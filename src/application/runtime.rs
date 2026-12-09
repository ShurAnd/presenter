//! Единственный владелец прикладного состояния восстановления и его сроков.
//!
//! Runtime работает в отдельном потоке. GUI отправляет команды и наблюдения,
//! читает иммутабельный snapshot и получает события. Остановка подтверждается
//! флагом `done` только после фактического выхода цикла и финальной записи;
//! timeout сам по себе не считается завершением.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::fleet::AppMode;

use super::commands::{
    AppCommand, AppError, CommandId, CommandReply, FleetCommand, RecoveryCommand,
    RecoveryObservation, COMMAND_REPLY_TIMEOUT,
};
use super::events::{ApplicationEvent, OperationOutcome};
use super::fleet::{FleetForward, FleetService};
use super::operations::OperationRegistry;
use super::recovery::RecoveryService;
use super::scheduler::{ScheduledTask, Scheduler};
use super::snapshot::{ApplicationSnapshot, RuntimeMetrics, ShutdownReport};

const INPUT_CAPACITY: usize = 256;
const EVENT_CAPACITY: usize = 512;
const COMMAND_HISTORY_CAPACITY: usize = 256;
const MAX_CANCELLED_DRAIN: usize = 256;
const MAX_INPUTS_PER_ITERATION: usize = 32;
const MAX_DEADLINES_PER_ITERATION: usize = 64;
/// Верхняя граница ожидания без сроков: поток просыпается только по команде,
/// наблюдению или остановке.
const IDLE_WAIT: Duration = Duration::from_secs(1);
const METRICS_PUBLISH_INTERVAL: Duration = Duration::from_secs(1);
const STORE_TICK: Duration = Duration::from_millis(100);
const FINISH_POLL: Duration = Duration::from_millis(500);

enum RuntimeInput {
    Command { id: CommandId, command: AppCommand, reply: SyncSender<CommandReply> },
    Observation(RecoveryObservation),
    /// Пробуждение scheduler после shutdown flag или внешнего события. Не
    /// является командой и не меняет прикладное состояние.
    Wake,
}

/// Ограниченная история результатов команд. Позволяет после `Pending`
/// определить фактический результат, не повторяя потенциально выполненную
/// команду.
#[derive(Default)]
struct CommandJournal {
    order: VecDeque<CommandId>,
    replies: BTreeMap<CommandId, CommandReply>,
}

impl CommandJournal {
    fn record(&mut self, id: CommandId, reply: CommandReply) {
        if self.replies.insert(id, reply).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > COMMAND_HISTORY_CAPACITY {
            if let Some(oldest) = self.order.pop_front() {
                self.replies.remove(&oldest);
            }
        }
    }

    fn get(&self, id: CommandId) -> Option<CommandReply> {
        self.replies.get(&id).cloned()
    }
}

/// Мини-адаптер для callback сетевого worker: не владеет состоянием, только
/// просит runtime проснуться.
pub(crate) struct FleetWake {
    tx: SyncSender<RuntimeInput>,
    stop: Arc<AtomicBool>,
}

impl FleetWake {
    pub(crate) fn wake(&self) {
        if !self.stop.load(Ordering::SeqCst) {
            let _ = self.tx.try_send(RuntimeInput::Wake);
        }
    }
}

pub(crate) struct ApplicationHandle {
    instance_id: u64,
    tx: SyncSender<RuntimeInput>,
    events: Receiver<ApplicationEvent>,
    fleet_events: Receiver<FleetForward>,
    snapshot: Arc<RwLock<Arc<ApplicationSnapshot>>>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    done_rx: Receiver<()>,
    join: Option<JoinHandle<()>>,
    next_command: AtomicU64,
    journal: Arc<Mutex<CommandJournal>>,
}

impl ApplicationHandle {
    /// Запустить Controller runtime. `store_path = None` создаёт выключенное
    /// восстановление (Agent, тестовая среда без профиля). `wake` — только
    /// платформенное уведомление GUI о новом событии; оно не вычисляет сроки и
    /// не выполняет прикладную логику.
    pub(crate) fn start(
        mode: AppMode,
        store_path: Option<PathBuf>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);
        let instance_id = crate::fleet::recovery::now_unix_ms()
            .wrapping_shl(16)
            .wrapping_add(NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed));
        let recovery = match store_path {
            Some(path) => RecoveryService::open(path),
            None => RecoveryService::disabled("состояние восстановления отключено для этого режима"),
        };
        let (mut fleet, fleet_events) = FleetService::new();
        let snapshot = Arc::new(RwLock::new(Arc::new(ApplicationSnapshot::initial(
            instance_id,
            mode,
            fleet.snapshot(),
            recovery.view(),
        ))));
        let (tx, rx) = sync_channel(INPUT_CAPACITY);
        let (event_tx, events) = sync_channel(EVENT_CAPACITY);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let journal = Arc::new(Mutex::new(CommandJournal::default()));
        let thread_snapshot = snapshot.clone();
        let thread_done = done.clone();
        let thread_stop = stop.clone();
        let thread_journal = journal.clone();
        let join = thread::Builder::new()
            .name("application-runtime".into())
            .spawn(move || {
                run_runtime(
                    instance_id,
                    mode,
                    recovery,
                    fleet,
                    thread_snapshot,
                    rx,
                    event_tx,
                    thread_stop,
                    thread_done,
                    done_tx,
                    wake,
                    thread_journal,
                );
            })
            .map_err(|error| {
                crate::jlog!("[Application] runtime spawn_failed: {error}");
                error
            })
            .ok();
        if join.is_none() {
            // Runtime не существует: нельзя оставлять ложное ожидание в
            // ShutdownBarrier. Восстановление в этом запуске недоступно.
            done.store(true, Ordering::SeqCst);
        }
        Self {
            instance_id,
            tx,
            events,
            fleet_events,
            snapshot,
            stop,
            done,
            done_rx,
            join,
            next_command: AtomicU64::new(1),
            journal,
        }
    }

    pub(crate) fn instance_id(&self) -> u64 {
        self.instance_id
    }

    pub(crate) fn snapshot(&self) -> Arc<ApplicationSnapshot> {
        read_snapshot(&self.snapshot)
    }

    /// Отправить команду и дождаться подтверждения принятия/короткого
    /// результата. Длительные операции завершаются отдельным событием и
    /// отражаются в snapshot.
    pub(crate) fn submit(&self, command: AppCommand) -> CommandReply {
        if self.done.load(Ordering::SeqCst) {
            return CommandReply::Rejected(AppError::stopped());
        }
        if self.stop.load(Ordering::SeqCst) {
            return CommandReply::Rejected(AppError::shutting_down());
        }
        let id = CommandId(self.next_command.fetch_add(1, Ordering::SeqCst));
        let (reply_tx, reply_rx) = sync_channel(1);
        // Команда пользователя не должна теряться молча. Очередь ограничена;
        // при полном канале честно сообщаем busy, не выдавая команду за принятую.
        match self.tx.try_send(RuntimeInput::Command { id, command, reply: reply_tx }) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => return CommandReply::Rejected(AppError::busy()),
            Err(TrySendError::Disconnected(_)) => {
                return CommandReply::Rejected(AppError::stopped());
            }
        }
        match reply_rx.recv_timeout(COMMAND_REPLY_TIMEOUT) {
            Ok(reply) => reply,
            // Команда уже в очереди и может исполниться. Не выдаём её за
            // отклонённую: GUI обязан запомнить CommandId и позднее запросить
            // фактический результат.
            Err(_) => CommandReply::Pending { command: id },
        }
    }

    /// Фактический результат ранее принятой команды, включая случай, когда
    /// `submit` вернул `Pending`.
    pub(crate) fn command_result(&self, command: CommandId) -> Option<CommandReply> {
        self.journal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(command)
    }

    /// Поставить команду без ожидания ответа. Нужна диагностике и будущим
    /// пакетным операциям; `Accepted` здесь означает только доставку в очередь.
    pub(crate) fn try_submit(&self, command: AppCommand) -> Result<CommandId, AppError> {
        if self.done.load(Ordering::SeqCst) {
            return Err(AppError::stopped());
        }
        if self.stop.load(Ordering::SeqCst) {
            return Err(AppError::shutting_down());
        }
        let id = CommandId(self.next_command.fetch_add(1, Ordering::SeqCst));
        let (reply_tx, _reply_rx) = sync_channel(1);
        match self.tx.try_send(RuntimeInput::Command { id, command, reply: reply_tx }) {
            Ok(()) => Ok(id),
            Err(TrySendError::Full(_)) => Err(AppError::busy()),
            Err(TrySendError::Disconnected(_)) => Err(AppError::stopped()),
        }
    }
    /// Send+Sync-пробуждение для callback сетевого worker. Сеть уже работает
    /// в своём worker; это только ускоряет прикладной loop.
    pub(crate) fn fleet_wake(&self) -> FleetWake {
        FleetWake { tx: self.tx.clone(), stop: self.stop.clone() }
    }

    // (drain_fleet_events ниже)

    /// Забрать не более `limit` событий для legacy ShowCoordinator/панелей.
    pub(crate) fn drain_fleet_events(&self, limit: usize) -> Vec<FleetForward> {
        let mut events = Vec::new();
        while events.len() < limit {
            match self.fleet_events.try_recv() {
                Ok(event) => events.push(event),
                Err(_) => break,
            }
        }
        if !events.is_empty() {
            // Освободили визуальный backlog — просим runtime продолжить приём
            // сетевых событий без ожидания следующего 100-мс срока.
            let _ = self.tx.try_send(RuntimeInput::Wake);
        }
        events
    }

    pub(crate) fn observe(&self, observation: RecoveryObservation) {
        if self.done.load(Ordering::SeqCst) {
            return;
        }
        let _ = self.tx.try_send(RuntimeInput::Observation(observation));
    }

    /// Неблокирующее чтение событий; не более `limit` за кадр.
    pub(crate) fn drain_events(&self, limit: usize) -> Vec<ApplicationEvent> {
        let mut events = Vec::new();
        while events.len() < limit {
            match self.events.try_recv() {
                Ok(event) => events.push(event),
                Err(_) => break,
            }
        }
        events
    }

    /// Флаг фактического выхода runtime для ShutdownBarrier.
    pub(crate) fn done_flag(&self) -> Arc<AtomicBool> {
        self.done.clone()
    }

    /// Попросить runtime завершиться. Никогда не блокирует GUI: stop flag
    /// проверяется циклом, а `Wake` лишь ускоряет пробуждение. Подтверждением
    /// является только `done_flag` после финальной записи.
    pub(crate) fn request_shutdown(&self) {
        if self.done.load(Ordering::SeqCst) {
            return;
        }
        self.stop.store(true, Ordering::SeqCst);
        // Если очередь заполнена, сам stop flag всё равно будет замечен не
        // позднее ближайшего deadline (100 мс).
        let _ = self.tx.try_send(RuntimeInput::Wake);
    }

    /// Синхронная ветка выхода: дождаться подтверждения, но не считать timeout
    /// успехом. Результат финальной записи читается из snapshot отдельно.
    pub(crate) fn shutdown_blocking(&mut self) -> Option<ShutdownReport> {
        self.request_shutdown();
        if self.done.load(Ordering::SeqCst) && self.join.is_none() {
            // Повторный вызов после уже подтверждённой остановки не должен
            // ждать второй сигнал канала.
            return self.snapshot().shutdown.clone();
        }
        let confirmed = self.done_rx.recv_timeout(Duration::from_secs(8)).is_ok();
        if confirmed {
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
            return self.snapshot().shutdown.clone();
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn test_replace_store(&self, path: PathBuf) -> super::snapshot::RecoveryView {
        let _ = self.submit(AppCommand::Recovery(RecoveryCommand::TestReplaceStore(path)));
        self.snapshot().recovery.clone()
    }

    #[cfg(test)]
    pub(crate) fn test_set_prompt(&self, saved: crate::fleet::recovery::SavedActiveShow) {
        let _ = self.submit(AppCommand::Recovery(RecoveryCommand::TestSetPrompt(Arc::new(saved))));
    }

    #[cfg(test)]
    pub(crate) fn test_set_enabled(&self, enabled: bool) {
        let _ = self.submit(AppCommand::Recovery(RecoveryCommand::TestSetEnabled(enabled)));
    }

    /// Не блокировать Drop: если runtime уже остановлен или занят, поток
    /// завершится по собственному ShutdownBarrier.
    fn request_shutdown_on_drop(&self) {
        if self.done.load(Ordering::SeqCst) {
            return;
        }
        // Drop не должен блокировать GUI, если runtime занят диском.
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.try_send(RuntimeInput::Wake);
    }
}

impl Drop for ApplicationHandle {
    fn drop(&mut self) {
        self.request_shutdown_on_drop();
    }
}

fn read_snapshot(cell: &Arc<RwLock<Arc<ApplicationSnapshot>>>) -> Arc<ApplicationSnapshot> {
    match cell.read() {
        Ok(guard) => guard.clone(),
        Err(error) => error.into_inner().clone(),
    }
}

fn publish_snapshot(
    cell: &Arc<RwLock<Arc<ApplicationSnapshot>>>,
    snapshot: ApplicationSnapshot,
) -> Arc<ApplicationSnapshot> {
    let snapshot = Arc::new(snapshot);
    match cell.write() {
        Ok(mut guard) => *guard = snapshot.clone(),
        Err(error) => *error.into_inner() = snapshot.clone(),
    }
    snapshot
}

fn send_event(
    tx: &SyncSender<ApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    event: ApplicationEvent,
    gap_pending: &mut bool,
    metrics: &mut RuntimeMetrics,
) {
    if *gap_pending {
        match tx.try_send(ApplicationEvent::EventGap) {
            Ok(()) => {
                *gap_pending = false;
                wake();
            }
            Err(TrySendError::Full(_)) => {
                metrics.event_gaps = metrics.event_gaps.saturating_add(1);
                return;
            }
            Err(TrySendError::Disconnected(_)) => return,
        }
    }
    match tx.try_send(event) {
        Ok(()) => wake(),
        Err(TrySendError::Full(_)) => {
            *gap_pending = true;
            metrics.event_gaps = metrics.event_gaps.saturating_add(1);
        }
        Err(TrySendError::Disconnected(_)) => {}
    }
}

struct RuntimeState {
    instance_id: u64,
    mode: AppMode,
    recovery: RecoveryService,
    fleet: FleetService,
    operations: OperationRegistry,
    metrics: RuntimeMetrics,
    revision: u64,
    shutting_down: bool,
    shutdown: Option<ShutdownReport>,
    gap_pending: bool,
    journal: Arc<Mutex<CommandJournal>>,
}

impl RuntimeState {
    fn publish(&mut self, cell: &Arc<RwLock<Arc<ApplicationSnapshot>>>) {
        self.revision = self.revision.saturating_add(1);
        self.metrics.snapshots = self.metrics.snapshots.saturating_add(1);
        let snapshot = ApplicationSnapshot {
            revision: self.revision,
            instance_id: self.instance_id,
            mode: self.mode,
            shutting_down: self.shutting_down,
            shutdown: self.shutdown.clone(),
            fleet: self.fleet.snapshot(),
            recovery: self.recovery.view(),
            operations: self.operations.view(),
            metrics: self.metrics,
        };
        publish_snapshot(cell, snapshot);
    }

    fn event(
        &mut self,
        events: &SyncSender<ApplicationEvent>,
        wake: &Arc<dyn Fn() + Send + Sync>,
        event: ApplicationEvent,
    ) {
        send_event(events, wake, event, &mut self.gap_pending, &mut self.metrics);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_runtime(
    instance_id: u64,
    mode: AppMode,
    recovery: RecoveryService,
    fleet: FleetService,
    snapshot_cell: Arc<RwLock<Arc<ApplicationSnapshot>>>,
    input: Receiver<RuntimeInput>,
    events: SyncSender<ApplicationEvent>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    done_tx: Sender<()>,
    wake: Arc<dyn Fn() + Send + Sync>,
    journal: Arc<Mutex<CommandJournal>>,
) {
    let mut runtime = RuntimeState {
        instance_id,
        mode,
        recovery,
        fleet,
        operations: OperationRegistry::default(),
        metrics: RuntimeMetrics::default(),
        revision: 0,
        shutting_down: false,
        shutdown: None,
        gap_pending: false,
        journal,
    };
    let mut scheduler = Scheduler::new();
    scheduler.schedule_after(STORE_TICK, ScheduledTask::RecoveryTick);
    scheduler.schedule_after(FINISH_POLL, ScheduledTask::RecoveryFinishPoll);
    let mut last_metrics_publish = Instant::now();

    while !stop.load(Ordering::SeqCst) {
        runtime.metrics.iterations = runtime.metrics.iterations.saturating_add(1);
        let now = Instant::now();
        let mut immediate = false;
        let timeout = scheduler.wait_timeout(now, IDLE_WAIT);
        let mut processed = 0usize;
        match input.recv_timeout(timeout) {
            Ok(message) => {
                processed += 1;
                handle_input(message, &mut runtime, &events, &wake, &snapshot_cell, &stop);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        while !stop.load(Ordering::SeqCst) && processed < MAX_INPUTS_PER_ITERATION {
            match input.try_recv() {
                Ok(message) => {
                    processed += 1;
                    handle_input(message, &mut runtime, &events, &wake, &snapshot_cell, &stop);
                }
                Err(_) => break,
            }
        }
        if processed == MAX_INPUTS_PER_ITERATION {
            immediate = true;
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }

        let due = scheduler.due(Instant::now(), MAX_DEADLINES_PER_ITERATION);
        for task in due {
            match task {
                ScheduledTask::RecoveryTick => {
                    let now = Instant::now();
                    runtime.recovery.tick(now);
                    if runtime.recovery.observation_due(now) {
                        runtime.event(&events, &wake, ApplicationEvent::RecoveryObservationDue);
                        runtime.recovery.mark_observation_requested(now);
                    }
                    scheduler.schedule_after(STORE_TICK, ScheduledTask::RecoveryTick);
                }
                ScheduledTask::RecoveryFinishPoll => {
                    if runtime.recovery.finish_due(Instant::now()) {
                        runtime.event(&events, &wake, ApplicationEvent::RecoveryFinishDue);
                    }
                    scheduler.schedule_after(FINISH_POLL, ScheduledTask::RecoveryFinishPoll);
                }
            }
            runtime.metrics.deadline_fires = runtime.metrics.deadline_fires.saturating_add(1);
        }

        runtime.fleet.poll(Instant::now());

        let metrics_due = last_metrics_publish.elapsed() >= METRICS_PUBLISH_INTERVAL;
        let recovery_dirty = runtime.recovery.take_dirty();
        let fleet_dirty = runtime.fleet.take_dirty();
        if recovery_dirty || fleet_dirty || metrics_due {
            runtime.publish(&snapshot_cell);
            runtime.event(&events, &wake, ApplicationEvent::StateChanged { revision: runtime.revision });
            last_metrics_publish = Instant::now();
        }
        if immediate {
            continue;
        }
    }

    runtime.shutting_down = true;
    let cancelled_commands = cancel_pending_commands(&input, &mut runtime);
    let unflushed_forward_events = runtime.fleet.pending_len();
    runtime.fleet.detach(true);
    let flush_error = runtime.recovery.shutdown_flush().err();
    if let Some(error) = &flush_error {
        crate::jlog!("[Application] shutdown_flush_failed: {error}");
    }
    runtime.shutdown = Some(ShutdownReport {
        flush_error,
        cancelled_commands,
        unflushed_forward_events,
    });
    runtime.publish(&snapshot_cell);
    done.store(true, Ordering::SeqCst);
    let _ = done_tx.send(());
    let _ = events.try_send(ApplicationEvent::RuntimeStopped);
    wake();
}

fn cancel_pending_commands(input: &Receiver<RuntimeInput>, runtime: &mut RuntimeState) -> usize {
    let mut cancelled = 0usize;
    while cancelled < MAX_CANCELLED_DRAIN {
        match input.try_recv() {
            Ok(RuntimeInput::Command { id, reply, .. }) => {
                let result = CommandReply::Cancelled { command: id };
                runtime
                    .journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .record(id, result.clone());
                let _ = reply.send(result);
                cancelled = cancelled.saturating_add(1);
            }
            Ok(RuntimeInput::Observation(_)) | Ok(RuntimeInput::Wake) => {}
            Err(_) => break,
        }
    }
    cancelled
}

fn handle_input(
    message: RuntimeInput,
    runtime: &mut RuntimeState,
    events: &SyncSender<ApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    snapshot_cell: &Arc<RwLock<Arc<ApplicationSnapshot>>>,
    stop: &AtomicBool,
) {
    match message {
        RuntimeInput::Command { id, command, reply } => {
            if stop.load(Ordering::SeqCst) {
                let result = CommandReply::Cancelled { command: id };
                runtime
                    .journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .record(id, result.clone());
                let _ = reply.send(result);
                return;
            }
            runtime.metrics.commands = runtime.metrics.commands.saturating_add(1);
            let result = handle_command(command, runtime, events, wake);
            runtime
                .journal
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .record(id, result.clone());
            if let CommandReply::Rejected(error) = &result {
                runtime.event(
                    events,
                    wake,
                    ApplicationEvent::CommandRejected {
                        command: id,
                        code: error.code,
                        message: error.message.clone(),
                    },
                );
            }
            // Команда, меняющая состояние, публикует snapshot до ответа: GUI
            // получает согласованный результат, а не прошлую ревизию.
            let recovery_dirty = runtime.recovery.take_dirty();
            let fleet_dirty = runtime.fleet.take_dirty();
            if recovery_dirty || fleet_dirty {
                runtime.publish(snapshot_cell);
                let revision = runtime.revision;
                runtime.event(events, wake, ApplicationEvent::StateChanged { revision });
            }
            let _ = reply.send(result);
        }
        RuntimeInput::Observation(observation) => {
            runtime.metrics.observations = runtime.metrics.observations.saturating_add(1);
            runtime.recovery.observe(observation);
        }
        RuntimeInput::Wake => {}
    }
}

fn handle_command(
    command: AppCommand,
    runtime: &mut RuntimeState,
    events: &SyncSender<ApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> CommandReply {
    match command {
        AppCommand::Fleet(command) => match command {
            FleetCommand::Attach { receiver, handle, reset } => {
                match runtime.fleet.attach(receiver, handle, reset) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => CommandReply::Rejected(AppError::rejected_fleet(error)),
                }
            }
            FleetCommand::Detach { clear } => {
                runtime.fleet.detach(clear);
                CommandReply::Accepted { operation: None }
            }
            FleetCommand::Reset => {
                runtime.fleet.detach(true);
                CommandReply::Accepted { operation: None }
            }
            FleetCommand::ForgetAgent(agent_id) => {
                runtime.fleet.forget(&agent_id);
                CommandReply::Accepted { operation: None }
            }
            FleetCommand::RenameAgent { agent_id, name } => {
                runtime.fleet.rename(&agent_id, &name);
                CommandReply::Accepted { operation: None }
            }
        },
        #[cfg(debug_assertions)]
        AppCommand::DiagnosticHold(duration) => {
            // Только диагностика probe: имитирует занятый runtime, чтобы
            // проверить `Pending` и последующее определение результата.
            std::thread::sleep(duration);
            CommandReply::Accepted { operation: None }
        }
        AppCommand::Recovery(command) => match command {
            RecoveryCommand::Reload => {
                runtime.recovery.reload_for_command();
                CommandReply::Accepted { operation: None }
            }
            RecoveryCommand::SaveCritical { saved, active } => {
                let operation = match runtime.operations.begin(
                    runtime.instance_id,
                    "recovery_save",
                    "сохранение состояния мероприятия",
                ) {
                    Ok(operation) => operation,
                    Err(error) => return CommandReply::Rejected(AppError::operation_limit(error)),
                };
                let result = runtime.recovery.save_critical(saved.as_deref(), active);
                let outcome = if result.is_ok() {
                    OperationOutcome::Completed
                } else {
                    OperationOutcome::Failed
                };
                if runtime.operations.finish(
                    operation,
                    outcome,
                    result.as_ref().err().cloned().unwrap_or_default(),
                ) {
                    runtime.event(events, wake, ApplicationEvent::OperationFinished { id: operation, outcome });
                }
                CommandReply::Saved(result)
            }
            RecoveryCommand::Flush { saved, active } => {
                CommandReply::Saved(runtime.recovery.flush(saved.as_deref(), active))
            }
            RecoveryCommand::TakePrompt => {
                let (saved, finish_pending) = runtime.recovery.take_prompt();
                CommandReply::Prompt { saved, finish_pending }
            }
            RecoveryCommand::Discard => CommandReply::Discarded(runtime.recovery.discard()),
            RecoveryCommand::CancelPending => {
                runtime.recovery.cancel_pending();
                CommandReply::Accepted { operation: None }
            }
            RecoveryCommand::SetEnabled(enabled) => {
                runtime.recovery.set_enabled(enabled);
                CommandReply::Accepted { operation: None }
            }
            RecoveryCommand::SetFinishPending(pending) => {
                runtime.recovery.set_finish_pending(pending);
                CommandReply::Accepted { operation: None }
            }
            RecoveryCommand::SetMaterialHint { source, item_id } => {
                runtime.recovery.set_material_hint(source, item_id);
                CommandReply::Accepted { operation: None }
            }
            RecoveryCommand::SetChairmanHint(chairman) => {
                runtime.recovery.set_chairman_hint(chairman);
                CommandReply::Accepted { operation: None }
            }
            RecoveryCommand::SetSourceError(error) => {
                runtime.recovery.set_source_error(error);
                CommandReply::Accepted { operation: None }
            }
            #[cfg(test)]
            RecoveryCommand::TestReplaceStore(path) => {
                runtime.recovery.replace_store_for_tests(path);
                CommandReply::Accepted { operation: None }
            }
            #[cfg(test)]
            RecoveryCommand::TestSetPrompt(saved) => {
                runtime.recovery.set_prompt_for_tests(saved);
                CommandReply::Accepted { operation: None }
            }
            #[cfg(test)]
            RecoveryCommand::TestSetEnabled(enabled) => {
                runtime.recovery.set_enabled_for_tests(enabled);
                CommandReply::Accepted { operation: None }
            }
        },
    }
}

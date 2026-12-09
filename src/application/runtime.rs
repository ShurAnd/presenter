//! Единственный владелец прикладного состояния восстановления и его сроков.
//!
//! Runtime работает в отдельном потоке. GUI отправляет команды и наблюдения,
//! читает иммутабельный snapshot и получает события. Остановка подтверждается
//! флагом `done` только после фактического выхода цикла и финальной записи;
//! timeout сам по себе не считается завершением.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::fleet::AppMode;

use super::commands::{
    AppCommand, AppError, CommandId, CommandReply, RecoveryCommand, RecoveryObservation,
    COMMAND_REPLY_TIMEOUT,
};
use super::events::{ApplicationEvent, OperationOutcome};
use super::operations::OperationRegistry;
use super::recovery::RecoveryService;
use super::scheduler::{ScheduledTask, Scheduler};
use super::snapshot::{ApplicationSnapshot, RuntimeMetrics};

const INPUT_CAPACITY: usize = 256;
const EVENT_CAPACITY: usize = 512;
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
    Shutdown { ack: SyncSender<()> },
}

pub(crate) struct ApplicationHandle {
    instance_id: u64,
    tx: SyncSender<RuntimeInput>,
    events: Receiver<ApplicationEvent>,
    snapshot: Arc<RwLock<Arc<ApplicationSnapshot>>>,
    done: Arc<AtomicBool>,
    done_rx: Receiver<()>,
    join: Option<JoinHandle<()>>,
    next_command: AtomicU64,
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
        let snapshot = Arc::new(RwLock::new(Arc::new(ApplicationSnapshot::initial(
            instance_id,
            mode,
            recovery.view(),
        ))));
        let (tx, rx) = sync_channel(INPUT_CAPACITY);
        let (event_tx, events) = sync_channel(EVENT_CAPACITY);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let done = Arc::new(AtomicBool::new(false));
        let thread_snapshot = snapshot.clone();
        let thread_done = done.clone();
        let join = thread::Builder::new()
            .name("application-runtime".into())
            .spawn(move || {
                run_runtime(
                    instance_id,
                    mode,
                    recovery,
                    thread_snapshot,
                    rx,
                    event_tx,
                    thread_done,
                    done_tx,
                    wake,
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
            snapshot,
            done,
            done_rx,
            join,
            next_command: AtomicU64::new(1),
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
            Err(_) => CommandReply::Rejected(AppError::timeout()),
        }
    }

    /// Наблюдение не является пользовательской командой: при заполненной
    /// очереди оно безопасно пропускается, следующий срок попросит новое.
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

    /// Попросить runtime завершиться; подтверждение придёт в `done_flag`.
    pub(crate) fn request_shutdown(&self) {
        if self.done.load(Ordering::SeqCst) {
            return;
        }
        let (ack, _rx) = sync_channel(1);
        // Остановка должна быть доставлена даже при заполненной очереди команд.
        // Runtime разбирает ограниченные пачки, поэтому ожидание ограничено.
        let _ = self.tx.send(RuntimeInput::Shutdown { ack });
    }

    /// Синхронная ветка выхода: дождаться подтверждения, но не считать timeout
    /// успехом.
    pub(crate) fn shutdown_blocking(&mut self) -> bool {
        self.request_shutdown();
        let confirmed = self.done_rx.recv_timeout(Duration::from_secs(8)).is_ok();
        if confirmed {
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
        confirmed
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
        // Drop не должен блокировать GUI, если runtime занят диском. Явная
        // остановка использует гарантированную доставку и ShutdownBarrier.
        let (ack, _rx) = sync_channel(1);
        let _ = self.tx.try_send(RuntimeInput::Shutdown { ack });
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
    operations: OperationRegistry,
    metrics: RuntimeMetrics,
    revision: u64,
    shutting_down: bool,
    gap_pending: bool,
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

fn run_runtime(
    instance_id: u64,
    mode: AppMode,
    recovery: RecoveryService,
    snapshot_cell: Arc<RwLock<Arc<ApplicationSnapshot>>>,
    input: Receiver<RuntimeInput>,
    events: SyncSender<ApplicationEvent>,
    done: Arc<AtomicBool>,
    done_tx: Sender<()>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let mut runtime = RuntimeState {
        instance_id,
        mode,
        recovery,
        operations: OperationRegistry::default(),
        metrics: RuntimeMetrics::default(),
        revision: 0,
        shutting_down: false,
        gap_pending: false,
    };
    let mut scheduler = Scheduler::new();
    scheduler.schedule_after(STORE_TICK, ScheduledTask::RecoveryTick);
    scheduler.schedule_after(FINISH_POLL, ScheduledTask::RecoveryFinishPoll);
    let mut last_metrics_publish = Instant::now();
    let mut stop = false;

    while !stop {
        runtime.metrics.iterations = runtime.metrics.iterations.saturating_add(1);
        let now = Instant::now();
        let mut immediate = false;
        let timeout = scheduler.wait_timeout(now, IDLE_WAIT);
        let mut processed = 0usize;
        match input.recv_timeout(timeout) {
            Ok(message) => {
                processed += 1;
                stop = handle_input(message, &mut runtime, &events, &wake, &snapshot_cell);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        while !stop && processed < MAX_INPUTS_PER_ITERATION {
            match input.try_recv() {
                Ok(message) => {
                    processed += 1;
                    stop = handle_input(message, &mut runtime, &events, &wake, &snapshot_cell);
                }
                Err(_) => break,
            }
        }
        if processed == MAX_INPUTS_PER_ITERATION {
            immediate = true;
        }
        if stop {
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

        let metrics_due = last_metrics_publish.elapsed() >= METRICS_PUBLISH_INTERVAL;
        if runtime.recovery.take_dirty() || metrics_due {
            runtime.publish(&snapshot_cell);
            runtime.event(&events, &wake, ApplicationEvent::StateChanged { revision: runtime.revision });
            last_metrics_publish = Instant::now();
        }
        if immediate {
            continue;
        }
    }

    runtime.shutting_down = true;
    runtime.recovery.shutdown_flush();
    runtime.publish(&snapshot_cell);
    done.store(true, Ordering::SeqCst);
    let _ = done_tx.send(());
    let _ = events.try_send(ApplicationEvent::RuntimeStopped);
}

fn handle_input(
    message: RuntimeInput,
    runtime: &mut RuntimeState,
    events: &SyncSender<ApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    snapshot_cell: &Arc<RwLock<Arc<ApplicationSnapshot>>>,
) -> bool {
    match message {
        RuntimeInput::Command { id, command, reply } => {
            runtime.metrics.commands = runtime.metrics.commands.saturating_add(1);
            let result = handle_command(command, runtime, events, wake);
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
            if runtime.recovery.take_dirty() {
                runtime.publish(snapshot_cell);
                let revision = runtime.revision;
                runtime.event(events, wake, ApplicationEvent::StateChanged { revision });
            }
            let _ = reply.send(result);
            false
        }
        RuntimeInput::Observation(observation) => {
            runtime.metrics.observations = runtime.metrics.observations.saturating_add(1);
            runtime.recovery.observe(observation);
            false
        }
        RuntimeInput::Shutdown { ack } => {
            runtime.shutting_down = true;
            let _ = ack.send(());
            let _ = snapshot_cell;
            true
        }
    }
}

fn handle_command(
    command: AppCommand,
    runtime: &mut RuntimeState,
    events: &SyncSender<ApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> CommandReply {
    match command {
        AppCommand::Recovery(command) => match command {
            RecoveryCommand::Reload => {
                runtime.recovery.reload_for_command();
                CommandReply::Accepted { operation: None }
            }
            RecoveryCommand::SaveCritical { saved, active } => {
                let operation = runtime.operations.begin(
                    runtime.instance_id,
                    "recovery_save",
                    "сохранение состояния мероприятия",
                );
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

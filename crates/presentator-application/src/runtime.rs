//! Единственный владелец прикладного состояния Controller: recovery, Fleet
//! registry и ShowService.
//!
//! Runtime работает в отдельном потоке. GUI отправляет команды, читает
//! иммутабельный snapshot и получает события/платформенные effects. Остановка
//! подтверждается флагом `done` только после фактического выхода цикла и
//! финальной записи; timeout сам по себе не считается завершением.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use presentator_core::AppMode;
use presentator_core::{Clock, SecretProtector};
use presentator_storage::ports::{ConfigFileLockProvider, FileLockProvider};

use super::commands::{
    AppCommand, AppError, CommandId, CommandReply, FleetCommand, RecoveryCommand,
    ShowCommand, COMMAND_REPLY_TIMEOUT,
};
use super::effects::PlatformEffect;
use super::event_dispatch::{EventDispatcher, EventStreamError, EventSubscriptionCursor};
use super::events::{ApplicationEvent, OperationOutcome, SequencedApplicationEvent};
use super::fleet::{FleetForward, FleetService};
use super::material_runtime::{MaterialEffect, MaterialRuntime};
use super::operations::OperationRegistry;
use super::recovery::RecoveryService;
use super::scheduler::{ScheduledTask, Scheduler};
use super::show_runtime::ShowRuntime;
use super::snapshot::{ApplicationSnapshot, RuntimeMetrics, ShutdownReport};

const INPUT_CAPACITY: usize = 256;
const EMERGENCY_INPUT_CAPACITY: usize = 16;
const MAX_EMERGENCY_PER_ITERATION: usize = 4;
/// Отдельный резерв доставки terminal/observation результатов материалов.
/// GUI-команды не могут вытеснить terminal result из этого канала.
const MATERIAL_RESULT_CAPACITY: usize = 128;
const EVENT_CAPACITY: usize = 512;
const EFFECT_CAPACITY: usize = 64;
const COMMAND_HISTORY_CAPACITY: usize = 256;
const MAX_CANCELLED_DRAIN: usize = 256;
const MAX_INPUTS_PER_ITERATION: usize = 32;
const MAX_DEADLINES_PER_ITERATION: usize = 64;
/// Верхняя граница ожидания без сроков: поток просыпается только по команде,
/// наблюдению или остановке.
const IDLE_WAIT: Duration = Duration::from_secs(1);
const SHOW_TICK: Duration = Duration::from_millis(100);
const MAX_AGENT_RESET_FLOORS: usize = 256;
const MATERIAL_TICK: Duration = Duration::from_millis(250);

enum RuntimeInput {
    Command { id: CommandId, command: AppCommand, reply: SyncSender<CommandReply> },
    /// Пробуждение scheduler после shutdown flag или внешнего события. Не
    /// является командой и не меняет прикладное состояние.
    Wake,
}

#[derive(Clone, Debug)]
pub enum CommandLookup {
    Pending,
    Ready(CommandReply),
    Expired,
    Unknown,
}

/// Ограниченная история результатов и зарегистрированных queue identities.
/// Произвольный внешний CommandId не попадает в cancelled set: cancel допустим
/// только для команды, которая действительно была поставлена этим handle.
#[derive(Default)]
struct CommandJournal {
    order: VecDeque<CommandId>,
    replies: BTreeMap<CommandId, CommandReply>,
    pending: std::collections::BTreeSet<CommandId>,
    expired_order: VecDeque<CommandId>,
    expired: std::collections::BTreeSet<CommandId>,
    cancelled: std::collections::HashSet<CommandId>,
}

impl CommandJournal {
    fn register(&mut self, id: CommandId) {
        self.pending.insert(id);
        self.expired.remove(&id);
    }

    fn unregister(&mut self, id: CommandId) {
        self.pending.remove(&id);
        self.cancelled.remove(&id);
    }

    fn record(&mut self, id: CommandId, reply: CommandReply) {
        self.unregister(id);
        if self.replies.insert(id, reply).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > COMMAND_HISTORY_CAPACITY {
            if let Some(oldest) = self.order.pop_front() {
                self.replies.remove(&oldest);
                if self.expired.insert(oldest) {
                    self.expired_order.push_back(oldest);
                }
            }
        }
        while self.expired_order.len() > COMMAND_HISTORY_CAPACITY {
            if let Some(oldest) = self.expired_order.pop_front() {
                self.expired.remove(&oldest);
            }
        }
    }

    fn get(&self, id: CommandId) -> Option<CommandReply> {
        self.replies.get(&id).cloned()
    }

    fn lookup(&self, id: CommandId) -> CommandLookup {
        if let Some(reply) = self.get(id) {
            return CommandLookup::Ready(reply);
        }
        if self.pending.contains(&id) {
            return CommandLookup::Pending;
        }
        if self.expired.contains(&id) {
            return CommandLookup::Expired;
        }
        CommandLookup::Unknown
    }

    fn request_cancel(&mut self, id: CommandId) -> bool {
        if !self.pending.contains(&id) || self.replies.contains_key(&id) {
            return false;
        }
        self.cancelled.insert(id);
        true
    }

    fn take_cancel(&mut self, id: CommandId) -> bool {
        self.cancelled.remove(&id)
    }
}

/// Мини-адаптер для callback сетевого worker: не владеет состоянием, только
/// просит runtime проснуться.
pub struct FleetWake {
    tx: SyncSender<RuntimeInput>,
    stop: Arc<AtomicBool>,
}

impl FleetWake {
    pub fn wake(&self) {
        if !self.stop.load(Ordering::SeqCst) {
            let _ = self.tx.try_send(RuntimeInput::Wake);
        }
    }
}

#[derive(Clone)]
pub struct ApplicationDependencies {
    pub clock: Arc<dyn Clock>,
    pub audio: Arc<dyn super::audio::AudioPortFactory>,
    pub secrets: Arc<dyn SecretProtector>,
    pub file_locks: Arc<dyn FileLockProvider>,
    pub config_locks: Arc<dyn ConfigFileLockProvider>,
    pub vinteo_config_path: PathBuf,
}

impl ApplicationDependencies {
    pub fn new(
        clock: Arc<dyn Clock>,
        audio: Arc<dyn super::audio::AudioPortFactory>,
        secrets: Arc<dyn SecretProtector>,
        file_locks: Arc<dyn FileLockProvider>,
        config_locks: Arc<dyn ConfigFileLockProvider>,
        vinteo_config_path: PathBuf,
    ) -> Self {
        Self { clock, audio, secrets, file_locks, config_locks, vinteo_config_path }
    }
}

pub struct ApplicationHandle {
    instance_id: u64,
    tx: SyncSender<RuntimeInput>,
    emergency_tx: SyncSender<RuntimeInput>,
    material_tx: SyncSender<RuntimeInput>,
    events: EventDispatcher,
    // Receivers are wrapped so the shared handle is Sync for the Tauri
    // composition. Only one trusted adapter consumer thread drains effects; the
    // mutex protects that single-consumer contract and makes Arc<Handle> Send.
    fleet_events: Mutex<Receiver<FleetForward>>,
    platform_effects: Mutex<Receiver<PlatformEffect>>,
    material_effects: Mutex<Receiver<MaterialEffect>>,
    cancelled_effects: super::effects::CancelledEffectSet,
    /// Debug/probe-only producer for deterministic effect backpressure tests.
    /// Production runtime remains the only owner of effect scheduling.
    #[cfg(debug_assertions)]
    test_platform_effects: SyncSender<PlatformEffect>,
    snapshot: Arc<RwLock<Arc<ApplicationSnapshot>>>,
    /// Sender sync worker'а, созданного Application Runtime. GUI получает его
    /// только для передачи в Controller server, не владея lifecycle.
    sync_port: Arc<Mutex<Option<presentator_fleet::sync::InputSender>>>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    done_rx: Mutex<Receiver<()>>,
    join: Option<JoinHandle<()>>,
    next_command: AtomicU64,
    journal: Arc<Mutex<CommandJournal>>,
    startup_failed: Option<String>,
}

fn is_emergency_command(command: &AppCommand) -> bool {
    matches!(
        command,
        AppCommand::Show(ShowCommand::ForceResetShow | ShowCommand::ForceResetAgentShow { .. })
    )
}

fn send_routed_input(
    ordinary: &SyncSender<RuntimeInput>,
    emergency: &SyncSender<RuntimeInput>,
    id: CommandId,
    command: AppCommand,
    reply: SyncSender<CommandReply>,
) -> Result<(), TrySendError<RuntimeInput>> {
    let is_emergency = is_emergency_command(&command);
    let tx = if is_emergency { emergency } else { ordinary };
    let result = tx.try_send(RuntimeInput::Command { id, command, reply });
    if is_emergency {
        let metrics = presentator_diagnostics::queue::register(
            "application.runtime.emergency.queue",
            EMERGENCY_INPUT_CAPACITY,
        );
        if result.is_ok() {
            metrics.enqueued();
            let _ = ordinary.try_send(RuntimeInput::Wake);
        } else {
            metrics.rejected();
        }
    }
    result
}

impl ApplicationHandle {
    /// Запустить Controller runtime. `store_path = None` создаёт выключенное
    /// восстановление (Agent, тестовая среда без профиля). `wake` — только
    /// платформенное уведомление GUI о новом событии; оно не вычисляет сроки и
    /// не выполняет прикладную логику.
    pub fn start(
        mode: AppMode,
        store_path: Option<PathBuf>,
        wake: Arc<dyn Fn() + Send + Sync>,
        dependencies: ApplicationDependencies,
    ) -> Self {
        Self::start_impl(mode, store_path, wake, dependencies, false)
    }

    #[cfg(debug_assertions)]
    pub fn test_startup_failure(
        mode: AppMode,
        store_path: Option<PathBuf>,
        wake: Arc<dyn Fn() + Send + Sync>,
        dependencies: ApplicationDependencies,
    ) -> Self {
        Self::start_impl(mode, store_path, wake, dependencies, true)
    }

    fn start_impl(
        mode: AppMode,
        store_path: Option<PathBuf>,
        wake: Arc<dyn Fn() + Send + Sync>,
        dependencies: ApplicationDependencies,
        fail_thread_spawn: bool,
    ) -> Self {
        static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);
        let instance_id = presentator_recovery::now_unix_ms()
            .wrapping_shl(16)
            .wrapping_add(NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed));
        let recovery = match store_path {
            Some(path) => RecoveryService::open(path, dependencies.file_locks.clone()),
            None => RecoveryService::disabled(
                "состояние восстановления отключено для этого режима",
                dependencies.file_locks.clone(),
            ),
        };
        let (mut fleet, fleet_events) = FleetService::new();
        let snapshot = Arc::new(RwLock::new(Arc::new(ApplicationSnapshot::initial(
            instance_id,
            mode,
            fleet.snapshot(),
            recovery.view(),
        ))));
        let (tx, rx) = sync_channel(INPUT_CAPACITY);
        let (emergency_tx, emergency_rx) = sync_channel(EMERGENCY_INPUT_CAPACITY);
        let (material_tx, material_rx) = sync_channel(MATERIAL_RESULT_CAPACITY);
        let (event_tx, events) = sync_channel(EVENT_CAPACITY);
        let (effect_tx, platform_effects) = sync_channel(EFFECT_CAPACITY);
        #[cfg(debug_assertions)]
        let test_platform_effects = effect_tx.clone();
        let (material_effect_tx, material_effects) = sync_channel(EFFECT_CAPACITY);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let journal = Arc::new(Mutex::new(CommandJournal::default()));
        let cancelled_effects = super::effects::new_cancelled_effect_set();
        let sync_port = Arc::new(Mutex::new(None));
        let thread_snapshot = snapshot.clone();
        let thread_done = done.clone();
        let thread_stop = stop.clone();
        let thread_journal = journal.clone();
        let thread_cancelled_effects = cancelled_effects.clone();
        let thread_sync_port = sync_port.clone();
        let thread_wake = tx.clone();
        let mut startup_failed = None;
        let join = if fail_thread_spawn {
            startup_failed = Some("диагностический отказ создания runtime thread".into());
            None
        } else {
            match thread::Builder::new()
                .name("application-runtime".into())
                .spawn(move || {
                    run_runtime(
                        instance_id,
                        mode,
                        recovery,
                        fleet,
                        thread_snapshot,
                        rx,
                        emergency_rx,
                        material_rx,
                        event_tx,
                        effect_tx,
                        material_effect_tx,
                        thread_stop,
                        thread_done,
                        done_tx,
                        wake,
                        thread_journal,
                        thread_cancelled_effects,
                        thread_sync_port,
                        thread_wake,
                        dependencies,
                    );
                }) {
                Ok(join) => Some(join),
                Err(error) => {
                    presentator_diagnostics::jlog!("[Application] runtime spawn_failed: {error}");
                    startup_failed = Some(error.to_string());
                    None
                }
            }
        };
        if join.is_none() {
            // Runtime не существует: нельзя оставлять ложное ожидание в
            // ShutdownBarrier. Восстановление в этом запуске недоступно.
            done.store(true, Ordering::SeqCst);
        }
        Self {
            instance_id,
            tx,
            emergency_tx,
            material_tx,
            events: EventDispatcher::new(events),
            fleet_events: Mutex::new(fleet_events),
            platform_effects: Mutex::new(platform_effects),
            material_effects: Mutex::new(material_effects),
            cancelled_effects,
            #[cfg(debug_assertions)]
            test_platform_effects,
            snapshot,
            sync_port,
            stop,
            done,
            done_rx: Mutex::new(done_rx),
            join,
            next_command: AtomicU64::new(1),
            journal,
            startup_failed,
        }
    }

    pub fn startup_failed(&self) -> Option<&str> {
        self.startup_failed.as_deref()
    }

    pub fn instance_id(&self) -> u64 {
        self.instance_id
    }

    pub fn snapshot(&self) -> Arc<ApplicationSnapshot> {
        read_snapshot(&self.snapshot)
    }

    /// Отправить команду и дождаться подтверждения принятия/короткого
    /// результата. Длительные операции завершаются отдельным событием и
    /// отражаются в snapshot.
    pub fn submit(&self, command: AppCommand) -> CommandReply {
        if self.done.load(Ordering::SeqCst) {
            return CommandReply::Rejected(AppError::stopped());
        }
        if self.stop.load(Ordering::SeqCst) {
            return CommandReply::Rejected(AppError::shutting_down());
        }
        let id = CommandId(self.next_command.fetch_add(1, Ordering::SeqCst));
        let (reply_tx, reply_rx) = sync_channel(1);
        self.journal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .register(id);
        // Команда пользователя не должна теряться молча. Очередь ограничена;
        // при полном канале честно сообщаем busy, не выдавая команду за принятую.
        match send_routed_input(&self.tx, &self.emergency_tx, id, command, reply_tx) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                self.journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .unregister(id);
                return CommandReply::Rejected(AppError::busy());
            }
            Err(TrySendError::Disconnected(_)) => {
                self.journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .unregister(id);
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
    pub fn command_result(&self, command: CommandId) -> Option<CommandReply> {
        self.journal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(command)
    }

    pub fn command_lookup(&self, command: CommandId) -> CommandLookup {
        self.journal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .lookup(command)
    }

    /// Отменить ещё не применённую команду. Уже исполненная команда не
    /// отменяется; для показа в этом случае вызывается обычный Close.
    pub fn cancel_command(&self, command: CommandId) -> bool {
        if self.done.load(Ordering::SeqCst) {
            return false;
        }
        self.journal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .request_cancel(command)
    }

    /// Поставить команду без ожидания ответа. Нужна диагностике и будущим
    /// пакетным операциям; `Accepted` здесь означает только доставку в очередь.
    pub fn try_submit(&self, command: AppCommand) -> Result<CommandId, AppError> {
        self.try_submit_retain(command).map_err(|(error, _)| error)
    }

    /// Как `try_submit`, но при переполнении возвращает саму команду, чтобы
    /// adapter мог повторить доставку terminal result без повторного действия.
    pub fn try_submit_retain(
        &self,
        command: AppCommand,
    ) -> Result<CommandId, (AppError, AppCommand)> {
        if self.done.load(Ordering::SeqCst) {
            return Err((AppError::stopped(), command));
        }
        if self.stop.load(Ordering::SeqCst) {
            return Err((AppError::shutting_down(), command));
        }
        let id = CommandId(self.next_command.fetch_add(1, Ordering::SeqCst));
        let (reply_tx, _reply_rx) = sync_channel(1);
        self.journal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .register(id);
        match send_routed_input(&self.tx, &self.emergency_tx, id, command, reply_tx) {
            Ok(()) => Ok(id),
            Err(TrySendError::Full(RuntimeInput::Command { command, .. })) => {
                self.journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .unregister(id);
                Err((AppError::busy(), command))
            }
            Err(TrySendError::Disconnected(RuntimeInput::Command { command, .. })) => {
                self.journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .unregister(id);
                Err((AppError::stopped(), command))
            }
            Err(TrySendError::Full(RuntimeInput::Wake))
            | Err(TrySendError::Disconnected(RuntimeInput::Wake)) => {
                unreachable!("try_submit_retain always sends a Command")
            }
        }
    }
    /// Send+Sync-пробуждение для callback сетевого worker. Сеть уже работает
    /// в своём worker; это только ускоряет прикладной loop.
    /// Доставить terminal/observation материала по отдельному резервному
    /// каналу. Обычные GUI-команды не могут занять это место.
    pub fn try_submit_material_result(
        &self,
        command: AppCommand,
    ) -> Result<CommandId, (AppError, AppCommand)> {
        if self.done.load(Ordering::SeqCst) {
            return Err((AppError::stopped(), command));
        }
        if self.stop.load(Ordering::SeqCst) {
            return Err((AppError::shutting_down(), command));
        }
        let id = CommandId(self.next_command.fetch_add(1, Ordering::SeqCst));
        let (reply_tx, _reply_rx) = sync_channel(1);
        self.journal
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .register(id);
        match self.material_tx.try_send(RuntimeInput::Command {
            id,
            command,
            reply: reply_tx,
        }) {
            Ok(()) => {
                let _ = self.tx.try_send(RuntimeInput::Wake);
                Ok(id)
            }
            Err(TrySendError::Full(RuntimeInput::Command { command, .. })) => {
                self.journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .unregister(id);
                Err((AppError::busy(), command))
            }
            Err(TrySendError::Disconnected(RuntimeInput::Command { command, .. })) => {
                self.journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .unregister(id);
                Err((AppError::stopped(), command))
            }
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                unreachable!("material result always sends a Command")
            }
        }
    }

    pub fn fleet_wake(&self) -> FleetWake {
        FleetWake { tx: self.tx.clone(), stop: self.stop.clone() }
    }

    /// Sender существующего sync worker'а для Controller server. `None`, пока
    /// Application Runtime не запустил синхронизацию. GUI не создаёт второй
    /// handle и не владеет его lifecycle.
    pub fn sync_sender(&self) -> Option<presentator_fleet::sync::InputSender> {
        match self.sync_port.lock() {
            Ok(port) => port.clone(),
            Err(error) => error.into_inner().clone(),
        }
    }

    pub fn sync_snapshot(&self) -> super::sync::SyncSnapshot {
        self.snapshot().sync.clone()
    }

    // (drain_fleet_events ниже)

    /// Забрать не более `limit` событий для legacy ShowCoordinator/панелей.
    pub fn drain_fleet_events(&self, limit: usize) -> Vec<FleetForward> {
        let mut events = Vec::new();
        while events.len() < limit {
            match match self.fleet_events.lock() {
                Ok(receiver) => receiver.try_recv(),
                Err(error) => error.into_inner().try_recv(),
            } {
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

    /// Неблокирующее чтение платформенных эффектов. Legacy adapter исполняет
    /// их на UI thread и возвращает результат отдельной командой.
    pub fn drain_platform_effects(&self, limit: usize) -> Vec<PlatformEffect> {
        let mut effects = Vec::new();
        while effects.len() < limit {
            match match self.platform_effects.lock() {
                Ok(receiver) => receiver.try_recv(),
                Err(error) => error.into_inner().try_recv(),
            } {
                Ok(effect) => effects.push(effect),
                Err(_) => break,
            }
        }
        effects
    }

    pub fn take_effect_cancelled(&self, id: super::effects::EffectId) -> bool {
        super::effects::take_effect_cancelled(&self.cancelled_effects, id)
    }

    /// Diagnostics-only: enqueue already-identified platform effects to verify
    /// bounded backpressure. Не является production scheduling route.
    #[cfg(debug_assertions)]
    pub fn test_push_platform_effect(
        &self,
        effect: PlatformEffect,
    ) -> Result<(), String> {
        self.test_platform_effects
            .try_send(effect)
            .map_err(|error| format!("test platform effect: {error}"))
    }

    /// Effects подготовки/identity/синхронизации материалов. GUI исполняет их
    /// существующими workers и возвращает terminal result с generation.
    pub fn drain_material_effects(&self, limit: usize) -> Vec<MaterialEffect> {
        let mut effects = Vec::new();
        while effects.len() < limit {
            match match self.material_effects.lock() {
                Ok(receiver) => receiver.try_recv(),
                Err(error) => error.into_inner().try_recv(),
            } {
                Ok(effect) => effects.push(effect),
                Err(_) => break,
            }
        }
        effects
    }


    /// Legacy consumer того же единственного dispatcher. Подписки получают
    /// независимые копии и не теряют события из-за этого вызова.
    pub fn drain_events(&self, limit: usize) -> Vec<ApplicationEvent> {
        self.events.drain_legacy(limit)
    }

    pub fn subscribe_events(&self, capacity: usize) -> EventSubscriptionCursor {
        self.events.subscribe(capacity)
    }

    pub fn snapshot_and_subscribe(
        &self,
        capacity: usize,
    ) -> (Arc<ApplicationSnapshot>, EventSubscriptionCursor) {
        self.events.snapshot_and_subscribe(&self.snapshot, capacity)
    }

    pub fn drain_event_subscription(
        &self,
        subscription_id: u64,
        limit: usize,
    ) -> Result<Vec<SequencedApplicationEvent>, EventStreamError> {
        self.events.drain(subscription_id, limit)
    }

    pub fn unsubscribe_events(&self, subscription_id: u64) -> bool {
        self.events.unsubscribe(subscription_id)
    }

    pub fn event_subscription_count(&self) -> usize {
        self.events.subscription_count()
    }

    /// Флаг фактического выхода runtime для ShutdownBarrier.
    pub fn done_flag(&self) -> Arc<AtomicBool> {
        self.done.clone()
    }

    /// Попросить runtime завершиться. Никогда не блокирует GUI: stop flag
    /// проверяется циклом, а `Wake` лишь ускоряет пробуждение. Подтверждением
    /// является только `done_flag` после финальной записи.
    pub fn shutdown_requested(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    pub fn request_shutdown(&self) {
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
    pub fn shutdown_blocking(&mut self) -> Option<ShutdownReport> {
        self.request_shutdown();
        if self.done.load(Ordering::SeqCst) && self.join.is_none() {
            // Повторный вызов после уже подтверждённой остановки не должен
            // ждать второй сигнал канала.
            return self.snapshot().shutdown.clone();
        }
        let confirmed = match self.done_rx.lock() {
            Ok(receiver) => receiver.recv_timeout(Duration::from_secs(8)).is_ok(),
            Err(error) => error.into_inner().recv_timeout(Duration::from_secs(8)).is_ok(),
        };
        if confirmed {
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
            return self.snapshot().shutdown.clone();
        }
        None
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_replace_store(&self, path: PathBuf) -> super::snapshot::RecoveryView {
        let _ = self.submit(AppCommand::Recovery(RecoveryCommand::TestReplaceStore(path)));
        self.snapshot().recovery.clone()
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_prompt(&self, saved: presentator_recovery::SavedActiveShow) {
        let _ = self.submit(AppCommand::Recovery(RecoveryCommand::TestSetPrompt(Arc::new(saved))));
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_enabled(&self, enabled: bool) {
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

/// Платформенная Raster-подготовка публикует производные PNG через
/// существующий application-owned sync worker. Второй handle не создаётся.
impl super::raster::RasterSyncPort for ApplicationHandle {
    fn raster_snapshot(&self) -> presentator_fleet::sync::Snapshot {
        self.sync_snapshot().snapshot.unwrap_or_default()
    }

    fn set_raster_tasks(&self, sources: Vec<presentator_fleet::sync::RasterSource>) -> Result<(), String> {
        let Some(sender) = self.sync_sender() else {
            return Err("Fleet sync worker не запущен".into());
        };
        sender
            .try_send(presentator_fleet::sync::Input::SetRasterTasks(sources))
            .map_err(|error| {
                presentator_diagnostics::jlog_critical!(
                    "[Application] RASTER_SYNC_TASKS_DEFERRED reason={error}"
                );
                format!("sync input недоступен: {error}")
            })
    }
}

/// Прикладной desired set и наблюдения sync worker'а применяются в потоке
/// runtime. GUI не публикует материалы и не вычисляет readiness.
fn sync_tick(runtime: &mut RuntimeState) {
    let now = Instant::now();
    for command in runtime.sync.observe() {
        let _ = runtime.materials.handle(command, now);
    }
    sync_refresh(runtime);
    refresh_preview(runtime);
    if let Some(id) = runtime.preview.snapshot().selected_material {
        prepare_selected_pse(runtime, id);
    }
}

fn sync_refresh(runtime: &mut RuntimeState) {
    runtime
        .sync
        .set_desired(runtime.materials.desired_sync_sources());
}

/// Preview target/priority/thumbnail plan вычисляются application runtime по
/// авторитетным MaterialSnapshot/ShowSnapshot/PlaybackLifecycleSnapshot.
fn refresh_preview(runtime: &mut RuntimeState) {
    let (materials, _) = runtime.materials.snapshot();
    let show = runtime.show.snapshot();
    let playback = runtime.playback.snapshot();
    runtime.preview.update(&materials, &show, &playback);
    let preview = runtime.preview.snapshot();
    runtime.raster.update(&materials, &show, &preview);
}

fn prepare_selected_pse(runtime: &mut RuntimeState, material_id: u64) {
    use presentator_core::material::{DisplayMode, MaterialKind};
    let identity = (material_id, runtime.sync.snapshot().revision);
    if runtime.last_pse_prepare == Some(identity) {
        return;
    }
    let Some(material) = runtime.materials.get(material_id) else { return };
    if material.kind != MaterialKind::PowerPoint
        || !matches!(
            std::path::Path::new(&material.name)
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| extension.to_ascii_lowercase()),
            Some(extension) if extension == "pptx" || extension == "ppsx"
        )
        || !material.ready()
    {
        return;
    }
    let key = format!("i:{material_id}");
    let sync = runtime.sync.snapshot();
    let Some(file) = sync.material_file(&key).cloned().or_else(|| material.file_meta()) else {
        return;
    };
    let show = runtime.show.snapshot();
    let registry = runtime.fleet.snapshot().registry;
    let targets: Vec<_> = registry
        .agents()
        .iter()
        .filter(|record| {
            record.state == presentator_fleet::registry::AgentConnectionState::Online
                && record.capabilities.pse
                && runtime.participation.show_enabled(&record.agent_id)
                && sync.agent_ready(&key, &record.agent_id)
        })
        .filter_map(|record| {
            let active_mode = show
                .active()
                .and_then(|active| active.participants.get(&record.agent_id))
                .map(|participant| participant.display_mode);
            let mode = show.forced_display_mode.or(active_mode).unwrap_or(record.preferred_display_mode);
            (mode == DisplayMode::Pse).then_some((record.agent_id.clone(), record.session_id))
        })
        .collect();
    if targets.is_empty() {
        runtime.last_pse_prepare = Some(identity);
        return;
    }
    if let Some(handle) = runtime.fleet.handle() {
        if let Err(error) = handle.prepare_pse(targets, file) {
            presentator_diagnostics::jlog!("[Runtime] PSE_PREPARE_REJECTED reason={error}");
        }
        runtime.last_pse_prepare = Some(identity);
    }
}

fn read_snapshot(cell: &Arc<RwLock<Arc<ApplicationSnapshot>>>) -> Arc<ApplicationSnapshot> {    match cell.read() {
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

fn sequenced(next_sequence: &mut u64, event: ApplicationEvent) -> SequencedApplicationEvent {
    let sequence = (*next_sequence).max(1);
    *next_sequence = sequence
        .checked_add(1)
        .expect("Application EventSeq exhausted");
    SequencedApplicationEvent { sequence, event }
}

fn send_pending_gap(
    tx: &SyncSender<SequencedApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    gap_pending: &mut bool,
    next_sequence: &mut u64,
    metrics: &mut RuntimeMetrics,
) {
    if !*gap_pending {
        return;
    }
    match tx.try_send(sequenced(next_sequence, ApplicationEvent::EventGap)) {
        Ok(()) => {
            *gap_pending = false;
            wake();
        }
        Err(TrySendError::Full(_)) => {
            metrics.event_gaps = metrics.event_gaps.saturating_add(1);
        }
        Err(TrySendError::Disconnected(_)) => {}
    }
}

fn send_event(
    tx: &SyncSender<SequencedApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    event: ApplicationEvent,
    gap_pending: &mut bool,
    next_sequence: &mut u64,
    metrics: &mut RuntimeMetrics,
) {
    send_pending_gap(tx, wake, gap_pending, next_sequence, metrics);
    match tx.try_send(sequenced(next_sequence, event)) {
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
    show: ShowRuntime,
    participation: super::participation::ParticipationService,
    playback: super::playback_runtime::PlaybackRuntime,
    /// Явный StartShow без готовых Agent ждёт только закрытие прежней Fleet
    /// группы; встроенный проигрыватель затем открывается без сетевого флага.
    pending_local_start: Option<u64>,
    reset_command_floor: u64,
    agent_reset_floors: BTreeMap<String, u64>,
    last_pse_prepare: Option<(u64, u64)>,
    audio: super::audio::AudioService,
    preview: super::preview::PreviewService,
    raster: super::raster::RasterService,
    offline_export: super::offline::OfflineExportService,
    vinteo: super::vinteo::VinteoService,
    scene: super::scene::SceneService,
    sync: super::sync::SyncService,
    materials: MaterialRuntime,
    operations: OperationRegistry,
    metrics: RuntimeMetrics,
    revision: u64,
    shutting_down: bool,
    shutdown: Option<ShutdownReport>,
    gap_pending: bool,
    next_event_seq: u64,
    journal: Arc<Mutex<CommandJournal>>,
}

impl RuntimeState {
    fn publish(&mut self, cell: &Arc<RwLock<Arc<ApplicationSnapshot>>>) {
        self.revision = self.revision.saturating_add(1);
        self.metrics.snapshots = self.metrics.snapshots.saturating_add(1);
        let (materials, event) = self.materials.snapshot();
        let mut show = self.show.snapshot();
        show.playback_lifecycle = self.playback.snapshot();
        let snapshot = ApplicationSnapshot {
            revision: self.revision,
            instance_id: self.instance_id,
            mode: self.mode,
            shutting_down: self.shutting_down,
            shutdown: self.shutdown.clone(),
            fleet: self.fleet.snapshot(),
            recovery: self.recovery.view(),
            show,
            participation: self.participation.snapshot(),
            audio: self.audio.snapshot(),
            preview: self.preview.snapshot(),
            raster: self.raster.snapshot(),
            offline_export: self.offline_export.snapshot(),
            vinteo: self.vinteo.snapshot(),
            scene: self.scene.snapshot(),
            sync: self.sync.snapshot(),
            materials,
            event,
            operations: self.operations.view(),
            metrics: self.metrics,
        };
        publish_snapshot(cell, snapshot);
    }

    fn event(
        &mut self,
        events: &SyncSender<SequencedApplicationEvent>,
        wake: &Arc<dyn Fn() + Send + Sync>,
        event: ApplicationEvent,
    ) {
        send_event(
            events,
            wake,
            event,
            &mut self.gap_pending,
            &mut self.next_event_seq,
            &mut self.metrics,
        );
    }

    fn flush_event_gap(
        &mut self,
        events: &SyncSender<SequencedApplicationEvent>,
        wake: &Arc<dyn Fn() + Send + Sync>,
    ) {
        send_pending_gap(
            events,
            wake,
            &mut self.gap_pending,
            &mut self.next_event_seq,
            &mut self.metrics,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn run_runtime(
    instance_id: u64,
    mode: AppMode,
    recovery: RecoveryService,
    mut fleet: FleetService,
    snapshot_cell: Arc<RwLock<Arc<ApplicationSnapshot>>>,
    input: Receiver<RuntimeInput>,
    emergency_input: Receiver<RuntimeInput>,
    material_input: Receiver<RuntimeInput>,
    events: SyncSender<SequencedApplicationEvent>,
    effects: SyncSender<PlatformEffect>,
    material_effects: SyncSender<MaterialEffect>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    done_tx: Sender<()>,
    wake: Arc<dyn Fn() + Send + Sync>,
    journal: Arc<Mutex<CommandJournal>>,
    cancelled_effects: super::effects::CancelledEffectSet,
    sync_port: Arc<Mutex<Option<presentator_fleet::sync::InputSender>>>,
    wake_tx: SyncSender<RuntimeInput>,
    dependencies: ApplicationDependencies,
) {
    let playback_effects = effects.clone();
    let controller_generation = fleet.snapshot().generation;
    let sync_wake: Arc<dyn Fn() + Send + Sync> = {
        let wake_tx = wake_tx.clone();
        let gui_wake = wake.clone();
        Arc::new(move || {
            let _ = wake_tx.try_send(RuntimeInput::Wake);
            gui_wake();
        })
    };
    let vinteo_wake = sync_wake.clone();
    // Фабрика вызывается именно здесь: concrete Player и его worker ownership
    // не переносятся из GUI в runtime-поток.
    let audio = super::audio::AudioService::new(dependencies.audio.as_ref(), true, false, 74);
    let vinteo = super::vinteo::VinteoService::new(
        dependencies.clock,
        dependencies.secrets,
        dependencies.config_locks,
        dependencies.vinteo_config_path,
    );
    let mut runtime = RuntimeState {
        instance_id,
        mode,
        recovery,
        fleet,
        show: ShowRuntime::new(effects),
        participation: super::participation::ParticipationService::default(),
        playback: super::playback_runtime::PlaybackRuntime::new_with_instance(
            playback_effects,
            cancelled_effects,
            instance_id,
        ),
        pending_local_start: None,
        reset_command_floor: 0,
        agent_reset_floors: BTreeMap::new(),
        last_pse_prepare: None,
        audio,
        preview: super::preview::PreviewService::default(),
        raster: super::raster::RasterService::default(),
        offline_export: super::offline::OfflineExportService::default(),
        vinteo,
        scene: super::scene::SceneService::default(),
        materials: MaterialRuntime::new(material_effects),
        sync: super::sync::SyncService::new(
            sync_port,
            sync_wake,
            controller_generation,
        ),
        operations: OperationRegistry::default(),
        metrics: RuntimeMetrics::default(),
        revision: 0,
        shutting_down: false,
        shutdown: None,
        gap_pending: false,
        next_event_seq: 1,
        journal,
    };
    runtime.vinteo.set_wake(vinteo_wake);
    let mut scheduler = Scheduler::new();
    scheduler.schedule_after(SHOW_TICK, ScheduledTask::ShowTick);
    scheduler.schedule_after(SHOW_TICK, ScheduledTask::PlaybackTick);
    scheduler.schedule_after(MATERIAL_TICK, ScheduledTask::AudioTick);
    scheduler.schedule_after(MATERIAL_TICK, ScheduledTask::SyncTick);
    scheduler.schedule_after(Duration::from_millis(100), ScheduledTask::VinteoTick);
    scheduler.schedule_after(Duration::from_millis(100), ScheduledTask::SceneTick);
    scheduler.schedule_after(MATERIAL_TICK, ScheduledTask::MaterialTick);
    let iteration_metrics = presentator_diagnostics::queue::register(
        "application.runtime.iteration",
        MAX_INPUTS_PER_ITERATION,
    );
    let emergency_metrics = presentator_diagnostics::queue::register(
        "application.runtime.emergency.queue",
        EMERGENCY_INPUT_CAPACITY,
    );

    while !stop.load(Ordering::SeqCst) {
        let iteration_started = Instant::now();
        runtime.metrics.iterations = runtime.metrics.iterations.saturating_add(1);
        let now = Instant::now();
        let mut immediate = false;
        let timeout = scheduler.wait_timeout(now, IDLE_WAIT);
        let mut processed = 0usize;
        let mut emergency = 0usize;
        while !stop.load(Ordering::SeqCst)
            && processed < MAX_INPUTS_PER_ITERATION
            && emergency < MAX_EMERGENCY_PER_ITERATION
        {
            match emergency_input.try_recv() {
                Ok(message) => {
                    processed += 1;
                    emergency += 1;
                    emergency_metrics.dequeued();
                    let emergency_started = Instant::now();
                    handle_input(message, &mut runtime, &events, &wake, &snapshot_cell, &stop);
                    emergency_metrics.emergency_dispatched(emergency_started.elapsed());
                }
                Err(_) => break,
            }
        }
        // Terminal/observation материалов имеет приоритет и отдельный резерв
        // канала: GUI-команды не могут занять это место.
        while !stop.load(Ordering::SeqCst) && processed < MAX_INPUTS_PER_ITERATION {
            match material_input.try_recv() {
                Ok(message) => {
                    processed += 1;
                    handle_input(message, &mut runtime, &events, &wake, &snapshot_cell, &stop);
                }
                Err(_) => break,
            }
        }
        match input.recv_timeout(if processed > 0 { Duration::ZERO } else { timeout }) {
            Ok(message) => {
                processed += 1;
                handle_input(message, &mut runtime, &events, &wake, &snapshot_cell, &stop);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        while !stop.load(Ordering::SeqCst) && processed < MAX_INPUTS_PER_ITERATION {
            if emergency < MAX_EMERGENCY_PER_ITERATION {
                if let Ok(message) = emergency_input.try_recv() {
                    processed += 1;
                    emergency += 1;
                    emergency_metrics.dequeued();
                    let emergency_started = Instant::now();
                    handle_input(message, &mut runtime, &events, &wake, &snapshot_cell, &stop);
                    emergency_metrics.emergency_dispatched(emergency_started.elapsed());
                    continue;
                }
            }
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
                ScheduledTask::ShowTick => {
                    let now = Instant::now();
                    let registry = runtime.fleet.snapshot().registry;
                    let chairman = runtime.show.tick(now, &registry);
                    sync_chairman_ooxml(&mut runtime.playback, &mut runtime.show, chairman, now);
                    let (materials, _) = runtime.materials.snapshot();
                    let sync = runtime.sync.snapshot();
                    runtime
                        .show
                        .pump_recovery(now, &registry, &materials, &sync);
                    if runtime.show.snapshot().active().is_none() {
                        if let Some(material_id) = runtime.pending_local_start.take() {
                            let _ = start_local_standalone(&mut runtime, material_id);
                        }
                    }
                    reconcile_auto_participants(
                        &mut runtime,
                        &registry,
                        now,
                        &events,
                        &wake,
                    );
                    scheduler.schedule_after(SHOW_TICK, ScheduledTask::ShowTick);
                }
                ScheduledTask::PlaybackTick => {
                    let now = Instant::now();
                    let show = runtime.show.snapshot();
                    let (materials, _) = runtime.materials.snapshot();
                    runtime.playback.tick(
                        now,
                        &show,
                        &materials,
                        runtime.mode == AppMode::Controller,
                    );
                    scheduler.schedule_after(SHOW_TICK, ScheduledTask::PlaybackTick);
                }
                ScheduledTask::AudioTick => {
                    runtime.audio.tick();
                    runtime.materials.set_audio_sources(runtime.audio.sync_sources());
                    scheduler.schedule_after(MATERIAL_TICK, ScheduledTask::AudioTick);
                }
                ScheduledTask::SyncTick => {
                    sync_tick(&mut runtime);
                    scheduler.schedule_after(MATERIAL_TICK, ScheduledTask::SyncTick);
                }
                ScheduledTask::VinteoTick => {
                    let now = Instant::now();
                    runtime
                        .vinteo
                        .tick(now, runtime.mode == AppMode::Controller);
                    scheduler.schedule_after(
                        Duration::from_millis(100),
                        ScheduledTask::VinteoTick,
                    );
                }
                ScheduledTask::SceneTick => {
                    let now = Instant::now();
                    let show = runtime.show.snapshot();
                    let registry = runtime.fleet.snapshot().registry;
                    runtime
                        .scene
                        .tick(now, &show, &registry, runtime.mode == AppMode::Controller);
                    scheduler.schedule_after(
                        Duration::from_millis(100),
                        ScheduledTask::SceneTick,
                    );
                }
                ScheduledTask::MaterialTick => {
                    runtime.materials.tick(Instant::now());
                    scheduler.schedule_after(MATERIAL_TICK, ScheduledTask::MaterialTick);
                }
            }
            runtime.metrics.deadline_fires = runtime.metrics.deadline_fires.saturating_add(1);
        }

        {
            let RuntimeState {
                fleet,
                show,
                scene,
                playback,
                agent_reset_floors,
                ..
            } = &mut runtime;
            fleet.poll(now, |event, registry| {
                if let presentator_fleet::FleetEvent::AgentRemoved { agent_id } = event {
                    agent_reset_floors.remove(agent_id);
                }
                if let presentator_fleet::FleetEvent::InteractiveIntent {
                    agent_id,
                    session_id,
                    intent,
                } = event
                {
                    handle_explicit_interactive_intent(
                        playback,
                        show,
                        registry,
                        agent_id,
                        *session_id,
                        intent,
                        now,
                    );
                } else {
                    let chairman = show.handle_fleet_event(event, registry, now);
                    sync_chairman_ooxml(playback, show, chairman, now);
                }
                scene.handle_fleet_event(event, registry, now);
            });
        }

        sync_refresh(&mut runtime);
        refresh_preview(&mut runtime);
        let recovery_dirty = runtime.recovery.take_dirty();
        let fleet_dirty = runtime.fleet.take_dirty();
        let show_dirty = runtime.show.take_dirty();
        let participation_dirty = runtime.participation.take_dirty();
        let playback_dirty = runtime.playback.take_dirty();
        let audio_dirty = runtime.audio.take_dirty();
        let sync_dirty = runtime.sync.take_dirty();
        let preview_dirty = runtime.preview.take_dirty();
        let raster_dirty = runtime.raster.take_dirty();
        let offline_dirty = runtime.offline_export.take_dirty();
        let vinteo_dirty = runtime.vinteo.take_dirty();
        let scene_dirty = runtime.scene.take_dirty();
        let material_dirty = runtime.materials.take_dirty();
        #[cfg(debug_assertions)]
        if std::env::var_os("PRESENTATOR_DEBUG_REVISION").is_some() {
            let reasons = [
                ("recovery", recovery_dirty),
                ("fleet", fleet_dirty),
                ("show", show_dirty),
                ("participation", participation_dirty),
                ("playback", playback_dirty),
                ("audio", audio_dirty),
                ("sync", sync_dirty),
                ("preview", preview_dirty),
                ("raster", raster_dirty),
                ("offline", offline_dirty),
                ("vinteo", vinteo_dirty),
                ("scene", scene_dirty),
                ("materials", material_dirty),
            ];
            let reasons: Vec<_> = reasons.into_iter().filter_map(|(name, dirty)| dirty.then_some(name)).collect();
            if !reasons.is_empty() {
                eprintln!("RUNTIME_REVISION_SOURCES {}", reasons.join(","));
            }
        }
        if recovery_dirty
            || fleet_dirty
            || show_dirty
            || participation_dirty
            || playback_dirty
            || audio_dirty
            || sync_dirty
            || preview_dirty
            || raster_dirty
            || offline_dirty
            || vinteo_dirty
            || scene_dirty
            || material_dirty
        {
            runtime.publish(&snapshot_cell);
            runtime.event(&events, &wake, ApplicationEvent::StateChanged { revision: runtime.revision });
        }
        // Gap доставляется даже если после переполнения больше нет прикладной
        // активности: ожидание нового события не скрывает потерю последовательности.
        runtime.flush_event_gap(&events, &wake);
        iteration_metrics.processed(iteration_started.elapsed());
        if immediate {
            continue;
        }
    }

    // Terminal results, уже доставленные в резервный канал, применяются до
    // финального сохранения материалов. Это не запускает worker повторно.
    while let Ok(message) = material_input.try_recv() {
        handle_input(message, &mut runtime, &events, &wake, &snapshot_cell, &stop);
    }
    runtime.shutting_down = true;
    let cancelled_commands = cancel_pending_commands(&input, &mut runtime);
    let unflushed_forward_events = runtime.fleet.pending_len();
    runtime.fleet.detach(true);
    runtime.show.set_handle(None, runtime.fleet.generation());
    let playback_shutdown = runtime.playback.shutdown();
    let audio_shutdown = runtime.audio.shutdown();
    let sync_shutdown = runtime.sync.shutdown();
    let preview_requests_cancelled = runtime.preview.shutdown();
    let raster_plan_cancelled = runtime.raster.shutdown();
    let offline_export_state = runtime.offline_export.shutdown();
    runtime.vinteo.begin_shutdown();
    let scene_shutdown = runtime.scene.shutdown();
    runtime.show.shutdown_effects();
    let material_save_error = runtime.materials.shutdown(Instant::now()).err();
    if let Some(error) = &material_save_error {
        presentator_diagnostics::jlog!("[Application] shutdown_material_save_failed: {error}");
    }
    let flush_error = runtime.recovery.shutdown_flush().err();
    if let Some(error) = &flush_error {
        presentator_diagnostics::jlog!("[Application] shutdown_flush_failed: {error}");
    }
    // Ожидание Vinteo выполняется после остальных прикладных результатов.
    let vinteo_shutdown = runtime.vinteo.finish_shutdown();
    runtime.shutdown = Some(ShutdownReport {
        flush_error,
        material_save_error,
        cancelled_commands,
        unflushed_forward_events,
        playback: playback_shutdown,
        audio: audio_shutdown,
        sync: sync_shutdown,
        preview_requests_cancelled,
        raster_plan_cancelled,
        offline_export_state,
        vinteo: vinteo_shutdown,
        scene: scene_shutdown,
    });
    runtime.publish(&snapshot_cell);
    runtime.event(&events, &wake, ApplicationEvent::RuntimeStopped);
    done.store(true, Ordering::SeqCst);
    let _ = done_tx.send(());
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
            Ok(RuntimeInput::Wake) => {}
            Err(_) => break,
        }
    }
    cancelled
}

fn record_agent_reset_floor(
    floors: &mut BTreeMap<String, u64>,
    global_floor: &mut u64,
    agent_id: &str,
    command_id: u64,
    known: bool,
) {
    if !known {
        floors.remove(agent_id);
        return;
    }
    if let Some(floor) = floors.get_mut(agent_id) {
        *floor = (*floor).max(command_id);
        return;
    }
    if floors.len() >= MAX_AGENT_RESET_FLOORS {
        *global_floor = (*global_floor).max(command_id);
        presentator_diagnostics::jlog_critical!(
            "[Application] AGENT_RESET_FLOOR_SATURATED agent={agent_id} boundary=global"
        );
        return;
    }
    floors.insert(agent_id.to_string(), command_id);
}

fn reset_boundary_is_stale(
    id: CommandId,
    command: &AppCommand,
    reset_floor: u64,
    agent_floors: &BTreeMap<String, u64>,
) -> bool {
    if id.0 == 0 {
        return false;
    }
    match command {
        AppCommand::Show(ShowCommand::ForceResetShow) => id.0 < reset_floor,
        AppCommand::Show(ShowCommand::ForceResetAgentShow { agent_id }) => {
            id.0 < reset_floor
                || agent_floors
                    .get(agent_id)
                    .is_some_and(|floor| id.0 < *floor)
        }
        _ => false,
    }
}

fn record_group_reset_boundary(
    id: CommandId,
    reset_floor: &mut u64,
    agent_floors: &mut BTreeMap<String, u64>,
) {
    *reset_floor = (*reset_floor).max(id.0);
    agent_floors.retain(|_, floor| *floor > *reset_floor);
}

fn record_reset_boundary(id: CommandId, command: &AppCommand, runtime: &mut RuntimeState) {
    if reset_boundary_is_stale(
        id,
        command,
        runtime.reset_command_floor,
        &runtime.agent_reset_floors,
    ) {
        return;
    }
    match command {
        AppCommand::Show(ShowCommand::ForceResetShow) => {
            record_group_reset_boundary(
                id,
                &mut runtime.reset_command_floor,
                &mut runtime.agent_reset_floors,
            );
        }
        AppCommand::Show(ShowCommand::ForceResetAgentShow { agent_id }) => {
            let registry = runtime.fleet.snapshot().registry;
            let show = runtime.show.snapshot();
            let known = registry.get(agent_id).is_some()
                || show.participants.contains_key(agent_id)
                || show
                    .retired()
                    .any(|retired| retired.participant.agent_id.as_str() == agent_id)
                || runtime.show.is_emergency_excluded(agent_id);
            record_agent_reset_floor(
                &mut runtime.agent_reset_floors,
                &mut runtime.reset_command_floor,
                agent_id,
                id.0,
                known,
            );
        }
        _ => {}
    }
}

fn reset_cancels_show_intent(command: &ShowCommand) -> bool {
    match command {
        ShowCommand::StartAuto { .. }
        | ShowCommand::StartSelected { .. }
        | ShowCommand::Start { .. }
        | ShowCommand::Close { .. }
        | ShowCommand::ForceFinish { .. }
        | ShowCommand::ForceResetShow
        | ShowCommand::ForceResetAgentShow { .. }
        | ShowCommand::Next
        | ShowCommand::Previous
        | ShowCommand::GoToSlide(_)
        | ShowCommand::ActivateHyperlink { .. }
        | ShowCommand::ActivateTrigger { .. }
        | ShowCommand::ActivateMedia { .. }
        | ShowCommand::NativeAction(_)
        | ShowCommand::LocalOperatorClick { .. }
        | ShowCommand::Synchronize
        | ShowCommand::RestoreAll
        | ShowCommand::RestoreDevice(_)
        | ShowCommand::SetChairman(_)
        | ShowCommand::CancelChairman
        | ShowCommand::CaptureControl
        | ShowCommand::VideoControl { .. }
        | ShowCommand::MediaControl { .. }
        | ShowCommand::SetAgentShowEnabled { .. }
        | ShowCommand::SetAllAgentsShowEnabled { .. }
        | ShowCommand::TransitionOpen { .. }
        | ShowCommand::TransitionClose { .. }
        | ShowCommand::TransitionFailed { .. }
        | ShowCommand::RestoreSaved { .. }
        | ShowCommand::ContinueRecovery { .. }
        | ShowCommand::SetAnimationExpectations(_)
        | ShowCommand::SetLocalEngineState { .. }
        | ShowCommand::RecoveryNoteError { .. }
        | ShowCommand::RecoveryOpen(_) => true,
        ShowCommand::SetDisplayMode { active, .. } => *active,
        ShowCommand::SetForcedDisplayMode { .. }
        | ShowCommand::SetTargetSelected { .. }
        | ShowCommand::SelectAll { .. }
        | ShowCommand::LocalNativeObservation { .. }
        | ShowCommand::LocalEngine(_)
        | ShowCommand::LocalNavigationOutcome(_)
        | ShowCommand::RecoveryCleanup { .. }
        | ShowCommand::EffectResult(_) => false,
    }
}

fn cancelled_by_reset_parts(
    id: CommandId,
    command: &AppCommand,
    reset_floor: u64,
    agent_floors: &BTreeMap<String, u64>,
) -> bool {
    if id.0 == 0 {
        return false;
    }
    if matches!(
        command,
        AppCommand::Show(ShowCommand::ForceResetShow)
            | AppCommand::Show(ShowCommand::ForceResetAgentShow { .. })
    ) {
        return reset_boundary_is_stale(id, command, reset_floor, agent_floors);
    }
    if let AppCommand::Show(command) = command {
        if !reset_cancels_show_intent(command) {
            return false;
        }
        if id.0 < reset_floor {
            return true;
        }
        let agent_id = match command {
            ShowCommand::ForceResetAgentShow { agent_id }
            | ShowCommand::RestoreDevice(agent_id)
            | ShowCommand::SetAgentShowEnabled { agent_id, .. }
            | ShowCommand::SetDisplayMode { agent_id, .. }
            | ShowCommand::SetTargetSelected { agent_id, .. }
            | ShowCommand::TransitionOpen { agent_id }
            | ShowCommand::TransitionClose { agent_id }
            | ShowCommand::TransitionFailed { agent_id, .. }
            | ShowCommand::RecoveryNoteError { agent_id, .. } => Some(agent_id),
            ShowCommand::VideoControl { agent_id, .. } | ShowCommand::MediaControl { agent_id, .. } => {
                agent_id.as_ref()
            }
            _ => None,
        };
        if let Some(agent_id) = agent_id {
            return agent_floors
                .get(agent_id)
                .is_some_and(|floor| id.0 < *floor);
        }
        if matches!(
            command,
            ShowCommand::StartAuto { .. } | ShowCommand::StartSelected { .. } | ShowCommand::Start { .. }
        ) {
            return false;
        }
        return agent_floors.values().any(|floor| id.0 < *floor);
    }
    if id.0 < reset_floor {
        return matches!(
            command,
            AppCommand::Navigate(_) | AppCommand::Playback(_) | AppCommand::VideoControl { .. }
        );
    }
    match command {
        AppCommand::Navigate(_) => agent_floors.values().any(|floor| id.0 < *floor),
        AppCommand::VideoControl { agent_id: Some(agent_id), .. } => agent_floors
            .get(agent_id)
            .is_some_and(|floor| id.0 < *floor),
        AppCommand::VideoControl { agent_id: None, .. } => {
            agent_floors.values().any(|floor| id.0 < *floor)
        }
        _ => false,
    }
}

fn cancelled_by_reset(id: CommandId, command: &AppCommand, runtime: &RuntimeState) -> bool {
    cancelled_by_reset_parts(
        id,
        command,
        runtime.reset_command_floor,
        &runtime.agent_reset_floors,
    )
}

fn handle_input(
    message: RuntimeInput,
    runtime: &mut RuntimeState,
    events: &SyncSender<SequencedApplicationEvent>,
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
            let cancelled = runtime
                .journal
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take_cancel(id);
            if cancelled {
                let result = CommandReply::Cancelled { command: id };
                runtime
                    .journal
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .record(id, result.clone());
                presentator_diagnostics::jlog!("[Application] command_cancelled_before_apply id={id:?}");
                let _ = reply.send(result);
                return;
            }
            record_reset_boundary(id, &command, runtime);
            if cancelled_by_reset(id, &command, runtime) {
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
            let command_kind = command.kind();
            let diagnostic_name = command.diagnostic_name();
            let mut result = handle_command(id, command, runtime, events, wake);
            presentator_diagnostics::jlog!(
                "[Application] COMMAND_RESULT runtime={} id={} type={} subtype={} result={}",
                runtime.instance_id,
                id.0,
                command_kind,
                diagnostic_name,
                match &result {
                    CommandReply::Rejected(error) => format!("rejected:{}:{}", error.code, error.message),
                    CommandReply::Pending { .. } => "pending".into(),
                    CommandReply::Cancelled { .. } => "cancelled".into(),
                    CommandReply::Saved(Err(error)) | CommandReply::Discarded(Err(error)) =>
                        format!("failed:{error}"),
                    _ => "accepted".into(),
                }
            );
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
            // Сначала публикуем состояние команды, затем фиксируем terminal
            // результат в журнале. Иначе GUI, прочитавший результат, мог бы
            // увидеть ещё старый snapshot и ошибочно счесть Start устаревшим.
            sync_refresh(runtime);
            refresh_preview(runtime);
            let recovery_dirty = runtime.recovery.take_dirty();
            let fleet_dirty = runtime.fleet.take_dirty();
            let show_dirty = runtime.show.take_dirty();
            let playback_dirty = runtime.playback.take_dirty();
            let audio_dirty = runtime.audio.take_dirty();
            let sync_dirty = runtime.sync.take_dirty();
            let preview_dirty = runtime.preview.take_dirty();
            let raster_dirty = runtime.raster.take_dirty();
            let offline_dirty = runtime.offline_export.take_dirty();
            let vinteo_dirty = runtime.vinteo.take_dirty();
            let scene_dirty = runtime.scene.take_dirty();
            let material_dirty = runtime.materials.take_dirty();
            if recovery_dirty
                || fleet_dirty
                || show_dirty
                || playback_dirty
                || audio_dirty
                || sync_dirty
                || preview_dirty
                || raster_dirty
                || offline_dirty
                || vinteo_dirty
                || scene_dirty
                || material_dirty
            {
                runtime.publish(snapshot_cell);
                let revision = runtime.revision;
                runtime.event(events, wake, ApplicationEvent::StateChanged { revision });
            }
            if let CommandReply::ShowAccepted { revision, .. } = &mut result {
                *revision = runtime.revision;
            }
            runtime
                .journal
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .record(id, result.clone());
            let _ = reply.send(result);
        }
        RuntimeInput::Wake => {}
    }
}

/// Итог именно фазы dispatch. `Dispatched` не означает подтверждённый показ
/// на Agent; реестр операций не отслеживает второй этап.
fn dispatch_outcome(
    command: &str,
    sent: usize,
    failed: usize,
) -> (OperationOutcome, String) {
    if failed == 0 {
        (
            OperationOutcome::Dispatched,
            format!(
                "{command}: dispatch завершён, отправлено {sent}; подтверждение Agent ожидается"
            ),
        )
    } else if sent > 0 {
        (
            OperationOutcome::Partial,
            format!(
                "{command}: отправлено {sent} получателям, ошибок {failed}; подтверждение частичное"
            ),
        )
    } else {
        (
            OperationOutcome::Failed,
            format!("{command}: не отправлено ни одному получателю; ошибок {failed}"),
        )
    }
}

fn handle_scene_command(
    command: super::scene::SceneCommand,
    runtime: &mut RuntimeState,
    events: &SyncSender<SequencedApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> CommandReply {
    use super::scene::SceneCommand;

    if runtime.mode != AppMode::Controller {
        // Agent local scene остаётся adapter'ом; удалённые сцены Controller
        // здесь не отправляются.
        match command {
            SceneCommand::SetLocal { screen } => {
                runtime.scene.set_local(screen);
                return CommandReply::Accepted { operation: None };
            }
            SceneCommand::SetTimer { countdown, secs } => {
                runtime.scene.set_timer(countdown, secs);
                return CommandReply::Accepted { operation: None };
            }
            SceneCommand::RunTimer { run } => {
                runtime.scene.run_timer(run);
                return CommandReply::Accepted { operation: None };
            }
            SceneCommand::ResetTimer => {
                runtime.scene.reset_timer();
                return CommandReply::Accepted { operation: None };
            }
            SceneCommand::Show { kind } => {
                runtime.scene.show_scene(
                    kind,
                    Vec::new(),
                    &runtime.fleet.snapshot().registry,
                    Instant::now(),
                );
                return CommandReply::Accepted { operation: None };
            }
            SceneCommand::Close => return CommandReply::Accepted { operation: None },
            #[cfg(debug_assertions)]
            SceneCommand::TestTransport(transport) => {
                runtime.scene.set_transport(Some(transport));
                return CommandReply::Accepted { operation: None };
            }
            #[cfg(debug_assertions)]
            SceneCommand::Test(action) => {
                action(&mut runtime.scene);
                return CommandReply::Accepted { operation: None };
            }
        }
    }

    let now = Instant::now();
    let show = runtime.show.snapshot();
    let registry = runtime.fleet.snapshot().registry;
    let scope = runtime.scene.scope_with_enabled(&show, &registry, |agent_id| {
        runtime.participation.show_enabled(agent_id)
    });
    match command {
        SceneCommand::SetLocal { screen } => {
            runtime.scene.set_local(screen);
            CommandReply::Accepted { operation: None }
        }
        SceneCommand::SetTimer { countdown, secs } => {
            runtime.scene.set_timer(countdown, secs);
            runtime.scene.timer_changed(&registry, now);
            CommandReply::Accepted { operation: None }
        }
        SceneCommand::RunTimer { run } => {
            runtime.scene.run_timer(run);
            runtime.scene.timer_changed(&registry, now);
            CommandReply::Accepted { operation: None }
        }
        SceneCommand::ResetTimer => {
            runtime.scene.reset_timer();
            runtime.scene.timer_changed(&registry, now);
            CommandReply::Accepted { operation: None }
        }
        SceneCommand::Show { kind } => {
            if show.active().is_some_and(|active| !active.closing) {
                let close = handle_show_command(
                    CommandId(0),
                    ShowCommand::Close { saved: None },
                    runtime,
                    events,
                    wake,
                );
                if let CommandReply::Rejected(error) = close {
                    return CommandReply::Rejected(error);
                }
            }
            runtime.scene.show_scene(kind, scope, &registry, now);
            CommandReply::Accepted { operation: None }
        }
        SceneCommand::Close => {
            if show.active().is_some() || show.retired().next().is_some() {
                let close = handle_show_command(
                    CommandId(0),
                    ShowCommand::Close { saved: None },
                    runtime,
                    events,
                    wake,
                );
                return match close {
                    CommandReply::ShowAccepted { operation, .. }
                    | CommandReply::Accepted { operation } => {
                        CommandReply::Accepted { operation }
                    }
                    other => other,
                };
            }
            runtime.scene.show_scene(
                presentator_fleet::protocol::SceneKind::Background,
                scope,
                &registry,
                now,
            );
            CommandReply::Accepted { operation: None }
        }
        #[cfg(debug_assertions)]
        SceneCommand::TestTransport(transport) => {
            runtime.scene.set_transport(Some(transport));
            CommandReply::Accepted { operation: None }
        }
        #[cfg(debug_assertions)]
        SceneCommand::Test(action) => {
            action(&mut runtime.scene);
            CommandReply::Accepted { operation: None }
        }
    }
}

enum AutoStartPlan {
    Remote(ShowCommand),
    Local { material_id: u64 },
    Cancelled,
}

fn plan_auto_start(
    runtime: &mut RuntimeState,
    registry: &presentator_fleet::AgentRegistry,
    material_id: u64,
    command_id: CommandId,
) -> Result<AutoStartPlan, String> {
    let mut targets: Vec<String> = registry
        .agents()
        .iter()
        .filter(|agent| {
            agent.state == presentator_fleet::registry::AgentConnectionState::Online
                && runtime.participation.show_enabled(&agent.agent_id)
        })
        .map(|agent| agent.agent_id.clone())
        .collect();
    let had_targets = !targets.is_empty();
    targets.retain(|agent_id| {
        runtime
            .agent_reset_floors
            .get(agent_id)
            .is_none_or(|floor| command_id.0 >= *floor)
    });
    if targets.is_empty() {
        return Ok(if had_targets && command_id.0 != 0 {
            AutoStartPlan::Cancelled
        } else {
            AutoStartPlan::Local { material_id }
        });
    }
    match plan_selected_start(
        runtime,
        registry,
        material_id,
        targets,
        std::collections::BTreeMap::new(),
    ) {
        Ok(command) => Ok(AutoStartPlan::Remote(command)),
        Err(_) => {
            // Неготовые/неподдерживающие формат Agent продолжают существующую
            // подготовку и присоединяются позже. Локальная готовность, recovery
            // и поддержка форматов повторно проверяются при самом Open.
            Ok(AutoStartPlan::Local { material_id })
        }
    }
}

fn start_local_standalone(
    runtime: &mut RuntimeState,
    material_id: u64,
) -> CommandReply {
    if runtime.mode != AppMode::Controller {
        return CommandReply::Rejected(AppError {
            code: "show_local_rejected",
            message: "локальный показ доступен только в режиме Controller".into(),
        });
    }
    let recovery = runtime.recovery.view();
    if recovery.prompt.is_some() || recovery.load_error.is_some() {
        return CommandReply::Rejected(AppError {
            code: "show_local_rejected",
            message: "сначала завершите выбор восстановления мероприятия".into(),
        });
    }
    let playback = runtime.playback.snapshot();
    if playback.standalone
        && playback.phase != presentator_engine_api::PlaybackPhase::Idle
        && playback.material_id == Some(material_id)
    {
        presentator_diagnostics::jlog!(
            "[ShowRuntime] DUPLICATE_START_IGNORED material={material_id} group=0 standalone=true"
        );
        return CommandReply::Accepted { operation: None };
    }
    let show = runtime.show.snapshot();
    if show.active().is_some() {
        return CommandReply::Rejected(AppError {
            code: "show_local_rejected",
            message: "активный групповой показ уже существует".into(),
        });
    }
    let (materials, _) = runtime.materials.snapshot();
    let Some(record) = runtime.materials.get(material_id) else {
        return CommandReply::Rejected(AppError {
            code: "show_local_rejected",
            message: "материал отсутствует в прикладном списке".into(),
        });
    };
    if !record.ready() || record.file_meta().is_none() {
        return CommandReply::Rejected(AppError {
            code: "show_local_rejected",
            message: "материал ещё не подготовлен прикладным runtime".into(),
        });
    }
    if !matches!(
        record.kind,
        presentator_core::material::MaterialKind::PowerPoint
            | presentator_core::material::MaterialKind::Pdf
            | presentator_core::material::MaterialKind::Video
            | presentator_core::material::MaterialKind::Image
    ) {
        return CommandReply::Rejected(AppError {
            code: "show_local_rejected",
            message: "этот формат не поддерживается локальным показом оператора".into(),
        });
    }
    match runtime.playback.command(
        super::playback::PlaybackCommand::OpenStandalone {
            item_id: material_id,
        },
        &show,
        &materials,
    ) {
        Ok(()) => {
            runtime.show.set_auto_plan(true);
            let _ = runtime.materials.handle(
                super::material_runtime::MaterialCommand::SetActiveMaterial {
                    id: Some(material_id),
                },
                Instant::now(),
            );
            CommandReply::Accepted { operation: None }
        }
        Err(error) => CommandReply::Rejected(AppError {
            code: "show_local_start_failed",
            message: error,
        }),
    }
}

fn plan_selected_start(
    runtime: &mut RuntimeState,
    registry: &presentator_fleet::AgentRegistry,
    material_id: u64,
    targets: Vec<String>,
    modes: std::collections::BTreeMap<String, presentator_core::material::DisplayMode>,
) -> Result<ShowCommand, String> {
    if runtime.mode != AppMode::Controller {
        return Err("запуск группы доступен только в режиме Controller".into());
    }
    let recovery = runtime.recovery.view();
    if recovery.prompt.is_some() || recovery.load_error.is_some() {
        return Err("сначала завершите выбор восстановления мероприятия".into());
    }
    if targets.is_empty() {
        return Err("выберите устройства на панели целей показа".into());
    }
    let (_file, kind, total_slides, source) = {
        let record = runtime
            .materials
            .get(material_id)
            .ok_or_else(|| "материал отсутствует в прикладном списке".to_string())?;
        if !record.ready() {
            return Err("материал ещё не подготовлен прикладным runtime".into());
        }
        if !record.kind.has_remote_runtime() {
            return Err(format!(
                "удалённый показ формата «{}» пока не реализован",
                record.kind.label()
            ));
        }
        let file = record
            .file_meta()
            .ok_or_else(|| "SHA-256 материала ещё не подтверждён".to_string())?;
        (file, record.kind, record.slide_total(), record.src.clone())
    };
    if !runtime.sync.snapshot().active || !runtime.fleet.snapshot().server_running {
        return Err("Fleet-сервер и синхронизация должны быть запущены".into());
    }
    let show = runtime.show.snapshot();
    let mut seeds = Vec::new();
    let mut selected_modes = std::collections::BTreeMap::new();
    let mut raster_unsupported = 0usize;
    let mut video_unsupported = 0usize;
    let mut native_unsupported = 0usize;
    let mut pse_unsupported = 0usize;
    for agent_id in targets {
        if agent_id == crate::show_coordinator::LOCAL_TARGET {
            return Err("локальный участник выбирается отдельной политикой Controller".into());
        }
        if !runtime.participation.show_enabled(&agent_id) {
            // Ручное отключение оператора имеет приоритет над любым Start plan.
            continue;
        }
        let Some(agent) = registry.get(&agent_id) else { continue };
        let mode = if kind == presentator_core::material::MaterialKind::PowerPoint {
            modes
                .get(&agent_id)
                .copied()
                .unwrap_or_else(|| runtime.show.next_display_mode_for(&agent_id, agent.preferred_display_mode))
        } else {
            presentator_core::material::DisplayMode::Native
        };
        let online = agent.state == presentator_fleet::registry::AgentConnectionState::Online;
        let existing_offline = !online && show.active().is_some_and(|active| {
            active.participants.contains_key(&agent_id)
        });
        let supported = match mode {
            presentator_core::material::DisplayMode::Raster => agent.capabilities.supports_raster_show(),
            presentator_core::material::DisplayMode::Pse => agent.capabilities.supports_pse(),
            presentator_core::material::DisplayMode::Native => agent.capabilities.supports_remote_show(kind),
        };
        if !supported {
            if let Some(forced) = show.forced_display_mode.filter(|_| kind == presentator_core::material::MaterialKind::PowerPoint) {
                let error = format!("Agent {agent_id} не поддерживает принудительный режим {forced:?}; показ не запущен");
                runtime.participation.note_error(&agent_id, error.clone());
                return Err(error);
            }
            if mode == presentator_core::material::DisplayMode::Raster {
                raster_unsupported += 1;
            } else if mode == presentator_core::material::DisplayMode::Pse {
                pse_unsupported += 1;
            } else if kind == presentator_core::material::MaterialKind::Video {
                video_unsupported += 1;
            } else if kind == presentator_core::material::MaterialKind::PowerPoint
                && agent.capabilities.supports_raster_show()
            {
                native_unsupported += 1;
            }
            continue;
        }
        let material_view = runtime
            .materials
            .get(material_id)
            .ok_or_else(|| "материал отсутствует в прикладном списке".to_string())?;
        let native_ready = material_view.agent_ready(&agent_id);
        if (!online && !existing_offline)
            || (online
                && matches!(
                    mode,
                    presentator_core::material::DisplayMode::Native
                        | presentator_core::material::DisplayMode::Pse
                )
                && !native_ready)
        {
            if let Some(forced) = show.forced_display_mode.filter(|_| {
                kind == presentator_core::material::MaterialKind::PowerPoint && online
            }) {
                let error = format!("Agent {agent_id} не имеет готового PPTX для принудительного режима {forced:?}");
                runtime.participation.note_error(&agent_id, error.clone());
                return Err(error);
            }
            continue;
        }
        seeds.push(crate::show_coordinator::ParticipantSeed {
            agent_id: agent_id.clone(),
            session_id: agent.session_id,
            show_id: super::show::next_presentation_id(),
            slide_sync: agent.capabilities.slide_sync,
            chairman_control: agent.capabilities.supports_chairman_control_for(mode),
            raster_show: agent.capabilities.supports_raster_show(),
            chairman_ack: agent.capabilities.supports_chairman_ack_for(mode),
        });
        selected_modes.insert(agent_id, mode);
    }
    if seeds.is_empty() {
        return Err(if video_unsupported > 0 {
            "ни одно выбранное устройство не поддерживает удалённое видео".into()
        } else if raster_unsupported > 0 {
            "ни одно выбранное устройство не поддерживает выбранный режим Raster".into()
        } else if pse_unsupported > 0 {
            "PSE недоступен на выбранных устройствах; скрытый fallback не выполняется".into()
        } else if native_unsupported > 0 {
            "Native PowerPoint недоступен; выберите режим Raster".into()
        } else {
            "ни одно выбранное устройство не готово к показу".into()
        });
    }
    if selected_modes
        .values()
        .any(|mode| *mode == presentator_core::material::DisplayMode::Raster)
    {
        runtime
            .raster
            .handle(super::raster::RasterCommand::PrepareItem(material_id));
    }
    Ok(ShowCommand::Start {
        group_id: super::show::next_presentation_id(),
        material_id,
        seeds,
        modes: selected_modes,
        recovery_hint: Some(crate::commands::ShowRecoveryHint {
            source: Some(source.to_string_lossy().into_owned()),
            item_id: Some(material_id),
            total_slides,
        }),
    })
}

fn set_agent_show_enabled(
    runtime: &mut RuntimeState,
    registry: &presentator_fleet::AgentRegistry,
    agent_id: &str,
    enabled: bool,
    now: Instant,
) -> Result<(), String> {
    if agent_id.is_empty()
        || agent_id.len() > 256
        || agent_id == crate::show_coordinator::LOCAL_TARGET
    {
        return Err("недопустимый идентификатор Agent".into());
    }
    let known = registry.get(agent_id).is_some()
        || runtime.participation.is_manual_exclusion(agent_id)
        || runtime.show.snapshot().participants.contains_key(agent_id)
        || runtime
            .show
            .snapshot()
            .retired()
            .any(|retired| retired.participant.agent_id == agent_id);
    if !known {
        return Err("Agent не найден в авторитетном registry".into());
    }
    let changed = runtime
        .participation
        .set_show_enabled(agent_id, enabled)?;
    let snapshot = runtime.show.snapshot();
    let Some(active) = snapshot.active() else {
        if changed {
            runtime.participation.begin_change(
                agent_id,
                if enabled {
                    super::participation::ParticipationChange::Enabling
                } else {
                    super::participation::ParticipationChange::Disabling
                },
            );
            runtime.participation.complete_change(agent_id);
        }
        return Ok(());
    };
    if active.closing {
        // Решение сохраняется; текущая закрывающаяся группа не меняется.
        runtime.participation.complete_change(agent_id);
        return Ok(());
    }
    if enabled {
        if active.participants.contains_key(agent_id) {
            runtime.participation.complete_change(agent_id);
            runtime.participation.clear_error(agent_id);
            return Ok(());
        }
        let Some(agent) = registry.get(agent_id) else {
            runtime
                .participation
                .note_error(agent_id, "Agent не найден в registry; участие применится после подключения");
            return Ok(());
        };
        if agent.state != presentator_fleet::registry::AgentConnectionState::Online {
            runtime
                .participation
                .note_error(agent_id, "Agent не подключён; участие применится после подключения");
            return Ok(());
        }
        let kind = active
            .kind
            .ok_or_else(|| "активный материал не определён".to_string())?;
        let mode = if kind == presentator_core::material::MaterialKind::PowerPoint {
            runtime.show.scoped_display_mode_for(agent_id, agent.preferred_display_mode)
        } else {
            presentator_core::material::DisplayMode::Native
        };
        let supported = match mode {
            presentator_core::material::DisplayMode::Raster => agent.capabilities.supports_raster_show(),
            presentator_core::material::DisplayMode::Pse => agent.capabilities.supports_pse(),
            presentator_core::material::DisplayMode::Native => agent.capabilities.supports_remote_show(kind),
        };
        if !supported {
            let error = format!(
                "Agent не поддерживает актуальный режим показа ({:?})",
                mode
            );
            runtime.participation.note_error(agent_id, error.clone());
            return Err(error);
        }
        runtime.participation.begin_change(
            agent_id,
            super::participation::ParticipationChange::Enabling,
        );
        let seed = crate::show_coordinator::ParticipantSeed {
            agent_id: agent_id.to_string(),
            session_id: agent.session_id,
            show_id: super::show::next_presentation_id(),
            slide_sync: agent.capabilities.slide_sync,
            chairman_control: agent.capabilities.supports_chairman_control_for(mode),
            raster_show: agent.capabilities.supports_raster_show(),
            chairman_ack: agent.capabilities.supports_chairman_ack_for(mode),
        };
        presentator_diagnostics::jlog!(
            "[Application] PARTICIPANT_INCLUDE_REQUEST agent={agent_id} mode={mode:?} configured_next={:?}",
            active.next_display_mode_for(agent_id, agent.preferred_display_mode)
        );
        match runtime
            .show
            .include_participant(seed, mode, now, registry)
        {
            Ok(()) => {
                runtime.participation.complete_change(agent_id);
                runtime.participation.clear_error(agent_id);
                Ok(())
            }
            Err(error) => {
                runtime.participation.note_error(agent_id, error.clone());
                Err(error)
            }
        }
    } else {
        if !active.participants.contains_key(agent_id) {
            runtime.participation.complete_change(agent_id);
            return Ok(());
        }
        runtime.participation.begin_change(
            agent_id,
            super::participation::ParticipationChange::Disabling,
        );
        match runtime.show.exclude_participant(agent_id, now, registry) {
            Ok(()) => {
                runtime.participation.complete_change(agent_id);
                Ok(())
            }
            Err(error) => {
                runtime.participation.note_error(agent_id, error.clone());
                Err(error)
            }
        }
    }
}

fn reconcile_auto_participants(
    runtime: &mut RuntimeState,
    registry: &presentator_fleet::AgentRegistry,
    now: Instant,
    events: &SyncSender<SequencedApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) {
    if runtime.mode != AppMode::Controller || !runtime.show.auto_plan() {
        return;
    }
    let snapshot = runtime.show.snapshot();
    let Some(active) = snapshot.active() else {
        let playback = runtime.playback.snapshot();
        if !playback.standalone
            || matches!(
                playback.phase,
                presentator_engine_api::PlaybackPhase::Idle
                    | presentator_engine_api::PlaybackPhase::Closing
            )
        {
            return;
        }
        let Some(material_id) = runtime.materials.snapshot().0.active_material else {
            return;
        };
        let material_ready = registry.agents().iter().any(|agent| {
            agent.state == presentator_fleet::registry::AgentConnectionState::Online
                && runtime.participation.show_enabled(&agent.agent_id)
                && runtime
                    .materials
                    .get(material_id)
                    .is_some_and(|material| material.agent_ready(&agent.agent_id))
        });
        if material_ready {
            let position = playback.position.slide;
            let result = handle_show_command(
                CommandId(0),
                ShowCommand::StartAuto { material_id },
                runtime,
                events,
                wake,
            );
            if let CommandReply::Rejected(error) = result {
                presentator_diagnostics::jlog!(
                    "[Application] embedded group handoff rejected: {}",
                    error.message
                );
            } else if let Some(slide) = position.filter(|slide| *slide > 1) {
                let _ = handle_show_command(
                    CommandId(0),
                    ShowCommand::GoToSlide(slide),
                    runtime,
                    events,
                    wake,
                );
            }
        }
        return;
    };
    if active.closing {
        return;
    }
    let Some(kind) = active.kind else { return };
    for agent in registry.agents() {
        if agent.state != presentator_fleet::registry::AgentConnectionState::Online {
            continue;
        }
        if !runtime.participation.show_enabled(&agent.agent_id)
            || active.participants.contains_key(&agent.agent_id)
            || runtime.show.is_emergency_excluded(&agent.agent_id)
        {
            continue;
        }
        let mode = if kind == presentator_core::material::MaterialKind::PowerPoint {
            runtime.show.scoped_display_mode_for(&agent.agent_id, agent.preferred_display_mode)
        } else {
            presentator_core::material::DisplayMode::Native
        };
        let supported = match mode {
            presentator_core::material::DisplayMode::Raster => agent.capabilities.supports_raster_show(),
            presentator_core::material::DisplayMode::Pse => agent.capabilities.supports_pse(),
            presentator_core::material::DisplayMode::Native => agent.capabilities.supports_remote_show(kind),
        };
        if !supported {
            runtime.participation.note_error(
                &agent.agent_id,
                format!("Agent не поддерживает режим {mode:?}"),
            );
            continue;
        }
        let seed = crate::show_coordinator::ParticipantSeed {
            agent_id: agent.agent_id.clone(),
            session_id: agent.session_id,
            show_id: super::show::next_presentation_id(),
            slide_sync: agent.capabilities.slide_sync,
            chairman_control: agent.capabilities.supports_chairman_control_for(mode),
            raster_show: agent.capabilities.supports_raster_show(),
            chairman_ack: agent.capabilities.supports_chairman_ack_for(mode),
        };
        match runtime
            .show
            .include_participant(seed, mode, now, registry)
        {
            Ok(()) => {
                runtime.participation.complete_change(&agent.agent_id);
                runtime.participation.clear_error(&agent.agent_id);
            }
            Err(error) => runtime
                .participation
                .note_error(&agent.agent_id, error),
        }
    }
}

fn accepted_chairman_ooxml_action(
    outcome: &super::show_coordinator::ChairmanNavigationOutcome,
) -> Option<super::playback::PlaybackNavAction> {
    use super::show_coordinator::ChairmanNavigationDisposition;
    use super::playback::PlaybackNavAction;
    match outcome.disposition {
        ChairmanNavigationDisposition::Accepted => outcome.ooxml_action,
        ChairmanNavigationDisposition::RequiresReconciliation => outcome.ooxml_action.filter(|action| {
            matches!(action, PlaybackNavAction::GoTo(_) | PlaybackNavAction::GoToLastViewed(_))
        }),
        _ => None,
    }
}

fn sync_chairman_ooxml(
    playback: &mut super::playback_runtime::PlaybackRuntime,
    show: &mut ShowRuntime,
    outcome: Option<super::show_coordinator::ChairmanNavigationOutcome>,
    now: Instant,
) {
    let Some(outcome) = outcome else { return };
    let agent_id = outcome.agent_id.as_str();
    let session_id = outcome.session_id;
    if outcome.disposition
        == super::show_coordinator::ChairmanNavigationDisposition::RequiresReconciliation
        && outcome.ooxml_action.is_none()
    {
        presentator_diagnostics::jlog!(
            "[Runtime] OOXML_CHAIRMAN_OBSERVATION agent={agent_id} session={session_id} show={} epoch={} sequence={} slide={} click={:?} phase=visual_phase_unknown reason=unproven_semantic_mapping",
            outcome.show_id,
            outcome.authority_epoch,
            outcome.sequence,
            outcome.slide,
            outcome.click_index
        );
        return;
    }
    let Some(action) = accepted_chairman_ooxml_action(&outcome) else {
        presentator_diagnostics::jlog!(
            "[Runtime] OOXML_CHAIRMAN_IGNORED agent={agent_id} session={session_id} show={} epoch={} sequence={} disposition={:?}",
            outcome.show_id,
            outcome.authority_epoch,
            outcome.sequence,
            outcome.disposition
        );
        return;
    };
    let lifecycle = playback.snapshot();
    if lifecycle.engine != presentator_engine_api::EngineKind::OoxmlPowerPoint
        || lifecycle.phase != presentator_engine_api::PlaybackPhase::Active
    {
        return;
    }
    let snapshot = show.snapshot();
    let Some(active) = snapshot.active() else { return };
    let Some(participant) = active.participants.get(agent_id) else { return };
    let cross_slide_absolute = outcome.disposition
        == super::show_coordinator::ChairmanNavigationDisposition::RequiresReconciliation
        && matches!(action, super::playback::PlaybackNavAction::GoTo(_))
        && active.target_slide.index() == Some(outcome.slide);
    if active.closing
        || snapshot.control_source
            != super::show_coordinator::ControlSource::Chairman(agent_id.to_string())
        || participant.session_id != session_id
        || participant.show_id != outcome.show_id
        || snapshot.playback.authority_epoch != outcome.authority_epoch
        || snapshot.playback.target_origin != super::playback::TargetOrigin::Chairman
        || active.target_slide.index() != Some(outcome.slide)
        || (!cross_slide_absolute
            && outcome.click_index.is_some_and(|click| active.target_click != Some(click)))
        || active.group_id != lifecycle.group_id
        || !active
            .material
            .sha256
            .eq_ignore_ascii_case(&outcome.material_sha256)
        || !lifecycle
            .material_sha256
            .eq_ignore_ascii_case(&outcome.material_sha256)
    {
        presentator_diagnostics::jlog!(
            "[Runtime] OOXML_CHAIRMAN_STALE agent={agent_id} session={session_id} show={} epoch={} sequence={} slide={} action={action:?}",
            outcome.show_id,
            outcome.authority_epoch,
            outcome.sequence,
            outcome.slide
        );
        return;
    }
    let effect_id = super::effects::next_effect_id();
    if let Err(error) = show.begin_chairman_navigation(
        effect_id,
        action,
        lifecycle.generation.0,
        &outcome,
        now,
    ) {
        presentator_diagnostics::jlog!(
            "[Runtime] OOXML_CHAIRMAN_SYNC_FAILED agent={agent_id} session={session_id} show={} epoch={} sequence={} slide={} effect={} error={error}",
            outcome.show_id,
            outcome.authority_epoch,
            outcome.sequence,
            outcome.slide,
            effect_id
        );
        return;
    }
    if let Err(error) = playback.step_with_id(effect_id, action, &snapshot) {
        show.cancel_local_navigation(effect_id, super::playback::NavigationOutcome::Cancelled);
        presentator_diagnostics::jlog!(
            "[Runtime] OOXML_CHAIRMAN_SYNC_FAILED agent={agent_id} session={session_id} show={} epoch={} sequence={} slide={} effect={} error={error}",
            outcome.show_id,
            outcome.authority_epoch,
            outcome.sequence,
            outcome.slide,
            effect_id
        );
        return;
    }
    presentator_diagnostics::jlog!(
        "[Runtime] OOXML_CHAIRMAN_SYNC agent={agent_id} session={session_id} show={} epoch={} sequence={} slide={} click={:?} effect={} action={action:?} source=chairman_observation dispatch=none",
        outcome.show_id,
        outcome.authority_epoch,
        outcome.sequence,
        outcome.slide,
        outcome.click_index,
        effect_id
    );
}

fn handle_explicit_interactive_intent(
    playback: &mut super::playback_runtime::PlaybackRuntime,
    show: &mut ShowRuntime,
    registry: &presentator_fleet::AgentRegistry,
    agent_id: &str,
    session_id: u64,
    intent: &presentator_fleet::protocol::InteractiveIntent,
    now: Instant,
) {
    use presentator_fleet::protocol::InteractiveIntentOutcome;
    let started = Instant::now();
    let show_snapshot = show.snapshot();
    let mode = show_snapshot.active().and_then(|active| {
        active.participants.get(agent_id).map(|participant| participant.display_mode)
    });
    let compatible = mode.is_some_and(|mode| {
        registry.get(agent_id).is_some_and(|record| {
            record.session_id == session_id
                && record.state == presentator_fleet::registry::AgentConnectionState::Online
                && record.capabilities.supports_interactive_intent()
                && record.capabilities.supports_interactive_action_for(mode, &intent.action)
        })
    });
    if !compatible {
        let ack = super::show_coordinator::interactive_intent_ack(
            intent,
            InteractiveIntentOutcome::Rejected,
            Some("отправитель, session или action capability не подтверждены".into()),
        );
        show.send_interactive_intent_ack(agent_id, session_id, &ack);
        return;
    }
    let lifecycle = playback.snapshot();
    if lifecycle.engine != presentator_engine_api::EngineKind::OoxmlPowerPoint
        || lifecycle.phase != presentator_engine_api::PlaybackPhase::Active
    {
        let ack = super::show_coordinator::interactive_intent_ack(
            intent,
            InteractiveIntentOutcome::Unsupported,
            Some("explicit group navigation требует активный OOXML Controller".into()),
        );
        show.send_interactive_intent_ack(agent_id, session_id, &ack);
        return;
    }
    let effect_id = super::effects::next_effect_id();
    let mut decision = show.begin_explicit_chairman_navigation(
        agent_id,
        session_id,
        intent,
        effect_id,
        lifecycle.generation.0,
        now,
    );
    if let Some(action) = decision.action {
        let snapshot = show.snapshot();
        if let Err(error) = playback.step_with_id(effect_id, action, &snapshot) {
            show.cancel_local_navigation(
                effect_id,
                super::playback::NavigationOutcome::Cancelled,
            );
            decision.ack.outcome = InteractiveIntentOutcome::Cancelled;
            decision.ack.reason = Some(error.clone());
            show.fail_explicit_chairman_navigation(
                intent.intent_id,
                InteractiveIntentOutcome::Cancelled,
                error,
            );
        }
    }
    presentator_diagnostics::jlog!(
        "[Runtime] INTERACTIVE_INTENT_ADMISSION agent={agent_id} session={session_id} intent={} source_seq={} outcome={:?} controller_seq={} target_revision={} operation={:?} elapsed_us={}",
        intent.intent_id,
        intent.source_sequence,
        decision.ack.outcome,
        decision.ack.controller_sequence,
        decision.ack.target_revision,
        decision.ack.operation_id,
        started.elapsed().as_micros()
    );
    show.send_interactive_intent_ack(agent_id, session_id, &decision.ack);
}

fn begin_ooxml_navigation(
    runtime: &mut RuntimeState,
    action: super::playback::PlaybackNavAction,
    now: Instant,
) -> Result<bool, String> {
    let lifecycle = runtime.playback.snapshot();
    if lifecycle.engine != presentator_engine_api::EngineKind::OoxmlPowerPoint
        || lifecycle.phase != presentator_engine_api::PlaybackPhase::Active
    {
        return Ok(false);
    }
    let effect_id = super::effects::next_effect_id();
    runtime.show.begin_local_navigation(
        effect_id,
        action,
        lifecycle.generation.0,
        now,
    )?;
    let show = runtime.show.snapshot();
    if let Err(error) = runtime
        .playback
        .step_with_id(effect_id, action, &show)
    {
        runtime
            .show
            .cancel_local_navigation(effect_id, super::playback::NavigationOutcome::Cancelled);
        return Err(error);
    }
    presentator_diagnostics::jlog!(
        "[Runtime] OOXML_NAV_INTENT effect={} generation={} action={action:?}",
        effect_id,
        lifecycle.generation.0
    );
    Ok(true)
}

fn duplicate_active_start(runtime: &RuntimeState, material_id: u64) -> Option<(u64, String)> {
    let file = runtime.materials.get(material_id)?.file_meta()?;
    let snapshot = runtime.show.snapshot();
    let active = snapshot.active()?;
    (!active.closing
        && active.material.size == file.size
        && active
            .material
            .sha256
            .eq_ignore_ascii_case(&file.sha256))
    .then(|| (active.group_id, active.material.sha256.clone()))
}

fn duplicate_selected_start(
    runtime: &RuntimeState,
    material_id: u64,
    targets: &[String],
    modes: &BTreeMap<String, presentator_core::material::DisplayMode>,
) -> Option<(u64, String)> {
    let (group_id, sha256) = duplicate_active_start(runtime, material_id)?;
    let active = runtime.show.snapshot().active()?.clone();
    (active.participants.len() == targets.len()
        && targets.iter().all(|agent_id| {
            active.participants.get(agent_id).is_some_and(|participant| {
                let expected = if active.kind == Some(presentator_core::material::MaterialKind::PowerPoint) {
                    modes.get(agent_id).copied().unwrap_or(participant.display_mode)
                } else {
                    presentator_core::material::DisplayMode::Native
                };
                participant.display_mode == expected
            })
        }))
    .then_some((group_id, sha256))
}

fn duplicate_start_ignored(material_id: u64, group_id: u64, sha256: &str) -> CommandReply {
    presentator_diagnostics::jlog!(
        "[ShowRuntime] DUPLICATE_START_IGNORED material={material_id} group={group_id} sha={}",
        &sha256[..sha256.len().min(12)]
    );
    CommandReply::Accepted { operation: None }
}

fn handle_show_command(
    command_id: CommandId,
    command: ShowCommand,
    runtime: &mut RuntimeState,
    events: &SyncSender<SequencedApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> CommandReply {
    let now = Instant::now();
    if let ShowCommand::StartAuto { material_id } = &command {
        if let Some((group_id, sha256)) = duplicate_active_start(runtime, *material_id) {
            return duplicate_start_ignored(*material_id, group_id, &sha256);
        }
    }
    let registry = runtime.fleet.snapshot().registry;
    let reject = |message: String| {
        CommandReply::Rejected(AppError {
            code: "show_rejected",
            message,
        })
    };
    let mut auto_start = false;
    let command = match command {
        ShowCommand::StartAuto { material_id } => {
            auto_start = true;
            runtime.pending_local_start = None;
            let _ = runtime.playback.command(
                super::playback::PlaybackCommand::SetEnabled(true),
                &runtime.show.snapshot(),
                &runtime.materials.snapshot().0,
            );
            match plan_auto_start(runtime, &registry, material_id, command_id) {
                Ok(AutoStartPlan::Remote(command)) => command,
                Ok(AutoStartPlan::Local { material_id }) => {
                    if runtime.show.snapshot().active().is_some() {
                        let result = handle_show_command(
                            CommandId(0),
                            ShowCommand::Close { saved: None },
                            runtime,
                            events,
                            wake,
                        );
                        if !matches!(result, CommandReply::Rejected(_)) {
                            runtime.pending_local_start = Some(material_id);
                        }
                        return result;
                    }
                    return start_local_standalone(runtime, material_id);
                }
                Ok(AutoStartPlan::Cancelled) => {
                    return CommandReply::Cancelled { command: command_id };
                }
                Err(error) => return reject(error),
            }
        }
        ShowCommand::StartSelected {
            material_id,
            mut targets,
            mut modes,
        } => {
            targets.retain(|agent_id| {
                runtime
                    .agent_reset_floors
                    .get(agent_id)
                    .is_none_or(|floor| command_id.0 >= *floor)
            });
            modes.retain(|agent_id, _| targets.contains(agent_id));
            if targets.is_empty() {
                return CommandReply::Cancelled { command: command_id };
            }
            if let Some((group_id, sha256)) =
                duplicate_selected_start(runtime, material_id, &targets, &modes)
            {
                return duplicate_start_ignored(material_id, group_id, &sha256);
            }
            match plan_selected_start(runtime, &registry, material_id, targets, modes) {
                Ok(command) => command,
                Err(error) => return reject(error),
            }
        }
        command => command,
    };
    match command {
        ShowCommand::StartAuto { .. } => {
            unreachable!("StartAuto is converted to Start before dispatch")
        }
        ShowCommand::StartSelected { .. } => {
            unreachable!("StartSelected is converted to Start before dispatch")
        }
        ShowCommand::Start {
            group_id,
            material_id,
            seeds,
            modes,
            recovery_hint,
        } => {
            let material = {
                let Some(record) = runtime.materials.get(material_id) else {
                    return reject("материал не найден в прикладном списке".into());
                };
                if !record.ready() {
                    return reject("материал ещё не подготовлен прикладным runtime".into());
                }
                let Some(material) = record.file_meta() else {
                    return reject("SHA-256 материала ещё не подтверждён".into());
                };
                (material, record.kind, record.slide_total())
            };
            if let Some(active) = runtime.show.snapshot().active().filter(|active| {
                !active.closing
                    && active.material.size == material.0.size
                    && active
                        .material
                        .sha256
                        .eq_ignore_ascii_case(&material.0.sha256)
            }) {
                let equivalent = active.participants.len() == seeds.len()
                    && seeds.iter().all(|seed| {
                        active.participants.get(&seed.agent_id).is_some_and(|participant| {
                            let expected_mode = if active.kind
                                == Some(presentator_core::material::MaterialKind::PowerPoint)
                            {
                                modes.get(&seed.agent_id).copied().unwrap_or(participant.display_mode)
                            } else {
                                presentator_core::material::DisplayMode::Native
                            };
                            participant.session_id == seed.session_id
                                && participant.display_mode == expected_mode
                        })
                    });
                if !equivalent {
                    return reject(
                        "текущий материал уже демонстрируется с другим составом или режимом участников; используйте Close либо аварийный сброс".into(),
                    );
                }
                let group_id = active.group_id;
                return duplicate_start_ignored(material_id, group_id, &material.0.sha256);
            }
            let mut recovery_hint = recovery_hint;
            if let Some(hint) = recovery_hint.as_mut() {
                if hint.total_slides.is_none() {
                    hint.total_slides = material.2;
                }
            }
            presentator_diagnostics::jlog!(
                "[ShowRuntime] START material={} kind={:?} position={:?} total_slides={:?}",
                &material.0.sha256[..material.0.sha256.len().min(12)],
                material.1,
                material.1.initial_position(),
                material.2
            );
            let operation = match runtime.operations.begin(
                runtime.instance_id,
                "show_start",
                "запуск показа",
            ) {
                Ok(operation) => operation,
                Err(error) => return CommandReply::Rejected(AppError::operation_limit(error)),
            };
            let result = runtime.show.start(
                group_id,
                material.0,
                seeds,
                &modes,
                &mut runtime.recovery,
                recovery_hint.as_ref(),
                &registry,
                now,
            );
            let (outcome, message) = match &result {
                Ok((_, dispatch)) => {
                    dispatch_outcome("Open", dispatch.open_sent, dispatch.open_failed)
                }
                Err(error) => (OperationOutcome::Failed, error.clone()),
            };
            if runtime.operations.finish(operation, outcome, message) {
                runtime.event(
                    events,
                    wake,
                    ApplicationEvent::OperationFinished {
                        id: operation,
                        outcome,
                    },
                );
            }
            match result {
                Ok((_, dispatch)) => {
                    runtime.show.set_auto_plan(auto_start);
                    let _ = runtime.materials.handle(
                        super::material_runtime::MaterialCommand::SetActiveMaterial {
                            id: Some(material_id),
                        },
                        now,
                    );
                    let show = runtime.show.snapshot();
                    runtime
                        .scene
                        .on_material_started(&show, &registry, now);
                    CommandReply::ShowAccepted {
                        operation: Some(operation),
                        dispatch,
                        revision: 0,
                    }
                }
                Err(error) => CommandReply::Rejected(AppError {
                    code: "show_start_failed",
                    message: error,
                }),
            }
        }
        ShowCommand::Close { saved } => {
            runtime.pending_local_start = None;
            if runtime.show.snapshot().active().is_none()
                && runtime.playback.snapshot().phase
                    != presentator_engine_api::PlaybackPhase::Idle
            {
                let show = runtime.show.snapshot();
                let (materials, _) = runtime.materials.snapshot();
                return match runtime.playback.command(
                    super::playback::PlaybackCommand::CloseCurrent {
                        reason: "close_show".into(),
                    },
                    &show,
                    &materials,
                ) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => CommandReply::Rejected(AppError {
                        code: "close_show_local_failed",
                        message: error,
                    }),
                };
            }
            let operation = match runtime.operations.begin(
                runtime.instance_id,
                "show_close",
                "закрытие показа",
            ) {
                Ok(operation) => operation,
                Err(error) => return CommandReply::Rejected(AppError::operation_limit(error)),
            };
            let (scene_scope, had_scene_scope) = {
                let show = runtime.show.snapshot();
                (
                    runtime.scene.scope(&show, &registry),
                    show.active().is_some() || show.retired().next().is_some(),
                )
            };
            let result = runtime.show.close(
                saved,
                &mut runtime.recovery,
                &registry,
                now,
            );
            let summary = result
                .as_ref()
                .map(|(_, dispatch)| (dispatch.close_sent, dispatch.close_failed))
                .map_err(Clone::clone);
            finish_show_operation(runtime, events, wake, operation, "Close", summary);
            match result {
                Ok((_, dispatch)) => {
                    runtime.show.set_auto_plan(false);
                    let _ = runtime.materials.handle(
                        super::material_runtime::MaterialCommand::SetActiveMaterial { id: None },
                        now,
                    );
                    if had_scene_scope {
                        runtime
                            .scene
                            .on_group_closed(&scene_scope, &registry, now);
                    }
                    CommandReply::ShowAccepted {
                        operation: Some(operation),
                        dispatch,
                        revision: 0,
                    }
                }
                Err(error) => CommandReply::Rejected(AppError {
                    code: "show_close_failed",
                    message: error,
                }),
            }
        }
        ShowCommand::ForceResetShow => {
            runtime.pending_local_start = None;
            let operation = match runtime.operations.begin(
                runtime.instance_id,
                "show_force_reset",
                "аварийное завершение показа",
            ) {
                Ok(operation) => operation,
                Err(error) => return CommandReply::Rejected(AppError::operation_limit(error)),
            };
            let (scene_scope, had_scene_scope) = {
                let show = runtime.show.snapshot();
                (
                    runtime.scene.scope(&show, &registry),
                    show.active().is_some() || show.retired().next().is_some(),
                )
            };
            if runtime.show.snapshot().active().is_none()
                && runtime.playback.snapshot().phase
                    != presentator_engine_api::PlaybackPhase::Idle
            {
                let show = runtime.show.snapshot();
                let (materials, _) = runtime.materials.snapshot();
                if let Err(error) = runtime.playback.command(
                    super::playback::PlaybackCommand::CloseCurrent {
                        reason: "force_reset_show".into(),
                    },
                    &show,
                    &materials,
                ) {
                    finish_show_operation(
                        runtime,
                        events,
                        wake,
                        operation,
                        "ForceResetShow",
                        Err(error.clone()),
                    );
                    return CommandReply::Rejected(AppError {
                        code: "show_force_reset_failed",
                        message: error,
                    });
                }
            }
            let dispatch = runtime.show.force_reset_show(&registry, now);
            finish_show_operation(
                runtime,
                events,
                wake,
                operation,
                "ForceResetShow",
                Ok((dispatch.close_sent, dispatch.close_failed)),
            );
            let _ = runtime.materials.handle(
                super::material_runtime::MaterialCommand::SetActiveMaterial { id: None },
                now,
            );
            if had_scene_scope {
                runtime
                    .scene
                    .on_group_closed(&scene_scope, &registry, now);
            }
            CommandReply::ShowAccepted {
                operation: Some(operation),
                dispatch,
                revision: 0,
            }
        }
        ShowCommand::ForceResetAgentShow { agent_id } => {
            if agent_id.is_empty() || agent_id.len() > 256 {
                return reject("недопустимый идентификатор Agent".into());
            }
            let operation = match runtime.operations.begin(
                runtime.instance_id,
                "agent_force_reset",
                "сброс Agent к фону",
            ) {
                Ok(operation) => operation,
                Err(error) => return CommandReply::Rejected(AppError::operation_limit(error)),
            };
            let result = runtime
                .show
                .force_reset_agent(&agent_id, &registry, now)
                .map(|dispatch| (dispatch.close_sent, dispatch.close_failed));
            finish_show_operation(
                runtime,
                events,
                wake,
                operation,
                "ForceResetAgentShow",
                result.clone(),
            );
            match result {
                Ok(_) => CommandReply::Accepted {
                    operation: Some(operation),
                },
                Err(error) => CommandReply::Rejected(AppError {
                    code: "agent_force_reset_failed",
                    message: error,
                }),
            }
        }
        ShowCommand::ForceFinish { saved } => {
            runtime.pending_local_start = None;
            if runtime.show.snapshot().active().is_none()
                && runtime.playback.snapshot().phase
                    != presentator_engine_api::PlaybackPhase::Idle
            {
                let show = runtime.show.snapshot();
                let (materials, _) = runtime.materials.snapshot();
                return match runtime.playback.command(
                    super::playback::PlaybackCommand::CloseCurrent {
                        reason: "force_finish_local".into(),
                    },
                    &show,
                    &materials,
                ) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => CommandReply::Rejected(AppError {
                        code: "force_finish_local_failed",
                        message: error,
                    }),
                };
            }
            let operation = match runtime.operations.begin(
                runtime.instance_id,
                "show_force_finish",
                "принудительное завершение",
            ) {
                Ok(operation) => operation,
                Err(error) => return CommandReply::Rejected(AppError::operation_limit(error)),
            };
            let (scene_scope, had_scene_scope) = {
                let show = runtime.show.snapshot();
                (
                    runtime.scene.scope(&show, &registry),
                    show.active().is_some() || show.retired().next().is_some(),
                )
            };
            let result = runtime.show.force_finish(
                saved,
                &mut runtime.recovery,
                &registry,
                now,
            );
            let summary = result
                .as_ref()
                .map(|(_, dispatch)| (dispatch.close_sent, dispatch.close_failed))
                .map_err(Clone::clone);
            finish_show_operation(
                runtime,
                events,
                wake,
                operation,
                "ForceFinish Close",
                summary,
            );
            match result {
                Ok((_, dispatch)) => {
                    runtime.show.set_auto_plan(false);
                    let _ = runtime.materials.handle(
                        super::material_runtime::MaterialCommand::SetActiveMaterial { id: None },
                        now,
                    );
                    if had_scene_scope {
                        runtime
                            .scene
                            .on_group_closed(&scene_scope, &registry, now);
                    }
                    CommandReply::ShowAccepted {
                        operation: Some(operation),
                        dispatch,
                        revision: 0,
                    }
                }
                Err(error) => CommandReply::Rejected(AppError {
                    code: "show_force_finish_failed",
                    message: error,
                }),
            }
        }
        ShowCommand::Next => {
            match begin_ooxml_navigation(runtime, super::playback::PlaybackNavAction::Next, now) {
                Ok(true) => return CommandReply::Accepted { operation: None },
                Ok(false) => {}
                Err(error) => return reject(error),
            }
            match runtime.show.next(now, &registry) {
            Ok(_) => {
                let show = runtime.show.snapshot();
                let (materials, _) = runtime.materials.snapshot();
                if runtime.playback.snapshot().phase != presentator_engine_api::PlaybackPhase::Active {
                    return CommandReply::Accepted { operation: None };
                }
                match runtime.playback.command(
                    super::playback::PlaybackCommand::Step {
                        action: super::playback::PlaybackNavAction::Next,
                    },
                    &show,
                    &materials,
                ) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => reject(error),
                }
            }
            Err(error) => reject(error),
            }
        }
        ShowCommand::Previous => {
            match begin_ooxml_navigation(runtime, super::playback::PlaybackNavAction::Previous, now) {
                Ok(true) => return CommandReply::Accepted { operation: None },
                Ok(false) => {}
                Err(error) => return reject(error),
            }
            match runtime.show.prev(now, &registry) {
            Ok(_) => {
                let show = runtime.show.snapshot();
                let (materials, _) = runtime.materials.snapshot();
                if runtime.playback.snapshot().phase != presentator_engine_api::PlaybackPhase::Active {
                    return CommandReply::Accepted { operation: None };
                }
                match runtime.playback.command(
                    super::playback::PlaybackCommand::Step {
                        action: super::playback::PlaybackNavAction::Previous,
                    },
                    &show,
                    &materials,
                ) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => reject(error),
                }
            }
            Err(error) => reject(error),
            }
        }
        ShowCommand::GoToSlide(number) => {
            if runtime.show.snapshot().active().is_none() {
                let show = runtime.show.snapshot();
                let (materials, _) = runtime.materials.snapshot();
                return match runtime.playback.command(
                    super::playback::PlaybackCommand::Step {
                        action: super::playback::PlaybackNavAction::GoTo(number),
                    },
                    &show,
                    &materials,
                ) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => reject(error),
                };
            }
            match begin_ooxml_navigation(
                runtime,
                super::playback::PlaybackNavAction::GoTo(number),
                now,
            ) {
                Ok(true) => return CommandReply::Accepted { operation: None },
                Ok(false) => {}
                Err(error) => return reject(error),
            }
            match runtime.show.go_to(number, now, &registry) {
                Ok(_) => {
                    let show = runtime.show.snapshot();
                    let (materials, _) = runtime.materials.snapshot();
                    if runtime.playback.snapshot().phase != presentator_engine_api::PlaybackPhase::Active {
                        return CommandReply::Accepted { operation: None };
                    }
                    match runtime.playback.command(
                        super::playback::PlaybackCommand::Step {
                            action: super::playback::PlaybackNavAction::GoTo(number),
                        },
                        &show,
                        &materials,
                    ) {
                        Ok(()) => CommandReply::Accepted { operation: None },
                        Err(error) => reject(error),
                    }
                }
                Err(error) => reject(error),
            }
        }
        ShowCommand::ActivateHyperlink {
            interaction_id,
            region,
            engine_generation,
            group_id,
            show_id,
            authority_epoch,
            source_slide,
            target_slide,
            last_viewed,
        } => {
            if std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some() {
                println!("EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_RUNTIME source={source_slide} target={target_slide} interaction={interaction_id}");
            }
            let lifecycle = runtime.playback.snapshot();
            let show = runtime.show.snapshot();
            if std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some() {
                println!(
                    "EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_RUNTIME_GUARD engine={:?} phase={:?} generation={}/{} group={}/{} authority={}/{} observed={:?} source={} active={} standalone={} material_match={}",
                    lifecycle.engine,
                    lifecycle.phase,
                    lifecycle.generation.0,
                    engine_generation,
                    lifecycle.group_id,
                    group_id,
                    show.playback.authority_epoch,
                    authority_epoch,
                    show.playback.operator_observed.and_then(|position| position.slide),
                    source_slide,
                    show.active().is_some(),
                    lifecycle.standalone,
                    lifecycle.material_sha256.eq_ignore_ascii_case(&region.presentation_sha256)
                );
            }
            let runtime_source = show
                .playback
                .operator_observed
                .and_then(|position| position.slide)
                .or_else(|| {
                    (show.active().is_none() && lifecycle.standalone)
                        .then_some(lifecycle.position.slide)
                        .flatten()
                });
            if lifecycle.engine != presentator_engine_api::EngineKind::OoxmlPowerPoint
                || lifecycle.phase != presentator_engine_api::PlaybackPhase::Active
                || lifecycle.generation.0 != engine_generation
                || lifecycle.group_id != group_id
                || show.playback.authority_epoch != authority_epoch
                || !lifecycle.material_sha256.eq_ignore_ascii_case(&region.presentation_sha256)
                || runtime_source != Some(source_slide)
                || region.slide_number != source_slide
            {
                return reject("stale hyperlink activation отклонена Runtime".into());
            }
            let action = if last_viewed {
                super::playback::PlaybackNavAction::GoToLastViewed(target_slide)
            } else {
                super::playback::PlaybackNavAction::GoTo(target_slide)
            };
            if show.active().is_none() {
                if show_id != 0 || !lifecycle.standalone {
                    return reject("hyperlink activation требует исходный standalone show".into());
                }
                let (materials, _) = runtime.materials.snapshot();
                return match runtime.playback.command(
                    super::playback::PlaybackCommand::Step { action },
                    &show,
                    &materials,
                ) {
                    Ok(()) => {
                        presentator_diagnostics::jlog!(
                            "[Runtime] OOXML_HYPERLINK_STANDALONE interaction={interaction_id} source={source_slide} target={target_slide}"
                        );
                        if std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some() {
                            println!("EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_RUNTIME_ACCEPTED source={source_slide} target={target_slide}");
                        }
                        CommandReply::Accepted { operation: None }
                    }
                    Err(error) => reject(error),
                };
            }
            let effect_id = super::effects::next_effect_id();
            if let Err(error) = runtime.show.begin_operator_hyperlink(
                effect_id,
                interaction_id.clone(),
                region.clone(),
                engine_generation,
                group_id,
                show_id,
                authority_epoch,
                source_slide,
                target_slide,
                last_viewed,
                now,
            ) {
                return reject(error);
            }
            if let Err(error) = runtime.playback.step_with_id(
                effect_id,
                action,
                &show,
            ) {
                runtime.show.cancel_local_navigation(
                    effect_id,
                    super::playback::NavigationOutcome::Cancelled,
                );
                return reject(error);
            }
            presentator_diagnostics::jlog!(
                "[Runtime] OOXML_HYPERLINK_ACCEPTED interaction={interaction_id} effect={effect_id} source={source_slide} target={target_slide}"
            );
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::ActivateTrigger {
            interaction_id,
            trigger,
            engine_generation,
            group_id,
            show_id,
            authority_epoch,
            source_slide,
        } => {
            let lifecycle = runtime.playback.snapshot();
            let show = runtime.show.snapshot();
            let runtime_source = show
                .playback
                .operator_observed
                .and_then(|position| position.slide)
                .or_else(|| {
                    (show.active().is_none() && lifecycle.standalone)
                        .then_some(lifecycle.position.slide)
                        .flatten()
                });
            if lifecycle.engine != presentator_engine_api::EngineKind::OoxmlPowerPoint
                || lifecycle.phase != presentator_engine_api::PlaybackPhase::Active
                || lifecycle.generation.0 != engine_generation
                || lifecycle.group_id != group_id
                || show.playback.authority_epoch != authority_epoch
                || !lifecycle.material_sha256.eq_ignore_ascii_case(&trigger.presentation_sha256)
                || runtime_source != Some(source_slide)
                || trigger.slide_number != source_slide
            {
                return reject("stale trigger activation отклонена Runtime".into());
            }
            let effect_id = super::effects::next_effect_id();
            if show.active().is_none() {
                if show_id != 0 || !lifecycle.standalone {
                    return reject("trigger activation требует исходный standalone show".into());
                }
                return match runtime.playback.trigger_with_id(effect_id, trigger, &show) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => reject(error),
                };
            }
            if let Err(error) = runtime.show.begin_operator_trigger(
                effect_id,
                interaction_id,
                trigger.clone(),
                engine_generation,
                group_id,
                show_id,
                authority_epoch,
                source_slide,
                now,
            ) {
                return reject(error);
            }
            if let Err(error) = runtime.playback.trigger_with_id(effect_id, trigger.clone(), &show) {
                runtime.show.cancel_local_navigation(
                    effect_id,
                    super::playback::NavigationOutcome::Cancelled,
                );
                return reject(error);
            }
            presentator_diagnostics::jlog!(
                "[Runtime] OOXML_TRIGGER_ACCEPTED effect={effect_id} source={source_slide} sequence={} group={}",
                trigger.sequence_id,
                trigger.group_index
            );
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::ActivateMedia {
            interaction_id,
            media,
            control,
            engine_generation,
            group_id,
            show_id,
            authority_epoch,
            source_slide,
        } => {
            let lifecycle = runtime.playback.snapshot();
            let show = runtime.show.snapshot();
            let runtime_source = show
                .playback
                .operator_observed
                .and_then(|position| position.slide)
                .or_else(|| {
                    (show.active().is_none() && lifecycle.standalone)
                        .then_some(lifecycle.position.slide)
                        .flatten()
                });
            if lifecycle.engine != presentator_engine_api::EngineKind::OoxmlPowerPoint
                || lifecycle.phase != presentator_engine_api::PlaybackPhase::Active
                || lifecycle.generation.0 != engine_generation
                || lifecycle.group_id != group_id
                || show.playback.authority_epoch != authority_epoch
                || !lifecycle.material_sha256.eq_ignore_ascii_case(&media.presentation_sha256)
                || runtime_source != Some(source_slide)
                || media.slide_number != source_slide
            {
                return reject("stale media activation отклонена Runtime".into());
            }
            let effect_id = super::effects::next_effect_id();
            if show.active().is_none() {
                if show_id != 0 || !lifecycle.standalone {
                    return reject("media activation требует исходный standalone show".into());
                }
                return match runtime.playback.media_with_id(effect_id, media, control, &show) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => reject(error),
                };
            }
            if let Err(error) = runtime.show.begin_operator_media(
                effect_id,
                interaction_id,
                media.clone(),
                control,
                engine_generation,
                group_id,
                show_id,
                authority_epoch,
                source_slide,
                now,
            ) {
                return reject(error);
            }
            if let Err(error) = runtime.playback.media_with_id(effect_id, media.clone(), control, &show) {
                runtime.show.cancel_local_navigation(
                    effect_id,
                    super::playback::NavigationOutcome::Cancelled,
                );
                return reject(error);
            }
            presentator_diagnostics::jlog!(
                "[Runtime] OOXML_MEDIA_ACCEPTED effect={effect_id} source={source_slide} slide_id={} shape={} control={control:?}",
                media.slide_id,
                media.shape_id
            );
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::NativeAction(action) => {
            match runtime.show.native_action(action, now, &registry) {
                Ok(_) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        }
        ShowCommand::Synchronize => match runtime.show.synchronize(now, &registry) {
            Ok(_) => CommandReply::Accepted { operation: None },
            Err(error) => reject(error),
        },
        ShowCommand::RestoreAll => match runtime.show.restore(None, now, &registry) {
            Ok(_) => CommandReply::Accepted { operation: None },
            Err(error) => reject(error),
        },
        ShowCommand::RestoreDevice(agent_id) => {
            match runtime.show.restore(Some(&agent_id), now, &registry) {
                Ok(_) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        }
        ShowCommand::SetChairman(agent_id) => {
            match runtime.show.set_chairman(&agent_id, now) {
                Ok(_) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        }
        ShowCommand::CancelChairman => match runtime.show.cancel_chairman() {
            Ok(()) => CommandReply::Accepted { operation: None },
            Err(error) => reject(error),
        },
        ShowCommand::CaptureControl => match runtime.show.capture_control() {
            Ok(()) => CommandReply::Accepted { operation: None },
            Err(error) => reject(error),
        },
        ShowCommand::VideoControl { agent_id, control } => {
            match runtime
                .show
                .video_control(agent_id.as_deref(), control, now, &registry)
            {
                Ok(_) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        }
        ShowCommand::MediaControl {
            slide,
            shape_id,
            control,
            agent_id,
        } => {
            if agent_id.is_some()
                && !matches!(control, presentator_fleet::protocol::MediaControl::Mute | presentator_fleet::protocol::MediaControl::Unmute)
            {
                return reject("scoped embedded media command поддерживает только Mute/Unmute".into());
            }
            match runtime
                .show
                .media_control_scoped(slide, shape_id, control, agent_id.as_deref(), now, &registry)
            {
                Ok(_) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        },
        ShowCommand::SetForcedDisplayMode { mode } => {
            runtime.show.set_forced_display_mode(mode);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::SetDisplayMode {
            agent_id,
            mode,
            active,
        } => {
            if active {
                match runtime.show.request_display_mode(&agent_id, mode, now) {
                    Ok(()) => CommandReply::Accepted { operation: None },
                    Err(error) => reject(error),
                }
            } else {
                runtime.show.set_next_display_mode(&agent_id, mode);
                CommandReply::Accepted { operation: None }
            }
        }
        ShowCommand::SetAgentShowEnabled { agent_id, enabled } => {
            match set_agent_show_enabled(runtime, &registry, &agent_id, enabled, now) {
                Ok(()) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        }
        ShowCommand::SetAllAgentsShowEnabled { enabled } => {
            let ids: Vec<String> = registry
                .agents()
                .iter()
                .map(|agent| agent.agent_id.clone())
                .collect();
            if !enabled
                && runtime
                    .participation
                    .snapshot()
                    .disabled
                    .len()
                    .saturating_add(ids.len())
                    > super::participation::MAX_PARTICIPATION_ENTRIES
            {
                return reject("слишком много Agent с отключённым показом".into());
            }
            for agent_id in ids {
                if let Err(error) =
                    set_agent_show_enabled(runtime, &registry, &agent_id, enabled, now)
                {
                    return reject(error);
                }
            }
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::SetTargetSelected { agent_id, selected } => {
            runtime.show.set_target_selected(&agent_id, selected);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::SelectAll {
            agent_ids,
            selected,
        } => {
            runtime.show.select_all(agent_ids, selected);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::LocalNativeObservation {
            group_id,
            material_sha256,
            engine_generation,
            authority_epoch,
            slide,
            click,
            click_count,
        } => match runtime.show.local_observation(
            group_id,
            &material_sha256,
            engine_generation,
            authority_epoch,
            slide,
            click,
            click_count,
            now,
            &registry,
        ) {
            Ok(_) => CommandReply::Accepted { operation: None },
            Err(error) => reject(error),
        },
        ShowCommand::LocalOperatorClick {
            group_id,
            material_sha256,
            engine_generation,
            authority_epoch,
            slide,
            click,
            click_count,
        } => match runtime.show.local_click(
            group_id,
            &material_sha256,
            engine_generation,
            authority_epoch,
            slide,
            click,
            click_count,
            now,
            &registry,
        ) {
            Ok(_) => CommandReply::Accepted { operation: None },
            Err(error) => reject(error),
        },
        ShowCommand::LocalEngine(observation) => {
            runtime.playback.observe_local_engine(&observation);
            runtime.show.local_engine(observation, now);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::LocalNavigationOutcome(outcome) => {
            match runtime
                .show
                .complete_local_navigation(outcome, now, &registry)
            {
                Ok(_) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        }
        ShowCommand::TransitionOpen { agent_id } => {
            match runtime.show.transition_open(&agent_id, now, &registry) {
                Ok(()) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        }
        ShowCommand::TransitionClose { agent_id } => {
            match runtime.show.transition_close(&agent_id, now, &registry) {
                Ok(()) => CommandReply::Accepted { operation: None },
                Err(error) => reject(error),
            }
        }
        ShowCommand::TransitionFailed { agent_id, error } => {
            runtime.show.transition_failed(&agent_id, error);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::ContinueRecovery { finish } => {
            let (prompt, finish_pending) = runtime.recovery.take_prompt();
            let Some(saved) = prompt else {
                return reject("ожидающее восстановление отсутствует".into());
            };
            let mut effective = (*saved).clone();
            let before = effective.participants.len();
            effective.participants.retain(|participant| {
                participant.agent_id == crate::show_coordinator::LOCAL_TARGET
                    || runtime.participation.show_enabled(&participant.agent_id)
            });
            if effective.participants.len() != before {
                presentator_diagnostics::jlog!(
                    "[Recovery] MANUAL_EXCLUSION_KEPT saved={} active={}",
                    before,
                    effective.participants.len()
                );
            }
            runtime
                .recovery
                .set_chairman_hint(effective.chairman_appointment.clone());
            runtime.recovery.set_material_hint(
                effective.material.source.clone(),
                effective.material.item_id,
            );
            runtime
                .recovery
                .set_finish_pending(finish || finish_pending || effective.is_closing());
            runtime.recovery.set_source_error(None);
            if effective.is_cleanup() {
                runtime.show.restore_cleanup(&effective, &registry);
            } else {
                runtime.show.restore_saved(
                    &effective,
                    finish || finish_pending,
                    &registry,
                );
                if let Err(error) = runtime.recovery.save_critical(
                    Some(&Arc::new(effective)),
                    finish || finish_pending,
                ) {
                    runtime.show.recovery_note_error(
                        "",
                        format!("восстановление: ошибка записи состояния: {error}"),
                    );
                }
            }
            runtime.recovery.set_enabled(true);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::RestoreSaved { saved, finish } => {
            // Ручное отключение приоритетнее сохранённого участника. Retired
            // записи сохраняются: их Close всё равно должен быть подтверждён.
            let mut effective = (*saved).clone();
            let before = effective.participants.len();
            effective.participants.retain(|participant| {
                participant.agent_id == crate::show_coordinator::LOCAL_TARGET
                    || runtime.participation.show_enabled(&participant.agent_id)
            });
            if effective.participants.len() != before {
                presentator_diagnostics::jlog!(
                    "[Recovery] MANUAL_EXCLUSION_KEPT saved={} active={}",
                    before,
                    effective.participants.len()
                );
            }
            let saved = Arc::new(effective);
            runtime.show.restore_saved(&saved, finish, &registry);
            if let Err(error) = runtime.recovery.save_critical(
                Some(&saved),
                finish || saved.is_closing(),
            ) {
                runtime.show.recovery_note_error(
                    "",
                    format!("восстановление: запись состояния не удалась: {error}"),
                );
            }
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::RecoveryCleanup { saved } => {
            runtime.show.restore_cleanup(&saved, &registry);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::SetAnimationExpectations(expectations) => {
            runtime.show.set_animation_expectations(expectations);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::SetLocalEngineState { ppt_closing } => {
            runtime.show.set_ppt_closing(ppt_closing);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::RecoveryNoteError { agent_id, error } => {
            runtime.show.recovery_note_error(&agent_id, error);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::RecoveryOpen(request) => {
            runtime.show.recovery_open(request, now, &registry);
            CommandReply::Accepted { operation: None }
        }
        ShowCommand::EffectResult(result) => {
            let navigation_outcome = match result.status {
                super::effects::EffectStatus::Cancelled => {
                    Some(super::playback::NavigationOutcome::Cancelled)
                }
                super::effects::EffectStatus::Failed => {
                    Some(super::playback::NavigationOutcome::Failed)
                }
                super::effects::EffectStatus::Unconfirmed => {
                    Some(super::playback::NavigationOutcome::Unconfirmed)
                }
                _ => None,
            };
            if let Some(outcome) = navigation_outcome {
                runtime.show.cancel_local_navigation(result.id, outcome);
            }
            runtime.playback.complete_effect(&result);
            runtime.show.complete_effect(result);
            CommandReply::Accepted { operation: None }
        }
    }
}

fn finish_show_operation(
    runtime: &mut RuntimeState,
    events: &SyncSender<SequencedApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    operation: super::commands::OperationId,
    command: &'static str,
    result: Result<(usize, usize), String>,
) {
    let (outcome, message) = match &result {
        Ok((sent, failed)) => dispatch_outcome(command, *sent, *failed),
        Err(error) => (OperationOutcome::Failed, error.clone()),
    };
    if runtime.operations.finish(operation, outcome, message) {
        runtime.event(
            events,
            wake,
            ApplicationEvent::OperationFinished { id: operation, outcome },
        );
    }
}

fn handle_command(
    command_id: CommandId,
    command: AppCommand,
    runtime: &mut RuntimeState,
    events: &SyncSender<SequencedApplicationEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
) -> CommandReply {
    match command {
        AppCommand::Fleet(command) => match command {
            FleetCommand::Attach { receiver, handle, reset } => {
                if reset {
                    runtime.agent_reset_floors.clear();
                }
                match runtime.fleet.attach(receiver, handle, reset) {
                    Ok(()) => {
                        runtime.show.set_handle(
                            runtime.fleet.handle(),
                            runtime.fleet.generation(),
                        );
                        runtime.scene.set_transport(
                            runtime.fleet.handle().map(|handle| {
                                Arc::new(super::scene::ControllerSceneTransport::new(handle))
                                    as Arc<dyn super::scene::SceneTransport>
                            }),
                        );
                        runtime
                            .sync
                            .bind_controller_generation(runtime.fleet.generation());
                        CommandReply::Accepted { operation: None }
                    }
                    Err(error) => CommandReply::Rejected(AppError::rejected_fleet(error)),
                }
            }
            FleetCommand::Detach { clear } => {
                if clear {
                    runtime.agent_reset_floors.clear();
                }
                runtime.fleet.detach(clear);
                runtime.show.set_handle(None, runtime.fleet.generation());
                runtime.scene.set_transport(None);
                runtime.sync.stop();
                CommandReply::Accepted { operation: None }
            }
            FleetCommand::Reset => {
                runtime.agent_reset_floors.clear();
                runtime.fleet.detach(true);
                runtime.show.set_handle(None, runtime.fleet.generation());
                runtime.scene.set_transport(None);
                runtime.sync.stop();
                CommandReply::Accepted { operation: None }
            }
            FleetCommand::ForgetAgent(agent_id) => {
                runtime.fleet.forget(&agent_id);
                runtime.agent_reset_floors.remove(&agent_id);
                CommandReply::Accepted { operation: None }
            }
            FleetCommand::RenameAgent { agent_id, name } => {
                runtime.fleet.rename(&agent_id, &name);
                CommandReply::Accepted { operation: None }
            }
        },
        #[cfg(debug_assertions)]
        AppCommand::DiagnosticHold(duration, started) => {
            // Только диагностика probe: имитирует занятый runtime, чтобы
            // проверить `Pending` и последующее определение результата.
            if let Some(started) = started {
                let _ = started.send(());
            }
            std::thread::sleep(duration);
            CommandReply::Accepted { operation: None }
        }
        #[cfg(debug_assertions)]
        AppCommand::TestAgentUpsert(record) => {
            runtime.fleet.test_upsert(record);
            CommandReply::Accepted { operation: None }
        }
        AppCommand::Show(command) => {
            handle_show_command(command_id, command, runtime, events, wake)
        }
        AppCommand::Navigate(command) => {
            if runtime.show.snapshot().active().is_some() {
                return handle_show_command(
                    command_id,
                    match command {
                        crate::commands::NavigationCommand::Next => ShowCommand::Next,
                        crate::commands::NavigationCommand::Previous => ShowCommand::Previous,
                    },
                    runtime,
                    events,
                    wake,
                );
            }
            let action = match command {
                crate::commands::NavigationCommand::Next => {
                    super::playback::PlaybackNavAction::Next
                }
                crate::commands::NavigationCommand::Previous => {
                    super::playback::PlaybackNavAction::Previous
                }
            };
            let show = runtime.show.snapshot();
            let (materials, _) = runtime.materials.snapshot();
            match runtime.playback.command(
                super::playback::PlaybackCommand::Step { action },
                &show,
                &materials,
            ) {
                Ok(()) => CommandReply::Accepted { operation: None },
                Err(error) => CommandReply::Rejected(AppError {
                    code: "playback_rejected",
                    message: error,
                }),
            }
        }
        AppCommand::VideoControl { agent_id, control } => {
            if runtime.show.snapshot().active().is_some() {
                return handle_show_command(
                    command_id,
                    ShowCommand::VideoControl { agent_id, control },
                    runtime,
                    events,
                    wake,
                );
            }
            if agent_id.is_some() {
                return CommandReply::Rejected(AppError {
                    code: "show_rejected",
                    message: "адресная групповая видеокоманда требует активный показ".into(),
                });
            }
            let show = runtime.show.snapshot();
            let (materials, _) = runtime.materials.snapshot();
            match runtime.playback.command(
                super::playback::PlaybackCommand::VideoControl { control },
                &show,
                &materials,
            ) {
                Ok(()) => CommandReply::Accepted { operation: None },
                Err(error) => CommandReply::Rejected(AppError {
                    code: "playback_rejected",
                    message: error,
                }),
            }
        }
        AppCommand::Playback(command) => {
            let show = runtime.show.snapshot();
            let (materials, _) = runtime.materials.snapshot();
            match runtime.playback.command(command, &show, &materials) {
                Ok(()) => CommandReply::Accepted { operation: None },
                Err(error) => CommandReply::Rejected(AppError {
                    code: "playback_rejected",
                    message: error,
                }),
            }
        }
        AppCommand::Audio(command) => {
            match runtime.audio.handle(command, Instant::now()) {
                Ok(_removed) => {
                    runtime
                        .materials
                        .set_audio_sources(runtime.audio.sync_sources());
                    CommandReply::Accepted { operation: None }
                }
                Err(error) => CommandReply::Rejected(AppError {
                    code: "audio_rejected",
                    message: error,
                }),
            }
        }
        AppCommand::Preview(command) => {
            let selected = match &command {
                super::preview::PreviewCommand::SelectMaterial(id) => *id,
                super::preview::PreviewCommand::SelectSlide { item_id, .. } => Some(*item_id),
                _ => None,
            };
            runtime.preview.handle(command);
            refresh_preview(runtime);
            if let Some(id) = selected {
                prepare_selected_pse(runtime, id);
            }
            CommandReply::Accepted { operation: None }
        }
        AppCommand::Raster(command) => {
            if let super::raster::RasterCommand::PrepareItem(id) = command {
                // Raster preparation uses the same PreviewEngine material
                // selection; selecting only in the legacy GUI is insufficient.
                runtime.preview.handle(super::preview::PreviewCommand::SelectMaterial(Some(id)));
            }
            runtime.raster.handle(command);
            refresh_preview(runtime);
            CommandReply::Accepted { operation: None }
        }
        AppCommand::OfflineExport(command) => {
            let (materials, _) = runtime.materials.snapshot();
            runtime.offline_export.handle(command, &materials);
            CommandReply::Accepted { operation: None }
        }
        AppCommand::Vinteo(command) => {
            let controller = runtime.mode == AppMode::Controller;
            match runtime.vinteo.validate_command(&command, controller) {
                Ok(()) => {
                    runtime.vinteo.handle(command, controller);
                    CommandReply::Accepted { operation: None }
                }
                Err(reason) => {
                    runtime.vinteo.reject(reason.clone());
                    CommandReply::Rejected(AppError {
                        code: "vinteo_rejected",
                        message: reason,
                    })
                }
            }
        }
        AppCommand::Scene(command) => {
            handle_scene_command(command, runtime, events, wake)
        }
        AppCommand::Sync(command) => match runtime.sync.handle(command) {
            Ok(()) => CommandReply::Accepted { operation: None },
            Err(error) => CommandReply::Rejected(AppError {
                code: "sync_rejected",
                message: error,
            }),
        },
        AppCommand::Material(command) => {
            match runtime.materials.handle(command, Instant::now()) {
                Ok(()) => CommandReply::Accepted { operation: None },
                Err(error) => CommandReply::Rejected(AppError {
                    code: "material_rejected",
                    message: error,
                }),
            }
        }
        AppCommand::Event(command) => {
            match runtime.materials.handle_event(command, Instant::now()) {
                Ok(()) => CommandReply::Accepted { operation: None },
                Err(error) => CommandReply::Rejected(AppError {
                    code: "event_rejected",
                    message: error,
                }),
            }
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
            #[cfg(any(test, debug_assertions))]
            RecoveryCommand::TestReplaceStore(path) => {
                runtime.recovery.replace_store_for_tests(path);
                CommandReply::Accepted { operation: None }
            }
            #[cfg(any(test, debug_assertions))]
            RecoveryCommand::TestSetPrompt(saved) => {
                runtime.recovery.set_prompt_for_tests(saved);
                CommandReply::Accepted { operation: None }
            }
            #[cfg(any(test, debug_assertions))]
            RecoveryCommand::TestSetEnabled(enabled) => {
                runtime.recovery.set_enabled_for_tests(enabled);
                CommandReply::Accepted { operation: None }
            }
        },
    }
}


#[cfg(test)]
mod chairman_ooxml_tests {
    use super::*;
    use crate::show_coordinator::{
        ChairmanNavigationDisposition, ChairmanNavigationOutcome,
    };
    use presentator_fleet::protocol::ChairmanNavigationEvent;

    fn outcome(
        disposition: ChairmanNavigationDisposition,
        action: Option<crate::playback::PlaybackNavAction>,
    ) -> ChairmanNavigationOutcome {
        let event = ChairmanNavigationEvent {
            show_id: 10,
            presentation_sha256: "a".repeat(64),
            slide: 2,
            click_index: Some(1),
            click_count: Some(3),
            authority_epoch: 4,
            sequence: 8,
            goto_operation_id: 0,
        };
        ChairmanNavigationOutcome::new("a", 3, &event, disposition, action)
    }

    #[test]
    fn only_currently_accepted_outcome_can_start_ooxml_navigation() {
        for disposition in [
            ChairmanNavigationDisposition::Duplicate,
            ChairmanNavigationDisposition::Stale,
            ChairmanNavigationDisposition::Deferred,
            ChairmanNavigationDisposition::SamePosition,
            ChairmanNavigationDisposition::RequiresReconciliation,
            ChairmanNavigationDisposition::Rejected,
        ] {
            let outcome = outcome(disposition, Some(crate::playback::PlaybackNavAction::Next));
            assert_eq!(accepted_chairman_ooxml_action(&outcome), None, "{disposition:?}");
        }
        let accepted = outcome(
            ChairmanNavigationDisposition::Accepted,
            Some(crate::playback::PlaybackNavAction::Next),
        );
        assert_eq!(
            accepted_chairman_ooxml_action(&accepted),
            Some(crate::playback::PlaybackNavAction::Next)
        );
        for action in [
            crate::playback::PlaybackNavAction::Next,
            crate::playback::PlaybackNavAction::Previous,
        ] {
            let relative = outcome(ChairmanNavigationDisposition::RequiresReconciliation, Some(action));
            assert_eq!(accepted_chairman_ooxml_action(&relative), None, "{action:?}");
        }
        for action in [
            crate::playback::PlaybackNavAction::GoTo(2),
            crate::playback::PlaybackNavAction::GoToLastViewed(2),
        ] {
            let absolute = outcome(ChairmanNavigationDisposition::RequiresReconciliation, Some(action));
            assert_eq!(accepted_chairman_ooxml_action(&absolute), Some(action));
        }
    }
}


#[cfg(test)]
mod reset_routing_tests {
    use super::*;

    #[test]
    fn full_ordinary_input_does_not_block_emergency_command() {
        let (ordinary_tx, ordinary_rx) = sync_channel(1);
        let (emergency_tx, emergency_rx) = sync_channel(EMERGENCY_INPUT_CAPACITY);
        let (reply, _reply_rx) = sync_channel(1);
        send_routed_input(
            &ordinary_tx,
            &emergency_tx,
            CommandId(1),
            AppCommand::Navigate(crate::commands::NavigationCommand::Next),
            reply,
        ).unwrap();
        let (reply, _reply_rx) = sync_channel(1);
        send_routed_input(
            &ordinary_tx,
            &emergency_tx,
            CommandId(2),
            AppCommand::Show(ShowCommand::ForceResetShow),
            reply,
        ).unwrap();
        assert!(matches!(
            emergency_rx.try_recv(),
            Ok(RuntimeInput::Command {
                id: CommandId(2),
                command: AppCommand::Show(ShowCommand::ForceResetShow),
                ..
            })
        ));
        drop(ordinary_rx);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn emergency_arriving_during_normal_command_precedes_queued_close() {
        let dir = std::env::temp_dir().join(format!(
            "presentator-emergency-batch-{}-{}",
            std::process::id(),
            presentator_recovery::now_unix_ms(),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut runtime = ApplicationHandle::start(
            AppMode::Controller,
            None,
            Arc::new(|| {}),
            crate::probe::probe_dependencies(&dir),
        );
        crate::probe::hold_runtime_for_probe(&runtime, Duration::from_millis(300)).unwrap();
        let queued = runtime
            .try_submit(AppCommand::Show(ShowCommand::Close { saved: None }))
            .unwrap();
        let reset = runtime
            .try_submit(AppCommand::Show(ShowCommand::ForceResetShow))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline
            && (runtime.command_result(queued).is_none()
                || runtime.command_result(reset).is_none())
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(
            runtime.command_result(queued),
            Some(CommandReply::Cancelled { .. })
        ), "queued result: {:?}", runtime.command_result(queued));
        assert!(matches!(
            runtime.command_result(reset),
            Some(CommandReply::ShowAccepted { .. } | CommandReply::Accepted { .. })
        ), "Reset result: {:?}", runtime.command_result(reset));
        assert!(runtime.shutdown_blocking().is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn emergency_input_has_a_bounded_saturation_result() {
        let (ordinary_tx, _ordinary_rx) = sync_channel(1);
        let (emergency_tx, _emergency_rx) = sync_channel(EMERGENCY_INPUT_CAPACITY);
        for index in 0..EMERGENCY_INPUT_CAPACITY {
            let (reply, _reply_rx) = sync_channel(1);
            send_routed_input(
                &ordinary_tx,
                &emergency_tx,
                CommandId(index as u64 + 1),
                AppCommand::Show(ShowCommand::ForceResetAgentShow { agent_id: "a".into() }),
                reply,
            ).unwrap();
        }
        let (reply, _reply_rx) = sync_channel(1);
        assert!(send_routed_input(
            &ordinary_tx,
            &emergency_tx,
            CommandId(999),
            AppCommand::Show(ShowCommand::ForceResetShow),
            reply,
        ).is_err());
    }

    #[test]
    fn reset_preserves_execution_results_and_cancels_only_stale_intents() {
        let floors = BTreeMap::from([("a".to_string(), 10)]);
        let observation = crate::playback::LocalEngineObservation {
            group_id: 1,
            material_sha256: "a".repeat(64),
            generation: crate::playback::EngineGeneration(7),
            kind: crate::playback::EngineKind::NativePowerPoint,
            phase: crate::playback::PlaybackPhase::Idle,
            position: None,
            video: None,
            authority_epoch: 3,
        };
        let outcome = crate::playback::LocalNavigationOutcome {
            effect_id: 9,
            engine_generation: 7,
            group_id: 1,
            material_sha256: "a".repeat(64),
            authority_epoch: 3,
            action: crate::playback::PlaybackNavAction::Next,
            observation: crate::playback::NavigationObservation {
                outcome: crate::playback::NavigationOutcome::Cancelled,
                before: Default::default(),
                after: Default::default(),
                execution_ms: None,
            },
        };
        let results = [
            AppCommand::Show(ShowCommand::LocalEngine(observation)),
            AppCommand::Show(ShowCommand::LocalNavigationOutcome(outcome)),
            AppCommand::Show(ShowCommand::EffectResult(crate::effects::PlatformEffectResult {
                id: 9,
                generation: 7,
                status: crate::effects::EffectStatus::Completed,
                error: None,
            })),
            AppCommand::Show(ShowCommand::RecoveryCleanup {
                saved: Arc::new(presentator_recovery::SavedActiveShow::completed(1)),
            }),
        ];
        for command in &results {
            assert!(!cancelled_by_reset_parts(CommandId(1), command, 20, &floors));
            assert!(!cancelled_by_reset_parts(CommandId(1), command, 0, &floors));
        }

        assert!(cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Show(ShowCommand::Close { saved: None }),
            0,
            &floors,
        ));
        assert!(cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Show(ShowCommand::RestoreAll),
            0,
            &floors,
        ));
        assert!(cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Show(ShowCommand::SetAgentShowEnabled {
                agent_id: "a".into(),
                enabled: true,
            }),
            0,
            &floors,
        ));
        assert!(!cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Show(ShowCommand::SetAgentShowEnabled {
                agent_id: "b".into(),
                enabled: true,
            }),
            0,
            &floors,
        ));
        assert!(cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Show(ShowCommand::SetAllAgentsShowEnabled { enabled: true }),
            0,
            &floors,
        ));
        assert!(cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Show(ShowCommand::SetDisplayMode {
                agent_id: "a".into(),
                mode: presentator_core::material::DisplayMode::Pse,
                active: true,
            }),
            0,
            &floors,
        ));
        assert!(!cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Show(ShowCommand::SetDisplayMode {
                agent_id: "a".into(),
                mode: presentator_core::material::DisplayMode::Pse,
                active: false,
            }),
            0,
            &floors,
        ));
        assert!(cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Show(ShowCommand::LocalOperatorClick {
                group_id: 1,
                material_sha256: "a".repeat(64),
                engine_generation: 7,
                authority_epoch: 3,
                slide: 2,
                click: 0,
                click_count: Some(0),
            }),
            20,
            &floors,
        ));
        assert!(cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Navigate(crate::commands::NavigationCommand::Next),
            0,
            &floors,
        ));
        assert!(cancelled_by_reset_parts(
            CommandId(9),
            &AppCommand::Playback(crate::playback::PlaybackCommand::ReopenCurrent),
            20,
            &floors,
        ));
        assert!(!cancelled_by_reset_parts(
            CommandId(21),
            &AppCommand::Show(ShowCommand::StartAuto { material_id: 1 }),
            20,
            &BTreeMap::new(),
        ));
    }

    #[test]
    fn older_group_reset_preserves_newer_agent_boundary() {
        let mut floors = BTreeMap::new();
        let mut global = 0;
        record_agent_reset_floor(&mut floors, &mut global, "a", 110, true);
        record_group_reset_boundary(CommandId(100), &mut global, &mut floors);

        assert_eq!(global, 100);
        assert_eq!(floors.get("a"), Some(&110));
        assert!(!cancelled_by_reset_parts(
            CommandId(105),
            &AppCommand::Show(ShowCommand::StartAuto { material_id: 1 }),
            global,
            &floors,
        ));
        assert!(105 < floors["a"]);
        assert!(!floors.contains_key("b"));
    }

    #[test]
    fn reset_boundaries_are_order_independent_and_ignore_stale_producers() {
        fn apply(
            global: &mut u64,
            floors: &mut BTreeMap<String, u64>,
            id: u64,
            command: &AppCommand,
        ) -> bool {
            if cancelled_by_reset_parts(CommandId(id), command, *global, floors) {
                return false;
            }
            match command {
                AppCommand::Show(ShowCommand::ForceResetShow) => {
                    record_group_reset_boundary(CommandId(id), global, floors);
                }
                AppCommand::Show(ShowCommand::ForceResetAgentShow { agent_id }) => {
                    record_agent_reset_floor(floors, global, agent_id, id, true);
                }
                _ => {}
            }
            true
        }

        let group = AppCommand::Show(ShowCommand::ForceResetShow);
        let agent = |id: &str| {
            AppCommand::Show(ShowCommand::ForceResetAgentShow { agent_id: id.into() })
        };
        for reverse in [false, true] {
            let mut global = 0;
            let mut floors = BTreeMap::new();
            let first = if reverse { 100 } else { 110 };
            let second = if reverse { 110 } else { 100 };
            let agent_a = agent("a");
            let first_command = if reverse { &group } else { &agent_a };
            let second_command = if reverse { &agent_a } else { &group };
            assert!(apply(&mut global, &mut floors, first, first_command));
            assert!(apply(&mut global, &mut floors, second, second_command));
            assert_eq!((global, floors.get("a")), (100, Some(&110)));

            assert!(apply(&mut global, &mut floors, 100, &group));
            assert_eq!(floors.get("a"), Some(&110));
            assert!(!apply(&mut global, &mut floors, 90, &agent("a")));
            assert!(!apply(&mut global, &mut floors, 99, &group));
            assert_eq!((global, floors.get("a")), (100, Some(&110)));

            let start = AppCommand::Show(ShowCommand::StartAuto { material_id: 1 });
            assert!(!cancelled_by_reset_parts(CommandId(105), &start, global, &floors));
            assert!(105 < floors["a"]);
            assert!(!floors.contains_key("b"));

            assert!(apply(&mut global, &mut floors, 150, &group));
            assert_eq!(global, 150);
            assert!(floors.is_empty());
            assert!(!apply(&mut global, &mut floors, 140, &agent("a")));
            assert!(!cancelled_by_reset_parts(CommandId(151), &start, global, &floors));
        }

        let mut global = 0;
        let mut floors = BTreeMap::new();
        assert!(apply(&mut global, &mut floors, 120, &agent("a")));
        assert!(apply(&mut global, &mut floors, 130, &agent("b")));
        assert!(apply(&mut global, &mut floors, 125, &group));
        assert_eq!(global, 125);
        assert!(!floors.contains_key("a"));
        assert_eq!(floors.get("b"), Some(&130));
    }

    #[test]
    fn agent_reset_floors_are_monotonic_bounded_and_removed_with_device() {
        let mut floors = BTreeMap::new();
        let mut global = 0;
        for index in 0..MAX_AGENT_RESET_FLOORS {
            record_agent_reset_floor(
                &mut floors,
                &mut global,
                &format!("agent-{index}"),
                10,
                true,
            );
        }
        record_agent_reset_floor(&mut floors, &mut global, "agent-0", 5, true);
        assert_eq!(floors["agent-0"], 10);
        record_agent_reset_floor(&mut floors, &mut global, "overflow", 11, true);
        assert_eq!(global, 11);
        assert_eq!(floors.len(), MAX_AGENT_RESET_FLOORS);
        record_agent_reset_floor(&mut floors, &mut global, "agent-0", 12, false);
        assert!(!floors.contains_key("agent-0"));
    }

    #[test]
    fn blocked_journal_for_ten_seconds_does_not_stop_runtime_commands() {
        use presentator_diagnostics::journal::JournalSink;
        use std::sync::atomic::AtomicBool;

        struct BlockedSink {
            release: std::sync::mpsc::Receiver<()>,
            started: Arc<AtomicBool>,
            released: Arc<AtomicBool>,
        }
        impl JournalSink for BlockedSink {
            fn write_batch(&mut self, _lines: &[String]) -> std::io::Result<()> {
                self.started.store(true, Ordering::SeqCst);
                let result = self.release.recv_timeout(Duration::from_secs(10)).map_err(|error| {
                    std::io::Error::new(std::io::ErrorKind::TimedOut, error)
                });
                self.released.store(true, Ordering::SeqCst);
                result?;
                Ok(())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let dir = std::env::temp_dir().join(format!(
            "presentator-journal-fault-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let dependencies = crate::probe::probe_dependencies(&dir);
        let (release, released) = sync_channel(1);
        let writer_started = Arc::new(AtomicBool::new(false));
        let writer_released = Arc::new(AtomicBool::new(false));
        let guard = presentator_diagnostics::journal::init_with_sink_for_test(
            dir.join("blocked.log"),
            dependencies.clock.clone(),
            "test",
            Box::new(BlockedSink {
                release: released,
                started: writer_started.clone(),
                released: writer_released.clone(),
            }),
        )
        .expect("test journal initialization");
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        let mut runtime = ApplicationHandle::start(
            AppMode::Controller,
            None,
            wake,
            dependencies,
        );
        let wait_started = Instant::now();
        while !writer_started.load(Ordering::SeqCst) && wait_started.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(writer_started.load(Ordering::SeqCst), "journal writer не заблокирован");

        let commands_started = Instant::now();
        for _ in 0..16 {
            let result = runtime.submit(AppCommand::Recovery(
                crate::commands::RecoveryCommand::CancelPending,
            ));
            assert!(!matches!(result, CommandReply::Pending { .. } | CommandReply::Rejected(_)));
        }
        let reset_started = Instant::now();
        let reset = runtime.submit(AppCommand::Show(ShowCommand::ForceResetShow));
        let emergency_us = reset_started.elapsed().as_micros();
        assert!(!matches!(reset, CommandReply::Pending { .. } | CommandReply::Rejected(_)));
        let commands_elapsed = commands_started.elapsed();
        assert!(commands_elapsed < Duration::from_secs(2));
        assert!(writer_started.load(Ordering::SeqCst));
        assert!(!writer_released.load(Ordering::SeqCst), "writer должен оставаться заблокированным");

        std::thread::sleep(Duration::from_secs(10).saturating_sub(commands_started.elapsed()));
        let _ = release.try_send(());
        let shutdown = runtime.shutdown_blocking();
        assert!(shutdown.is_some());
        drop(guard);
        let metrics = presentator_diagnostics::journal::diagnostics();
        assert!(metrics.normal_capacity + metrics.critical_capacity <= 1152);
        eprintln!(
            "F1 PASS commands_elapsed_ms={} emergency_us={} writer_block_ms=10000 queue_high_water={}",
            commands_elapsed.as_millis(),
            emergency_us,
            metrics.high_water
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

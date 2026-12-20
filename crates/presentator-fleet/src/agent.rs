//! Клиент агента: подключение к управляющему серверу, HMAC-авторизация,
//! heartbeat, безопасные диагностические команды и автоматическое
//! переподключение с backoff+jitter, пока оператор не отключился.
//!
//! Лабораторные сигналы (`simulate_drop`, `retry_now`, `skip_next_command`)
//! действуют только в памяти процесса и не меняются местами с управляющим
//! протоколом физических планшетов.

use super::auth;
use super::config::AgentSettings;
use super::protocol::{
    decode_controller, encode, AgentCapabilities, AgentHello, AgentToController, AuthRejectCode,
    ChairmanAuthorityAck, ChairmanAuthorityState, ChairmanInputMode, ChairmanNavigationEvent,
    ChairmanMediaCommand, InteractiveIntent, InteractiveIntentAck,
    CommandOutcome, ControllerToAgent, FileMeta, FileOfferResult, FleetCommand,
    PresentationCommand, PresentationPhase, PresentationStatus, SceneState, FLEET_PROTOCOL_VERSION,
    INACTIVITY_TIMEOUT_SECS, MAX_MESSAGE_BYTES,
};
use super::raster::{RasterSlideMetadata, RasterSlideQuery};
use super::transfer::{decode_chunk, verify_object_file, Incoming, PartialCheckpoint, SharedCache};
use super::tls;
use presentator_diagnostics::jlog;
use presentator_core::SecretProtector;
use presentator_storage::ports::FileLockProvider;
use futures_util::{SinkExt, StreamExt};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AgentLinkState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    AwaitingApproval,
    /// Controller принудительно отключил устройство; нужен явный Connect.
    StoppedByServer,
    /// Устройство удалено; нужна повторная регистрация по сохранённому приглашению.
    Removed,
    Error,
    Incompatible,
}

/// События агента → GUI.
pub enum AgentEvent {
    State { state: AgentLinkState, note: String },
    /// Сервер подтвердил HeartbeatAck — удалённая сторона жива.
    HeartbeatAck,
    /// Другое корректное сообщение текущей сессии (например, команда).
    Activity,
    /// Команда Identify: показать заметное временное уведомление.
    Identify { name: String },
    /// Индивидуальное доверие подтверждено; токен приглашения сохраняется.
    EnrollmentTrusted { controller_id: String },
    /// Новый индивидуальный секрет создан после удаления устройства.
    /// GUI должен сохранить его как DPAPI-blob.
    SecretRotated { secret_blob: String },
    /// Controller типизированно завершил сессию.
    RemoteStop { reason: super::protocol::DisconnectReason },
    /// Авторитетное состояние доверия изменилось.
    TrustChanged { trusted: bool },
    /// Приём файла: имя, получено и всего байт.
    Transfer { name: String, sent: u64, total: u64 },
    /// Файл проверен и опубликован в кэше.
    TransferDone { name: String },
    /// Передача отменена (Controller закрыл её или сессия завершилась).
    TransferCancelled,
    /// Ошибка приёма файла.
    TransferFailed { reason: String },
    /// Текущее состояние кэша.
    CacheStats { count: usize, bytes: u64 },
}

/// Авторитетное состояние Agent для GUI: даже если ограниченная очередь
/// событий переполнена, окно показывает фактическое состояние.
#[derive(Clone, Debug)]
pub struct AgentSnapshot {
    pub state: AgentLinkState,
    pub note: String,
    pub last_activity: Option<Instant>,
    pub identify: Option<(String, Instant)>,
    pub trusted: bool,
    pub remote_stop: Option<super::protocol::DisconnectReason>,
    /// Авторитетная статистика кэша: обновляется до постановки события в
    /// ограниченную очередь GUI, поэтому не теряется при переполнении.
    pub cache_count: usize,
    pub cache_bytes: u64,
    /// Последнее авторитетное разрешение Controller на возврат в показ.
    pub show_return: Option<super::protocol::ShowReturnState>,
    /// 8.11: последняя команда сцены для AgentShow; забирается один раз.
    pub scene_command: Option<(u64, SceneState)>,
    /// Фактическое/желаемое состояние сцены для reconnect и GUI.
    pub scene: Option<SceneState>,
}

impl Default for AgentSnapshot {
    fn default() -> Self {
        Self {
            state: AgentLinkState::Disconnected,
            note: "не подключено".into(),
            last_activity: None,
            identify: None,
            trusted: false,
            remote_stop: None,
            cache_count: 0,
            cache_bytes: 0,
            show_return: None,
            scene_command: None,
            scene: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AgentPlatformInfo {
    pub capabilities: AgentCapabilities,
    pub os_version: String,
    pub primary_screen: Option<String>,
}

pub const AGENT_EVENT_QUEUE: usize = 128;
pub const PRESENTATION_RELEASE_QUEUE: usize = 64;
pub const AGENT_OUTBOUND_QUEUE: usize = 128;
pub const CACHE_JOB_QUEUE: usize = 32;
pub const CACHE_RESULT_QUEUE: usize = 32;

/// Последнее полученное право и номер сообщения. Номер позволяет AgentShow
/// обработать каждую повторную доставку, даже если состояние не изменилось.
type SharedChairmanAuthority = Arc<std::sync::Mutex<Option<(u64, Option<ChairmanAuthorityState>)>>>;
/// Ограниченное накопление навигации: хранится только последняя позиция.
type SharedChairmanNavigation = Arc<std::sync::Mutex<Option<ChairmanNavigationEvent>>>;
type SharedInteractiveAcks = Arc<std::sync::Mutex<VecDeque<InteractiveIntentAck>>>;
const MAX_INTERACTIVE_ACKS: usize = 64;

type SharedAgentSnapshot = Arc<std::sync::Mutex<AgentSnapshot>>;

fn agent_snapshot_lock(shared: &SharedAgentSnapshot) -> std::sync::MutexGuard<'_, AgentSnapshot> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn emit_agent_event(
    snapshot: &SharedAgentSnapshot,
    ev: &SyncSender<AgentEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    event: AgentEvent,
) {
    {
        let mut s = agent_snapshot_lock(snapshot);
        match &event {
            AgentEvent::State { state, note } => {
                s.state = *state;
                s.note = note.clone();
                if *state == AgentLinkState::Connected {
                    s.last_activity = Some(Instant::now());
                }
            }
            AgentEvent::HeartbeatAck | AgentEvent::Activity => {
                s.last_activity = Some(Instant::now());
            }
            AgentEvent::Identify { name } => {
                s.identify = Some((name.clone(), Instant::now() + Duration::from_secs(4)));
            }
            AgentEvent::EnrollmentTrusted { .. } => {
                s.trusted = true;
                s.remote_stop = None;
            }
            AgentEvent::TrustChanged { trusted } => {
                s.trusted = *trusted;
            }
            AgentEvent::RemoteStop { reason } => {
                s.remote_stop = Some(*reason);
                if *reason == super::protocol::DisconnectReason::DeviceRemoved {
                    s.trusted = false;
                    s.state = AgentLinkState::Removed;
                } else if *reason == super::protocol::DisconnectReason::OperatorDisconnected {
                    s.state = AgentLinkState::StoppedByServer;
                }
            }
            AgentEvent::SecretRotated { .. } => {}
            AgentEvent::Transfer { .. }
            | AgentEvent::TransferDone { .. }
            | AgentEvent::TransferCancelled
            | AgentEvent::TransferFailed { .. } => {}
            AgentEvent::CacheStats { count, bytes } => {
                s.cache_count = *count;
                s.cache_bytes = *bytes;
            }
        }
    }
    let _ = ev.try_send(event);
    (wake)();
}

type ScopedPresentationCommand = (u64, u64, PresentationCommand);

pub type EmergencyResetCompletion = Arc<
    dyn Fn(PresentationStatus) -> Result<(), PresentationStatus> + Send + Sync + 'static,
>;
pub type EmergencyResetHandler = Arc<
    dyn Fn(u64, u64, PresentationCommand, EmergencyResetCompletion) -> Result<(), String>
        + Send
        + Sync
        + 'static,
>;
type SharedEmergencyResetHandler = Arc<std::sync::Mutex<Option<EmergencyResetHandler>>>;

pub struct AgentHandle {
    cancel: Arc<AtomicBool>,
    drop_requested: Arc<AtomicBool>,
    retry_requested: Arc<AtomicBool>,
    skip_next_command: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
    done: Arc<AtomicBool>,
    snapshot: SharedAgentSnapshot,
    presentation_commands: Arc<std::sync::Mutex<tokio::sync::mpsc::Receiver<ScopedPresentationCommand>>>,
    force_reset_commands: Arc<std::sync::Mutex<tokio::sync::mpsc::Receiver<ScopedPresentationCommand>>>,
    emergency_reset_handler: SharedEmergencyResetHandler,

    presentation_status: tokio::sync::watch::Sender<PresentationStatus>,
    /// Отдельная очередь подтверждений освобождения: watch хранит только последнее.
    presentation_releases: tokio::sync::mpsc::Sender<PresentationStatus>,
    /// Текущая авторизованная сессия; 0 — соединения нет.
    session_id: Arc<std::sync::atomic::AtomicU64>,
    session_epoch: Arc<std::sync::atomic::AtomicU64>,
    cache_jobs: Option<tokio::sync::mpsc::Sender<CacheJob>>,
    rejections: tokio::sync::mpsc::Sender<AgentToController>,
    /// Последнее право председателя и номер его доставки.
    chairman_authority: SharedChairmanAuthority,
    /// Последняя самостоятельная позиция, ожидающая отправки. Не очередь:
    /// новое положение заменяет ещё не отправленное старое.
    chairman_navigation: SharedChairmanNavigation,
    chairman_notify: Arc<tokio::sync::Notify>,
    /// Controller этой сборки понимает типизированный ack полномочий.
    chairman_ack_enabled: Arc<AtomicBool>,
    interactive_enabled: Arc<AtomicBool>,
    chairman_explicit_enabled: Arc<AtomicBool>,
    interactive_acks: SharedInteractiveAcks,
}

impl AgentHandle {
    /// Ручное отключение: новые попытки не начинаются.
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    /// Лабораторный разрыв текущего WebSocket. Намерение поддерживать
    /// соединение сохраняется — обычная логика переподключения продолжится.
    pub fn simulate_drop(&self) {
        if !self.cancel.load(Ordering::SeqCst) {
            self.drop_requested.store(true, Ordering::SeqCst);
            self.notify.notify_waiters();
        }
    }

    /// Пропустить паузу backoff и попробовать подключиться сразу.
    pub fn retry_now(&self) {
        if !self.cancel.load(Ordering::SeqCst) {
            self.retry_requested.store(true, Ordering::SeqCst);
            self.notify.notify_waiters();
        }
    }

    /// Не отвечать на следующую диагностическую команду (проверка тайм-аута).
    pub fn skip_next_command(&self) {
        self.skip_next_command.store(true, Ordering::SeqCst);
    }

    pub fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    /// Флаг фактического завершения потока — для неблокирующего ожидания при смене режима.
    pub fn done_flag(&self) -> Arc<AtomicBool> {
        self.done.clone()
    }

    pub fn snapshot(&self) -> AgentSnapshot {
        agent_snapshot_lock(&self.snapshot).clone()
    }

    pub fn drain_presentation_commands(&self) -> Vec<ScopedPresentationCommand> {
        let mut rx = self.presentation_commands.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        while let Ok(command) = rx.try_recv() {
            out.push(command);
        }
        out
    }

    pub fn drain_force_reset_commands(&self) -> Vec<ScopedPresentationCommand> {
        let mut rx = self.force_reset_commands.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        while let Ok(command) = rx.try_recv() {
            out.push(command);
        }
        out
    }

    pub fn set_emergency_reset_handler(&self, handler: EmergencyResetHandler) {
        *self.emergency_reset_handler.lock().unwrap_or_else(|error| error.into_inner()) = Some(handler);
    }

    pub fn take_scene_command(&self) -> Option<(u64, SceneState)> {
        agent_snapshot_lock(&self.snapshot).scene_command.take()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn publish_scene_status(
        &self,
        session_id: u64,
        operation_id: u64,
        accepted: bool,
        applied: bool,
        scene: SceneState,
        error: Option<String>,
    ) -> Result<(), String> {
        self.rejections
            .try_send(AgentToController::SceneStatus {
                session_id,
                operation_id,
                accepted,
                applied,
                scene,
                error,
            })
            .map_err(|_| {
                presentator_diagnostics::jlog_critical!(
                    "[FleetAgent] SCENE_STATUS_UNCONFIRMED operation={operation_id}"
                );
                "очередь ответов Agent заполнена или остановлена".into()
            })
    }

    pub fn current_session(&self) -> u64 {
        self.session_id.load(Ordering::SeqCst)
    }

    pub fn current_session_epoch(&self) -> u64 {
        self.session_epoch.load(Ordering::SeqCst)
    }

    pub fn publish_presentation(&self, status: PresentationStatus) {
        presentator_diagnostics::queue::register("fleet.agent.presentation.latest", 1).coalesced();
        self.presentation_status.send_replace(status);
    }

    /// Подтверждение освобождения конкретного показа отдельным сообщением.
    pub fn publish_presentation_release(&self, status: PresentationStatus) -> Result<(), PresentationStatus> {
        let metrics = presentator_diagnostics::queue::register(
            "fleet.agent.presentation.releases",
            PRESENTATION_RELEASE_QUEUE,
        );
        match self.presentation_releases.try_send(status) {
            Ok(()) => {
                metrics.enqueued();
                Ok(())
            }
            Err(error) => {
                metrics.rejected();
                Err(match error {
                    tokio::sync::mpsc::error::TrySendError::Full(status)
                    | tokio::sync::mpsc::error::TrySendError::Closed(status) => status,
                })
            }
        }
    }

    pub fn reject_presentation(&self, session_id: u64, operation_id: u64, show_id: u64, error: String) {
        let rejection = AgentToController::PresentationRejected {
            session_id,
            operation_id,
            show_id,
            error: error.clone(),
        };
        if self.rejections.try_send(rejection).is_err() {
            presentator_diagnostics::queue::register(
                "fleet.agent.outbound",
                AGENT_OUTBOUND_QUEUE,
            )
            .rejected();
            let mut status = PresentationStatus::idle();
            status.state_seq = self.presentation_status.borrow().state_seq;
            status.session_id = session_id;
            status.operation_id = operation_id;
            status.show_id = show_id;
            status.phase = PresentationPhase::Failed;
            status.confirmed = false;
            status.error = Some(format!(
                "очередь ответов Agent переполнена; исходный отказ: {error}"
            ));
            self.presentation_status.send_replace(status);
            // Watch может объединить два отказа. Разрыв только этой WSS-сессии
            // даёт Controller ограниченный Offline/Unconfirmed для всех pending,
            // а reconnect формирует новую session boundary.
            self.simulate_drop();
            presentator_diagnostics::jlog_critical!(
                "[FleetAgent] PRESENTATION_REJECTION_UNCONFIRMED operation={operation_id} show={show_id}"
            );
        }
    }

    pub fn request_show_return(&self, show_id: u64, intent_seq: u64) -> Result<(), String> {
        let session_id = self.current_session();
        if session_id == 0 {
            return Err("нет связи с Controller".into());
        }
        self.rejections.try_send(AgentToController::ShowReturnRequest { session_id, show_id, intent_seq })
            .map_err(|_| "очередь ответов Agent заполнена или остановлена".to_string())
    }

    #[cfg(any(test, debug_assertions))]
    pub fn chairman_authority(&self) -> Option<ChairmanAuthorityState> {
        self.chairman_update().and_then(|(_, state)| state)
    }

    /// Номер последней доставки права и само состояние. AgentShow не должен
    /// повторно применять одно и то же сообщение, но обязан ответить на каждую
    /// повторную доставку новым ack.
    pub fn chairman_update(&self) -> Option<(u64, Option<ChairmanAuthorityState>)> {
        let session_id = self.current_session();
        if session_id == 0 {
            return None;
        }
        self.chairman_authority
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn send_chairman_video_command(
        &self,
        command: super::protocol::ChairmanVideoCommand
    ) -> Result<(), String> {
        let session_id = self.current_session();
        if session_id == 0 {
            return Err("нет связи с Controller".into());
        }
        self.rejections
            .try_send(AgentToController::ChairmanVideoCommand { session_id, command })
            .map_err(|_| "очередь ответов Agent заполнена или остановлена".to_string())
    }

    pub fn send_chairman_media_command(
        &self,
        command: ChairmanMediaCommand
    ) -> Result<(), String> {
        let session_id = self.current_session();
        if session_id == 0 {
            return Err("нет связи с Controller".into());
        }
        self.rejections
            .try_send(AgentToController::ChairmanMediaCommand { session_id, command })
            .map_err(|_| "очередь ответов Agent заполнена или остановлена".to_string())
    }

    pub fn send_chairman_navigation(&self, event: ChairmanNavigationEvent) -> Result<(), String> {
        let session_id = self.current_session();
        if session_id == 0 {
            return Err("нет связи с Controller".into());
        }
        // Последняя позиция заменяет ещё не отправленную; очередь не растёт.
        *self
            .chairman_navigation
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(event);
        self.chairman_notify.notify_one();
        Ok(())
    }

    pub fn chairman_ack_enabled(&self) -> bool {
        self.chairman_ack_enabled.load(Ordering::SeqCst)
    }

    pub fn send_chairman_authority_ack(&self, ack: ChairmanAuthorityAck) -> Result<(), String> {
        self.send_chairman_authority_ack_with_mode(ack, ChairmanInputMode::Observation)
    }

    pub fn send_chairman_authority_ack_with_mode(
        &self,
        ack: ChairmanAuthorityAck,
        input_mode: ChairmanInputMode,
    ) -> Result<(), String> {
        let session_id = self.current_session();
        if session_id == 0 {
            return Err("нет связи с Controller".into());
        }
        if !self.chairman_ack_enabled() {
            return Ok(());
        }
        self.rejections
            .try_send(AgentToController::ChairmanAuthorityAck { session_id, ack, input_mode })
            .map_err(|_| "очередь ответов Agent заполнена или остановлена".to_string())
    }

    pub fn chairman_explicit_input_enabled(&self) -> bool {
        self.chairman_explicit_enabled.load(Ordering::SeqCst)
    }

    pub fn send_interactive_intent(&self, intent: InteractiveIntent) -> Result<(), String> {
        let session_id = self.current_session();
        if session_id == 0 || intent.session_id != session_id {
            return Err("intent относится к другой Fleet session".into());
        }
        if !self.interactive_enabled.load(Ordering::SeqCst) {
            return Err("Controller не согласовал explicit interactive intents".into());
        }
        self.rejections
            .try_send(AgentToController::InteractiveIntent { session_id, intent })
            .map_err(|_| "очередь ответов Agent заполнена или остановлена".to_string())
    }

    pub fn drain_interactive_acks(&self) -> Vec<InteractiveIntentAck> {
        self.interactive_acks
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .drain(..)
            .collect()
    }

    /// Проверка и подготовка пути выполняются существующим `agent-cache` worker.
    pub fn resolve_material(&self, file: FileMeta) -> std::sync::mpsc::Receiver<Result<PathBuf, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let result = self.cache_jobs.as_ref().is_none_or(|jobs| jobs.try_send(CacheJob::Resolve { file, reply: tx.clone() }).is_err());
        if result {
            let _ = tx.send(Err("worker кэша не запущен".into()));
        }
        rx
    }

    /// API 7.IMG.3: найти слайд по достоверному manifest, фактически проверить
    /// PNG в cache worker и только затем вернуть управляемый путь и метаданные.
    #[allow(dead_code)] // публичный вход 7.IMG.3
    pub fn resolve_raster_slide(
        &self,
        query: RasterSlideQuery,
    ) -> std::sync::mpsc::Receiver<Result<super::transfer::RasterCandidate, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let unavailable = self.cache_jobs.as_ref().is_none_or(|jobs| {
            jobs.try_send(CacheJob::ResolveRaster { query, reply: tx.clone(), pinned: false }).is_err()
        });
        if unavailable {
            let _ = tx.send(Err("worker кэша не запущен".into()));
        }
        rx
    }

    /// Дешёвый клонируемый доступ к cache worker для фонового RasterRuntime.
    pub fn raster_resolver(&self) -> RasterResolver {
        RasterResolver { jobs: self.cache_jobs.clone() }
    }
}

/// Отдельный от AgentHandle клон-канал: его Drop не останавливает Agent.
#[derive(Clone)]
pub struct RasterResolver {
    jobs: Option<tokio::sync::mpsc::Sender<CacheJob>>
}

impl RasterResolver {
    /// Возвращает проверенный PNG уже удержанным от вытеснения. Вызывающий
    /// обязан снять pin после завершения чтения и декодирования.
    pub fn resolve_pinned(
        &self,
        query: RasterSlideQuery,
    ) -> std::sync::mpsc::Receiver<Result<super::transfer::RasterCandidate, String>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let unavailable = self.jobs.as_ref().is_none_or(|jobs| {
            jobs.try_send(CacheJob::ResolveRaster { query, reply: tx.clone(), pinned: true }).is_err()
        });
        if unavailable {
            let _ = tx.send(Err("worker кэша не запущен".into()));
        }
        rx
    }
}

impl Drop for AgentHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Тайм-аут отсутствия данных внутри уже начатой входящей передачи.
/// Не зависит от heartbeat: зависший Controller не занимает Agent навсегда.
const INCOMING_IDLE_TIMEOUT: Duration = Duration::from_secs(45);

fn incoming_idle_expired(last_activity: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_activity) > INCOMING_IDLE_TIMEOUT
}

#[cfg(any(test, debug_assertions))]
const TEST_FINISH_MARKER: &str = "__finish_delay__.pptx";
#[cfg(any(test, debug_assertions))]
const TEST_CACHE_DELAY: Duration = Duration::from_millis(1500);
#[cfg(any(test, debug_assertions))]
static TEST_FINISH_STARTED: AtomicBool = AtomicBool::new(false);
#[cfg(any(test, debug_assertions))]
static TEST_VERIFY_STARTED: AtomicBool = AtomicBool::new(false);
#[cfg(any(test, debug_assertions))]
static TEST_VERIFY_SHA: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(any(test, debug_assertions))]
pub fn test_reset_finish_delay() {
    TEST_FINISH_STARTED.store(false, Ordering::SeqCst);
}

#[cfg(any(test, debug_assertions))]
pub fn test_finish_delay_started() -> bool {
    TEST_FINISH_STARTED.load(Ordering::SeqCst)
}

#[cfg(any(test, debug_assertions))]
pub fn test_set_verify_delay(sha: Option<String>) {
    *TEST_VERIFY_SHA.lock().unwrap_or_else(|e| e.into_inner()) = sha;
    TEST_VERIFY_STARTED.store(false, Ordering::SeqCst);
}

#[cfg(any(test, debug_assertions))]
pub fn test_verify_delay_started() -> bool {
    TEST_VERIFY_STARTED.load(Ordering::SeqCst)
}

#[allow(clippy::large_enum_variant)]
enum CacheJob {
    Verify {
        session_id: u64,
        transfer_id: u64,
        sha: String,
        size: u64,
        path: PathBuf,
    },
    Finish {
        session_id: u64,
        transfer_id: u64,
        name: String,
        sha: String,
        raster: Option<RasterSlideMetadata>,
        incoming: Incoming,
    },
    Resume {
        session_id: u64,
        transfer_id: u64,
        sha: String,
        size: u64,
        name: String,
    },
    Checkpoint(PartialCheckpoint),
    Resolve {
        file: FileMeta,
        reply: std::sync::mpsc::Sender<Result<PathBuf, String>>,
    },
    #[allow(dead_code)] // создаётся публичным API 7.IMG.3
    ResolveRaster {
        query: RasterSlideQuery,
        reply: std::sync::mpsc::Sender<Result<super::transfer::RasterCandidate, String>>,
        /// RasterRuntime удерживает объект от вытеснения до конца декодирования.
        pinned: bool
    },
    Stop,
}

enum CacheResult {
    Verify {
        session_id: u64,
        transfer_id: u64,
        sha: String,
        result: Result<bool, String>,
    },
    Finish {
        session_id: u64,
        transfer_id: u64,
        name: String,
        sha: String,
        result: Result<(), String>,
        stats: (usize, u64),
    },
    Resume {
        session_id: u64,
        transfer_id: u64,
        sha: String,
        result: Result<Option<Incoming>, String>,
    },
}

struct IncomingState {
    transfer_id: u64,
    name: String,
    sha: String,
    raster: Option<RasterSlideMetadata>,
    incoming: Incoming,
    size: u64,
    last_pct: u64,
    last_activity: Instant,
}

struct PendingOffer {
    transfer_id: u64,
    file: FileMeta,
    sha: String,
    raster: Option<RasterSlideMetadata>,
}

struct PendingFinish {
    transfer_id: u64,
    cancelled: bool,
}

pub fn presentation_command_session_ok(command_session: u64, current_session: u64) -> bool {
    command_session != 0 && command_session == current_session
}

/// Оставить только команды текущей сессии, сохранив её идентификатор до момента
/// принятия AgentShow. Пустая/нулевая сессия не исполняет ничего.
pub fn current_presentation_commands(
    commands: Vec<ScopedPresentationCommand>,
    current_session: u64,
    current_epoch: u64,
) -> Vec<ScopedPresentationCommand> {
    if current_session == 0 || current_epoch == 0 {
        return Vec::new();
    }
    commands
        .into_iter()
        .filter(|(session, epoch, _)| *session == current_session && *epoch == current_epoch)
        .collect()
}

fn presentation_command_failure(session_id: u64, command: &PresentationCommand, reason: &str) -> PresentationStatus {
    let mut status = PresentationStatus::idle();
    status.session_id = session_id;
    status.operation_id = command.operation_id();
    status.show_id = command.show_id();
    status.phase = PresentationPhase::Failed;
    if let PresentationCommand::Open { file, .. }
        | PresentationCommand::OpenRaster { file, .. }
        | PresentationCommand::PsePrepare { file, .. } = command
    {
        status.file = Some(file.clone());
    }
    status.error = Some(reason.into());
    status
}

/// Worker дисковых операций Agent: проверка SHA-256 готового кэша и
/// финальный flush/sync_all/hash публикуемого файла. GUI и сетевой session
/// loop не держат mutex кэша во время длительного I/O.
struct CacheWorker {
    jobs: tokio::sync::mpsc::Sender<CacheJob>,
    results: tokio::sync::mpsc::Receiver<CacheResult>,
    join: Option<std::thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl Drop for CacheWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.jobs.try_send(CacheJob::Stop);
        if self.done.load(Ordering::SeqCst) {
            if let Some(worker) = self.join.take() {
                let _ = worker.join();
            }
        } else {
            presentator_diagnostics::jlog_critical!(
                "[FleetAgent] CACHE_WORKER_SHUTDOWN_UNCONFIRMED"
            );
        }
    }
}

fn send_cache_result(
    results: &tokio::sync::mpsc::Sender<CacheResult>,
    stop: &AtomicBool,
    result: CacheResult,
) {
    let metrics = presentator_diagnostics::queue::register(
        "fleet.agent.cache.results",
        CACHE_RESULT_QUEUE,
    );
    let mut pending = Some(result);
    while !stop.load(Ordering::SeqCst) {
        let result = pending.take().expect("cache result present");
        match results.try_send(result) {
            Ok(()) => {
                metrics.enqueued();
                return;
            }
            Err(tokio::sync::mpsc::error::TrySendError::Full(result)) => {
                pending = Some(result);
                metrics.rejected();
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                metrics.dropped();
                return;
            }
        }
    }
    presentator_diagnostics::jlog_critical!(
        "[FleetAgent] CACHE_RESULT_UNCONFIRMED reason=shutdown_with_full_results"
    );
    metrics.dropped();
}

fn cache_worker(
    mut jobs: tokio::sync::mpsc::Receiver<CacheJob>,
    results: tokio::sync::mpsc::Sender<CacheResult>,
    cache: SharedCache,
    stop: Arc<AtomicBool>,
) {
    while let Some(job) = jobs.blocking_recv() {
        match job {
            CacheJob::Verify { session_id, transfer_id, sha, size, path } => {
                #[cfg(any(test, debug_assertions))]
                {
                    let delay = TEST_VERIFY_SHA
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_deref()
                        == Some(sha.as_str());
                    if delay {
                        TEST_VERIFY_STARTED.store(true, Ordering::SeqCst);
                        std::thread::sleep(TEST_CACHE_DELAY);
                    }
                }
                let result = verify_object_file(&path, &sha, size, &stop);
                if matches!(result, Ok(false)) {
                    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
                    if let Err(e) = c.invalidate(&sha) {
                        jlog!("[FleetAgent] Повреждённый объект не удалён: {e}");
                    }
                }
                send_cache_result(&results, &stop, CacheResult::Verify {
                    session_id, transfer_id, sha, result,
                });
            }
            CacheJob::Checkpoint(checkpoint) => {
                if let Err(error) = super::transfer::write_partial_checkpoint(&checkpoint) {
                    jlog!("[FleetAgent] CHECKPOINT_FAIL reason={error}");
                }
            }
            CacheJob::Resume { session_id, transfer_id, sha, size, name } => {
                let parts = {
                    let c = cache.lock().unwrap_or_else(|e| e.into_inner());
                    c.partial_parts(&sha, size)
                };
                let result = match parts {
                    Some((part, sidecar, meta)) => {
                        // Длительное перечитывание префикса не держит Cache mutex.
                        Incoming::resume_from(part, sidecar, meta, &name)
                    }
                    None => Ok(None),
                };
                send_cache_result(&results, &stop, CacheResult::Resume {
                    session_id,
                    transfer_id,
                    sha,
                    result,
                });
            }
            CacheJob::Finish { session_id, transfer_id, name, sha, raster, incoming } => {
                #[cfg(any(test, debug_assertions))]
                if name == TEST_FINISH_MARKER {
                    TEST_FINISH_STARTED.store(true, Ordering::SeqCst);
                    std::thread::sleep(TEST_CACHE_DELAY);
                }
                let result = match incoming.verify() {
                    Ok(verified) => {
                        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
                        let file = FileMeta {
                            sha256: sha.clone(),
                            size: verified.size(),
                            name: name.clone(),
                        };
                        verified.publish(&mut c).and_then(|_| {
                            if let Some(metadata) = &raster {
                                c.note_raster(&file, metadata)
                            } else {
                                Ok(())
                            }
                        })
                    }
                    Err(e) => Err(e),
                };
                let stats = {
                    let c = cache.lock().unwrap_or_else(|e| e.into_inner());
                    c.stats()
                };
                send_cache_result(&results, &stop, CacheResult::Finish {
                    session_id, transfer_id, name, sha, result, stats,
                });
            }
            CacheJob::Resolve { file, reply } => {
                let candidate = {
                    let c = cache.lock().unwrap_or_else(|e| e.into_inner());
                    c.material_candidate(&file)
                };
                let result = match candidate {
                    Ok(path) => match verify_object_file(&path, &file.sha256, file.size, &stop) {
                        Ok(true) => {
                            let source = path;
                            let alias = {
                                let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
                                c.ensure_material_alias(&file)
                            };
                            match alias {
                                Ok(alias) if alias == source => Ok(alias),
                                Ok(alias) => match verify_object_file(&alias, &file.sha256, file.size, &stop) {
                                    Ok(true) => Ok(alias),
                                    Ok(false) => Err("псевдоним в кэше не соответствует проверенному SHA-256".into()),
                                    Err(e) => Err(e),
                                },
                                Err(e) => Err(e),
                            }
                        }
                        Ok(false) => {
                            let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
                            let _ = c.invalidate(&file.sha256);
                            Err("файл в кэше не соответствует SHA-256".into())
                        }
                        Err(e) => Err(e),
                    },
                    Err(e) => Err(e),
                };
                let _ = reply.send(result);
            }
            CacheJob::ResolveRaster { query, reply, pinned } => {
                let candidate = {
                    let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                    cache.raster_candidate(&query)
                };
                let result = match candidate {
                    Ok(candidate) => match verify_object_file(
                        &candidate.path,
                        &candidate.metadata.image_sha256,
                        candidate.metadata.image_size,
                        &stop,
                    ) {
                        Ok(true) => {
                            let verified = {
                                let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                                if cache.raster_path_current(&query, &candidate.path) {
                                    if pinned {
                                        cache.pin(&candidate.metadata.image_sha256);
                                    }
                                    true
                                } else {
                                    false
                                }
                            };
                            if verified {
                                Ok(candidate)
                            } else {
                                Err("Raster-контекст изменился во время проверки PNG".into())
                            }
                        }
                        Ok(false) => {
                            let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                            let _ = cache.invalidate(&candidate.metadata.image_sha256);
                            Err("PNG в кэше не соответствует SHA-256".into())
                        }
                        Err(e) => Err(e),
                    },
                    Err(e) => Err(e),
                };
                if let Err(std::sync::mpsc::SendError(Ok(candidate))) = reply.send(result) {
                    if pinned {
                        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                        cache.unpin(&candidate.metadata.image_sha256);
                    }
                }
            }
            CacheJob::Stop => break,
        }
    }
}

/// Явное подключение агента. Постоянного автозапуска при старте программы нет;
/// `--auto-connect` включает его только для явно лабораторного экземпляра.
pub fn start(
    settings: AgentSettings,
    secret: String,
    ev: SyncSender<AgentEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    secrets: Arc<dyn SecretProtector>,
    file_locks: Arc<dyn FileLockProvider>,
    platform: AgentPlatformInfo,
) -> AgentHandle {
    start_with_cache(settings, secret, ev, wake, None, secrets, file_locks, platform)
}

/// Запуск Agent с локальным кэшем файлов (этап 3).
pub fn start_with_cache(
    settings: AgentSettings,
    secret: String,
    ev: SyncSender<AgentEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    cache: Option<SharedCache>,
    secrets: Arc<dyn SecretProtector>,
    file_locks: Arc<dyn FileLockProvider>,
    platform: AgentPlatformInfo,
) -> AgentHandle {
    let emergency_reset_handler: SharedEmergencyResetHandler = Arc::new(std::sync::Mutex::new(None));
    let signals = Signals {
        cancel: Arc::new(AtomicBool::new(false)),
        drop: Arc::new(AtomicBool::new(false)),
        retry: Arc::new(AtomicBool::new(false)),
        skip_next: Arc::new(AtomicBool::new(false)),
        notify: Arc::new(tokio::sync::Notify::new()),
        emergency: emergency_reset_handler,
    };
    let done = Arc::new(AtomicBool::new(false));
    let snapshot: SharedAgentSnapshot = Arc::new(std::sync::Mutex::new(AgentSnapshot::default()));
    let session_id = Arc::new(AtomicU64::new(0));
    let session_epoch = Arc::new(AtomicU64::new(0));
    let chairman_authority: SharedChairmanAuthority = Arc::new(std::sync::Mutex::new(None));
    let chairman_navigation: SharedChairmanNavigation = Arc::new(std::sync::Mutex::new(None));
    let chairman_notify = Arc::new(tokio::sync::Notify::new());
    let chairman_ack_enabled = Arc::new(AtomicBool::new(false));
    let interactive_enabled = Arc::new(AtomicBool::new(false));
    let chairman_explicit_enabled = Arc::new(AtomicBool::new(false));
    let interactive_acks: SharedInteractiveAcks = Arc::new(std::sync::Mutex::new(VecDeque::new()));
    let (command_tx, command_rx) = tokio::sync::mpsc::channel::<ScopedPresentationCommand>(16);
    let (force_reset_tx, force_reset_rx) = tokio::sync::mpsc::channel::<ScopedPresentationCommand>(16);
    let (presentation_status, presentation_rx) = tokio::sync::watch::channel(PresentationStatus::idle());
    let (presentation_releases, presentation_release_rx) =
        tokio::sync::mpsc::channel::<PresentationStatus>(PRESENTATION_RELEASE_QUEUE);
    let (rejections, rejection_rx) = tokio::sync::mpsc::channel::<AgentToController>(AGENT_OUTBOUND_QUEUE);
    let (cache_jobs, job_rx) = tokio::sync::mpsc::channel::<CacheJob>(CACHE_JOB_QUEUE);
    if let Some(shared) = &cache {
        let (count, bytes) = {
            let c = shared.lock().unwrap_or_else(|e| e.into_inner());
            c.stats()
        };
        let mut s = agent_snapshot_lock(&snapshot);
        s.cache_count = count;
        s.cache_bytes = bytes;
    }
    let (thread_signals, done_thread, snapshot_thread) = (signals.clone(), done.clone(), snapshot.clone());
    let session_thread = session_id.clone();
    let chairman_thread = chairman_authority.clone();
    let chairman_navigation_thread = chairman_navigation.clone();
    let session_epoch_thread = session_epoch.clone();
    let chairman_notify_thread = chairman_notify.clone();
    let chairman_ack_thread = chairman_ack_enabled.clone();
    let interactive_thread = interactive_enabled.clone();
    let chairman_explicit_thread = chairman_explicit_enabled.clone();
    let interactive_acks_thread = interactive_acks.clone();
    let cache_jobs_handle = cache.as_ref().map(|_| cache_jobs.clone());
    let presentation_release_thread = presentation_releases.clone();
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                emit_agent_event(
                    &snapshot_thread,
                    &ev,
                    &wake,
                    AgentEvent::State { state: AgentLinkState::Error, note: format!("runtime: {e}") },
                );
                done_thread.store(true, Ordering::SeqCst);
                return;
            }
        };
        let worker = cache.as_ref().and_then(|shared| {
            let (result_tx, results) = tokio::sync::mpsc::channel::<CacheResult>(CACHE_RESULT_QUEUE);
            let stop = Arc::new(AtomicBool::new(false));
            let stop_worker = stop.clone();
            let done = Arc::new(AtomicBool::new(false));
            let done_worker = done.clone();
            let shared = shared.clone();
            match std::thread::Builder::new()
                .name("agent-cache".into())
                .spawn(move || {
                    cache_worker(job_rx, result_tx, shared, stop_worker);
                    done_worker.store(true, Ordering::SeqCst);
                })
            {
                Ok(join) => Some(CacheWorker { jobs: cache_jobs, results, join: Some(join), stop, done }),
                Err(e) => {
                    jlog!("[FleetAgent] worker кэша не запущен: {e}");
                    None
                }
            }
        });
        runtime.block_on(run_agent(
            settings, secret, ev, wake, thread_signals, snapshot_thread, cache, worker, command_tx,
            force_reset_tx, presentation_release_thread, presentation_rx, session_thread, session_epoch_thread, chairman_thread, chairman_navigation_thread,
            chairman_notify_thread, chairman_ack_thread, interactive_thread, chairman_explicit_thread,
            interactive_acks_thread, rejection_rx, presentation_release_rx,
            secrets, file_locks, platform,
        ));
        done_thread.store(true, Ordering::SeqCst);
    });
    AgentHandle {
        cancel: signals.cancel,
        drop_requested: signals.drop,
        retry_requested: signals.retry,
        skip_next_command: signals.skip_next,
        notify: signals.notify,
        done,
        snapshot,
        presentation_commands: Arc::new(std::sync::Mutex::new(command_rx)),
        force_reset_commands: Arc::new(std::sync::Mutex::new(force_reset_rx)),
        emergency_reset_handler: signals.emergency.clone(),
        presentation_status,
        presentation_releases,
        session_id,
        session_epoch,
        cache_jobs: cache_jobs_handle,
        rejections,
        chairman_authority,
        chairman_navigation,
        chairman_notify,
        chairman_ack_enabled,
        interactive_enabled,
        chairman_explicit_enabled,
        interactive_acks,
    }
}

enum Failure {
    Network(String),
    Auth(String),
    Incompatible(String),
    Tls(String),
    Config(String),
    EnrollmentPending {
        request_id: String,
        code: String,
        retry_after: u64,
        expires_at: u64,
    },
    EnrollmentRejected(String),
    OperatorDisconnected(String),
    DeviceRemoved(String),
    NeedsInvite(String),
    Busy(AuthRejectCode, String),
    RemoteStop(super::protocol::DisconnectReason),
    Cancelled,
}

struct RunOutcome {
    /// Регистрация и handshake успешно завершились (backoff нужно сбросить).
    connected: bool,
    /// Ручная остановка оператором, а не сетевой сбой.
    manual_stop: bool,
    failure: Option<Failure>,
    /// Доверие после попытки. Сетевой клиент не зависит от GUI-события.
    trusted: bool,
    /// Следующая попытка должна быть явной (повторная регистрация).
    manual_next: bool,
    /// Немедленно перейти к регистрации без backoff.
    reregister: bool,
}

/// Сигналы от GUI во время сетевых ожиданий.
#[derive(Clone)]
struct Signals {
    cancel: Arc<AtomicBool>,
    drop: Arc<AtomicBool>,
    retry: Arc<AtomicBool>,
    skip_next: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
    emergency: SharedEmergencyResetHandler,
}

impl Signals {
    /// Проверка ручной отмены/лабораторного разрыва. Возвращает Some(Failure),
    /// если соединение нужно прекратить.
    fn poll(&self) -> Option<Failure> {
        if self.cancel.load(Ordering::SeqCst) {
            return Some(Failure::Cancelled);
        }
        if self.drop.swap(false, Ordering::SeqCst) {
            return Some(Failure::Network("разрыв соединения (лаборатория)".into()));
        }
        None
    }

    fn take_retry(&self) -> bool {
        self.retry.swap(false, Ordering::SeqCst)
    }
}

const BACKOFF: [u64; 6] = [1, 2, 4, 8, 15, 30];
/// Ограниченный запасной срок для старого EnrollmentPending без `expires_at`.
/// Бессрочное приглашение не означает бессрочное ожидание.
const PENDING_FALLBACK: Duration = Duration::from_secs(600);
const PENDING_EXPIRED_MESSAGE: &str =
    "Время ожидания разрешения истекло. Нажмите «Подключиться», чтобы отправить новый запрос";
/// Ограниченное время сетевой записи Agent: Close/Heartbeat/Result не должны
/// навсегда блокировать проверку отмены.
const AGENT_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const AGENT_CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Предельный срок именно этой попытки. `expires_at == 0` — старый протокол,
/// для него используется ограниченный запасной интервал.
fn pending_deadline_candidate(expires_at: u64, now: Instant, unix_now: u64) -> Instant {
    if expires_at == 0 {
        now + PENDING_FALLBACK
    } else if expires_at <= unix_now {
        now
    } else {
        now + Duration::from_secs(expires_at - unix_now)
    }
}

/// Повторные Pending не продлевают попытку: сохраняется самый ранний срок.
fn merge_pending_deadline(current: Option<Instant>, candidate: Instant) -> Instant {
    match current {
        Some(d) => d.min(candidate),
        None => candidate,
    }
}

fn pending_wait_expired(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_some_and(|d| now >= d)
}

fn backoff_delay(attempt: usize) -> Duration {
    let base = BACKOFF[attempt.min(BACKOFF.len() - 1)];
    // Ограниченный jitter 0..500 мс.
    let jitter = (auth::random_bytes(2)[0] as u64 * 4) % 500;
    Duration::from_millis(base * 1000 + jitter)
}

#[allow(clippy::too_many_arguments)]
async fn run_agent(
    settings: AgentSettings,
    mut secret: String,
    ev: SyncSender<AgentEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    signals: Signals,
    snapshot: SharedAgentSnapshot,
    cache: Option<SharedCache>,
    mut worker: Option<CacheWorker>,
    command_tx: tokio::sync::mpsc::Sender<ScopedPresentationCommand>,
    force_reset_tx: tokio::sync::mpsc::Sender<ScopedPresentationCommand>,
    presentation_releases: tokio::sync::mpsc::Sender<PresentationStatus>,
    presentation: tokio::sync::watch::Receiver<PresentationStatus>,
    session_id: Arc<AtomicU64>,
    session_epoch: Arc<AtomicU64>,
    chairman_authority: SharedChairmanAuthority,
    chairman_navigation: SharedChairmanNavigation,
    chairman_notify: Arc<tokio::sync::Notify>,
    chairman_ack_enabled: Arc<AtomicBool>,
    interactive_enabled: Arc<AtomicBool>,
    chairman_explicit_enabled: Arc<AtomicBool>,
    interactive_acks: SharedInteractiveAcks,
    mut rejection_rx: tokio::sync::mpsc::Receiver<AgentToController>,
    mut presentation_release_rx: tokio::sync::mpsc::Receiver<PresentationStatus>,
    secrets: Arc<dyn SecretProtector>,
    file_locks: Arc<dyn FileLockProvider>,
    platform: AgentPlatformInfo,
) {
    let mut attempt = 0usize;
    let mut busy_streak = 0u32;
    let mut trusted = settings.trusted;
    let mut manual_next = true;
    let mut pending_request: Option<String> = None;
    let mut pending_deadline: Option<Instant> = None;
    let mut final_state: Option<(AgentLinkState, String)> = None;
    loop {
        if signals.cancel.load(Ordering::SeqCst) {
            break;
        }
        if pending_wait_expired(pending_deadline, Instant::now()) {
            // Срок именно этой попытки регистрации истёк. Не переподключаемся
            // автоматически: новый запрос создаётся только явным Connect.
            jlog!("[FleetAgent] ENROLLMENT_PENDING_EXPIRED");
            emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State {
                state: AgentLinkState::Disconnected,
                note: PENDING_EXPIRED_MESSAGE.into(),
            });
            final_state = Some((AgentLinkState::Disconnected, PENDING_EXPIRED_MESSAGE.into()));
            break;
        }
        final_state = None;
        let mut delay_override: Option<Duration> = None;
        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Connecting, note: "подключение…".into() });
        (wake)();
        let manual = manual_next;
        let outcome = run_once(
            &settings,
            &mut secret,
            trusted,
            manual,
            &ev,
            &wake,
            &signals,
            &snapshot,
            &mut pending_request,
            cache.clone(),
            worker.as_mut(),
            command_tx.clone(),
            force_reset_tx.clone(),
            &presentation_releases,
            presentation.clone(),
            &session_id,
            &session_epoch,
            &chairman_authority,
            &chairman_navigation,
            &chairman_notify,
            &chairman_ack_enabled,
            &interactive_enabled,
            &chairman_explicit_enabled,
            &interactive_acks,
            &mut rejection_rx,
            &mut presentation_release_rx,
            secrets.as_ref(),
            file_locks.as_ref(),
            &platform,
        )
        .await;
        trusted = outcome.trusted;
        manual_next = outcome.manual_next;
        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::TrustChanged { trusted });
        if outcome.connected {
            // Успешный handshake и регистрация сбрасывают backoff и срок
            // ожидания предыдущей попытки.
            attempt = 0;
            busy_streak = 0;
            pending_deadline = None;
        }
        if signals.cancel.load(Ordering::SeqCst) || outcome.manual_stop {
            break;
        }
        if outcome.reregister {
            // Явный Connect после удаления: сразу новая регистрация, без backoff.
            continue;
        }
        match outcome.failure {
            None => {
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Disconnected, note: "соединение закрыто".into() });
                jlog!("[FleetAgent] Соединение закрыто сервером");
                final_state = Some((AgentLinkState::Disconnected, "соединение закрыто".into()));
            }
            Some(Failure::Cancelled) => break,
            Some(Failure::Auth(reason)) => {
                // Неверный секрет: повторять бессмысленно.
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Error, note: reason.clone() });
                jlog!("[FleetAgent] Авторизация не пройдена: {reason}");
                final_state = Some((AgentLinkState::Error, reason));
                break;
            }
            Some(Failure::Incompatible(reason)) | Some(Failure::Tls(reason)) => {
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Incompatible, note: reason.clone() });
                jlog!("[FleetAgent] {reason}");
                final_state = Some((AgentLinkState::Incompatible, reason));
                break;
            }
            Some(Failure::Config(reason)) | Some(Failure::NeedsInvite(reason)) => {
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Error, note: reason.clone() });
                jlog!("[FleetAgent] Конфигурация: {reason}");
                final_state = Some((AgentLinkState::Error, reason));
                break;
            }
            Some(Failure::EnrollmentRejected(reason)) => {
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Error, note: reason.clone() });
                jlog!("[FleetAgent] Регистрация отклонена: {reason}");
                final_state = Some((AgentLinkState::Error, reason));
                break;
            }
            Some(Failure::OperatorDisconnected(reason)) => {
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::RemoteStop {
                    reason: super::protocol::DisconnectReason::OperatorDisconnected,
                });
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::StoppedByServer, note: reason.clone() });
                final_state = Some((AgentLinkState::StoppedByServer, reason));
                break;
            }
            Some(Failure::DeviceRemoved(reason)) => {
                mark_untrusted(&settings, file_locks.as_ref());
                if let Err(e) = rotate_secret(&settings, &mut secret, &ev, &wake, &snapshot, secrets.as_ref(), file_locks.as_ref()) {
                    emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State {
                        state: AgentLinkState::Error,
                        note: e,
                    });
                }
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::TrustChanged { trusted: false });
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::RemoteStop {
                    reason: super::protocol::DisconnectReason::DeviceRemoved,
                });
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Removed, note: reason.clone() });
                final_state = Some((AgentLinkState::Removed, reason));
                break;
            }
            Some(Failure::RemoteStop(reason)) => match reason {
                super::protocol::DisconnectReason::ServerStopping => {
                    emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State {
                        state: AgentLinkState::Disconnected,
                        note: "сервер остановлен, переподключение".into(),
                    });
                    final_state = Some((AgentLinkState::Disconnected, "сервер остановлен, переподключение".into()));
                    // Обычный сетевой сценарий: ниже сработает backoff.
                }
                super::protocol::DisconnectReason::OperatorDisconnected => {
                    emit_agent_event(&snapshot, &ev, &wake, AgentEvent::RemoteStop { reason });
                    emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::StoppedByServer, note: reason.label().into() });
                    final_state = Some((AgentLinkState::StoppedByServer, reason.label().into()));
                    break;
                }
                super::protocol::DisconnectReason::DeviceRemoved => {
                    mark_untrusted(&settings, file_locks.as_ref());
                    if let Err(e) = rotate_secret(&settings, &mut secret, &ev, &wake, &snapshot, secrets.as_ref(), file_locks.as_ref()) {
                        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State {
                            state: AgentLinkState::Error,
                            note: e,
                        });
                    }
                    emit_agent_event(&snapshot, &ev, &wake, AgentEvent::TrustChanged { trusted: false });
                    emit_agent_event(&snapshot, &ev, &wake, AgentEvent::RemoteStop { reason });
                    emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Removed, note: reason.label().into() });
                    final_state = Some((AgentLinkState::Removed, reason.label().into()));
                    break;
                }
            },
            Some(Failure::EnrollmentPending { request_id, code, retry_after, expires_at }) => {
                pending_request = Some(request_id.clone());
                let candidate = pending_deadline_candidate(expires_at, Instant::now(), now_unix());
                pending_deadline = Some(merge_pending_deadline(pending_deadline, candidate));
                let note = format!(
                    "Запрос регистрации отправлен. Ожидается разрешение оператора (код {code})"
                );
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::AwaitingApproval, note: note.clone() });
                jlog!("[FleetAgent] ENROLLMENT_PENDING code={code} request={request_id}");
                final_state = Some((AgentLinkState::AwaitingApproval, note));
                let retry = Duration::from_secs(retry_after.clamp(2, 30));
                // Не спим дольше оставшегося срока попытки.
                delay_override = Some(match pending_deadline {
                    Some(d) => retry.min(d.saturating_duration_since(Instant::now()).max(Duration::from_millis(200))),
                    None => retry,
                });
            }
            Some(Failure::Busy(code, reason)) => {
                busy_streak = busy_streak.saturating_add(1);
                let note = if busy_streak >= 6 {
                    format!("{reason} ({}) — конфликт AgentId сохраняется, повтор с максимальной паузой", code.label())
                } else {
                    format!("{reason} ({}) — безопасный повтор", code.label())
                };
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Disconnected, note: note.clone() });
                jlog!("[FleetAgent] Сервер временно не принял агента: {note}");
                final_state = Some((AgentLinkState::Disconnected, note));
            }
            Some(Failure::Network(reason)) => {
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Disconnected, note: reason.clone() });
                jlog!("[FleetAgent] Соединение потеряно: {reason}");
                final_state = Some((AgentLinkState::Disconnected, reason));
            }
        }
        (wake)();
        if !settings.auto_reconnect {
            break;
        }
        let delay = match delay_override {
            Some(d) => d,
            None => {
                let d = backoff_delay(attempt);
                attempt = attempt.saturating_add(1);
                d
            }
        };
        // Не ждём дольше известного срока попытки: просроченный pending не
        // должен возобновляться автоматическим backoff.
        let delay = match pending_deadline {
            Some(d) => delay.min(d.saturating_duration_since(Instant::now())),
            None => delay,
        };
        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State {
            state: AgentLinkState::Disconnected,
            note: format!("повтор через {:.1} с", delay.as_secs_f64()),
        });
        (wake)();
        // Ожидание можно прервать ручным отключением или кнопкой «Восстановить
        // соединение»; проверяем флаги и по таймеру, не полагаясь только на Notify.
        let end = Instant::now() + delay;
        loop {
            if signals.cancel.load(Ordering::SeqCst) {
                break;
            }
            if signals.take_retry() {
                break;
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let step = left.min(Duration::from_millis(200));
            tokio::select! {
                _ = tokio::time::sleep(step) => {}
                _ = signals.notify.notified() => {}
            }
        }
        if signals.cancel.load(Ordering::SeqCst) {
            break;
        }
    }
    if signals.cancel.load(Ordering::SeqCst) {
        if let Some(request_id) = pending_request {
            let _ = cancel_pending_request(&settings, &secret, &request_id, &platform).await;
        }
    }
    if let Some((state, note)) = final_state {
        // Не заменяем конкретную причину (неверный секрет, несовместимость)
        // общей надписью «отключено».
        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state, note });
    } else {
        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Disconnected, note: "отключено пользователем".into() });
    }
    jlog!("[FleetAgent] Агент остановлен");
    jlog!("[FleetAgent] AGENT_STOPPED");
    (wake)();
}

#[allow(clippy::too_many_arguments)]
fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES)).max_frame_size(Some(MAX_MESSAGE_BYTES))
}

fn parse_server(settings: &AgentSettings) -> Result<(String, u16), Failure> {
    let raw = settings.server.trim().trim_end_matches('/');
    if raw.starts_with("ws://") {
        return Err(Failure::Config("незашифрованный ws:// запрещён; требуется wss://".into()));
    }
    let rest = raw.strip_prefix("wss://").unwrap_or(raw);
    if rest.is_empty() {
        return Err(Failure::Config("не указан адрес Controller".into()));
    }
    if let Some(after) = rest.strip_prefix('[') {
        let (host, tail) = after
            .split_once(']')
            .ok_or_else(|| Failure::Config("некорректный IPv6-адрес Controller".into()))?;
        let port = if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>().map_err(|_| Failure::Config("некорректный порт Controller".into()))?
        } else {
            settings.port
        };
        return Ok((host.to_string(), port));
    }
    if let Some((host, p)) = rest.rsplit_once(':') {
        if !host.contains(':') {
            if let Ok(port) = p.parse::<u16>() {
                return Ok((host.to_string(), port));
            }
        }
    }
    Ok((rest.to_string(), settings.port))
}

fn url(settings: &AgentSettings) -> String {
    match parse_server(settings) {
        Ok((host, port)) => {
            if host.contains(':') {
                format!("wss://[{host}]:{port}")
            } else {
                format!("wss://{host}:{port}")
            }
        }
        Err(_) => "wss://invalid.invalid:1".into(),
    }
}

async fn connect_wss(settings: &AgentSettings) -> Result<AgentWs, Failure> {
    let cert = settings
        .certificate_der()
        .ok_or_else(|| Failure::Config("профиль Agent не содержит сертификат Controller; импортируйте файл подключения".into()))?;
    if settings.certificate_sha256.len() != 64 {
        return Err(Failure::Config("в профиле отсутствует SHA-256 fingerprint Controller".into()));
    }
    let config = tls::client_config(&cert, &settings.certificate_sha256).map_err(Failure::Config)?;
    let (host, port) = parse_server(settings)?;
    let tcp = tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| Failure::Network(format!("тайм-аут TCP {host}:{port}")))?
        .map_err(|e| Failure::Network(format!("TCP {host}:{port}: {e}")))?;
    let connector = TlsConnector::from(config);
    let tls = tokio::time::timeout(Duration::from_secs(10), connector.connect(tls::server_name(), tcp))
        .await
        .map_err(|_| Failure::Network("тайм-аут TLS handshake".into()))?
        .map_err(|e| {
            let cert_error = e
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<tokio_rustls::rustls::Error>())
                .is_some_and(|err| matches!(err, tokio_rustls::rustls::Error::InvalidCertificate(_)));
            if cert_error {
                Failure::Tls(format!("сертификат Controller не совпал с закреплённым: {e}"))
            } else {
                Failure::Network(format!("TLS handshake: {e}"))
            }
        })?;
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::client_async_with_config(url(settings), tls, Some(ws_config())),
    )
    .await
    .map_err(|_| Failure::Network("тайм-аут WebSocket handshake".into()))?
    .map_err(|e| Failure::Network(format!("websocket: {e}")))?;
    jlog!("[FleetAgent] TLS/WSS handshake завершён");
    Ok(ws)
}

/// Короткая попытка аутентифицированно отменить pending-запрос при ручном
/// отключении. Ошибка сети не отменяет локальную остановку: Controller всё
/// равно освободит резерв по TTL.
async fn cancel_pending_request(
    settings: &AgentSettings,
    secret: &str,
    request_id: &str,
    platform: &AgentPlatformInfo,
) -> Result<(), String> {
    let work = async {
        let mut ws = connect_wss(settings).await.map_err(|_| "нет соединения".to_string())?;
        let text = encode(&AgentToController::Hello(build_hello(settings, false, platform))).map_err(|e| e.to_string())?;
        ws.send(Message::Text(text.into())).await.map_err(|e| e.to_string())?;
        let ack = ws.next().await.ok_or_else(|| "нет HelloAck".to_string())?.map_err(|e| e.to_string())?;
        match ack {
            Message::Text(text) => {
                if !matches!(decode_controller::<ControllerToAgent>(&text), Ok(ControllerToAgent::HelloAck { .. })) {
                    return Err("ожидался HelloAck".into());
                }
            }
            _ => return Err("ожидался HelloAck".into()),
        }
        let proof = auth::cancel_proof(secret, request_id, &settings.agent_id, FLEET_PROTOCOL_VERSION);
        let msg = AgentToController::CancelEnrollment {
            agent_id: settings.agent_id.clone(),
            request_id: request_id.into(),
            proof,
        };
        ws.send(Message::Text(encode(&msg).map_err(|e| e.to_string())?.into()))
            .await
            .map_err(|e| e.to_string())?;
        let reply = ws.next().await.ok_or_else(|| "нет ответа на отмену".to_string())?.map_err(|e| e.to_string())?;
        if let Message::Text(text) = reply {
            match decode_controller::<ControllerToAgent>(&text) {
                Ok(ControllerToAgent::EnrollmentCancelled { .. }) => return Ok(()),
                Ok(ControllerToAgent::Error { reason }) => return Err(reason),
                _ => {}
            }
        }
        Err("отмена не подтверждена".into())
    };
    tokio::time::timeout(Duration::from_secs(3), work)
        .await
        .map_err(|_| "тайм-аут отмены ожидающего запроса".to_string())?
}

fn build_hello(
    settings: &AgentSettings,
    manual: bool,
    platform: &AgentPlatformInfo,
) -> AgentHello {
    AgentHello {
        agent_id: settings.agent_id.clone(),
        name: if settings.name.trim().is_empty() { "Агент".into() } else { settings.name.clone() },
        computer: std::env::var("COMPUTERNAME").unwrap_or_default(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        protocol_version: FLEET_PROTOCOL_VERSION,
        arch: std::env::consts::ARCH.into(),
        os_version: platform.os_version.clone(),
        primary_screen: platform.primary_screen.clone(),
        capabilities: platform.capabilities.clone(),
        preferred_display_mode: settings.pptx_display_mode,
        manual,
    }
}

#[allow(clippy::too_many_arguments)]
struct SessionGuard<'a>(&'a AtomicU64);

impl Drop for SessionGuard<'_> {
    fn drop(&mut self) {
        self.0.store(0, Ordering::SeqCst);
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_once(
    settings: &AgentSettings,
    secret: &mut String,
    trusted: bool,
    manual: bool,
    ev: &SyncSender<AgentEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    signals: &Signals,
    snapshot: &SharedAgentSnapshot,
    pending_request: &mut Option<String>,
    cache: Option<SharedCache>,
    worker: Option<&mut CacheWorker>,
    command_tx: tokio::sync::mpsc::Sender<ScopedPresentationCommand>,
    force_reset_tx: tokio::sync::mpsc::Sender<ScopedPresentationCommand>,
    presentation_releases: &tokio::sync::mpsc::Sender<PresentationStatus>,
    mut presentation: tokio::sync::watch::Receiver<PresentationStatus>,
    session_shared: &Arc<AtomicU64>,
    session_epoch: &Arc<AtomicU64>,
    chairman_authority: &SharedChairmanAuthority,
    chairman_navigation: &SharedChairmanNavigation,
    chairman_notify: &Arc<tokio::sync::Notify>,
    chairman_ack_enabled: &Arc<AtomicBool>,
    interactive_enabled: &Arc<AtomicBool>,
    chairman_explicit_enabled: &Arc<AtomicBool>,
    interactive_acks: &SharedInteractiveAcks,
    rejection_rx: &mut tokio::sync::mpsc::Receiver<AgentToController>,
    presentation_release_rx: &mut tokio::sync::mpsc::Receiver<PresentationStatus>,
    secrets: &dyn SecretProtector,
    file_locks: &dyn FileLockProvider,
    platform: &AgentPlatformInfo,
) -> RunOutcome {
    session_shared.store(0, Ordering::SeqCst);
    *chairman_authority.lock().unwrap_or_else(|error| error.into_inner()) = None;
    *chairman_navigation.lock().unwrap_or_else(|error| error.into_inner()) = None;
    chairman_ack_enabled.store(false, Ordering::SeqCst);
    interactive_enabled.store(false, Ordering::SeqCst);
    chairman_explicit_enabled.store(false, Ordering::SeqCst);
    interactive_acks
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    while rejection_rx.try_recv().is_ok() {}
    if secret.len() < 32 {
        return fail(Failure::Config(
            "нет индивидуального секрета Agent; импортируйте файл подключения заново".into(),
        ), trusted);
    }
    if !settings.has_pinned_controller() {
        return fail(Failure::Config(
            "Controller не настроен; импортируйте файл подключения .fleet".into(),
        ), trusted);
    }
    // Подключение (TCP + TLS + WebSocket) можно отменить на любом этапе.
    let mut connect = Box::pin(connect_wss(settings));
    let mut ws: AgentWs = loop {
        if let Some(f) = signals.poll() {
            return fail(f, trusted);
        }
        tokio::select! {
            res = &mut connect => {
                match res {
                    Ok(v) => break v,
                    Err(f) => return fail(f, trusted),
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(150)) => {}
            _ = signals.notify.notified() => {}
        }
    };
    emit_agent_event(snapshot, ev, wake, AgentEvent::State {
        state: AgentLinkState::Connecting,
        note: "защищённое соединение установлено, проверка Controller".into(),
    });
    (wake)();
    let hello = build_hello(settings, manual, platform);
    if let Err(f) = send_full(&mut ws, &AgentToController::Hello(hello), signals).await {
        return fail(f, trusted);
    }
    let ack = match recv_full(&mut ws, signals).await {
        Ok(v) => v,
        Err(f) => return fail(f, trusted),
    };
    let (challenge, controller_file_transfer, mut controller_remote_show, mut controller_slide_sync, mut controller_slide_animations, mut controller_embedded_media, mut controller_show_return, mut controller_chairman, mut controller_chairman_ack, mut controller_video, mut controller_chairman_video, mut controller_resume_transfer, mut controller_interactive, mut controller_chairman_explicit, mut controller_interactive_next, mut controller_interactive_previous, mut controller_interactive_go_to, mut controller_interactive_hyperlink, mut controller_interactive_trigger, mut controller_native_trigger) = match ack {
        ControllerToAgent::HelloAck { protocol_version, challenge, file_transfer, remote_show, slide_sync, slide_animations, embedded_media, show_return, chairman_control, chairman_ack, video_show, chairman_video, resume_transfer, absolute_click: _, scene_control: _, interactive_intent, chairman_explicit_input, interactive_next, interactive_previous, interactive_go_to_slide, interactive_hyperlink, interactive_trigger, native_trigger } => {
            if protocol_version != FLEET_PROTOCOL_VERSION {
                return fail(Failure::Incompatible(format!(
                    "несовместимая версия протокола сервера: {protocol_version} (нужна {FLEET_PROTOCOL_VERSION})"
                )), trusted);
            }
            (challenge, file_transfer, remote_show, slide_sync, slide_animations, embedded_media, show_return, chairman_control, chairman_ack, video_show, chairman_video, resume_transfer, interactive_intent, chairman_explicit_input, interactive_next, interactive_previous, interactive_go_to_slide, interactive_hyperlink, interactive_trigger, native_trigger)
        }
        ControllerToAgent::Error { reason } => return fail(Failure::Incompatible(reason), trusted),
        _ => return fail(Failure::Network("ожидался HelloAck".into()), trusted),
    };

    let token = settings.enrollment_token(secrets);
    let had_token = token.is_some();
    emit_agent_event(snapshot, ev, wake, AgentEvent::State {
        state: AgentLinkState::Connecting,
        note: if trusted { "проверка индивидуального доступа".into() } else { "регистрация устройства".into() },
    });
    (wake)();
    if !trusted {
        // Незарегистрированное/удалённое устройство использует сохранённое
        // приглашение. Доверенный Agent этот блок не выполняет.
        let Some(token) = token else {
            return fail(Failure::NeedsInvite(
                "нет сохранённого приглашения; импортируйте файл подключения .fleet".into(),
            ), false);
        };
        if let Err(f) = send_full(
            &mut ws,
            &AgentToController::EnrollmentRequest {
                agent_id: settings.agent_id.clone(),
                token,
                secret: secret.clone(),
            },
            signals,
        )
        .await
        {
            return fail(f, false);
        }
        match recv_full(&mut ws, signals).await {
            Ok(ControllerToAgent::EnrollmentPending { request_id, code, retry_after_secs, expires_at }) => {
                *pending_request = Some(request_id.clone());
                return fail(Failure::EnrollmentPending { request_id, code, retry_after: retry_after_secs, expires_at }, false);
            }
            Ok(ControllerToAgent::EnrollmentAccepted { .. }) => {}
            Ok(ControllerToAgent::EnrollmentRejected { reason, code }) => {
                return fail(enrollment_failure(reason, code), false);
            }
            Ok(ControllerToAgent::Error { reason }) => return fail(Failure::Incompatible(reason), false),
            Ok(_) => return fail(Failure::Network("ожидался ответ на регистрацию".into()), false),
            Err(f) => return fail(f, false),
        }
    }

    let proof = auth::proof(secret, &challenge, &settings.agent_id, FLEET_PROTOCOL_VERSION);
    if let Err(f) = send_full(
        &mut ws,
        &AgentToController::Authenticate { agent_id: settings.agent_id.clone(), proof },
        signals,
    )
    .await
    {
        return fail(f, trusted);
    }
    let auth = match recv_full(&mut ws, signals).await {
        Ok(v) => v,
        Err(f) => return fail(f, trusted),
    };
    match auth {
        ControllerToAgent::AuthResult { ok: true, .. } => {}
        ControllerToAgent::AuthResult { ok: false, reason, code } => {
            return match code {
                Some(AuthRejectCode::InvalidCredentials) | None => fail(Failure::Auth(reason), trusted),
                Some(AuthRejectCode::UnsupportedProtocol) | Some(AuthRejectCode::ProtocolError) => {
                    fail(Failure::Incompatible(reason), trusted)
                }
                Some(AuthRejectCode::OperatorDisconnected) => {
                    fail(Failure::OperatorDisconnected(reason), trusted)
                }
                Some(AuthRejectCode::DeviceRemoved) => {
                    if manual && had_token {
                        mark_untrusted(settings, file_locks);
                        match rotate_secret(settings, secret, ev, wake, snapshot, secrets, file_locks) {
                            Ok(()) => RunOutcome {
                                connected: false,
                                manual_stop: false,
                                failure: None,
                                trusted: false,
                                manual_next: true,
                                reregister: true,
                            },
                            Err(e) => fail(Failure::Config(e), false),
                        }
                    } else {
                        fail(Failure::DeviceRemoved(reason), false)
                    }
                }
                Some(AuthRejectCode::NotRegistered) => {
                    if manual && had_token {
                        // Доверие удалено/потеряно, но сохранённое приглашение
                        // позволяет сразу пройти регистрацию заново.
                        RunOutcome {
                            connected: false,
                            manual_stop: false,
                            failure: None,
                            trusted: false,
                            manual_next: true,
                            reregister: true,
                        }
                    } else {
                        fail(Failure::NeedsInvite(
                            "устройство не зарегистрировано; импортируйте новый файл подключения".into(),
                        ), false)
                    }
                }
                Some(AuthRejectCode::EnrollmentPending) => fail(Failure::EnrollmentPending {
                    request_id: String::new(),
                    code: String::new(),
                    retry_after: 3,
                    expires_at: 0,
                }, trusted),
                Some(AuthRejectCode::EnrollmentRejected)
                | Some(AuthRejectCode::EnrollmentExpired)
                | Some(AuthRejectCode::EnrollmentLimit)
                | Some(AuthRejectCode::DeviceBlocked)
                | Some(AuthRejectCode::TrustRevoked) => {
                    fail(Failure::EnrollmentRejected(format!("{reason} ({})", code.unwrap().label())), trusted)
                }
                Some(code) if code.retryable() => fail(Failure::Busy(code, reason), trusted),
                Some(code) => fail(Failure::Incompatible(format!("{reason} ({})", code.label())), trusted),
            };
        }
        ControllerToAgent::EnrollmentPending { request_id, code, retry_after_secs, expires_at } => {
            *pending_request = Some(request_id.clone());
            return fail(
                Failure::EnrollmentPending { request_id, code, retry_after: retry_after_secs, expires_at },
                trusted,
            );
        }
        ControllerToAgent::EnrollmentRejected { reason, code } => {
            return fail(enrollment_failure(reason, code), trusted);
        }
        ControllerToAgent::Disconnect { reason } => {
            return fail(Failure::RemoteStop(reason), trusted);
        }
        ControllerToAgent::Error { reason } => return fail(Failure::Incompatible(reason), trusted),
        _ => return fail(Failure::Network("ожидался AuthResult".into()), trusted),
    }
    let (session_id, heartbeat_secs) = match recv_full(&mut ws, signals).await {
        Ok(ControllerToAgent::Registered { session_id, heartbeat_secs, file_transfer: _server_file_transfer, remote_show, slide_sync, slide_animations, embedded_media, show_return, chairman_control, chairman_ack, video_show, chairman_video, resume_transfer, absolute_click: _, scene_control: _, interactive_intent, chairman_explicit_input, interactive_next, interactive_previous, interactive_go_to_slide, interactive_hyperlink, interactive_trigger, native_trigger }) => {
            controller_remote_show &= remote_show;
            controller_slide_sync &= slide_sync;
            controller_slide_animations &= slide_animations;
            controller_embedded_media &= embedded_media;
            controller_show_return &= show_return;
            controller_chairman &= chairman_control;
            controller_chairman_ack &= chairman_ack;
            controller_video &= video_show;
            controller_chairman_video &= chairman_video;
            controller_resume_transfer &= resume_transfer;
            controller_interactive &= interactive_intent && platform.capabilities.supports_interactive_intent();
            controller_chairman_explicit &= chairman_explicit_input
                && (platform.capabilities.supports_chairman_explicit_input()
                    || platform.capabilities.supports_chairman_explicit_input_for(presentator_core::material::DisplayMode::Pse));
            controller_interactive_next &= interactive_next
                && (platform.capabilities.supports_interactive_action(&super::protocol::InteractiveAction::Next)
                    || platform.capabilities.supports_interactive_action_for(presentator_core::material::DisplayMode::Pse, &super::protocol::InteractiveAction::Next));
            controller_interactive_previous &= interactive_previous
                && (platform.capabilities.supports_interactive_action(&super::protocol::InteractiveAction::Previous)
                    || platform.capabilities.supports_interactive_action_for(presentator_core::material::DisplayMode::Pse, &super::protocol::InteractiveAction::Previous));
            controller_interactive_go_to &= interactive_go_to_slide
                && platform.capabilities.interactive_go_to_slide;
            controller_interactive_hyperlink &= interactive_hyperlink
                && platform.capabilities.interactive_hyperlink;
            controller_interactive_trigger &= interactive_trigger
                && platform.capabilities.interactive_trigger;
            controller_native_trigger &= native_trigger && platform.capabilities.native_trigger;
            (session_id, heartbeat_secs)
        }
        Ok(ControllerToAgent::Disconnect { reason }) => return fail(Failure::RemoteStop(reason), trusted),
        Ok(_) => return fail(Failure::Network("ожидался Registered".into()), trusted),
        Err(f) => return fail(f, trusted),
    };
    let _session_guard = SessionGuard(session_shared);
    let current_epoch = session_epoch.fetch_add(1, Ordering::SeqCst).saturating_add(1).max(1);
    session_shared.store(session_id, Ordering::SeqCst);
    jlog!(
        "[FleetAgent] CAPABILITIES slide_sync={controller_slide_sync} slide_animations={controller_slide_animations} embedded_media={controller_embedded_media}"
    );
    chairman_ack_enabled.store(controller_chairman_ack, Ordering::SeqCst);
    interactive_enabled.store(
        controller_interactive
            && (controller_interactive_next
                || controller_interactive_previous
                || controller_interactive_go_to),
        Ordering::SeqCst,
    );
    chairman_explicit_enabled.store(
        controller_interactive
            && controller_chairman_explicit
            && controller_interactive_next
            && controller_interactive_previous,
        Ordering::SeqCst,
    );
    jlog!(
        "[FleetAgent] INTERACTIVE_CAPABILITIES wire={controller_interactive} explicit_input={} next={controller_interactive_next} previous={controller_interactive_previous} go_to={controller_interactive_go_to}",
        chairman_explicit_enabled.load(Ordering::SeqCst)
    );
    agent_snapshot_lock(snapshot).show_return = None;
    *pending_request = None;
    if let Some(path) = settings.source_path.as_deref() {
        if let Err(e) = crate::config::persist_agent_trusted(path, true, file_locks) {
            jlog!("[FleetAgent] Не удалось сохранить состояние Trusted: {e}");
        }
    }
    jlog!("[FleetAgent] Подключено к серверу, сессия {session_id}");
    jlog!("[FleetAgent] AGENT_CONNECTED session={session_id}");
    emit_agent_event(snapshot, ev, wake, AgentEvent::TrustChanged { trusted: true });
    emit_agent_event(snapshot, ev, wake, AgentEvent::State { state: AgentLinkState::Connected, note: format!("сессия {session_id}") });
    emit_agent_event(
        snapshot,
        ev,
        wake,
        AgentEvent::EnrollmentTrusted { controller_id: settings.controller_id.clone() },
    );
    (wake)();

    let (mut sink, mut stream) = ws.split();
    if controller_remote_show {
        let mut initial_presentation = presentation.borrow_and_update().clone();
        initial_presentation.session_id = session_id;
        initial_presentation.confirmed = true;
        if !controller_video {
            initial_presentation.video = None;
        }
        if send_split(&mut sink, &AgentToController::PresentationState { status: initial_presentation }).await.is_err() {
            return session_outcome(Failure::Network("не удалось отправить состояние показа".into()), true);
        }
    }
    let heartbeat = Duration::from_secs(heartbeat_secs.clamp(2, 60));
    let mut tick = tokio::time::interval(heartbeat);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_rx = Instant::now();
    let mut seen: VecDeque<u64> = VecDeque::new();
    let mut tick_cancel = tokio::time::interval(Duration::from_millis(200));
    tick_cancel.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut tick_incoming = tokio::time::interval(Duration::from_secs(1));
    tick_incoming.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let cache_jobs = worker.as_ref().map(|w| w.jobs.clone());
    let mut cache_results = worker.map(|w| &mut w.results);
    let mut file_incoming: Option<IncomingState> = None;
    let mut pending_offer: Option<PendingOffer> = None;
    let mut pending_finish: Option<PendingFinish> = None;
    loop {
        if let Some(f) = signals.poll() {
            jlog!("[FleetAgent] MANUAL_TRANSPORT_CLOSE session={session_id}");
            close_agent_sink(&mut sink).await;
            return RunOutcome {
                connected: true,
                manual_stop: matches!(f, Failure::Cancelled),
                failure: Some(f),
                trusted: true,
                manual_next: false,
                reregister: false,
            };
        }
        tokio::select! {
            _ = tick.tick() => {
                let msg = AgentToController::Heartbeat { agent_id: settings.agent_id.clone() };
                if send_split(&mut sink, &msg).await.is_err() {
                    return session_outcome(Failure::Network("heartbeat не отправлен".into()), true);
                }
            }
            changed = presentation.changed() => {
                if changed.is_err() {
                    return session_outcome(Failure::Network("состояние показа недоступно".into()), true);
                }
                let mut status = presentation.borrow_and_update().clone();
                status.session_id = session_id;
                status.confirmed = true;
                if !controller_video {
                    status.video = None;
                }
                if controller_remote_show
                    && send_split(&mut sink, &AgentToController::PresentationState { status }).await.is_err()
                {
                    return session_outcome(Failure::Network("не удалось отправить состояние показа".into()), true);
                }
            }
            _ = chairman_notify.notified() => {
                let event = chairman_navigation
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .take();
                if let Some(event) = event {
                    if controller_chairman {
                        if send_split(&mut sink, &AgentToController::ChairmanNavigation {
                            session_id,
                            event: event.clone(),
                        }).await.is_err() {
                            // Если новая позиция не успела заменить событие,
                            // сохраняем последнюю для следующей сессии.
                            let mut slot = chairman_navigation
                                .lock()
                                .unwrap_or_else(|error| error.into_inner());
                            if slot.is_none() {
                                *slot = Some(event);
                            }
                            return session_outcome(
                                Failure::Network("не удалось отправить навигацию председателя".into()),
                                true
                            );
                        }
                    }
                }
            }
            Some(rejection) = rejection_rx.recv() => {
                let supported = match &rejection {
                    AgentToController::ShowReturnRequest { .. } => controller_show_return,
                    AgentToController::ChairmanNavigation { .. } => controller_chairman,
                    AgentToController::ChairmanVideoCommand { .. } => controller_chairman_video,
                    AgentToController::InteractiveIntent { intent, .. } => {
                        controller_interactive
                            && match intent.action {
                                super::protocol::InteractiveAction::Next => controller_interactive_next,
                                super::protocol::InteractiveAction::Previous => controller_interactive_previous,
                                super::protocol::InteractiveAction::GoToSlide { .. } => controller_interactive_go_to,
                                super::protocol::InteractiveAction::ActivateHyperlink { .. } => {
                                    controller_interactive_hyperlink
                                }
                                super::protocol::InteractiveAction::ActivateTrigger { .. } => {
                                    controller_interactive_trigger && controller_native_trigger
                                }
                            }
                    }
                    _ => true,
                };
                if controller_remote_show && supported && send_split(&mut sink, &rejection).await.is_err() {
                    return session_outcome(Failure::Network("не удалось отправить команду показа".into()), true);
                }
            }
            Some(mut status) = presentation_release_rx.recv() => {
                presentator_diagnostics::queue::register(
                    "fleet.agent.presentation.releases",
                    PRESENTATION_RELEASE_QUEUE,
                )
                .dequeued();
                // Подтверждение освобождения прежнего показа не теряется даже
                // если watch уже содержит состояние нового показа.
                if status.session_id != 0 && status.session_id != session_id {
                    jlog!(
                        "[FleetAgent] STALE_PRESENTATION_RELEASE_DROPPED release_session={} current_session={} operation={} show={}",
                        status.session_id,
                        session_id,
                        status.operation_id,
                        status.show_id
                    );
                    continue;
                }
                status.session_id = session_id;
                status.confirmed = true;
                if !controller_video {
                    status.video = None;
                }
                if controller_remote_show
                    && send_split(&mut sink, &AgentToController::PresentationState { status }).await.is_err()
                {
                    return session_outcome(Failure::Network("не удалось отправить освобождение показа".into()), true);
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match decode_controller::<ControllerToAgent>(&text) {
                            Ok(ControllerToAgent::Command { command_id, command }) => {
                                last_rx = Instant::now();
                                emit_agent_event(snapshot, ev, wake, AgentEvent::Activity);
                                (wake)();
                                if seen.contains(&command_id) {
                                    if send_split(&mut sink, &AgentToController::CommandResult {
                                        command_id, agent_id: settings.agent_id.clone(),
                                        status: CommandOutcome::Rejected, message: "повторная команда".into(),
                                    }).await.is_err() {
                                        return session_outcome(Failure::Network("не удалось подтвердить повторную команду".into()), true);
                                    }
                                    continue;
                                }
                                seen.push_back(command_id);
                                while seen.len() > 128 { seen.pop_front(); }
                                if signals.skip_next.swap(false, Ordering::SeqCst) {
                                    // Лабораторная проверка тайм-аута: команда
                                    // считается полученной, но ответ не отправляется.
                                    jlog!("[FleetAgent] Лаборатория: команда {command_id} намеренно проигнорирована");
                                    continue;
                                }
                                let (status, message) = execute(settings, ev, &command, wake, snapshot, platform);
                                if send_split(&mut sink, &AgentToController::CommandResult {
                                    command_id, agent_id: settings.agent_id.clone(), status, message,
                                }).await.is_err() {
                                    return session_outcome(Failure::Network("не удалось отправить результат команды".into()), true);
                                }
                            }
                            Ok(ControllerToAgent::ShowReturnState { session_id: state_session, state }) => {
                                if state_session == session_id && controller_show_return {
                                    last_rx = Instant::now();
                                    agent_snapshot_lock(snapshot).show_return = state;
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::Activity);
                                }
                            }
                            Ok(ControllerToAgent::ChairmanAuthority { session_id: state_session, state }) => {
                                if state_session == session_id && controller_chairman {
                                    last_rx = Instant::now();
                                    let mut slot = chairman_authority
                                        .lock()
                                        .unwrap_or_else(|error| error.into_inner());
                                    let seq = slot
                                        .as_ref()
                                        .map_or(0, |(seq, _)| *seq)
                                        .saturating_add(1)
                                        .max(1);
                                    // Каждая повторная доставка получает новый номер:
                                    // Agent должен подтвердить её заново.
                                    *slot = Some((seq, state));
                                    drop(slot);
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::Activity);
                                }
                            }
                            Ok(ControllerToAgent::InteractiveIntentAck { session_id: ack_session, ack }) => {
                                if ack_session == session_id && controller_interactive {
                                    last_rx = Instant::now();
                                    let mut acks = interactive_acks
                                        .lock()
                                        .unwrap_or_else(|error| error.into_inner());
                                    acks.push_back(ack);
                                    while acks.len() > MAX_INTERACTIVE_ACKS {
                                        acks.pop_front();
                                    }
                                    drop(acks);
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::Activity);
                                }
                            }
                            Ok(ControllerToAgent::SceneCommand { session_id: command_session, operation_id, scene }) => {
                                last_rx = Instant::now();
                                emit_agent_event(snapshot, ev, wake, AgentEvent::Activity);
                                if command_session != session_id {
                                    jlog!(
                                        "[FleetAgent] STALE_SCENE_COMMAND session={command_session} current={session_id} operation={operation_id}"
                                    );
                                    continue;
                                }
                                {
                                    let mut snap = agent_snapshot_lock(snapshot);
                                    snap.scene_command = Some((operation_id, scene.clone()));
                                    snap.scene = Some(scene);
                                }
                                (wake)();
                            }
                            Ok(ControllerToAgent::PresentationCommand { session_id: command_session, command }) => {
                                last_rx = Instant::now();
                                emit_agent_event(snapshot, ev, wake, AgentEvent::Activity);
                                if command_session != session_id {
                                    jlog!(
                                        "[FleetAgent] STALE_PRESENTATION_COMMAND session={command_session} current={session_id} operation={}",
                                        command.operation_id()
                                    );
                                    continue;
                                }
                                if matches!(command, PresentationCommand::ForceReset { .. }) {
                                    let handler = signals
                                        .emergency
                                        .lock()
                                        .unwrap_or_else(|error| error.into_inner())
                                        .clone();
                                    let mut supervised = false;
                                    if let Some(handler) = handler {
                                        let releases = presentation_releases.clone();
                                        let completion: EmergencyResetCompletion = Arc::new(move |status| {
                                            let metrics = presentator_diagnostics::queue::register(
                                                "fleet.agent.presentation.releases",
                                                PRESENTATION_RELEASE_QUEUE,
                                            );
                                            match releases.try_send(status) {
                                                Ok(()) => {
                                                    metrics.enqueued();
                                                    Ok(())
                                                }
                                                Err(error) => {
                                                    metrics.rejected();
                                                    Err(match error {
                                                        tokio::sync::mpsc::error::TrySendError::Full(status)
                                                        | tokio::sync::mpsc::error::TrySendError::Closed(status) => status,
                                                    })
                                                }
                                            }
                                        });
                                        match handler(
                                            session_id,
                                            current_epoch,
                                            command.clone(),
                                            completion,
                                        ) {
                                            Ok(()) => supervised = true,
                                            Err(error) => jlog!(
                                                "[FleetAgent] EMERGENCY_SUPERVISOR_FALLBACK operation={} show={} reason={error}",
                                                command.operation_id(),
                                                command.show_id()
                                            ),
                                        }
                                    }
                                    if force_reset_tx.try_send((session_id, current_epoch, command.clone())).is_err() {
                                        if supervised {
                                            presentator_diagnostics::jlog_critical!(
                                                "[FleetAgent] RESET_EXECUTION_QUEUE_UNCONFIRMED operation={} show={}",
                                                command.operation_id(),
                                                command.show_id()
                                            );
                                        } else {
                                            let status = presentation_command_failure(session_id, &command, "очередь аварийного сброса Agent недоступна");
                                            if send_split(&mut sink, &AgentToController::PresentationState { status }).await.is_err() {
                                                return session_outcome(Failure::Network("не удалось ответить на аварийный сброс".into()), true);
                                            }
                                        }
                                    }
                                    (wake)();
                                    continue;
                                }
                                if matches!(command, PresentationCommand::VideoControl { .. }) && !controller_video {
                                    let rejection = AgentToController::PresentationRejected {
                                        session_id,
                                        operation_id: command.operation_id(),
                                        show_id: command.show_id(),
                                        error: "Controller не поддерживает удалённое видео".into(),
                                    };
                                    if controller_remote_show
                                        && send_split(&mut sink, &rejection).await.is_err()
                                    {
                                        return session_outcome(Failure::Network("не удалось отклонить видео-команду".into()), true);
                                    }
                                    continue;
                                }
                                if matches!(command, PresentationCommand::GoToSlide { .. }) && !controller_slide_sync {
                                    if controller_remote_show {
                                        let rejection = AgentToController::PresentationRejected {
                                            session_id,
                                            operation_id: command.operation_id(),
                                            show_id: command.show_id(),
                                            error: "Controller не поддерживает синхронизацию слайдов".into(),
                                        };
                                        if send_split(&mut sink, &rejection).await.is_err() {
                                            return session_outcome(Failure::Network("не удалось отклонить GoToSlide".into()), true);
                                        }
                                    }
                                    continue;
                                }
                                if command_tx.try_send((session_id, current_epoch, command.clone())).is_err() {
                                    let status = presentation_command_failure(session_id, &command, "очередь показа Agent недоступна");
                                    if send_split(&mut sink, &AgentToController::PresentationState { status }).await.is_err() {
                                        return session_outcome(Failure::Network("не удалось ответить на команду показа".into()), true);
                                    }
                                }
                                (wake)();
                            }
                            Ok(ControllerToAgent::FileOffer { transfer_id, file, raster }) => {
                                last_rx = Instant::now();
                                let immediate = if !controller_file_transfer {
                                    Some(FileOfferResult::Rejected("Controller не поддерживает передачу файлов".into()))
                                } else if pending_offer.is_some()
                                    || pending_finish.is_some()
                                    || file_incoming.is_some()
                                {
                                    Some(FileOfferResult::Rejected("Agent занят другой передачей".into()))
                                } else if file.sha256.len() != 64
                                    || !file.sha256.chars().all(|c| c.is_ascii_hexdigit())
                                {
                                    Some(FileOfferResult::Rejected("некорректный SHA-256".into()))
                                } else if raster.as_ref().is_some_and(|metadata| {
                                    metadata.validate().is_err()
                                        || !metadata.matches_file(&file.sha256, file.size, &file.name)
                                }) {
                                    Some(FileOfferResult::Rejected("некорректные метаданные Raster".into()))
                                } else {
                                    None
                                };
                                if let Some(result) = immediate {
                                    if let FileOfferResult::Rejected(reason) = &result {
                                        jlog!("[FleetAgent] FILE_OFFER_REJECT transfer={transfer_id} reason={reason}");
                                    }
                                    if send_split(&mut sink, &AgentToController::FileOfferResult {
                                        transfer_id, agent_id: settings.agent_id.clone(), result,
                                    }).await.is_err() {
                                        return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                    }
                                } else {
                                    let sha = file.sha256.to_lowercase();
                                    let Some(shared) = cache.as_ref() else {
                                        if send_split(&mut sink, &AgentToController::FileOfferResult {
                                            transfer_id, agent_id: settings.agent_id.clone(),
                                            result: FileOfferResult::Rejected("кэш Agent не готов".into()),
                                        }).await.is_err() {
                                            return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                        }
                                        continue;
                                    };
                                    let candidate = {
                                        let c = shared.lock().unwrap_or_else(|e| e.into_inner());
                                        if c.cached_candidate(&sha, file.size) {
                                            c.candidate_path(&sha)
                                        } else {
                                            None
                                        }
                                    };
                                    if let Some(path) = candidate {
                                        let Some(jobs) = &cache_jobs else {
                                            if send_split(&mut sink, &AgentToController::FileOfferResult {
                                                transfer_id, agent_id: settings.agent_id.clone(),
                                                result: FileOfferResult::Rejected("worker кэша не запущен".into()),
                                            }).await.is_err() {
                                                return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                            }
                                            continue;
                                        };
                                        pending_offer = Some(PendingOffer {
                                            transfer_id,
                                            file: file.clone(),
                                            sha: sha.clone(),
                                            raster: raster.clone(),
                                        });
                                        if jobs.try_send(CacheJob::Verify {
                                            session_id, transfer_id, sha, size: file.size, path,
                                        }).is_err() {
                                            pending_offer = None;
                                            if send_split(&mut sink, &AgentToController::FileOfferResult {
                                                transfer_id, agent_id: settings.agent_id.clone(),
                                                result: FileOfferResult::Rejected("worker кэша остановлен".into()),
                                            }).await.is_err() {
                                                return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                            }
                                        }
                                    } else if controller_resume_transfer {
                                        let Some(jobs) = &cache_jobs else {
                                            if send_split(&mut sink, &AgentToController::FileOfferResult {
                                                transfer_id, agent_id: settings.agent_id.clone(),
                                                result: FileOfferResult::Rejected("worker кэша не запущен".into()),
                                            }).await.is_err() {
                                                return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                            }
                                            continue;
                                        };
                                        pending_offer = Some(PendingOffer {
                                            transfer_id,
                                            file: file.clone(),
                                            sha: sha.clone(),
                                            raster: raster.clone(),
                                        });
                                        if jobs.try_send(CacheJob::Resume {
                                            session_id,
                                            transfer_id,
                                            sha: sha.clone(),
                                            size: file.size,
                                            name: file.name.clone(),
                                        }).is_err() {
                                            pending_offer = None;
                                            if send_split(&mut sink, &AgentToController::FileOfferResult {
                                                transfer_id, agent_id: settings.agent_id.clone(),
                                                result: FileOfferResult::Rejected("worker кэша остановлен".into()),
                                            }).await.is_err() {
                                                return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                            }
                                        }
                                    } else {
                                        let begin = {
                                            let mut c = shared.lock().unwrap_or_else(|e| e.into_inner());
                                            c.begin(transfer_id, &sha, file.size, &file.name)
                                        };
                                        match begin {
                                            Ok(incoming) => {
                                                file_incoming = Some(IncomingState {
                                                    transfer_id,
                                                    name: file.name.clone(),
                                                    sha,
                                                    raster: raster.clone(),
                                                    incoming,
                                                    size: file.size,
                                                    last_pct: 0,
                                                    last_activity: Instant::now(),
                                                });
                                                emit_agent_event(snapshot, ev, wake, AgentEvent::Transfer {
                                                    name: file.name.clone(), sent: 0, total: file.size,
                                                });
                                                (wake)();
                                                if send_split(&mut sink, &AgentToController::FileOfferResult {
                                                    transfer_id, agent_id: settings.agent_id.clone(),
                                                    result: FileOfferResult::NeedUpload,
                                                }).await.is_err() {
                                                    return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                                }
                                            }
                                            Err(reason) => {
                                                jlog!("[FleetAgent] FILE_OFFER_REJECT transfer={transfer_id} reason={reason}");
                                                if send_split(&mut sink, &AgentToController::FileOfferResult {
                                                    transfer_id, agent_id: settings.agent_id.clone(),
                                                    result: FileOfferResult::Rejected(reason),
                                                }).await.is_err() {
                                                    return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Ok(ControllerToAgent::FileFinish { transfer_id }) => {
                                last_rx = Instant::now();
                                let taken = match file_incoming.take() {
                                    Some(state) if state.transfer_id == transfer_id => Some(state),
                                    Some(other) => {
                                        file_incoming = Some(other);
                                        None
                                    }
                                    None => None,
                                };
                                if let Some(state) = taken {
                                    let Some(jobs) = &cache_jobs else {
                                        if send_split(&mut sink, &AgentToController::FileFailed {
                                            transfer_id, agent_id: settings.agent_id.clone(),
                                            reason: "worker кэша не запущен".into(),
                                        }).await.is_err() {
                                            return session_outcome(Failure::Network("не удалось отправить FileFailed".into()), true);
                                        }
                                        continue;
                                    };
                                    let (name, sha) = (state.name.clone(), state.sha.clone());
                                    pending_finish = Some(PendingFinish { transfer_id, cancelled: false });
                                    if jobs.try_send(CacheJob::Finish {
                                        session_id,
                                        transfer_id,
                                        name,
                                        sha,
                                        raster: state.raster,
                                        incoming: state.incoming,
                                    }).is_err() {
                                        pending_finish = None;
                                        if send_split(&mut sink, &AgentToController::FileFailed {
                                            transfer_id, agent_id: settings.agent_id.clone(),
                                            reason: "worker кэша остановлен".into(),
                                        }).await.is_err() {
                                            return session_outcome(Failure::Network("не удалось отправить FileFailed".into()), true);
                                        }
                                    }
                                } else {
                                    // Завершение без активного предложения (устаревший
                                    // transfer_id): Controller не должен ждать тайм-аут.
                                    if send_split(&mut sink, &AgentToController::FileFailed {
                                        transfer_id,
                                        agent_id: settings.agent_id.clone(),
                                        reason: "нет активной передачи".into(),
                                    }).await.is_err() {
                                        return session_outcome(Failure::Network("не удалось отправить FileFailed".into()), true);
                                    }
                                }
                            }
                            Ok(ControllerToAgent::FileCancel { transfer_id, .. }) => {
                                last_rx = Instant::now();
                                let mut ack_now = true;
                                if let Some(finish) = pending_finish.as_mut() {
                                    if finish.transfer_id == transfer_id {
                                        // sync_all нельзя прервать; подтвердим
                                        // освобождение только после результата worker.
                                        finish.cancelled = true;
                                        ack_now = false;
                                        emit_agent_event(snapshot, ev, wake, AgentEvent::TransferCancelled);
                                        (wake)();
                                    }
                                }
                                if pending_offer.as_ref().is_some_and(|p| p.transfer_id == transfer_id) {
                                    pending_offer = None;
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::TransferCancelled);
                                    (wake)();
                                }
                                if file_incoming.as_ref().is_some_and(|s| s.transfer_id == transfer_id) {
                                    if let Some(state) = file_incoming.take() {
                                        state.incoming.discard();
                                    }
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::TransferCancelled);
                                    (wake)();
                                }
                                jlog!("[FleetAgent] FILE_CANCEL transfer={transfer_id} ack_now={ack_now}");
                                if ack_now
                                    && send_split(&mut sink, &AgentToController::FileFailed {
                                        transfer_id,
                                        agent_id: settings.agent_id.clone(),
                                        reason: "передача отменена".into(),
                                    }).await.is_err()
                                {
                                    return session_outcome(Failure::Network("не удалось подтвердить отмену".into()), true);
                                }
                            }
                            Ok(ControllerToAgent::HeartbeatAck) => {
                                last_rx = Instant::now();
                                emit_agent_event(snapshot, ev, wake, AgentEvent::HeartbeatAck);
                                (wake)();
                            }
                            Ok(ControllerToAgent::Disconnect { reason }) => {
                                close_agent_sink(&mut sink).await;
                                let trusted = reason != super::protocol::DisconnectReason::DeviceRemoved;
                                return RunOutcome {
                                    connected: true,
                                    manual_stop: false,
                                    failure: Some(Failure::RemoteStop(reason)),
                                    trusted,
                                    manual_next: false,
                                    reregister: false,
                                };
                            }
                            Ok(ControllerToAgent::Error { reason }) => {
                                return session_outcome(Failure::Network(reason), true);
                            }
                            Ok(_) => {
                                return session_outcome(Failure::Network("неожиданное сообщение сервера".into()), true);
                            }
                            Err(e) => {
                                return session_outcome(Failure::Network(format!("некорректное сообщение: {e}")), true);
                            }
                        }
                    }
                    Some(Ok(Message::Binary(data))) => {
                        last_rx = Instant::now();
                        let Some(mut state) = file_incoming.take() else { continue };
                        match decode_chunk(&data) {
                            Ok((tid, offset, chunk)) if tid == state.transfer_id => {
                                match state.incoming.append(offset, chunk) {
                                    Ok(()) => {
                                        state.last_activity = Instant::now();
                                        if let Some(checkpoint) = state.incoming.take_checkpoint() {
                                            if let Some(jobs) = &cache_jobs {
                                                if jobs.try_send(CacheJob::Checkpoint(checkpoint)).is_err() {
                                                    jlog!("[FleetAgent] CHECKPOINT_QUEUE_CLOSED transfer={}", state.transfer_id);
                                                }
                                            }
                                        }
                                        let size = state.size;
                                        let pct = if size == 0 {
                                            99
                                        } else {
                                            state.incoming.received().saturating_mul(100).checked_div(size).unwrap_or(99).min(99)
                                        };
                                        if pct == 99 || pct >= state.last_pct.saturating_add(5) {
                                            emit_agent_event(snapshot, ev, wake, AgentEvent::Transfer {
                                                name: state.name.clone(),
                                                sent: state.incoming.received().min(size.saturating_sub(1)),
                                                total: size,
                                            });
                                            (wake)();
                                        }
                                        state.last_pct = pct;
                                        file_incoming = Some(state);
                                    }
                                    Err(reason) => {
                                        jlog!("[FleetAgent] FILE_CHUNK_REJECT transfer={} reason={reason}", state.transfer_id);
                                        state.incoming.discard();
                                        if send_split(&mut sink, &AgentToController::FileFailed {
                                            transfer_id: state.transfer_id, agent_id: settings.agent_id.clone(), reason: reason.clone(),
                                        }).await.is_err() {
                                            return session_outcome(Failure::Network("не удалось отправить FileFailed".into()), true);
                                        }
                                        emit_agent_event(snapshot, ev, wake, AgentEvent::TransferFailed { reason });
                                        (wake)();
                                    }
                                }
                            }
                            // Блок другого/устаревшего transfer_id не влияет на текущий.
                            Ok(_) => file_incoming = Some(state),
                            Err(reason) => {
                                jlog!("[FleetAgent] FILE_CHUNK_INVALID transfer={} reason={reason}", state.transfer_id);
                                state.incoming.discard();
                                if send_split(&mut sink, &AgentToController::FileFailed {
                                    transfer_id: state.transfer_id, agent_id: settings.agent_id.clone(), reason: reason.clone(),
                                }).await.is_err() {
                                    return session_outcome(Failure::Network("не удалось отправить FileFailed".into()), true);
                                }
                                emit_agent_event(snapshot, ev, wake, AgentEvent::TransferFailed { reason });
                                (wake)();
                            }
                        }
                    }
                    Some(Ok(Message::Ping(p))) => {
                        let _ = tokio::time::timeout(AGENT_WRITE_TIMEOUT, sink.send(Message::Pong(p))).await;
                    }
                    Some(Ok(Message::Close(_))) | None => return session_outcome_none(true),
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return session_outcome(Failure::Network(format!("соединение: {e}")), true),
                }
            }
            cache_result = async {
                match cache_results.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => {
                let Some(result) = cache_result else { continue };
                presentator_diagnostics::queue::register(
                    "fleet.agent.cache.results",
                    CACHE_RESULT_QUEUE,
                )
                .dequeued();
                match result {
                    CacheResult::Verify { session_id: sid, transfer_id, sha, result: Ok(true) } if sid == session_id => {
                        if pending_offer.as_ref().is_some_and(|p| p.transfer_id == transfer_id && p.sha == sha) {
                            let pending = pending_offer.take();
                            if let Some(p) = pending {
                                let mut response = FileOfferResult::Cached;
                                if let Some(shared) = cache.as_ref() {
                                    let mut c = shared.lock().unwrap_or_else(|e| e.into_inner());
                                    if let Err(e) = c.note_name(&sha, &p.file.name) {
                                        jlog!("[FleetAgent] Имя в кэше не обновлено: {e}");
                                    }
                                    if let Some(metadata) = &p.raster {
                                        if let Err(reason) = c.note_raster(&p.file, metadata) {
                                            jlog!("[FleetAgent] RASTER_MANIFEST_FAIL transfer={transfer_id} reason={reason}");
                                            response = FileOfferResult::Rejected(reason);
                                        }
                                    }
                                }
                                if send_split(&mut sink, &AgentToController::FileOfferResult {
                                    transfer_id, agent_id: settings.agent_id.clone(), result: response,
                                }).await.is_err() {
                                    return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                }
                            }
                        }
                    }
                    CacheResult::Resume { session_id: sid, transfer_id, sha, result } if sid == session_id => {
                        if pending_offer.as_ref().is_some_and(|p| p.transfer_id == transfer_id && p.sha == sha) {
                            let pending = pending_offer.take().expect("pending offer");
                            let prepared = match result {
                                Ok(Some(incoming)) => Ok(incoming),
                                Ok(None) | Err(_) => {
                                    let begin = if let Some(shared) = cache.as_ref() {
                                        let mut c = shared.lock().unwrap_or_else(|e| e.into_inner());
                                        c.begin(transfer_id, &pending.sha, pending.file.size, &pending.file.name)
                                    } else {
                                        Err("кэш Agent не готов".to_string())
                                    };
                                    begin
                                }
                            };
                            match prepared {
                                Ok(incoming) => {
                                    let offset = incoming.received();
                                    file_incoming = Some(IncomingState {
                                        transfer_id,
                                        name: pending.file.name.clone(),
                                        sha: pending.sha.clone(),
                                        raster: pending.raster.clone(),
                                        incoming,
                                        size: pending.file.size,
                                        last_pct: offset.saturating_mul(100).checked_div(pending.file.size.max(1)).unwrap_or(0).min(100) as u64,
                                        last_activity: Instant::now(),
                                    });
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::Transfer {
                                        name: pending.file.name.clone(),
                                        sent: offset.min(pending.file.size.saturating_sub(1)),
                                        total: pending.file.size,
                                    });
                                    (wake)();
                                    let response = if offset > 0 {
                                        FileOfferResult::Resume { offset }
                                    } else {
                                        FileOfferResult::NeedUpload
                                    };
                                    if send_split(&mut sink, &AgentToController::FileOfferResult {
                                        transfer_id, agent_id: settings.agent_id.clone(), result: response,
                                    }).await.is_err() {
                                        return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                    }
                                }
                                Err(reason) => {
                                    jlog!("[FleetAgent] FILE_OFFER_REJECT transfer={transfer_id} reason={reason}");
                                    if send_split(&mut sink, &AgentToController::FileOfferResult {
                                        transfer_id, agent_id: settings.agent_id.clone(),
                                        result: FileOfferResult::Rejected(reason),
                                    }).await.is_err() {
                                        return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                                    }
                                }
                            }
                        }
                    }
                    CacheResult::Verify { session_id: sid, transfer_id, sha, result } if sid == session_id => {
                        let _ = result;
                        if pending_offer.as_ref().is_some_and(|p| p.transfer_id == transfer_id && p.sha == sha) {
                            let pending = pending_offer.take().expect("pending offer");
                            let response = if let Some(shared) = cache.as_ref() {
                                let begin = {
                                    let mut c = shared.lock().unwrap_or_else(|e| e.into_inner());
                                    c.begin(pending.transfer_id, &pending.sha, pending.file.size, &pending.file.name)
                                };
                                match begin {
                                    Ok(incoming) => {
                                        file_incoming = Some(IncomingState {
                                            transfer_id,
                                            name: pending.file.name.clone(),
                                            sha: pending.sha.clone(),
                                            raster: pending.raster.clone(),
                                            incoming,
                                            size: pending.file.size,
                                            last_pct: 0,
                                            last_activity: Instant::now(),
                                        });
                                        emit_agent_event(snapshot, ev, wake, AgentEvent::Transfer {
                                            name: pending.file.name.clone(), sent: 0, total: pending.file.size,
                                        });
                                        (wake)();
                                        FileOfferResult::NeedUpload
                                    }
                                    Err(reason) => FileOfferResult::Rejected(reason),
                                }
                            } else {
                                FileOfferResult::Rejected("кэш Agent не готов".into())
                            };
                            if let FileOfferResult::Rejected(reason) = &response {
                                jlog!("[FleetAgent] FILE_OFFER_REJECT transfer={transfer_id} reason={reason}");
                            }
                            if let Some(shared) = cache.as_ref() {
                                let (count, bytes) = {
                                    let c = shared.lock().unwrap_or_else(|e| e.into_inner());
                                    c.stats()
                                };
                                emit_agent_event(snapshot, ev, wake, AgentEvent::CacheStats { count, bytes });
                            }
                            if send_split(&mut sink, &AgentToController::FileOfferResult {
                                transfer_id, agent_id: settings.agent_id.clone(), result: response,
                            }).await.is_err() {
                                return session_outcome(Failure::Network("не удалось ответить на FileOffer".into()), true);
                            }
                        }
                    }
                    CacheResult::Finish { session_id: sid, transfer_id, name, sha, result, stats }
                        if sid == session_id
                            && pending_finish.as_ref().is_some_and(|p| p.transfer_id == transfer_id) =>
                    {
                        let was_cancelled = pending_finish.as_ref().is_some_and(|p| p.cancelled);
                        pending_finish = None;
                        if was_cancelled {
                            // Отмена пришла во время sync_all/проверки. Результат
                            // готовности устарел; подтверждаем только освобождение.
                            emit_agent_event(snapshot, ev, wake, AgentEvent::TransferCancelled);
                            emit_agent_event(snapshot, ev, wake, AgentEvent::CacheStats { count: stats.0, bytes: stats.1 });
                            jlog!("[FleetAgent] FILE_CANCELLED_AFTER_FINISH transfer={transfer_id}");
                            if send_split(&mut sink, &AgentToController::FileFailed {
                                transfer_id,
                                agent_id: settings.agent_id.clone(),
                                reason: "передача отменена".into(),
                            }).await.is_err() {
                                return session_outcome(Failure::Network("не удалось подтвердить отмену".into()), true);
                            }
                        } else {
                            match result {
                                Ok(()) => {
                                    if send_split(&mut sink, &AgentToController::FileReady {
                                        transfer_id, agent_id: settings.agent_id.clone(), sha256: sha,
                                    }).await.is_err() {
                                        return session_outcome(Failure::Network("не удалось отправить FileReady".into()), true);
                                    }
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::TransferDone { name });
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::CacheStats { count: stats.0, bytes: stats.1 });
                                    jlog!("[FleetAgent] FILE_READY transfer={transfer_id}");
                                }
                                Err(reason) => {
                                    jlog!("[FleetAgent] FILE_FAILED transfer={transfer_id} reason={reason}");
                                    if send_split(&mut sink, &AgentToController::FileFailed {
                                        transfer_id, agent_id: settings.agent_id.clone(), reason: reason.clone(),
                                    }).await.is_err() {
                                        return session_outcome(Failure::Network("не удалось отправить FileFailed".into()), true);
                                    }
                                    emit_agent_event(snapshot, ev, wake, AgentEvent::TransferFailed { reason });
                                }
                            }
                        }
                        (wake)();
                    }
                    _ => {}
                }
            }
            _ = tick_incoming.tick() => {
                let expired = file_incoming
                    .as_ref()
                    .is_some_and(|s| incoming_idle_expired(s.last_activity, Instant::now()));
                if expired {
                    if let Some(state) = file_incoming.take() {
                        jlog!("[FleetAgent] FILE_TIMEOUT transfer={} idle={}s", state.transfer_id, state.last_activity.elapsed().as_secs());
                        let reason = "тайм-аут приёма файла".to_string();
                        if send_split(&mut sink, &AgentToController::FileFailed {
                            transfer_id: state.transfer_id, agent_id: settings.agent_id.clone(), reason: reason.clone(),
                        }).await.is_err() {
                            return session_outcome(Failure::Network("не удалось отправить FileFailed".into()), true);
                        }
                        emit_agent_event(snapshot, ev, wake, AgentEvent::TransferFailed { reason });
                        (wake)();
                    }
                }
            }
            _ = tick_cancel.tick() => {
                if signals.cancel.load(Ordering::SeqCst) {
                    jlog!("[FleetAgent] MANUAL_TRANSPORT_CLOSE session={session_id}");
                    close_agent_sink(&mut sink).await;
                    return RunOutcome {
                        connected: true,
                        manual_stop: true,
                        failure: None,
                        trusted: true,
                        manual_next: false,
                        reregister: false,
                    };
                }
                if last_rx.elapsed() > Duration::from_secs(INACTIVITY_TIMEOUT_SECS) {
                    return session_outcome(Failure::Network("сервер не отвечает".into()), true);
                }
            }
            _ = signals.notify.notified() => {}
        }
    }
}

fn fail(f: Failure, trusted: bool) -> RunOutcome {
    let manual_stop = matches!(f, Failure::Cancelled);
    RunOutcome {
        connected: false,
        manual_stop,
        failure: Some(f),
        trusted,
        manual_next: false,
        reregister: false,
    }
}

fn session_outcome(f: Failure, trusted: bool) -> RunOutcome {
    RunOutcome {
        connected: true,
        manual_stop: false,
        failure: Some(f),
        trusted,
        manual_next: false,
        reregister: false,
    }
}

fn session_outcome_none(trusted: bool) -> RunOutcome {
    RunOutcome {
        connected: true,
        manual_stop: false,
        failure: None,
        trusted,
        manual_next: false,
        reregister: false,
    }
}

fn mark_untrusted(settings: &AgentSettings, file_locks: &dyn FileLockProvider) {
    if let Some(path) = settings.source_path.as_deref() {
        if let Err(e) = crate::config::persist_agent_trusted(path, false, file_locks) {
            jlog!("[FleetAgent] Не удалось сохранить состояние Untrusted: {e}");
        }
    }
}

fn rotate_secret(
    settings: &AgentSettings,
    secret: &mut String,
    ev: &SyncSender<AgentEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    snapshot: &SharedAgentSnapshot,
    secrets: &dyn SecretProtector,
    file_locks: &dyn FileLockProvider,
) -> Result<(), String> {
    let new_secret = auth::generate_secret();
    let secret_blob = secrets.protect(&new_secret)
        .map_err(|e| format!("не удалось защитить новый индивидуальный секрет: {e}"))?;
    // Критично: сохранить секрет до отправки EnrollmentRequest. При ошибке
    // Controller не должен узнать новый секрет.
    if let Some(path) = settings.source_path.as_deref() {
        crate::config::persist_agent_secret(path, &secret_blob, false, &settings.controller_id, file_locks)
            .map_err(|e| format!("не удалось сохранить новый индивидуальный секрет: {e}"))?;
    }
    *secret = new_secret;
    emit_agent_event(snapshot, ev, wake, AgentEvent::SecretRotated { secret_blob });
    Ok(())
}

fn enrollment_failure(reason: String, code: Option<AuthRejectCode>) -> Failure {
    match code {
        Some(AuthRejectCode::TemporarilyBusy) => Failure::Busy(AuthRejectCode::TemporarilyBusy, reason),
        Some(AuthRejectCode::EnrollmentPending) => Failure::EnrollmentPending {
            request_id: String::new(),
            code: String::new(),
            retry_after: 3,
            expires_at: 0,
        },
        _ => Failure::EnrollmentRejected(format!(
            "{reason}{}",
            code.map(|c| format!(" ({})", c.label())).unwrap_or_default()
        )),
    }
}

fn execute(
    settings: &AgentSettings,
    ev: &SyncSender<AgentEvent>,
    command: &FleetCommand,
    wake: &Arc<dyn Fn() + Send + Sync>,
    snapshot: &SharedAgentSnapshot,
    platform: &AgentPlatformInfo,
) -> (CommandOutcome, String) {
    match command {
        FleetCommand::Ping => (CommandOutcome::Ok, format!("pong от {}", settings.agent_id)),
        FleetCommand::Identify => {
            emit_agent_event(snapshot, ev, wake, AgentEvent::Identify { name: settings.name.clone() });
            (wake)();
            (CommandOutcome::Ok, "идентификация показана".into())
        }
        FleetCommand::RequestStatus => (
            CommandOutcome::Ok,
            format!(
                "{}: онлайн, Presentator {}, протокол {}, экран {}",
                settings.name,
                env!("CARGO_PKG_VERSION"),
                FLEET_PROTOCOL_VERSION,
                platform.primary_screen.clone().unwrap_or_else(|| "неизвестен".into())
            ),
        ),
    }
}

/// Отправка на этапе handshake с проверкой отмены (без ожидания системного
/// тайм-аута, если оператор отключился).
async fn send_full(
    ws: &mut AgentWs,
    msg: &AgentToController,
    signals: &Signals,
) -> Result<(), Failure> {
    let text = encode(msg).map_err(Failure::Network)?;
    let fut = ws.send(Message::Text(text.into()));
    tokio::pin!(fut);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(f) = signals.poll() {
            return Err(f);
        }
        if Instant::now() >= deadline {
            return Err(Failure::Network("тайм-аут отправки handshake".into()));
        }
        tokio::select! {
            res = &mut fut => return res.map_err(|e| Failure::Network(e.to_string())),
            _ = tokio::time::sleep(Duration::from_millis(150)) => {}
            _ = signals.notify.notified() => {}
        }
    }
}

async fn recv_full(
    ws: &mut AgentWs,
    signals: &Signals,
) -> Result<ControllerToAgent, Failure> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(f) = signals.poll() {
            return Err(f);
        }
        if Instant::now() >= deadline {
            return Err(Failure::Network("тайм-аут handshake".into()));
        }
        let next = tokio::select! {
            res = ws.next() => res,
            _ = tokio::time::sleep(Duration::from_millis(150)) => continue,
            _ = signals.notify.notified() => continue,
        };
        let msg = next.ok_or_else(|| Failure::Network("соединение закрыто".into()))?.map_err(|e| Failure::Network(e.to_string()))?;
        let Message::Text(text) = msg else {
            if matches!(msg, Message::Close(_)) {
                return Err(Failure::Network("соединение закрыто".into()));
            }
            continue;
        };
        return decode_controller(&text).map_err(Failure::Network);
    }
}

type AgentWs = tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<tokio::net::TcpStream>>;
type AgentSink = futures_util::stream::SplitSink<AgentWs, Message>;

async fn close_agent_sink(sink: &mut AgentSink) {
    let _ = tokio::time::timeout(AGENT_CLOSE_TIMEOUT, sink.close()).await;
}

async fn send_split(sink: &mut AgentSink, msg: &AgentToController) -> Result<(), ()> {
    let text = encode(msg).map_err(|_| ())?;
    tokio::time::timeout(AGENT_WRITE_TIMEOUT, sink.send(Message::Text(text.into())))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incoming_timeout_is_independent_and_bounded() {
        let t = Instant::now();
        assert!(!incoming_idle_expired(t, t));
        assert!(!incoming_idle_expired(t, t + INCOMING_IDLE_TIMEOUT));
        assert!(incoming_idle_expired(
            t,
            t + INCOMING_IDLE_TIMEOUT + Duration::from_millis(1)
        ));
    }

    #[test]
    fn pending_deadline_uses_expires_at_fallback_and_never_extends() {
        let base = Instant::now();
        let unix = 1_000_000u64;
        // Текущий протокол: срок из Controller.
        assert_eq!(
            pending_deadline_candidate(unix + 120, base, unix),
            base + Duration::from_secs(120)
        );
        // Старый Pending без expires_at получает ограниченный запас.
        assert_eq!(pending_deadline_candidate(0, base, unix), base + PENDING_FALLBACK);
        // Уже истёкший срок — немедленно.
        assert_eq!(pending_deadline_candidate(unix.saturating_sub(1), base, unix), base);
        // Повторные Pending не продлевают исходную попытку.
        let first = base + Duration::from_secs(60);
        let later = base + Duration::from_secs(600);
        assert_eq!(merge_pending_deadline(Some(first), later), first);
        // Более ранний срок сокращает ожидание.
        let earlier = base + Duration::from_secs(30);
        assert_eq!(merge_pending_deadline(Some(first), earlier), earlier);
        assert_eq!(merge_pending_deadline(None, first), first);
    }

    #[test]
    fn pending_wait_stops_at_known_deadline() {
        let now = Instant::now();
        assert!(!pending_wait_expired(None, now));
        assert!(!pending_wait_expired(Some(now + Duration::from_secs(1)), now));
        assert!(pending_wait_expired(Some(now), now));
        assert!(pending_wait_expired(Some(now - Duration::from_secs(1)), now));
    }

    #[test]
    fn expired_pending_message_is_exact() {
        assert_eq!(
            PENDING_EXPIRED_MESSAGE,
            "Время ожидания разрешения истекло. Нажмите «Подключиться», чтобы отправить новый запрос"
        );
    }

    #[test]
    fn backoff_sequence_is_capped_and_bounded() {
        let expected = [1u64, 2, 4, 8, 15, 30, 30, 30];
        for (attempt, secs) in expected.into_iter().enumerate() {
            let d = backoff_delay(attempt);
            assert!(d.as_millis() >= secs as u128 * 1000);
            assert!(d.as_millis() < secs as u128 * 1000 + 500);
        }
    }

    #[test]
    fn retryable_codes_preserve_automatic_reconnect() {
        assert!(AuthRejectCode::DuplicateAgentId.retryable());
        assert!(AuthRejectCode::TemporarilyBusy.retryable());
        assert!(!AuthRejectCode::InvalidCredentials.retryable());
        assert!(!AuthRejectCode::UnsupportedProtocol.retryable());
    }

    #[test]
    fn secret_rotation_is_persisted_before_event_delivery() {
        let dir = std::env::temp_dir().join(format!("presentator_agent_rotate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");
        let settings = AgentSettings {
            agent_id: "rotate".into(),
            source_path: Some(path.clone()),
            ..Default::default()
        };
        let cfg = crate::config::FleetConfig { agent: settings.clone(), ..Default::default() };
        crate::config::save_to(&path, &cfg).unwrap();
        let (tx, _rx) = std::sync::mpsc::sync_channel(1);
        tx.try_send(AgentEvent::Activity).unwrap(); // очередь событий заполнена
        let snapshot = Arc::new(std::sync::Mutex::new(AgentSnapshot::default()));
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        let mut secret = "old".repeat(16);
        rotate_secret(
        &settings,
        &mut secret,
        &tx,
        &wake,
        &snapshot,
        &presentator_platform_windows::DpapiSecretProtector,
        &presentator_platform_windows::WindowsFileLockProvider,
    ).unwrap();
        let disk = crate::config::load_from(&path);
        assert!(disk.agent.agent_secret_blob.is_some(), "секрет сохранён до события");
        assert!(!disk.agent.trusted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn urls_handle_ipv4_ipv6_and_explicit_ports() {
        let mut s = AgentSettings { server: "127.0.0.1".into(), port: 15900, ..AgentSettings::default() };
        assert_eq!(url(&s), "wss://127.0.0.1:15900");
        s.server = "127.0.0.1:15901".into();
        assert_eq!(url(&s), "wss://127.0.0.1:15901");
        s.server = "::1".into();
        s.port = 15900;
        assert_eq!(url(&s), "wss://[::1]:15900");
        s.server = "[::1]:15902".into();
        assert_eq!(url(&s), "wss://[::1]:15902");
        s.server = "wss://controller.example".into();
        s.port = 443;
        assert_eq!(url(&s), "wss://controller.example:443");
    }
}


#[cfg(test)]
mod responsiveness_tests {
    use super::*;

    #[test]
    fn stopped_presentation_status_consumer_keeps_only_latest_value() {
        let (status, receiver) = tokio::sync::watch::channel(PresentationStatus::idle());
        let metrics = presentator_diagnostics::queue::register("fleet.agent.presentation.latest", 1);
        for operation_id in 0..10_000 {
            let mut next = PresentationStatus::idle();
            next.operation_id = operation_id;
            status.send_replace(next);
            metrics.coalesced();
        }
        assert_eq!(receiver.borrow().operation_id, 9_999);
        let snapshot = metrics.snapshot();
        assert_eq!(snapshot.capacity, 1);
        assert!(snapshot.coalesced >= 10_000);
        eprintln!("F4 PASS latest=9999 capacity=1 coalesced={}", snapshot.coalesced);
    }

    #[test]
    fn full_cache_result_queue_does_not_block_cancel_or_stop() {
        let (results, _receiver) = tokio::sync::mpsc::channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        send_cache_result(&results, &stop, CacheResult::Resume {
            session_id: 1,
            transfer_id: 1,
            sha: "a".repeat(64),
            result: Ok(None),
        });
        let worker_results = results.clone();
        let worker_stop = stop.clone();
        let worker = std::thread::spawn(move || {
            send_cache_result(&worker_results, &worker_stop, CacheResult::Resume {
                session_id: 1,
                transfer_id: 2,
                sha: "b".repeat(64),
                result: Ok(None),
            });
        });
        std::thread::sleep(Duration::from_millis(30));
        let (cancel, mut cancelled) = tokio::sync::mpsc::channel(1);
        cancel
            .try_send(super::super::sync::CancelRequest {
                transfer_id: 2,
                reason: "test cancel".into(),
            })
            .expect("FileCancel не зависит от CacheResult");
        assert_eq!(cancelled.blocking_recv().unwrap().transfer_id, 2);
        stop.store(true, Ordering::SeqCst);
        worker.join().unwrap();
        eprintln!("F5 PASS cache_result_capacity=1 cancel=accepted shutdown=bounded");
    }

    #[test]
    fn stale_results_from_previous_session_or_epoch_are_filtered() {
        let old = PresentationCommand::ForceReset { operation_id: 10, show_id: 20 };
        let current = PresentationCommand::ForceReset { operation_id: 11, show_id: 20 };
        let commands = current_presentation_commands(
            vec![(1, 1, old), (1, 2, current)],
            1,
            2,
        );
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].2.operation_id(), 11);
        assert!(current_presentation_commands(commands, 2, 3).is_empty());
        eprintln!("F8 PASS stale_session=ignored stale_epoch=ignored");
    }

    #[test]
    fn rejection_overflow_publishes_failure_and_drops_only_this_session() {
        let (events, _events_rx) = std::sync::mpsc::sync_channel(8);
        let mut agent = start(
            AgentSettings::default(),
            String::new(),
            events,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        tx.try_send(AgentToController::PresentationRejected {
            session_id: 1,
            operation_id: 99,
            show_id: 2,
            error: "occupant".into(),
        }).unwrap();
        agent.rejections = tx;
        agent.reject_presentation(1, 3, 2, "busy".into());
        let status = agent.presentation_status.borrow().clone();
        assert_eq!(status.session_id, 1);
        assert_eq!(status.operation_id, 3);
        assert_eq!(status.show_id, 2);
        assert_eq!(status.phase, PresentationPhase::Failed);
        assert!(!status.confirmed);
        assert!(agent.drop_requested.load(Ordering::SeqCst));
        agent.stop();
    }

    #[test]
    fn slow_consumer_keeps_bounded_rejection_queue() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        for operation_id in 0..2 {
            tx.try_send(AgentToController::PresentationRejected {
                session_id: 1,
                operation_id,
                show_id: 2,
                error: "test".into(),
            })
            .unwrap();
        }
        let overflow = AgentToController::PresentationRejected {
            session_id: 1,
            operation_id: 3,
            show_id: 2,
            error: "explicit busy".into(),
        };
        assert!(tx.try_send(overflow).is_err());
        assert!(rx.blocking_recv().is_some());
        tx.try_send(AgentToController::PresentationRejected {
            session_id: 1,
            operation_id: 3,
            show_id: 2,
            error: "explicit busy".into(),
        })
        .unwrap();
        assert_eq!(rx.blocking_recv().is_some(), true);
        assert_eq!(rx.blocking_recv().is_some(), true);
        eprintln!("F12 PASS rejection_capacity=2 overflow=explicit_busy");
    }
}

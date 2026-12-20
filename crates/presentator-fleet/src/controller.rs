//! Управляющий сервер агентов: WSS/TLS, первичная регистрация по приглашению,
//! индивидуальная HMAC-авторизация, heartbeat, диагностические команды.

use super::auth;
use super::protocol::{
    encode, AgentToController, AuthRejectCode, ChairmanAuthorityAck, ChairmanAuthorityState,
    ChairmanInputMode, ChairmanNavigationEvent, ChairmanVideoCommand, ChairmanMediaCommand, CommandOutcome, ControllerToAgent,
    DisconnectReason, FileMeta, FleetCommand, InteractiveIntent, InteractiveIntentAck, PresentationCommand, PresentationPhase, PresentationStatus, SceneState,
    FLEET_PROTOCOL_VERSION,
    COMMAND_TIMEOUT_SECS, HANDSHAKE_TIMEOUT_SECS, HEARTBEAT_SECS, INACTIVITY_TIMEOUT_SECS,
    MAX_MESSAGE_BYTES,
};
use super::registry::{AgentConnectionState, AgentRecord as Record};
use super::tls::ControllerIdentity;
use super::trust::{AuthCheck, EnrollmentAttempt, EnrollmentDecision, EnrollmentFailure, SecurityStore, SessionState};
use super::ControllerSettings;
use presentator_diagnostics::jlog;
use presentator_core::material::{DisplayMode, MaterialKind};
use futures_util::{SinkExt, StreamExt};
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, OwnedSemaphorePermit, Semaphore};
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

/// Одновременных незавершённых (ещё не авторизованных) соединений.
const MAX_UNAUTH: usize = 32;
/// Предел одновременных handshake с одного IP. Выше десяти локальных агентов,
/// но не даёт одному IP бесконечно обходить rate limit параллельными попытками.
pub const MAX_UNAUTH_PER_IP: usize = 12;
const MAX_PENDING_COMMANDS: usize = 512;
/// Верхняя граница одновременных авторизованных сессий (реестр тоже ограничен).
const MAX_SESSIONS: usize = 256;
/// Ограниченная очередь событий Controller → GUI. Потеря события не критична:
/// GUI сверяется с `ControllerSnapshot`.
pub const EVENT_QUEUE: usize = 1024;
/// Верхняя граница именно оперативного снимка; постоянное доверие хранится
/// отдельно и этой очисткой не затрагивается.
pub const MAX_OPERATIONAL_AGENTS: usize = 512;
/// Сколько IP с неудачными попытками помнить.
const MAX_FAIL_IPS: usize = 1024;
const FAIL_WINDOW: Duration = Duration::from_secs(60);
/// После пяти неудачных попыток с одного IP новые попытки временно отклоняются.
const MAX_FAILS_PER_WINDOW: usize = 5;
/// Периодичность проверки тайм-аутов команд: постоянный interval, не sleep в select.
const COMMAND_SWEEP: Duration = Duration::from_millis(250);
/// Предел одной сетевой записи: зависший агент не должен блокировать сессию.
const WS_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
/// Сколько ждать отправки Close при завершении.
const WS_CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// Очередь критических внутренних событий (регистрация, отключение, ошибки, результаты).
const INTERNAL_QUEUE: usize = 2048;
/// Ограниченная очередь управляющих операций GUI. Отдельный диспетчер
/// перекладывает их в сервер, поэтому GUI никогда не ждёт освобождения очереди.
const CONTROL_QUEUE: usize = 64;
const EMERGENCY_QUEUE: usize = 16;
/// Отдельная очередь подтверждений управляющих операций. GUI вычитывает её
/// каждый кадр, поэтому переполнение общего канала событий её не затрагивает.
const CONTROL_RESULTS: usize = 256;
/// Heartbeat-активность можно терять при переполнении — это не критическое событие.
const ACTIVITY_QUEUE: usize = 256;
const INTERACTIVE_INTENT_RATE_LIMIT: usize = 32;
const INTERACTIVE_INTENT_RATE_WINDOW: Duration = Duration::from_secs(1);

/// События сервера → GUI.
#[allow(clippy::large_enum_variant)]
pub enum FleetEvent {
    ServerStarted { address: String },
    ServerError { message: String },
    ServerStopped,
    AgentUpsert(Record),
    AgentOffline { agent_id: String, session_id: u64, error: String },
    AgentActivity { agent_id: String, session_id: u64, heartbeat: bool },
    AgentRejected { agent_id: String, name: String, address: String, reason: String, incompatible: bool },
    AgentRemoved { agent_id: String },
    PresentationState { agent_id: String, status: PresentationStatus },
    /// 8.11: фактическое состояние сцены после команды Agent.
    SceneStatus {
        agent_id: String,
        session_id: u64,
        operation_id: u64,
        accepted: bool,
        applied: bool,
        scene: SceneState,
        error: Option<String>
    },
    ShowReturnRequest { agent_id: String, session_id: u64, show_id: u64, intent_seq: u64 },
    ChairmanNavigation {
        agent_id: String,
        session_id: u64,
        event: ChairmanNavigationEvent
    },
    /// Намерение председателя для активного группового видео.
    ChairmanVideoCommand {
        agent_id: String,
        session_id: u64,
        command: ChairmanVideoCommand
    },
    /// 6.7.4: председатель управляет встроенным медиа.
    ChairmanMediaCommand {
        agent_id: String,
        session_id: u64,
        command: ChairmanMediaCommand
    },
    /// Сервер поставил полномочия в очередь конкретной сессии Agent либо
    /// отклонил отправку. Это ещё не подтверждение применения Agent.
    ChairmanAuthorityDelivery {
        agent_id: String,
        session_id: u64,
        state: Option<ChairmanAuthorityState>,
        result: Result<(), String>
    },
    /// Agent применил или отклонил полномочия после проверки runtime.
    ChairmanAuthorityAck {
        agent_id: String,
        session_id: u64,
        ack: ChairmanAuthorityAck,
        input_mode: ChairmanInputMode,
    },
    /// 14.0: отправитель определён авторизованной session, а не payload.
    InteractiveIntent {
        agent_id: String,
        session_id: u64,
        intent: InteractiveIntent,
    },
    /// Команда показа отклонена до/вместо изменения физического состояния.
    PresentationRejected {
        agent_id: String,
        session_id: u64,
        operation_id: u64,
        show_id: u64,
        error: String,
    },
    ControlResult {
        op_id: u64,
        agent_id: String,
        action: String,
        ok: bool,
        message: String,
    },
    CommandResult {
        command_id: u64,
        agent_id: String,
        session_id: u64,
        command: FleetCommand,
        outcome: CommandOutcome,
        message: String,
        rtt_ms: Option<u64>,
    },
}

/// Авторитетный снимок состояния Controller. GUI периодически сверяется с ним,
/// поэтому потеря отдельного события (ограниченная очередь) не оставляет
/// устройство в неверном состоянии.
#[derive(Clone, Debug, Default)]
pub struct ControllerSnapshot {
    pub running: bool,
    pub address: String,
    pub server_error: String,
    pub agents: HashMap<String, Record>,
    pub results: HashMap<String, String>,
    pub presentations: HashMap<String, PresentationStatus>,
    pub scenes: HashMap<String, (u64, SceneState)>,
}

/// Итог управляющей операции. Хранится в отдельной ограниченной очереди
/// результата, независимой от общего потока событий GUI, поэтому переполнение
/// `FleetEvent` не теряет подтверждение.
#[derive(Clone, Debug)]
pub struct ControlResultRecord {
    pub op_id: u64,
    pub agent_id: String,
    pub action: String,
    pub ok: bool,
    pub message: String,
}

type SharedControlResults = Arc<Mutex<VecDeque<ControlResultRecord>>>;
/// Незавершённые операции: op_id → (действие, AgentId). Нужны, чтобы при
/// остановке сервера выдать конечный статус, а не оставить GUI в ожидании.
type SharedControlOps = Arc<Mutex<HashMap<u64, (String, String)>>>;

type SharedSnapshot = Arc<Mutex<ControllerSnapshot>>;

fn push_control_result(
    results: &SharedControlResults,
    ops: &SharedControlOps,
    record: ControlResultRecord,
) {
    ops.lock().unwrap_or_else(|e| e.into_inner()).remove(&record.op_id);
    let mut q = results.lock().unwrap_or_else(|e| e.into_inner());
    q.push_back(record);
    while q.len() > CONTROL_RESULTS {
        q.pop_front();
    }
}

fn emit_control_result(
    results: &SharedControlResults,
    ops: &SharedControlOps,
    ev: &SyncSender<FleetEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    record: ControlResultRecord,
) {
    let event = FleetEvent::ControlResult {
        op_id: record.op_id,
        agent_id: record.agent_id.clone(),
        action: record.action.clone(),
        ok: record.ok,
        message: record.message.clone(),
    };
    push_control_result(results, ops, record);
    emit(ev, wake, event);
}

/// Завершить все ещё не подтверждённые операции (остановка/авария сервера).
fn finish_control_ops(
    results: &SharedControlResults,
    ops: &SharedControlOps,
    ev: Option<&SyncSender<FleetEvent>>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    message: &str,
) {
    let pending: Vec<(u64, (String, String))> = {
        let mut guard = ops.lock().unwrap_or_else(|e| e.into_inner());
        guard.drain().collect()
    };
    for (op_id, (action, agent_id)) in pending {
        let record = ControlResultRecord {
            op_id,
            agent_id,
            action,
            ok: false,
            message: message.to_string(),
        };
        push_control_result(results, ops, record.clone());
        if let Some(ev) = ev {
            emit(
                ev,
                wake,
                FleetEvent::ControlResult {
                    op_id: record.op_id,
                    agent_id: record.agent_id,
                    action: record.action,
                    ok: record.ok,
                    message: record.message,
                },
            );
        }
    }
}


fn snapshot_lock(shared: &SharedSnapshot) -> std::sync::MutexGuard<'_, ControllerSnapshot> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn snapshot_server_started(shared: &SharedSnapshot, address: &str) {
    let mut s = snapshot_lock(shared);
    s.running = true;
    s.address = address.to_string();
    s.server_error.clear();
}

fn snapshot_server_failed(shared: &SharedSnapshot, error: &str) {
    let mut s = snapshot_lock(shared);
    s.running = false;
    s.server_error = error.to_string();
}

fn snapshot_server_stopped(shared: &SharedSnapshot) {
    let mut s = snapshot_lock(shared);
    s.running = false;
    // Не затираем причину аварийной остановки: snapshot_server_stopped
    // вызывается и после критического overflow. Нормальная остановка имеет
    // пустой server_error; новый запуск очищает его в snapshot_server_started.
    for rec in s.agents.values_mut() {
        if rec.state == AgentConnectionState::Online {
            rec.state = AgentConnectionState::Offline;
            rec.session_id = 0;
            rec.last_error = "сервер остановлен".into();
        }
    }
    for status in s.presentations.values_mut() {
        status.confirmed = false;
    }
}

fn snapshot_upsert(shared: &SharedSnapshot, record: Record) {
    let mut s = snapshot_lock(shared);
    s.agents.insert(record.agent_id.clone(), record);
    while s.agents.len() > MAX_OPERATIONAL_AGENTS {
        let victim = s
            .agents
            .iter()
            .filter(|(_, r)| r.state != AgentConnectionState::Online)
            .min_by_key(|(_, r)| r.last_seen.or(r.connected_at).unwrap_or(Instant::now()))
            .map(|(id, _)| id.clone());
        match victim {
            Some(id) => {
                s.agents.remove(&id);
            }
            None => break,
        }
    }
}

fn snapshot_activity(shared: &SharedSnapshot, agent_id: &str, session_id: u64, heartbeat: bool) {
    let mut s = snapshot_lock(shared);
    if let Some(rec) = s.agents.get_mut(agent_id) {
        if rec.session_id == session_id {
            let now = Instant::now();
            rec.last_seen = Some(now);
            if heartbeat {
                rec.last_heartbeat = Some(now);
            }
        }
    }
}

/// Идемпотентно переводит именно эту сессию в Offline. Старое событие не
/// затрагивает новую сессию с тем же AgentId.
fn snapshot_offline(shared: &SharedSnapshot, agent_id: &str, session_id: u64, error: &str) {
    let mut s = snapshot_lock(shared);
    if let Some(rec) = s.agents.get_mut(agent_id) {
        if rec.session_id == session_id {
            rec.state = AgentConnectionState::Offline;
            rec.session_id = 0;
            rec.last_error = error.to_string();
            if let Some(status) = s.presentations.get_mut(agent_id) {
                status.confirmed = false;
            }
        }
    }
}

fn snapshot_presentation(shared: &SharedSnapshot, agent_id: &str, session_id: u64, mut status: PresentationStatus) {
    let mut s = snapshot_lock(shared);
    if s.agents.get(agent_id).is_some_and(|rec| rec.session_id == session_id) {
        status.session_id = session_id;
        status.confirmed = true;
        // Подтверждение освобождения прежнего show_id не подменяет текущий B.
        if super::protocol::is_release_of_other_show(s.presentations.get(agent_id), &status) {
            return;
        }
        s.presentations.insert(agent_id.to_string(), status);
    }
}

fn snapshot_remove(shared: &SharedSnapshot, agent_id: &str) {
    let mut s = snapshot_lock(shared);
    s.agents.remove(agent_id);
    s.results.remove(agent_id);
    s.presentations.remove(agent_id);
}

fn snapshot_rename(shared: &SharedSnapshot, agent_id: &str, name: &str) -> Option<Record> {
    let mut s = snapshot_lock(shared);
    let rec = s.agents.get_mut(agent_id)?;
    rec.name = name.to_string();
    Some(rec.clone())
}

fn snapshot_result(shared: &SharedSnapshot, agent_id: &str, session_id: u64, text: String) {
    let mut s = snapshot_lock(shared);
    if let Some(rec) = s.agents.get_mut(agent_id) {
        if rec.session_id == session_id {
            rec.last_result = text.chars().take(512).collect();
        }
    }
    s.results.insert(agent_id.to_string(), text);
    if s.results.len() > MAX_PENDING_COMMANDS {
        let known: std::collections::HashSet<String> = s.agents.keys().cloned().collect();
        s.results.retain(|id, _| known.contains(id));
    }
}

fn snapshot_ping(shared: &SharedSnapshot, agent_id: &str, session_id: u64, rtt_ms: u64) {
    let mut s = snapshot_lock(shared);
    if let Some(rec) = s.agents.get_mut(agent_id) {
        if rec.session_id == session_id {
            rec.ping_ms = Some(rtt_ms);
            rec.last_seen = Some(Instant::now());
        }
    }
}

/// Ограниченная доставка в GUI: критические состояния всё равно доступны через
/// `ControllerSnapshot`, поэтому переполнение не теряет итоговый статус.
static EVENT_OVERFLOWS: AtomicU64 = AtomicU64::new(0);
static CRITICAL_OVERFLOW: AtomicBool = AtomicBool::new(false);

/// Явный счётчик событий, не поместившихся в ограниченный канал. Overflow
/// виден в FleetSnapshot и журнале; snapshot остаётся механизмом reconciliation.
pub fn event_overflows() -> u64 {
    EVENT_OVERFLOWS.load(Ordering::SeqCst)
}

fn emit(ev: &SyncSender<FleetEvent>, wake: &Arc<dyn Fn() + Send + Sync>, event: FleetEvent) {
    // В async сетевом цикле нельзя блокироваться на GUI. Восстановимая
    // telemetry coalesced; переполнение невосстановимого события прекращает
    // текущий Controller, чтобы не выдать неизвестный результат за успех.
    match ev.try_send(event) {
        Ok(()) => {}
        Err(TrySendError::Full(event)) => {
            EVENT_OVERFLOWS.fetch_add(1, Ordering::SeqCst);
            let recoverable = matches!(
                &event,
                FleetEvent::AgentActivity { .. } | FleetEvent::ControlResult { .. }
            );
            if recoverable {
                jlog!("[FleetController] Восстановимое событие пропущено; overflow зафиксирован, snapshot восстанавливает состояние");
            } else {
                CRITICAL_OVERFLOW.store(true, Ordering::SeqCst);
                jlog!("[FleetController] Критическое событие не доставлено; Controller будет остановлен для reconciliation");
            }
        }
        Err(TrySendError::Disconnected(_)) => {}
    }
    (wake)();
}

fn critical_overflow() -> bool {
    CRITICAL_OVERFLOW.load(Ordering::SeqCst)
}

#[cfg(debug_assertions)]
pub fn diagnostic_abnormal_stop_preserves_error() -> bool {
    let snapshot: SharedSnapshot = Arc::new(Mutex::new(ControllerSnapshot::default()));
    snapshot_server_failed(&snapshot, "critical overflow");
    snapshot_server_stopped(&snapshot);
    let error = snapshot_lock(&snapshot).server_error.clone();
    error == "critical overflow"
}

fn reset_critical_overflow() {
    CRITICAL_OVERFLOW.store(false, Ordering::SeqCst);
}

enum ControllerReq {
    Send { agents: Vec<String>, command: FleetCommand },
    Presentation { targets: Vec<(String, u64)>, command: PresentationCommand },
    Scene { targets: Vec<(String, u64)>, operation_id: u64, scene: SceneState },
    ShowReturn { agent_id: String, session_id: u64, state: Option<super::protocol::ShowReturnState> },
    ChairmanAuthority { agent_id: String, session_id: u64, state: Option<ChairmanAuthorityState> },
    InteractiveAck { agent_id: String, session_id: u64, ack: InteractiveIntentAck },
    Disconnect { op_id: u64, agent_id: String, reply: Option<oneshot::Sender<Result<(), String>>> },
    Remove { op_id: u64, agent_id: String, reply: Option<oneshot::Sender<Result<(), String>>> },
    Rename {
        op_id: u64,
        agent_id: String,
        name: String,
        reply: Option<oneshot::Sender<Result<(), String>>>,
    },
    ResetName { op_id: u64, agent_id: String, reply: Option<oneshot::Sender<Result<(), String>>> },
}

/// Ручка сервера для GUI. Отмена приоритетная (AtomicBool + Notify), без ожидания.
pub struct ControllerHandle {
    req: mpsc::Sender<ControllerReq>,
    emergency_req: mpsc::Sender<ControllerReq>,
    control_tx: std::sync::mpsc::SyncSender<ControllerReq>,
    control_results: SharedControlResults,
    control_ops: SharedControlOps,
    next_op: Arc<AtomicU64>,
    manual_policy: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    notify: Arc<NotifyWrapper>,
    done: Arc<AtomicBool>,
    snapshot: SharedSnapshot,
}

/// Тонкая обёртка, чтобы не тянуть tokio::sync::Notify в публичный API.
struct NotifyWrapper(tokio::sync::Notify);

impl ControllerHandle {
    pub fn send_command(&self, agents: Vec<String>, command: FleetCommand) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("сервер остановлен".into());
        }
        self.req.try_send(ControllerReq::Send { agents, command }).map_err(|_| "очередь сервера заполнена".to_string())
    }

    fn send_presentation(&self, targets: Vec<(String, u64)>, command: PresentationCommand) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("сервер остановлен".into());
        }
        // Сессия выбрана вызывающим кодом при формировании команды. Повторно
        // по AgentId она не выбирается: reconnect не переадресует ожидание.
        let emergency = matches!(command, PresentationCommand::ForceReset { .. });
        let tx = if emergency { &self.emergency_req } else { &self.req };
        tx.try_send(ControllerReq::Presentation { targets, command })
            .map_err(|_| "очередь сервера заполнена".to_string())
    }

    pub fn open_presentation(&self, targets: Vec<(String, u64)>, operation_id: u64, show_id: u64, file: FileMeta) -> Result<(), String> {
        self.open_presentation_with_mode(targets, operation_id, show_id, file, DisplayMode::Native)
    }

    pub fn open_presentation_with_mode(&self, targets: Vec<(String, u64)>, operation_id: u64, show_id: u64, file: FileMeta, display_mode: DisplayMode) -> Result<(), String> {
        self.send_presentation(targets, PresentationCommand::Open { operation_id, show_id, file, display_mode })
    }

    pub fn open_raster_presentation(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        show_id: u64,
        file: FileMeta,
        slide: u32,
        total_slides: u32,
        profile: String,
        export_version: u32,
    ) -> Result<(), String> {
        self.send_presentation(targets, PresentationCommand::OpenRaster {
            operation_id,
            show_id,
            file,
            slide,
            total_slides,
            profile,
            export_version,
        })
    }

    pub fn prepare_pse(&self, targets: Vec<(String, u64)>, file: FileMeta) -> Result<(), String> {
        self.send_presentation(targets, PresentationCommand::PsePrepare { operation_id: 0, file })
    }

    pub fn close_presentation(&self, targets: Vec<(String, u64)>, operation_id: u64, show_id: u64) -> Result<(), String> {
        self.send_presentation(targets, PresentationCommand::Close { operation_id, show_id })
    }

    pub fn force_reset_presentation(&self, agent_id: String, session_id: u64, operation_id: u64, show_id: u64) -> Result<(), String> {
        self.send_presentation(
            vec![(agent_id, session_id)],
            PresentationCommand::ForceReset { operation_id, show_id },
        )
    }

    /// 8.11: сцена Agent не требует show_id.
    pub fn send_scene(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        scene: SceneState,
    ) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("сервер остановлен".into());
        }
        self.req
            .try_send(ControllerReq::Scene { targets, operation_id, scene })
            .map_err(|_| "очередь сервера заполнена".to_string())
    }

    pub fn go_to_slide(&self, targets: Vec<(String, u64)>, operation_id: u64, show_id: u64, slide_number: u32) -> Result<(), String> {
        self.send_presentation(targets, PresentationCommand::GoToSlide { operation_id, show_id, slide_number })
    }

    pub fn pse_go_to(&self, targets: Vec<(String, u64)>, operation_id: u64, show_id: u64, slide_number: u32, semantic_step: Option<i32>) -> Result<(), String> {
        self.send_presentation(targets, PresentationCommand::PseGoTo { operation_id, show_id, slide_number, semantic_step })
    }

    /// 6.7.3: абсолютное управление встроенным медиа Native PowerPoint.
    pub fn media_control(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        show_id: u64,
        presentation_sha256: String,
        slide_number: u32,
        shape_id: i32,
        control: super::protocol::MediaControl,
        media: Option<presentator_core::interactive::MediaIdentity>
    ) -> Result<(), String> {
        self.send_presentation(
            targets,
            PresentationCommand::MediaControl {
                operation_id,
                show_id,
                presentation_sha256,
                slide_number,
                shape_id,
                control,
                media
            }
        )
    }

    /// 6.7.2: абсолютный переход к шагу анимации Native PowerPoint.
    pub fn go_to_click(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        show_id: u64,
        slide_number: u32,
        click_index: i32,
        absolute: bool
    ) -> Result<(), String> {
        self.send_presentation(
            targets,
            PresentationCommand::GoToClick {
                operation_id,
                show_id,
                slide_number,
                click_index,
                absolute
            }
        )
    }

    /// 6.6.4: прямое действие Native PowerPoint без ClickIndex.
    pub fn native_action(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        show_id: u64,
        action: super::protocol::NativeAction
    ) -> Result<(), String> {
        self.send_presentation(
            targets,
            PresentationCommand::NativeAction {
                operation_id,
                show_id,
                action
            }
        )
    }

    pub fn video_control(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        show_id: u64,
        control: super::protocol::VideoControl
    ) -> Result<(), String> {
        self.send_presentation(targets, PresentationCommand::VideoControl { operation_id, show_id, control })
    }

    pub fn send_show_return(
        &self,
        agent_id: String,
        session_id: u64,
        state: Option<super::protocol::ShowReturnState>
    ) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("сервер остановлен".into());
        }
        self.req.try_send(ControllerReq::ShowReturn { agent_id, session_id, state })
            .map_err(|_| "очередь сервера заполнена".to_string())
    }

    pub fn send_chairman_authority(
        &self,
        agent_id: String,
        session_id: u64,
        state: Option<ChairmanAuthorityState>
    ) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("сервер остановлен".into());
        }
        self.req.try_send(ControllerReq::ChairmanAuthority { agent_id, session_id, state })
            .map_err(|_| "очередь сервера заполнена".to_string())
    }

    pub fn send_interactive_intent_ack(
        &self,
        agent_id: String,
        session_id: u64,
        ack: InteractiveIntentAck,
    ) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("сервер остановлен".into());
        }
        self.req
            .try_send(ControllerReq::InteractiveAck { agent_id, session_id, ack })
            .map_err(|_| "очередь сервера заполнена".to_string())
    }

    fn next_op(&self) -> u64 {
        self.next_op.fetch_add(1, Ordering::SeqCst)
    }

    fn control_send(
        &self,
        op_id: u64,
        action: &str,
        agent_id: &str,
        req: ControllerReq,
    ) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("сервер остановлен".into());
        }
        self.control_ops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(op_id, (action.to_string(), agent_id.to_string()));
        match self.control_tx.try_send(req) {
            Ok(()) => Ok(()),
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                self.control_ops
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&op_id);
                Err("очередь управления заполнена; повторите операцию".into())
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                self.control_ops
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&op_id);
                Err("очередь управления сервером закрыта".into())
            }
        }
    }

    /// Забрать все готовые подтверждения управляющих операций. Отдельная
    /// очередь не зависит от переполнения `FleetEvent`.
    #[cfg(any(test, debug_assertions))]
    pub fn drain_control_results(&self) -> Vec<ControlResultRecord> {
        self.drain_control_results_limit(usize::MAX)
    }

    /// Дренаж не более `limit` записей. Нужен application runtime, чтобы не
    /// вынимать из очереди больше, чем помещается в его bounded backlog.
    pub fn drain_control_results_limit(&self, limit: usize) -> Vec<ControlResultRecord> {
        let mut q = self
            .control_results
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let count = limit.min(q.len());
        q.drain(..count).collect()
    }

    /// Обновить политику приёма новых устройств без перезапуска сервера.
    pub fn set_manual_approval(&self, manual: bool) {
        self.manual_policy.store(manual, Ordering::SeqCst);
    }

    /// Надёжно поставить в очередь принудительное отключение. Результат
    /// доступен через `drain_control_results()` и событие `ControlResult`.
    pub fn disconnect(&self, agent_id: String) -> Result<(), String> {
        let op_id = self.next_op();
        self.control_send(
            op_id,
            "disconnect",
            &agent_id,
            ControllerReq::Disconnect { op_id, agent_id: agent_id.clone(), reply: None },
        )
    }

    /// Удалить устройство: доверие и сессия удаляются сервером согласованно.
    pub fn remove(&self, agent_id: String) -> Result<(), String> {
        let op_id = self.next_op();
        self.control_send(
            op_id,
            "remove",
            &agent_id,
            ControllerReq::Remove { op_id, agent_id: agent_id.clone(), reply: None },
        )
    }

    pub fn rename(&self, agent_id: String, name: String) -> Result<(), String> {
        let op_id = self.next_op();
        self.control_send(
            op_id,
            "rename",
            &agent_id,
            ControllerReq::Rename { op_id, agent_id: agent_id.clone(), name, reply: None },
        )
    }

    /// Сбросить пользовательское имя к последнему имени, полученному от Agent.
    pub fn reset_name(&self, agent_id: String) -> Result<(), String> {
        let op_id = self.next_op();
        self.control_send(
            op_id,
            "reset_name",
            &agent_id,
            ControllerReq::ResetName { op_id, agent_id: agent_id.clone(), reply: None },
        )
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        // Принятые, но ещё не выполненные операции получают конечный статус.
        let noop: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        finish_control_ops(
            &self.control_results,
            &self.control_ops,
            None,
            &noop,
            "сервер остановлен",
        );
        self.notify.0.notify_waiters();
    }

    pub fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }

    /// Флаг фактического завершения потока — для неблокирующего ожидания при смене режима.
    pub fn done_flag(&self) -> Arc<AtomicBool> {
        self.done.clone()
    }

    /// Авторитетное состояние сервера и реестра для периодической сверки GUI.
    pub fn snapshot(&self) -> ControllerSnapshot {
        snapshot_lock(&self.snapshot).clone()
    }
}

impl Drop for ControllerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Запустить сервер. Ошибка привязки порта приходит событием `ServerError`.
#[cfg(any(test, debug_assertions))]
pub fn start(
    settings: ControllerSettings,
    identity: ControllerIdentity,
    security: Arc<SecurityStore>,
    ev: SyncSender<FleetEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> ControllerHandle {
    start_with_sync(settings, identity, security, ev, wake, None)
}

/// Запуск сервера с менеджером автоматической синхронизации файлов (этап 3).
pub fn start_with_sync(
    settings: ControllerSettings,
    identity: ControllerIdentity,
    security: Arc<SecurityStore>,
    ev: SyncSender<FleetEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    sync: Option<super::sync::InputSender>,
) -> ControllerHandle {
    reset_critical_overflow();
    let (req_tx, req_rx) = mpsc::channel(128);
    let (emergency_tx, emergency_rx) = mpsc::channel(EMERGENCY_QUEUE);
    let manual_policy = Arc::new(AtomicBool::new(settings.manual_approval()));
    let (control_tx, control_rx) = std::sync::mpsc::sync_channel(CONTROL_QUEUE);
    let control_results: SharedControlResults = Arc::new(Mutex::new(VecDeque::new()));
    let control_ops: SharedControlOps = Arc::new(Mutex::new(HashMap::new()));
    let next_op = Arc::new(AtomicU64::new(0));
    let dispatcher_tx = req_tx.clone();
    std::thread::spawn(move || {
        while let Ok(req) = control_rx.recv() {
            if dispatcher_tx.blocking_send(req).is_err() {
                break;
            }
        }
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(NotifyWrapper(tokio::sync::Notify::new()));
    let done = Arc::new(AtomicBool::new(false));
    let snapshot: SharedSnapshot = Arc::new(Mutex::new(ControllerSnapshot::default()));
    let (c, n, d, s) = (cancel.clone(), notify.clone(), done.clone(), snapshot.clone());
    let policy = manual_policy.clone();
    let results = control_results.clone();
    let ops = control_ops.clone();
    let ev_after = ev.clone();
    let wake_after = wake.clone();
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                let message = format!("не удалось создать runtime: {e}");
                snapshot_server_failed(&s, &message);
                emit(&ev, &wake, FleetEvent::ServerError { message });
                finish_control_ops(&results, &ops, Some(&ev), &wake, "сервер не запущен");
                d.store(true, Ordering::SeqCst);
                return;
            }
        };
        runtime.block_on(run_server(
            settings, identity, security, ev, wake, req_rx, emergency_rx, c, n, s, policy, results.clone(), ops.clone(), sync,
        ));
        finish_control_ops(&results, &ops, Some(&ev_after), &wake_after, "сервер остановлен");
        d.store(true, Ordering::SeqCst);
    });
    ControllerHandle {
        req: req_tx,
        emergency_req: emergency_tx,
        control_tx,
        control_results,
        control_ops,
        next_op,
        manual_policy,
        cancel,
        notify,
        done,
        snapshot,
    }
}

#[allow(clippy::large_enum_variant)]
enum Internal {
    Register {
        record: Record,
        generation: u64,
        tx: mpsc::Sender<ControllerToAgent>,
        ack_tx: mpsc::Sender<ControllerToAgent>,
        kick: oneshot::Sender<DisconnectReason>,
        reply: oneshot::Sender<Result<u64, (AuthRejectCode, String)>>,
    },
    Activity { agent_id: String, session_id: u64, heartbeat: bool },
    Closed { agent_id: String, session_id: u64, error: String },
    Result { agent_id: String, session_id: u64, command_id: u64, status: CommandOutcome, message: String },
    Presentation { agent_id: String, session_id: u64, status: PresentationStatus },
    SceneStatus {
        agent_id: String,
        session_id: u64,
        operation_id: u64,
        accepted: bool,
        applied: bool,
        scene: SceneState,
        error: Option<String>
    },
    ShowReturnRequest { agent_id: String, session_id: u64, show_id: u64, intent_seq: u64 },
    ChairmanNavigation {
        agent_id: String,
        session_id: u64,
        event: ChairmanNavigationEvent
    },
    ChairmanVideoCommand {
        agent_id: String,
        session_id: u64,
        command: ChairmanVideoCommand
    },
    /// 6.7.4: председатель управляет встроенным медиа.
    ChairmanMediaCommand {
        agent_id: String,
        session_id: u64,
        command: ChairmanMediaCommand
    },
    ChairmanAuthorityAck {
        agent_id: String,
        session_id: u64,
        ack: ChairmanAuthorityAck,
        input_mode: ChairmanInputMode,
    },
    /// 14.0: отправитель определён авторизованной session, а не payload.
    InteractiveIntent {
        agent_id: String,
        session_id: u64,
        intent: InteractiveIntent,
    },
    PresentationRejected { agent_id: String, session_id: u64, operation_id: u64, show_id: u64, error: String },
    Rejected { agent_id: String, name: String, address: String, reason: String, incompatible: bool },
}

struct Session {
    session_id: u64,
    tx: mpsc::Sender<ControllerToAgent>,
    /// Admission ACK не занимает очередь presentation/Close команд.
    ack_tx: mpsc::Sender<ControllerToAgent>,
    kick: Option<oneshot::Sender<DisconnectReason>>,
}

/// Слот одновременного handshake с одного IP: освобождается RAII-ом.
struct IpSlot {
    ip: IpAddr,
    map: Arc<Mutex<HashMap<IpAddr, usize>>>,
}

impl IpSlot {
    fn acquire(ip: IpAddr, map: &Arc<Mutex<HashMap<IpAddr, usize>>>) -> Option<Self> {
        let mut m = map.lock().unwrap_or_else(|e| e.into_inner());
        let count = m.entry(ip).or_insert(0);
        if *count >= MAX_UNAUTH_PER_IP {
            return None;
        }
        *count += 1;
        Some(Self { ip, map: map.clone() })
    }
}

impl Drop for IpSlot {
    fn drop(&mut self) {
        let mut m = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = m.get_mut(&self.ip) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                m.remove(&self.ip);
            }
        }
    }
}

/// Страховка на время между регистрацией и передачей сессии в цикл
/// соединения: при ошибке, тайм-ауте или отмене задачи сессия снимается ровно
/// один раз (повторный Closed для старой сессии контроллер игнорирует).
/// Гарантия очистки зарегистрированной сессии: снимок обновляется синхронно
/// (даже если очередь событий переполнена), а событие Closed при аварийном
/// завершении задачи доставляется отдельной задачей.
struct SessionLease {
    agent_id: String,
    session_id: u64,
    tx: mpsc::Sender<Internal>,
    snapshot: SharedSnapshot,
    reason: String,
    armed: bool,
}

impl SessionLease {
    fn new(agent_id: String, session_id: u64, tx: mpsc::Sender<Internal>, snapshot: SharedSnapshot) -> Self {
        Self { agent_id, session_id, tx, snapshot, reason: "соединение закрыто".into(), armed: true }
    }

    fn set_reason(&mut self, reason: impl Into<String>) {
        self.reason = reason.into();
    }

    fn mark_offline(&self) {
        snapshot_offline(&self.snapshot, &self.agent_id, self.session_id, &self.reason);
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for SessionLease {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.mark_offline();
        let (agent_id, session_id, reason, tx) =
            (self.agent_id.clone(), self.session_id, self.reason.clone(), self.tx.clone());
        jlog!("[FleetController] SESSION_GUARD_CLOSED id={agent_id} session={session_id} reason={reason}");
        // Очередь критических событий ограничена, поэтому нельзя терять
        // очистку из-за try_send. Пока runtime жив, отдельная задача дождётся
        // места; при остановке сервера снимок и так очищается.
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let _ = tx
                    .send(Internal::Closed { agent_id, session_id, error: reason })
                    .await;
            });
        } else {
            let _ = tx.try_send(Internal::Closed { agent_id, session_id, error: reason });
        }
    }
}

struct Pending {
    session_id: u64,
    command: FleetCommand,
    deadline: Instant,
    sent_at: Instant,
}

/// Учёт неудачных авторизаций по нормализованному IP. Ключ — `IpAddr`, поэтому
/// смена исходящего TCP-порта не обходит ограничение. Хранится не больше
/// `MAX_FAILS_PER_WINDOW` отметок на IP и не больше `MAX_FAIL_IPS` адресов.
fn limiter_blocked(limiter: &Arc<Mutex<RateLimiter>>, ip: IpAddr) -> bool {
    limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .blocked_at(ip, Instant::now())
}

fn limiter_failure(limiter: &Arc<Mutex<RateLimiter>>, ip: IpAddr) {
    limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .record_failure_at(ip, Instant::now());
}

#[derive(Default)]
pub(crate) struct RateLimiter {
    entries: HashMap<IpAddr, VecDeque<Instant>>,
}

impl RateLimiter {
    /// IPv4-mapped IPv6 приводим к IPv4, чтобы 127.0.0.1 и ::ffff:127.0.0.1
    /// считались одним адресом.
    pub(crate) fn normalize(ip: IpAddr) -> IpAddr {
        match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(IpAddr::V6(v6)),
            v4 => v4,
        }
    }

    fn prune_at(&mut self, now: Instant) {
        self.entries.retain(|_, marks| {
            while marks.front().is_some_and(|t| now.saturating_duration_since(*t) >= FAIL_WINDOW) {
                marks.pop_front();
            }
            !marks.is_empty()
        });
    }

    fn evict_oldest(&mut self) {
        if let Some(oldest) = self
            .entries
            .iter()
            .min_by_key(|(_, marks)| marks.front().copied())
            .map(|(ip, _)| *ip)
        {
            self.entries.remove(&oldest);
        }
    }

    /// Новые попытки с этого IP временно не принимаются.
    pub(crate) fn blocked_at(&mut self, ip: IpAddr, now: Instant) -> bool {
        let ip = Self::normalize(ip);
        self.prune_at(now);
        self.entries.get(&ip).is_some_and(|marks| marks.len() >= MAX_FAILS_PER_WINDOW)
    }

    pub(crate) fn record_failure_at(&mut self, ip: IpAddr, now: Instant) {
        let ip = Self::normalize(ip);
        self.prune_at(now);
        if !self.entries.contains_key(&ip) {
            if self.entries.len() >= MAX_FAIL_IPS {
                self.evict_oldest();
            }
            self.entries.insert(ip, VecDeque::new());
        }
        if let Some(marks) = self.entries.get_mut(&ip) {
            marks.push_back(now);
            // Больше пяти отметок не нужно: этого достаточно, чтобы блокировать,
            // а старые всё равно истекают через FAIL_WINDOW.
            while marks.len() > MAX_FAILS_PER_WINDOW {
                marks.pop_front();
            }
        }
    }

    #[cfg(test)]
    fn tracked_ips(&self) -> usize {
        self.entries.len()
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_server(
    settings: ControllerSettings,
    identity: ControllerIdentity,
    security: Arc<SecurityStore>,
    ev: SyncSender<FleetEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    mut req_rx: mpsc::Receiver<ControllerReq>,
    mut emergency_rx: mpsc::Receiver<ControllerReq>,
    cancel: Arc<AtomicBool>,
    notify: Arc<NotifyWrapper>,
    snapshot: SharedSnapshot,
    manual_policy: Arc<AtomicBool>,
    control_results: SharedControlResults,
    control_ops: SharedControlOps,
    sync: Option<super::sync::InputSender>,
) {
    let tls_config = match identity.server_config() {
        Ok(c) => c,
        Err(e) => {
            let message = format!("TLS-идентичность Controller недоступна: {e}");
            jlog!("[FleetController] {message}");
            snapshot_server_failed(&snapshot, &message);
            emit(&ev, &wake, FleetEvent::ServerError { message });
            return;
        }
    };
    let acceptor = TlsAcceptor::from(tls_config);
    let listen = if settings.listen.trim().is_empty() { "0.0.0.0".to_string() } else { settings.listen.trim().to_string() };
    let addr = format!("{listen}:{}", settings.port);
    let listener = match TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            let message = format!("не удалось занять {addr}: {e}");
            jlog!("[FleetController] {message}");
            jlog!("[FleetController] FLEET_SERVER_ERROR address={addr} reason={e}");
            snapshot_server_failed(&snapshot, &message);
            emit(&ev, &wake, FleetEvent::ServerError { message });
            return;
        }
    };
    let local = listener.local_addr().map(|a| a.to_string()).unwrap_or(addr.clone());
    jlog!("[FleetController] WSS-сервер запущен на {local}");
    jlog!("[FleetController] FLEET_SERVER_STARTED address={local} transport=wss");
    snapshot_server_started(&snapshot, &local);
    emit(&ev, &wake, FleetEvent::ServerStarted { address: local.clone() });

    let (internal_tx, mut internal_rx) = mpsc::channel::<Internal>(INTERNAL_QUEUE);
    let (activity_tx, mut activity_rx) = mpsc::channel::<Internal>(ACTIVITY_QUEUE);
    let unauth = Arc::new(Semaphore::new(MAX_UNAUTH));
    let per_ip: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::new(Mutex::new(HashMap::new()));
    let mut sessions: HashMap<String, Session> = HashMap::new();
    let mut pending: HashMap<(String, u64), Pending> = HashMap::new();
    let mut next_session = 1u64;
    let mut next_command = 1u64;
    let limiter = Arc::new(Mutex::new(RateLimiter::default()));
    let auth_gate = Arc::new(tokio::sync::Mutex::new(()));
    let mut sweep = tokio::time::interval(COMMAND_SWEEP);
    sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut ordinary_pending = None;

    loop {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        if critical_overflow() {
            let message = "очередь FleetEvent переполнена: Controller остановлен для reconciliation";
            jlog!("[FleetController] {message}");
            snapshot_server_failed(&snapshot, message);
            break;
        }
        if ordinary_pending.is_none() {
            if let Ok(req) = req_rx.try_recv() {
                ordinary_pending = Some(req);
            }
        }
        if ordinary_pending.as_ref().is_some_and(|req| matches!(req, ControllerReq::Presentation { .. })) {
            let Some(ControllerReq::Presentation { targets, command }) = ordinary_pending.take() else {
                unreachable!("presentation checked")
            };
            handle_presentation_request(
                &sessions,
                &security,
                &snapshot,
                &ev,
                &wake,
                targets,
                command,
            );
            continue;
        }
        tokio::select! {
            biased;
            Some(req) = emergency_rx.recv(), if ordinary_pending.is_none() => {
                if let ControllerReq::Presentation { targets, command } = req {
                    handle_presentation_request(
                        &sessions,
                        &security,
                        &snapshot,
                        &ev,
                        &wake,
                        targets,
                        command,
                    );
                }
                if let Ok(req) = req_rx.try_recv() {
                    ordinary_pending = Some(req);
                }
            }
            _ = notify.0.notified() => {}
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else { continue };
                let ip = RateLimiter::normalize(peer.ip());
                if limiter_blocked(&limiter, ip) {
                    jlog!("[FleetController] Соединение отклонено (частые неудачные авторизации): {ip}");
                    drop(stream);
                    continue;
                }
                let Ok(permit) = unauth.clone().try_acquire_owned() else {
                    jlog!("[FleetController] Соединение отклонено (лимит незавершённых handshake): {ip}");
                    drop(stream);
                    continue;
                };
                let Some(ip_slot) = IpSlot::acquire(ip, &per_ip) else {
                    jlog!("[FleetController] Соединение отклонено (слишком много параллельных handshake с {ip})");
                    drop(stream);
                    continue;
                };
                let tx = internal_tx.clone();
                let activity = activity_tx.clone();
                let acceptor = acceptor.clone();
                let security = security.clone();
                let snapshot = snapshot.clone();
                let limiter = limiter.clone();
                let auth_gate = auth_gate.clone();
                let suppress_ack = settings.suppress_heartbeat_ack;
                let policy = manual_policy.clone();
                let sync = sync.clone();
                tokio::spawn(async move {
                    let _ = handle_conn(stream, peer.to_string(), ip, acceptor, security, tx, activity, permit, ip_slot, snapshot, suppress_ack, policy, limiter, auth_gate, sync).await;
                });
            }
            Some(internal) = internal_rx.recv() => {
                match internal {
                    Internal::Register { mut record, generation, tx, ack_tx, kick, reply } => {
                        if sessions.contains_key(&record.agent_id) {
                            let reason = "этот AgentId уже подключён активной сессией".to_string();
                            emit(&ev, &wake, FleetEvent::AgentRejected {
                                agent_id: record.agent_id.clone(),
                                name: record.name.clone(),
                                address: record.address.clone(),
                                reason: reason.clone(),
                                incompatible: false,
                            });
                            (wake)();
                            let _ = reply.send(Err((AuthRejectCode::DuplicateAgentId, reason)));
                            continue;
                        }
                        if sessions.len() >= MAX_SESSIONS {
                            let reason = "сервер занят: достигнут предел числа агентов".to_string();
                            let _ = reply.send(Err((AuthRejectCode::ServerUnavailable, reason)));
                            continue;
                        }
                        // Повторная проверка актуальности доверия именно в
                        // момент создания сессии: удаление/отключение могло
                        // произойти после проверки HMAC.
                        match security.session_state(&record.agent_id) {
                            SessionState::Allowed => {
                                if security.session_generation(&record.agent_id) != Some(generation) {
                                    let reason = "поколение доверия изменилось; требуется повторная авторизация".to_string();
                                    let _ = reply.send(Err((AuthRejectCode::TrustRevoked, reason)));
                                    continue;
                                }
                            }
                            SessionState::OperatorDisconnected => {
                                let reason = "устройство отключено оператором".to_string();
                                let _ = reply.send(Err((AuthRejectCode::OperatorDisconnected, reason)));
                                continue;
                            }
                            SessionState::Removed => {
                                let reason = "устройство удалено; требуется повторная регистрация".to_string();
                                let _ = reply.send(Err((AuthRejectCode::DeviceRemoved, reason)));
                                continue;
                            }
                            SessionState::Missing => {
                                let reason = "индивидуальное доверие больше не существует".to_string();
                                let _ = reply.send(Err((AuthRejectCode::NotRegistered, reason)));
                                continue;
                            }
                        }
                        let sid = next_session;
                        next_session = next_session.saturating_add(1);
                        record.session_id = sid;
                        record.state = AgentConnectionState::Online;
                        record.connected_at = Some(Instant::now());
                        record.last_seen = Some(Instant::now());
                        record.last_heartbeat = Some(Instant::now());
                        sessions.insert(record.agent_id.clone(), Session { session_id: sid, tx, ack_tx, kick: Some(kick) });
                        snapshot_upsert(&snapshot, record.clone());
                        jlog!("[FleetController] Агент зарегистрирован: {} ({})", record.agent_id, record.address);
                        jlog!("[FleetController] AGENT_ONLINE id={} addr={} session={}", record.agent_id, record.address, sid);
                        let agent_id = record.agent_id.clone();
                        let address = record.address.clone();
                        emit(&ev, &wake, FleetEvent::AgentUpsert(record));
                        (wake)();
                        if reply.send(Ok(sid)).is_err() {
                            // Handshake был отменён (тайм-аут/остановка), пока
                            // сервер регистрировал сессию. Не оставляем её.
                            sessions.remove(&agent_id);
                            snapshot_offline(&snapshot, &agent_id, sid, "handshake отменён");
                            jlog!("[FleetController] Регистрация отменена клиентом: {agent_id} ({address})");
                            emit(&ev, &wake, FleetEvent::AgentOffline {
                                agent_id, session_id: sid, error: "handshake отменён".into(),
                            });
                            (wake)();
                        }
                    }
                    Internal::Activity { agent_id, session_id, heartbeat } => {
                        if let Some(s) = sessions.get(&agent_id) {
                            if s.session_id == session_id {
                                snapshot_activity(&snapshot, &agent_id, session_id, heartbeat);
                                // Только отметки активности, без полного снимка.
                                emit(&ev, &wake, FleetEvent::AgentActivity { agent_id, session_id, heartbeat });
                                (wake)();
                            }
                        }
                    }
                    Internal::Closed { agent_id, session_id, error } => {
                        if let Some(s) = sessions.get(&agent_id) {
                            if s.session_id == session_id {
                                sessions.remove(&agent_id);
                                snapshot_offline(&snapshot, &agent_id, session_id, &error);
                                jlog!("[FleetController] SESSION_CLOSED id={agent_id} session={session_id} reason={error}");
                                // Не ждём тайм-аута: незавершённые команды этого
                                // агента сразу получают результат «офлайн».
                                let lost: Vec<(String, u64)> = pending.keys().filter(|(id, _)| id == &agent_id).cloned().collect();
                                for key in lost {
                                    if let Some(p) = pending.remove(&key) {
                                        let text = format!("{}: {} — агент отключился", p.command.label(), CommandOutcome::Offline.label());
                                        snapshot_result(&snapshot, &agent_id, session_id, text);
                                        emit(&ev, &wake, FleetEvent::CommandResult {
                                            command_id: key.1, agent_id: agent_id.clone(), session_id,
                                            command: p.command, outcome: CommandOutcome::Offline,
                                            message: "агент отключился".into(), rtt_ms: None,
                                        });
                                    }
                                }
                                jlog!("[FleetController] Агент отключён: {agent_id} ({error})");
                                jlog!("[FleetController] AGENT_OFFLINE id={agent_id} session={session_id} reason={error}");
                                emit(&ev, &wake, FleetEvent::AgentOffline { agent_id, session_id, error });
                                (wake)();
                            }
                        }
                    }
                    Internal::Result { agent_id, session_id, command_id, status, message } => {
                        let key = (agent_id.clone(), command_id);
                        let Some(p) = pending.get(&key) else { continue };
                        // Результат прежней сессии не должен закрывать новую команду.
                        if p.session_id != session_id { continue; }
                        let Some(p) = pending.remove(&key) else { continue };
                        let rtt = p.sent_at.elapsed().as_millis() as u64;
                        jlog!("[FleetController] Результат команды {command_id} от {agent_id}: {}", status.label());
                        let text = if message.is_empty() {
                            format!("{}: {}", p.command.label(), status.label())
                        } else {
                            format!("{}: {} — {message}", p.command.label(), status.label())
                        };
                        snapshot_result(&snapshot, &agent_id, session_id, text);
                        if status == CommandOutcome::Ok {
                            snapshot_ping(&snapshot, &agent_id, session_id, rtt);
                        }
                        emit(&ev, &wake, FleetEvent::CommandResult {
                            command_id, agent_id, session_id, command: p.command, outcome: status,
                            message, rtt_ms: Some(rtt),
                        });
                        (wake)();
                    }
                    Internal::Presentation { agent_id, session_id, status } => {
                        jlog!(
                            "[FleetController] PRESENTATION_STATE agent={} session={} operation={} show={} phase={:?} focus={:?} slide={:?} click={:?}/{:?}",
                            agent_id,
                            session_id,
                            status.operation_id,
                            status.show_id,
                            status.phase,
                            status.focus,
                            status.current_slide,
                            status.click_index,
                            status.click_count
                        );
                        snapshot_presentation(&snapshot, &agent_id, session_id, status.clone());
                        emit(&ev, &wake, FleetEvent::PresentationState { agent_id, status });
                    }
                    Internal::SceneStatus { agent_id, session_id, operation_id, accepted, applied, scene, error } => {
                        // Один захват snapshot на всю проверку. Вложенный
                        // snapshot_lock удерживал бы Mutex повторно и блокировал
                        // поток Controller навсегда.
                        let current = {
                            let mut snap = snapshot_lock(&snapshot);
                            let current = snap
                                .agents
                                .get(&agent_id)
                                .is_some_and(|record| record.session_id == session_id);
                            if current && accepted && applied && error.is_none() {
                                let newer = snap.scenes.get(&agent_id).is_none_or(
                                    |(stored_session, stored_scene)| {
                                        *stored_session < session_id
                                            || (*stored_session == session_id
                                                && stored_scene.revision <= scene.revision)
                                    },
                                );
                                if newer {
                                    snap.scenes
                                        .insert(agent_id.clone(), (session_id, scene.clone()));
                                }
                            }
                            current
                        };
                        if current {
                            emit(&ev, &wake, FleetEvent::SceneStatus {
                                agent_id,
                                session_id,
                                operation_id,
                                accepted,
                                applied,
                                scene,
                                error,
                            });
                        } else {
                            jlog!(
                                "[FleetController] STALE_SCENE_STATUS agent={agent_id} session={session_id} operation={operation_id}"
                            );
                        }
                    }
                    Internal::ShowReturnRequest { agent_id, session_id, show_id, intent_seq } => {
                        emit(&ev, &wake, FleetEvent::ShowReturnRequest {
                            agent_id, session_id, show_id, intent_seq,
                        });
                    }
                    Internal::ChairmanNavigation { agent_id, session_id, event } => {
                        emit(&ev, &wake, FleetEvent::ChairmanNavigation {
                            agent_id, session_id, event,
                        });
                    }
                    Internal::ChairmanVideoCommand { agent_id, session_id, command } => {
                        emit(&ev, &wake, FleetEvent::ChairmanVideoCommand {
                            agent_id, session_id, command,
                        });
                    }
                    Internal::ChairmanMediaCommand { agent_id, session_id, command } => {
                        emit(&ev, &wake, FleetEvent::ChairmanMediaCommand {
                            agent_id, session_id, command,
                        });
                    }
                    Internal::ChairmanAuthorityAck { agent_id, session_id, ack, input_mode } => {
                        emit(&ev, &wake, FleetEvent::ChairmanAuthorityAck {
                            agent_id, session_id, ack, input_mode,
                        });
                    }
                    Internal::InteractiveIntent { agent_id, session_id, intent } => {
                        emit(&ev, &wake, FleetEvent::InteractiveIntent {
                            agent_id, session_id, intent,
                        });
                    }
                    Internal::PresentationRejected { agent_id, session_id, operation_id, show_id, error } => {
                        emit(&ev, &wake, FleetEvent::PresentationRejected {
                            agent_id, session_id, operation_id, show_id, error,
                        });
                    }
                    Internal::Rejected { agent_id, name, address, reason, incompatible } => {
                        jlog!("[FleetController] Агент отклонён: {agent_id} — {reason}");
                        emit(&ev, &wake, FleetEvent::AgentRejected { agent_id, name, address, reason, incompatible });
                        (wake)();
                    }
                }
            }
            Some(activity) = activity_rx.recv() => {
                // Активность не критична: если очередь переполнена, GUI просто
                // увидит следующую отметку heartbeat.
                if let Internal::Activity { agent_id, session_id, heartbeat } = activity {
                    if let Some(s) = sessions.get(&agent_id) {
                        if s.session_id == session_id {
                            snapshot_activity(&snapshot, &agent_id, session_id, heartbeat);
                            emit(&ev, &wake, FleetEvent::AgentActivity { agent_id, session_id, heartbeat });
                            (wake)();
                        }
                    }
                }
            }
            Some(req) = async {
                if let Some(req) = ordinary_pending.take() {
                    Some(req)
                } else {
                    req_rx.recv().await
                }
            } => {
                match req {
                    ControllerReq::Disconnect { op_id, agent_id, reply } => {
                        let result = security.set_operator_disconnected(&agent_id, true);
                        if let Err(e) = &result {
                            emit_control_result(
                                &control_results,
                                &control_ops,
                                &ev,
                                &wake,
                                ControlResultRecord {
                                    op_id,
                                    agent_id: agent_id.clone(),
                                    action: "disconnect".into(),
                                    ok: false,
                                    message: e.clone(),
                                },
                            );
                            if let Some(reply) = reply { let _ = reply.send(Err(e.clone())); }
                            continue;
                        }
                        if let Some(session) = sessions.remove(&agent_id) {
                            if let Some(kick) = session.kick {
                                let _ = kick.send(DisconnectReason::OperatorDisconnected);
                            }
                            let lost: Vec<(String, u64)> = pending.keys().filter(|(id, _)| id == &agent_id).cloned().collect();
                            for key in lost {
                                if let Some(p) = pending.remove(&key) {
                                    let text = format!("{}: {} — отключено оператором", p.command.label(), CommandOutcome::Offline.label());
                                    snapshot_result(&snapshot, &agent_id, session.session_id, text);
                                    emit(&ev, &wake, FleetEvent::CommandResult {
                                        command_id: key.1, agent_id: agent_id.clone(), session_id: session.session_id,
                                        command: p.command, outcome: CommandOutcome::Offline,
                                        message: "отключено оператором".into(), rtt_ms: None,
                                    });
                                }
                            }
                            snapshot_offline(&snapshot, &agent_id, session.session_id, "отключено оператором");
                            jlog!("[FleetController] AGENT_OFFLINE id={agent_id} session={} reason=operator_disconnected", session.session_id);
                            emit(&ev, &wake, FleetEvent::AgentOffline {
                                agent_id: agent_id.clone(), session_id: session.session_id, error: "отключено оператором".into(),
                            });
                        }
                        let message = "Устройство отключено. Доверие сохранено.".to_string();
                        emit_control_result(
                            &control_results,
                            &control_ops,
                            &ev,
                            &wake,
                            ControlResultRecord {
                                op_id,
                                agent_id: agent_id.clone(),
                                action: "disconnect".into(),
                                ok: true,
                                message: message.clone(),
                            },
                        );
                        if let Some(reply) = reply { let _ = reply.send(Ok(())); }
                    }
                    ControllerReq::Remove { op_id, agent_id, reply } => {
                        let result = security.delete_device(&agent_id);
                        if let Err(e) = &result {
                            emit_control_result(
                                &control_results,
                                &control_ops,
                                &ev,
                                &wake,
                                ControlResultRecord {
                                    op_id,
                                    agent_id: agent_id.clone(),
                                    action: "remove".into(),
                                    ok: false,
                                    message: e.clone(),
                                },
                            );
                            if let Some(reply) = reply { let _ = reply.send(Err(e.clone())); }
                            continue;
                        }
                        if let Some(session) = sessions.remove(&agent_id) {
                            if let Some(kick) = session.kick {
                                let _ = kick.send(DisconnectReason::DeviceRemoved);
                            }
                            let lost: Vec<(String, u64)> = pending.keys().filter(|(id, _)| id == &agent_id).cloned().collect();
                            for key in lost {
                                if let Some(p) = pending.remove(&key) {
                                    let text = format!("{}: {} — устройство удалено", p.command.label(), CommandOutcome::Offline.label());
                                    snapshot_result(&snapshot, &agent_id, session.session_id, text);
                                    emit(&ev, &wake, FleetEvent::CommandResult {
                                        command_id: key.1, agent_id: agent_id.clone(), session_id: session.session_id,
                                        command: p.command, outcome: CommandOutcome::Offline,
                                        message: "устройство удалено".into(), rtt_ms: None,
                                    });
                                }
                            }
                            snapshot_offline(&snapshot, &agent_id, session.session_id, "устройство удалено");
                            emit(&ev, &wake, FleetEvent::AgentOffline {
                                agent_id: agent_id.clone(), session_id: session.session_id, error: "устройство удалено".into(),
                            });
                        }
                        snapshot_remove(&snapshot, &agent_id);
                        if let Some(sync) = &sync {
                            let _ = sync.try_send(super::sync::Input::AgentRemoved {
                                agent_id: agent_id.clone()
                            });
                        }
                        jlog!("[FleetController] AGENT_REMOVED id={agent_id}");
                        emit(&ev, &wake, FleetEvent::AgentRemoved { agent_id: agent_id.clone() });
                        let message = "Устройство удалено. Для подключения потребуется новая регистрация.".to_string();
                        emit_control_result(
                            &control_results,
                            &control_ops,
                            &ev,
                            &wake,
                            ControlResultRecord {
                                op_id,
                                agent_id: agent_id.clone(),
                                action: "remove".into(),
                                ok: true,
                                message: message.clone(),
                            },
                        );
                        if let Some(reply) = reply { let _ = reply.send(Ok(())); }
                    }
                    ControllerReq::Rename { op_id, agent_id, name, reply } => {
                        match security.rename_device(&agent_id, &name) {
                            Ok(summary) => {
                                if let Some(rec) = snapshot_rename(&snapshot, &agent_id, &summary.name) {
                                    emit(&ev, &wake, FleetEvent::AgentUpsert(rec));
                                }
                                let message = format!("Устройство переименовано: {}", summary.name);
                                emit_control_result(
                                    &control_results,
                                    &control_ops,
                                    &ev,
                                    &wake,
                                    ControlResultRecord {
                                        op_id,
                                        agent_id: agent_id.clone(),
                                        action: "rename".into(),
                                        ok: true,
                                        message: message.clone(),
                                    },
                                );
                                if let Some(reply) = reply { let _ = reply.send(Ok(())); }
                            }
                            Err(e) => {
                                emit_control_result(
                                    &control_results,
                                    &control_ops,
                                    &ev,
                                    &wake,
                                    ControlResultRecord {
                                        op_id,
                                        agent_id: agent_id.clone(),
                                        action: "rename".into(),
                                        ok: false,
                                        message: e.clone(),
                                    },
                                );
                                if let Some(reply) = reply { let _ = reply.send(Err(e)); }
                            }
                        }
                    }
                    ControllerReq::ResetName { op_id, agent_id, reply } => {
                        match security.reset_device_name(&agent_id) {
                            Ok(summary) => {
                                if let Some(rec) = snapshot_rename(&snapshot, &agent_id, &summary.name) {
                                    emit(&ev, &wake, FleetEvent::AgentUpsert(rec));
                                }
                                let message = format!("Имя сброшено к имени агента: {}", summary.name);
                                emit_control_result(
                                    &control_results,
                                    &control_ops,
                                    &ev,
                                    &wake,
                                    ControlResultRecord {
                                        op_id,
                                        agent_id: agent_id.clone(),
                                        action: "reset_name".into(),
                                        ok: true,
                                        message: message.clone(),
                                    },
                                );
                                if let Some(reply) = reply { let _ = reply.send(Ok(())); }
                            }
                            Err(e) => {
                                emit_control_result(
                                    &control_results,
                                    &control_ops,
                                    &ev,
                                    &wake,
                                    ControlResultRecord {
                                        op_id,
                                        agent_id: agent_id.clone(),
                                        action: "reset_name".into(),
                                        ok: false,
                                        message: e.clone(),
                                    },
                                );
                                if let Some(reply) = reply { let _ = reply.send(Err(e)); }
                            }
                        }
                    }
                    ControllerReq::ShowReturn { agent_id, session_id, state } => {
                        let session = sessions.get(&agent_id);
                        let capable = snapshot_lock(&snapshot).agents.get(&agent_id).is_some_and(|record| {
                            record.session_id == session_id && record.capabilities.show_return
                        });
                        if capable
                            && security.session_state(&agent_id) == SessionState::Allowed
                            && session.is_some_and(|session| session.session_id == session_id)
                        {
                            let _ = session.expect("checked").tx.try_send(ControllerToAgent::ShowReturnState {
                                session_id,
                                state,
                            });
                        }
                    }
                    ControllerReq::InteractiveAck { agent_id, session_id, ack } => {
                        if let Some(session) = sessions.get(&agent_id) {
                            if session.session_id == session_id {
                                if let Err(error) = session.ack_tx.try_send(
                                    ControllerToAgent::InteractiveIntentAck { session_id, ack },
                                ) {
                                    jlog!(
                                        "[FleetController] INTERACTIVE_ACK_DROPPED agent={agent_id} session={session_id} reason={error}"
                                    );
                                }
                            }
                        }
                    }
                    ControllerReq::ChairmanAuthority { agent_id, session_id, state } => {
                        let session = sessions.get(&agent_id);
                        let capable = snapshot_lock(&snapshot).agents.get(&agent_id).is_some_and(|record| {
                            record.session_id == session_id
                                && record.capabilities.supports_chairman_control()
                        });
                        let error = if !capable {
                            Some("Agent не поддерживает режим председателя или сессия изменилась".to_string())
                        } else if security.session_state(&agent_id) != SessionState::Allowed {
                            Some("устройство офлайн; полномочия не сохранены для будущей сессии".to_string())
                        } else if !session.is_some_and(|session| session.session_id == session_id) {
                            Some("сессия Agent уже закрыта".to_string())
                        } else {
                            None
                        };
                        let result = if let Some(error) = error {
                            Err(error)
                        } else {
                            session
                                .expect("checked")
                                .tx
                                .try_send(ControllerToAgent::ChairmanAuthority {
                                    session_id,
                                    state: state.clone(),
                                })
                                .map_err(|error| match error {
                                    tokio::sync::mpsc::error::TrySendError::Full(_) => {
                                        "очередь сессии Agent заполнена".to_string()
                                    }
                                    tokio::sync::mpsc::error::TrySendError::Closed(_) => {
                                        "сессия Agent закрыта".to_string()
                                    }
                                })
                        };
                        emit(&ev, &wake, FleetEvent::ChairmanAuthorityDelivery {
                            agent_id,
                            session_id,
                            state,
                            result,
                        });
                    }
                    ControllerReq::Presentation { targets, command } => {
                        handle_presentation_request(
                            &sessions,
                            &security,
                            &snapshot,
                            &ev,
                            &wake,
                            targets,
                            command,
                        );
                    }
                    ControllerReq::Scene { targets, operation_id, scene } => {
                        for (id, bound_session) in targets {
                            let session = sessions.get(&id);
                            let current_session = session.map_or(0, |s| s.session_id);
                            let supported = snapshot_lock(&snapshot)
                                .agents
                                .get(&id)
                                .is_some_and(|rec| {
                                    rec.capabilities.supports_scene_control()
                                        && rec.session_id == current_session
                                });
                            let rejection = if bound_session == 0 || session.is_none() {
                                Some("устройство офлайн; сцена не сохранена для будущей сессии".to_string())
                            } else if current_session != bound_session {
                                Some("сессия Agent сменилась; команда сцены не перенесена".to_string())
                            } else if security.session_state(&id) != SessionState::Allowed {
                                Some("устройство офлайн; команда сцены не выполнена".to_string())
                            } else if !supported {
                                Some("эта сборка Agent не поддерживает удалённое управление сценой".to_string())
                            } else {
                                None
                            };
                            let sent = rejection.is_none()
                                && session.is_some_and(|s| {
                                    s.tx.try_send(ControllerToAgent::SceneCommand {
                                        session_id: bound_session,
                                        operation_id,
                                        scene: scene.clone(),
                                    })
                                    .is_ok()
                                });
                            if rejection.is_some() || !sent {
                                let error = rejection
                                    .unwrap_or_else(|| "очередь команд Agent заполнена".into());
                                emit(&ev, &wake, FleetEvent::SceneStatus {
                                    agent_id: id,
                                    session_id: bound_session,
                                    operation_id,
                                    accepted: false,
                                    applied: false,
                                    scene: scene.clone(),
                                    error: Some(error),
                                });
                            }
                        }
                    }
                    ControllerReq::Send { agents, command } => {
                        for id in agents {
                            if security.session_state(&id) != SessionState::Allowed {
                                if let Some(session) = sessions.remove(&id) {
                                    let reason = if security.session_state(&id) == SessionState::Removed {
                                        DisconnectReason::DeviceRemoved
                                    } else {
                                        DisconnectReason::OperatorDisconnected
                                    };
                                    if let Some(kick) = session.kick {
                                        let _ = kick.send(reason);
                                    }
                                    snapshot_offline(&snapshot, &id, session.session_id, "полномочия отозваны");
                                    let lost: Vec<(String, u64)> = pending.keys().filter(|(agent, _)| agent == &id).cloned().collect();
                                    for key in lost {
                                        if let Some(p) = pending.remove(&key) {
                                            let text = format!("{}: {} — полномочия отозваны", p.command.label(), CommandOutcome::Offline.label());
                                            snapshot_result(&snapshot, &id, session.session_id, text);
                                            emit(&ev, &wake, FleetEvent::CommandResult {
                                                command_id: key.1, agent_id: id.clone(), session_id: session.session_id,
                                                command: p.command, outcome: CommandOutcome::Offline,
                                                message: "полномочия отозваны".into(), rtt_ms: None,
                                            });
                                        }
                                    }
                                    emit(&ev, &wake, FleetEvent::AgentOffline {
                                        agent_id: id.clone(), session_id: session.session_id,
                                        error: "полномочия отозваны".into(),
                                    });
                                }
                                let text = format!("{}: {} — агент офлайн", command.label(), CommandOutcome::Offline.label());
                                snapshot_result(&snapshot, &id, 0, text);
                                emit(&ev, &wake, FleetEvent::CommandResult {
                                    command_id: 0, agent_id: id, session_id: 0, command: command.clone(),
                                    outcome: CommandOutcome::Offline, message: "агент офлайн".into(), rtt_ms: None,
                                });
                                (wake)();
                                continue;
                            }
                            let Some(session) = sessions.get(&id) else {
                                let text = format!("{}: {} — агент офлайн", command.label(), CommandOutcome::Offline.label());
                                snapshot_result(&snapshot, &id, 0, text);
                                emit(&ev, &wake, FleetEvent::CommandResult {
                                    command_id: 0, agent_id: id, session_id: 0, command: command.clone(),
                                    outcome: CommandOutcome::Offline, message: "агент офлайн".into(), rtt_ms: None,
                                });
                                (wake)();
                                continue;
                            };
                            if pending.len() >= MAX_PENDING_COMMANDS {
                                let text = format!("{}: {} — очередь команд переполнена", command.label(), CommandOutcome::Rejected.label());
                                snapshot_result(&snapshot, &id, session.session_id, text);
                                emit(&ev, &wake, FleetEvent::CommandResult {
                                    command_id: 0, agent_id: id, session_id: session.session_id, command: command.clone(),
                                    outcome: CommandOutcome::Rejected, message: "очередь команд переполнена".into(), rtt_ms: None,
                                });
                                (wake)();
                                continue;
                            }
                            let cid = next_command;
                            next_command = next_command.saturating_add(1);
                            match session.tx.try_send(ControllerToAgent::Command { command_id: cid, command: command.clone() }) {
                                Ok(()) => {
                                    pending.insert((id.clone(), cid), Pending {
                                        session_id: session.session_id,
                                        command: command.clone(),
                                        deadline: Instant::now() + Duration::from_secs(COMMAND_TIMEOUT_SECS),
                                        sent_at: Instant::now(),
                                    });
                                    jlog!("[FleetController] Команда «{}» отправлена агенту {id}", command.label());
                                }
                                Err(_) => {
                                    let text = format!("{}: {} — очередь агента заполнена", command.label(), CommandOutcome::Offline.label());
                                    snapshot_result(&snapshot, &id, session.session_id, text);
                                    emit(&ev, &wake, FleetEvent::CommandResult {
                                        command_id: 0, agent_id: id, session_id: session.session_id, command: command.clone(),
                                        outcome: CommandOutcome::Offline, message: "очередь агента заполнена".into(), rtt_ms: None,
                                    });
                                    (wake)();
                                }
                            }
                        }
                    }
                }
            }
            _ = sweep.tick() => {
                let now = Instant::now();
                let expired: Vec<(String, u64)> = pending.iter().filter(|(_, p)| now >= p.deadline).map(|(k, _)| k.clone()).collect();
                for key in expired {
                    if let Some(p) = pending.remove(&key) {
                        jlog!("[FleetController] Тайм-аут команды {} у {}", key.1, key.0);
                        let text = format!("{}: {} — агент не ответил вовремя", p.command.label(), CommandOutcome::Timeout.label());
                        snapshot_result(&snapshot, &key.0, p.session_id, text);
                        emit(&ev, &wake, FleetEvent::CommandResult {
                            command_id: key.1, agent_id: key.0, session_id: p.session_id, command: p.command,
                            outcome: CommandOutcome::Timeout, message: "агент не ответил вовремя".into(), rtt_ms: None,
                        });
                        (wake)();
                    }
                }
            }
        }
    }
    // Остановка: закрываем соединения, чистим реестр. Задачи соединений
    // завершатся вместе с runtime; снимок переводит всех в Offline.
    sessions.clear();
    pending.clear();
    snapshot_server_stopped(&snapshot);
    if let Err(e) = security.delete_all_lab_invites() {
        jlog!("[FleetController] Не удалось очистить лабораторные приглашения: {e}");
    }
    jlog!("[FleetController] Сервер остановлен");
    jlog!("[FleetController] FLEET_SERVER_STOPPED");
    emit(&ev, &wake, FleetEvent::ServerStopped);
    (wake)();
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES)).max_frame_size(Some(MAX_MESSAGE_BYTES))
}

type ServerWs = tokio_tungstenite::WebSocketStream<tokio_rustls::server::TlsStream<tokio::net::TcpStream>>;
type ServerSink = futures_util::stream::SplitSink<ServerWs, Message>;

async fn sink_send(sink: &mut ServerSink, msg: Message) -> Result<(), String> {
    match tokio::time::timeout(WS_WRITE_TIMEOUT, sink.send(msg)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("тайм-аут записи в WebSocket".into()),
    }
}

async fn sink_close(sink: &mut ServerSink) {
    let _ = tokio::time::timeout(WS_CLOSE_TIMEOUT, sink.close()).await;
}

fn handle_presentation_request(
    sessions: &HashMap<String, Session>,
    security: &SecurityStore,
    snapshot: &SharedSnapshot,
    ev: &SyncSender<FleetEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    targets: Vec<(String, u64)>,
    command: PresentationCommand,
) {
    for (id, bound_session) in targets {
        let session = sessions.get(&id);
        let current_session = session.map_or(0, |s| s.session_id);
        let needs_slide_sync = matches!(command, PresentationCommand::GoToSlide { .. });
        let needs_slide_animations = matches!(command, PresentationCommand::GoToClick { .. });
        let needs_native_action = matches!(command, PresentationCommand::NativeAction { .. });
        let needs_native_trigger = matches!(
            command,
            PresentationCommand::NativeAction {
                action: super::protocol::NativeAction::ActivateTrigger { .. },
                ..
            }
        );
        let needs_embedded_media = matches!(command, PresentationCommand::MediaControl { .. });
        let video_control = matches!(command, PresentationCommand::VideoControl { .. });
        let video_seek = matches!(
            command,
            PresentationCommand::VideoControl {
                control: super::protocol::VideoControl::Seek(_),
                ..
            }
        );
        let raster_open = command.display_mode() == DisplayMode::Raster;
        let pse_prepare = matches!(command, PresentationCommand::PsePrepare { .. });
        let force_reset = matches!(command, PresentationCommand::ForceReset { .. });
        let open_kind = match &command {
            PresentationCommand::Open { file, .. } | PresentationCommand::PsePrepare { file, .. } => {
                Some(MaterialKind::from_name(&file.name))
            }
            _ => None,
        };
        let supported = snapshot_lock(snapshot)
            .agents
            .get(&id)
            .is_some_and(|rec| {
                (if force_reset {
                    rec.capabilities.emergency_reset
                } else {
                    rec.capabilities.remote_show
                })
                    && (!pse_prepare || rec.capabilities.pse)
                    && (!raster_open || rec.capabilities.supports_raster_show())
                    && open_kind.as_ref().is_none_or(|kind| {
                        kind.is_some_and(|kind| rec.capabilities.supports_remote_show(kind))
                    })
                    && (!needs_slide_sync || rec.capabilities.slide_sync)
                    && (!needs_slide_animations || rec.capabilities.supports_slide_animations())
                    && (!needs_native_action || rec.capabilities.supports_native_action())
                    && (!needs_native_trigger || rec.capabilities.native_trigger)
                    && (!needs_embedded_media || rec.capabilities.supports_embedded_media())
                    && (!video_control || rec.capabilities.supports_video_show())
                    && (!video_seek || rec.capabilities.supports_video_seek())
                    && rec.session_id == current_session
            });
        let rejection = if bound_session == 0 || session.is_none() {
            Some("устройство офлайн; команда не сохранена для будущей сессии".to_string())
        } else if current_session != bound_session {
            Some("сессия Agent сменилась; ожидающая команда не переносится в новую сессию".to_string())
        } else if security.session_state(&id) != SessionState::Allowed {
            Some("устройство офлайн; команда не сохранена для будущей сессии".to_string())
        } else if !supported {
            Some(if raster_open {
                "эта сборка Agent не поддерживает удалённый показ изображений слайдов".into()
            } else if open_kind.is_some() {
                "эта сборка Agent не поддерживает удалённый показ этого формата".into()
            } else if needs_embedded_media {
                "эта сборка Agent не поддерживает управление встроенным медиа".into()
            } else if video_seek {
                "эта сборка Agent не поддерживает групповую перемотку видео".into()
            } else if needs_native_trigger {
                "эта сборка Agent не поддерживает конкретный Native trigger PowerPoint".into()
            } else if needs_native_action {
                "эта сборка Agent не поддерживает прямое Native-действие PowerPoint".into()
            } else if needs_slide_animations {
                "эта сборка Agent не поддерживает синхронизацию шагов анимации".into()
            } else if needs_slide_sync {
                "эта сборка Agent не поддерживает синхронизацию слайдов".into()
            } else {
                "эта сборка Agent не поддерживает удалённый показ".into()
            })
        } else {
            None
        };
        let sent = rejection.is_none() && session.is_some_and(|s| {
            let message = ControllerToAgent::PresentationCommand {
                session_id: bound_session,
                command: command.clone(),
            };
            if force_reset {
                s.ack_tx.try_send(message).is_ok()
            } else {
                s.tx.try_send(message).is_ok()
            }
        });
        if rejection.is_some() || !sent {
            let error = rejection.unwrap_or_else(|| "очередь команд Agent заполнена".into());
            jlog!(
                "[FleetController] PRESENTATION_REJECTED agent={id} session={bound_session} operation={} show={} reason={error}",
                command.operation_id(),
                command.show_id()
            );
            emit(ev, wake, FleetEvent::PresentationRejected {
                agent_id: id,
                session_id: bound_session,
                operation_id: command.operation_id(),
                show_id: command.show_id(),
                error,
            });
        }
    }
}

/// Одно соединение: весь путь от TCP до регистрации ограничен одним абсолютным
/// deadline. Слот неавторизованного соединения освобождается Drop-ом permit-а
/// после успешной регистрации, ошибки, тайм-аута или отмены задачи.
#[allow(clippy::too_many_arguments)]
async fn handle_conn(
    stream: tokio::net::TcpStream,
    address: String,
    ip: IpAddr,
    acceptor: TlsAcceptor,
    security: Arc<SecurityStore>,
    internal: mpsc::Sender<Internal>,
    activity: mpsc::Sender<Internal>,
    permit: OwnedSemaphorePermit,
    ip_slot: IpSlot,
    snapshot: SharedSnapshot,
    suppress_heartbeat_ack: bool,
    manual_policy: Arc<AtomicBool>,
    limiter: Arc<Mutex<RateLimiter>>,
    auth_gate: Arc<tokio::sync::Mutex<()>>,
    sync: Option<super::sync::InputSender>,
) -> Result<(), String> {
    let established = tokio::time::timeout(
        Duration::from_secs(HANDSHAKE_TIMEOUT_SECS),
        establish(stream, &address, ip, acceptor, &security, &internal, &snapshot, manual_policy, &limiter, &auth_gate, sync.is_some()),
    )
    .await;
    let (hello, session, ws, out_rx, out_tx, ack_rx, lease, kick_rx) = match established {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            jlog!("[FleetController] Таймаут handshake: {address}");
            return Err("таймаут handshake".into());
        }
    };
    // Авторизованная сессия больше не занимает слот неавторизованных.
    drop(permit);
    drop(ip_slot);
    session_loop(hello, session, ws, out_rx, out_tx, ack_rx, internal, activity, lease, kick_rx, suppress_heartbeat_ack, sync).await
}

fn auth_reject_for(check: &AuthCheck) -> Option<(AuthRejectCode, String)> {
    match check {
        AuthCheck::InvalidSecret => Some((AuthRejectCode::InvalidCredentials, "неверный индивидуальный секрет".into())),
        AuthCheck::Unknown => Some((AuthRejectCode::NotRegistered, "устройство не зарегистрировано; требуется файл подключения".into())),
        AuthCheck::Blocked => Some((AuthRejectCode::DeviceBlocked, "устройство заблокировано оператором".into())),
        AuthCheck::OperatorDisconnected => {
            Some((AuthRejectCode::OperatorDisconnected, "устройство отключено оператором".into()))
        }
        AuthCheck::Removed => Some((AuthRejectCode::DeviceRemoved, "устройство удалено; требуется повторная регистрация".into())),
        AuthCheck::Pending { .. } | AuthCheck::Trusted(_) => None,
    }
}

fn enrollment_reject(failure: &EnrollmentFailure) -> (AuthRejectCode, String) {
    match failure {
        EnrollmentFailure::Expired => (AuthRejectCode::EnrollmentExpired, failure.label().into()),
        EnrollmentFailure::Limit => (AuthRejectCode::EnrollmentLimit, failure.label().into()),
        EnrollmentFailure::Blocked => (AuthRejectCode::DeviceBlocked, failure.label().into()),
        EnrollmentFailure::OperatorDisconnected => (AuthRejectCode::OperatorDisconnected, failure.label().into()),
        EnrollmentFailure::DeviceRemoved => (AuthRejectCode::DeviceRemoved, failure.label().into()),
        EnrollmentFailure::AttemptExpired => (AuthRejectCode::EnrollmentExpired, failure.label().into()),
        EnrollmentFailure::TooManyPending => (AuthRejectCode::TemporarilyBusy, failure.label().into()),
        EnrollmentFailure::BadRequest(_) => (AuthRejectCode::ProtocolError, failure.label().into()),
        _ => (AuthRejectCode::EnrollmentRejected, failure.label().into()),
    }
}

/// TLS → WebSocket → Hello → challenge → первичная регистрация или
/// индивидуальная Authenticate → регистрация сессии.
#[allow(clippy::too_many_arguments)]
async fn establish(
    stream: tokio::net::TcpStream,
    address: &str,
    ip: IpAddr,
    acceptor: TlsAcceptor,
    security: &Arc<SecurityStore>,
    internal: &mpsc::Sender<Internal>,
    snapshot: &SharedSnapshot,
    manual_policy: Arc<AtomicBool>,
    limiter: &Arc<Mutex<RateLimiter>>,
    auth_gate: &Arc<tokio::sync::Mutex<()>>,
    controller_file_transfer: bool,
) -> Result<
    (
        super::protocol::AgentHello,
        u64,
        ServerWs,
        mpsc::Receiver<ControllerToAgent>,
        mpsc::Sender<ControllerToAgent>,
        mpsc::Receiver<ControllerToAgent>,
        SessionLease,
        oneshot::Receiver<DisconnectReason>,
    ),
    String,
> {
    let tls = acceptor.accept(stream).await.map_err(|e| {
        jlog!("[FleetController] TLS handshake отклонён: {e}");
        format!("TLS: {e}")
    })?;
    let mut ws = tokio_tungstenite::accept_async_with_config(tls, Some(ws_config()))
        .await
        .map_err(|e| format!("websocket: {e}"))?;

    let text = match recv_text(&mut ws).await {
        Ok(t) => t,
        Err(e) => {
            let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
                ok: false, code: Some(AuthRejectCode::ProtocolError), reason: e.clone(),
            }).await;
            return Err(e);
        }
    };
    let hello = match super::protocol::decode_agent::<AgentToController>(&text) {
        Ok(AgentToController::Hello(h)) => h,
        Ok(_) => {
            let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
                ok: false, code: Some(AuthRejectCode::ProtocolError), reason: "первым должно быть Hello".into(),
            }).await;
            return Err("ожидался Hello".into());
        }
        Err(e) => {
            let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
                ok: false, code: Some(AuthRejectCode::ProtocolError), reason: e.clone(),
            }).await;
            return Err(e);
        }
    };
    if hello.protocol_version != FLEET_PROTOCOL_VERSION {
        let reason = format!(
            "несовместимая версия протокола: {} (нужна {})",
            hello.protocol_version, FLEET_PROTOCOL_VERSION
        );
        let _ = send_msg(&mut ws, &ControllerToAgent::Error { reason: reason.clone() }).await;
        let _ = internal
            .send(Internal::Rejected {
                agent_id: hello.agent_id.clone(),
                name: hello.name.clone(),
                address: address.to_string(),
                reason: "несовместимая версия протокола".into(),
                incompatible: true,
            })
            .await;
        return Err(reason);
    }
    let challenge = auth::hex(&auth::random_bytes(32));
    let ack = ControllerToAgent::HelloAck { protocol_version: FLEET_PROTOCOL_VERSION, challenge: challenge.clone(), file_transfer: controller_file_transfer, remote_show: true, slide_sync: true, slide_animations: true, embedded_media: true, show_return: true, chairman_control: true, chairman_ack: true, video_show: true, chairman_video: true, resume_transfer: true, absolute_click: true, scene_control: true, interactive_intent: true, chairman_explicit_input: true, interactive_next: true, interactive_previous: true, interactive_go_to_slide: true, interactive_hyperlink: false, interactive_trigger: false, native_trigger: true };
    send_msg(&mut ws, &ack).await?;

    let text = recv_text(&mut ws).await?;
    let first = super::protocol::decode_agent::<AgentToController>(&text)?;
    let (agent_id, proof) = match first {
        AgentToController::Authenticate { agent_id, proof } => {
            if agent_id != hello.agent_id {
                limiter_failure(limiter, ip);
                let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
                    ok: false, code: Some(AuthRejectCode::ProtocolError), reason: "AgentId не совпадает с Hello".into(),
                }).await;
                return Err("AgentId не совпадает с Hello".into());
            }
            (agent_id, proof)
        }
        AgentToController::CancelEnrollment { agent_id, request_id, proof } => {
            if agent_id != hello.agent_id {
                limiter_failure(limiter, ip);
                return Err("AgentId не совпадает для отмены".into());
            }
            match security.cancel_pending(&agent_id, &request_id, &proof, FLEET_PROTOCOL_VERSION) {
                Ok(()) => {
                    let _ = send_msg(&mut ws, &ControllerToAgent::EnrollmentCancelled { request_id }).await;
                    return Err("ожидающий запрос отменён".into());
                }
                Err(e) => {
                    limiter_failure(limiter, ip);
                    let _ = send_msg(&mut ws, &ControllerToAgent::Error { reason: e }).await;
                    return Err("отмена запроса отклонена".into());
                }
            }
        }
        AgentToController::EnrollmentRequest { agent_id, token, secret } => {
            if agent_id != hello.agent_id || secret.len() < 32 || token.len() < 16 {
                limiter_failure(limiter, ip);
                let _ = send_msg(&mut ws, &ControllerToAgent::EnrollmentRejected {
                    reason: "некорректный запрос регистрации".into(),
                    code: Some(AuthRejectCode::ProtocolError),
                }).await;
                return Err("некорректный EnrollmentRequest".into());
            }
            let attempt = EnrollmentAttempt {
                agent_id: agent_id.clone(),
                name: hello.name.clone(),
                address: address.to_string(),
                computer: hello.computer.clone(),
                app_version: hello.app_version.clone(),
                os_version: hello.os_version.clone(),
                arch: hello.arch.clone(),
                primary_screen: hello.primary_screen.clone().unwrap_or_default(),
                capabilities: hello.capabilities.clone(),
                invite_token: token,
                secret,
            };
            let enroll_result = {
                let _gate = auth_gate.lock().await;
                if limiter_blocked(limiter, ip) {
                    None
                } else {
                    let result = security.enroll(
                        attempt,
                        manual_policy.load(Ordering::SeqCst),
                        hello.manual,
                    );
                    if let Err(failure) = &result {
                        if matches!(
                            failure,
                            EnrollmentFailure::InvalidToken
                                | EnrollmentFailure::ExpectedDevice
                                | EnrollmentFailure::Limit
                                | EnrollmentFailure::Expired
                                | EnrollmentFailure::Revoked
                        ) {
                            limiter_failure(limiter, ip);
                        }
                    }
                    Some(result)
                }
            };
            let Some(enroll_result) = enroll_result else {
                let _ = send_msg(&mut ws, &ControllerToAgent::EnrollmentRejected {
                    reason: "слишком много неудачных попыток; повторите позже".into(),
                    code: Some(AuthRejectCode::TemporarilyBusy),
                }).await;
                return Err("rate limit регистрации".into());
            };
            match enroll_result {
                Ok(EnrollmentDecision::Pending(summary)) => {
                    jlog!(
                        "[FleetController] ENROLLMENT_PENDING id={} code={} invite={}",
                        summary.agent_id, summary.code, summary.invite_id
                    );
                    let _ = send_msg(&mut ws, &ControllerToAgent::EnrollmentPending {
                        request_id: summary.request_id,
                        code: summary.code,
                        retry_after_secs: 3,
                        expires_at: summary.expires_at,
                    }).await;
                    return Err("регистрация ожидает подтверждения".into());
                }
                Ok(EnrollmentDecision::Accepted { already_trusted }) => {
                    jlog!(
                        "[FleetController] ENROLLMENT_ACCEPTED id={} already_trusted={already_trusted}",
                        agent_id
                    );
                    let _ = send_msg(&mut ws, &ControllerToAgent::EnrollmentAccepted { agent_id: agent_id.clone() }).await;
                    // После принятия Agent обязан доказать владение новым
                    // индивидуальным секретом обычной Authenticate.
                    let text = recv_text(&mut ws).await?;
                    let AgentToController::Authenticate { agent_id: next_id, proof } =
                        super::protocol::decode_agent::<AgentToController>(&text)?
                    else {
                        return Err("после EnrollmentAccepted ожидался Authenticate".into());
                    };
                    if next_id != hello.agent_id {
                        limiter_failure(limiter, ip);
                        return Err("AgentId не совпадает после регистрации".into());
                    }
                    (next_id, proof)
                }
                Err(failure) => {
                    let (code, reason) = enrollment_reject(&failure);
                    jlog!(
                        "[FleetController] ENROLLMENT_REJECTED id={} reason={}",
                        hello.agent_id,
                        match &failure {
                            EnrollmentFailure::BadRequest(msg) => msg.clone(),
                            other => other.label().to_string(),
                        }
                    );
                    let _ = send_msg(&mut ws, &ControllerToAgent::EnrollmentRejected { reason, code: Some(code) }).await;
                    return Err("регистрация отклонена".into());
                }
            }
        }
        _ => {
            let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
                ok: false, code: Some(AuthRejectCode::ProtocolError),
                reason: "ожидался Authenticate или EnrollmentRequest".into(),
            }).await;
            return Err("ожидался Authenticate/EnrollmentRequest".into());
        }
    };

    let check = {
        let _gate = auth_gate.lock().await;
        if limiter_blocked(limiter, ip) {
            drop(_gate);
            let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
                ok: false,
                code: Some(AuthRejectCode::TemporarilyBusy),
                reason: "слишком много неудачных попыток; повторите позже".into(),
            }).await;
            return Err("rate limit авторизации".into());
        }
        let check = security.authenticate_proof(
            &agent_id,
            &challenge,
            &proof,
            FLEET_PROTOCOL_VERSION,
            hello.manual,
        );
        if matches!(check, AuthCheck::InvalidSecret) {
            limiter_failure(limiter, ip);
        }
        check
    };
    let trusted_info = match &check {
        AuthCheck::Trusted(summary) => {
            jlog!(
                "[FleetController] AUTH_OK id={agent_id} name={} generation={} mode=individual",
                summary.name,
                summary.generation
            );
            Some((summary.name.clone(), summary.generation))
        }
        _ => None,
    };
    match &check {
        AuthCheck::Trusted(_) => {}
        AuthCheck::Pending { request_id, code } => {
            let _ = send_msg(&mut ws, &ControllerToAgent::EnrollmentPending {
                request_id: request_id.clone(),
                code: code.clone(),
                retry_after_secs: 3,
                expires_at: 0,
            }).await;
            return Err("ожидается подтверждение регистрации".into());
        }
        _ => {
            let (code, reason) = auth_reject_for(&check).unwrap_or((AuthRejectCode::InvalidCredentials, "авторизация".into()));
            if code == AuthRejectCode::InvalidCredentials {
                jlog!("[FleetController] AUTH_REJECT id={agent_id} reason=invalid_credentials");
            } else {
                jlog!("[FleetController] AUTH_REJECT id={agent_id} code={code:?}");
            }
            let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult { ok: false, code: Some(code), reason }).await;
            return Err("авторизация отклонена".into());
        }
    }

    // Регистрация сетевой сессии.
    let (out_tx, out_rx) = mpsc::channel::<ControllerToAgent>(32);
    let (ack_tx, ack_rx) = mpsc::channel::<ControllerToAgent>(32);
    let (kick_tx, kick_rx) = oneshot::channel();
    let trusted_generation = trusted_info.as_ref().map(|(_, g)| *g).unwrap_or(0);
    // Актуальное имя Agent обновляется при каждом успешном подключении, но
    // явное имя оператора Controller имеет приоритет.
    let display_name = if let Some((_, generation)) = &trusted_info {
        match security.update_agent_name(&hello.agent_id, *generation, &hello.name) {
            Ok(name) => name,
            Err(e) => {
                jlog!("[FleetController] Имя Agent не обновлено: {e}");
                trusted_info.as_ref().map(|(n, _)| n.clone()).unwrap_or_else(|| hello.name.clone())
            }
        }
    } else {
        hello.name.clone()
    };
    let mut record = Record::new(&hello.agent_id, &display_name);
    record.address = address.to_string();
    record.app_version = hello.app_version.clone();
    record.protocol_version = hello.protocol_version;
    record.capabilities = hello.capabilities.clone();
    record.preferred_display_mode = hello.preferred_display_mode;
    record.computer = hello.computer.clone();
    record.os_version = hello.os_version.clone();
    record.arch = hello.arch.clone();
    record.primary_screen = hello.primary_screen.clone().unwrap_or_default();
    let (reply_tx, reply_rx) = oneshot::channel();
    if internal
        .send(Internal::Register {
            record,
            generation: trusted_generation,
            tx: out_tx.clone(),
            ack_tx,
            kick: kick_tx,
            reply: reply_tx,
        })
        .await
        .is_err()
    {
        return Err("сервер остановлен".into());
    }
    let session = match tokio::time::timeout(Duration::from_secs(3), reply_rx).await {
        Ok(Ok(Ok(sid))) => sid,
        Ok(Ok(Err((code, reason)))) => {
            let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult { ok: false, code: Some(code), reason }).await;
            return Err("регистрация отклонена".into());
        }
        Ok(Err(_)) | Err(_) => {
            let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
                ok: false, code: Some(AuthRejectCode::ServerUnavailable),
                reason: "сервер не завершил регистрацию".into(),
            })
            .await;
            return Err("регистрация не завершена".into());
        }
    };
    // С этого момента сессия уже в реестре: любая ошибка/отмена ниже обязана
    // её снять.
    let mut lease = SessionLease::new(hello.agent_id.clone(), session, internal.clone(), snapshot.clone());
    lease.set_reason("handshake не завершён");
    if let Err(e) = send_msg(&mut ws, &ControllerToAgent::AuthResult { ok: true, reason: String::new(), code: None }).await {
        lease.set_reason("не удалось отправить AuthResult");
        lease.mark_offline();
        let _ = internal.send(Internal::Closed {
            agent_id: hello.agent_id.clone(), session_id: session, error: "не удалось отправить AuthResult".into(),
        }).await;
        lease.disarm();
        return Err(e);
    }
    if let Err(e) = send_msg(&mut ws, &ControllerToAgent::Registered { session_id: session, heartbeat_secs: HEARTBEAT_SECS, file_transfer: controller_file_transfer, remote_show: true, slide_sync: true, slide_animations: true, embedded_media: true, show_return: true, chairman_control: true, chairman_ack: true, video_show: true, chairman_video: true, resume_transfer: true, absolute_click: true, scene_control: true, interactive_intent: true, chairman_explicit_input: true, interactive_next: true, interactive_previous: true, interactive_go_to_slide: true, interactive_hyperlink: false, interactive_trigger: false, native_trigger: true }).await {
        lease.set_reason("не удалось отправить Registered");
        lease.mark_offline();
        let _ = internal.send(Internal::Closed {
            agent_id: hello.agent_id.clone(), session_id: session, error: "не удалось отправить Registered".into(),
        }).await;
        lease.disarm();
        return Err(e);
    }
    jlog!("[FleetController] SESSION_OPEN id={} session={session}", hello.agent_id);
    Ok((hello, session, ws, out_rx, out_tx, ack_rx, lease, kick_rx))
}

/// Ограниченный набор отменённых transfer_id текущей сессии. Нужен, чтобы
/// FileCancel не обгонял уже стоящий в очереди FileOffer/FileFinish/блоки.
#[derive(Default)]
struct CancelledTransfers {
    entries: VecDeque<(u64, Instant)>,
}

impl CancelledTransfers {
    fn mark(&mut self, transfer_id: u64) {
        self.mark_at(transfer_id, Instant::now());
    }

    fn mark_at(&mut self, transfer_id: u64, now: Instant) {
        self.prune_at(now);
        self.entries.retain(|(id, _)| *id != transfer_id);
        self.entries.push_back((transfer_id, now));
        while self.entries.len() > super::sync::CANCELLED_MAX {
            self.entries.pop_front();
        }
    }

    fn contains(&mut self, transfer_id: u64) -> bool {
        self.contains_at(transfer_id, Instant::now())
    }

    fn contains_at(&mut self, transfer_id: u64, now: Instant) -> bool {
        self.prune_at(now);
        self.entries.iter().any(|(id, _)| *id == transfer_id)
    }

    fn prune_at(&mut self, now: Instant) {
        while self
            .entries
            .front()
            .is_some_and(|(_, at)| now.saturating_duration_since(*at) > super::sync::CANCELLED_TTL)
        {
            self.entries.pop_front();
        }
    }

    fn drops_message(&mut self, msg: &ControllerToAgent) -> bool {
        match msg {
            ControllerToAgent::FileOffer { transfer_id, .. } => self.contains(*transfer_id),
            _ => false,
        }
    }

    fn drops_data(&mut self, data: &super::sync::SessionData) -> bool {
        match data {
            super::sync::SessionData::Chunk(bytes) => super::transfer::decode_chunk(bytes)
                .map(|(id, _, _)| self.contains(id))
                .unwrap_or(false),
            super::sync::SessionData::Control(ControllerToAgent::FileFinish { transfer_id }) => {
                self.contains(*transfer_id)
            }
            super::sync::SessionData::Control(_) => false,
        }
    }
}

fn reset_cancels_command(command: &PresentationCommand, reset_show: u64, reset_operation: u64) -> bool {
    if matches!(command, PresentationCommand::Close { show_id: 0, .. }) {
        return true;
    }
    command.show_id() == reset_show
        && !matches!(command, PresentationCommand::PsePrepare { .. } | PresentationCommand::ForceReset { .. })
        && (command.operation_id() == 0 || command.operation_id() < reset_operation)
}

#[allow(clippy::too_many_arguments)]
async fn session_loop(
    hello: super::protocol::AgentHello,
    session: u64,
    ws: ServerWs,
    mut out_rx: mpsc::Receiver<ControllerToAgent>,
    out_tx: mpsc::Sender<ControllerToAgent>,
    mut ack_rx: mpsc::Receiver<ControllerToAgent>,
    internal: mpsc::Sender<Internal>,
    activity: mpsc::Sender<Internal>,
    mut lease: SessionLease,
    mut kick_rx: oneshot::Receiver<DisconnectReason>,
    suppress_heartbeat_ack: bool,
    sync: Option<super::sync::InputSender>,
) -> Result<(), String> {
    let (mut sink, mut stream) = ws.split();
    // Данные файлов идут отдельным ограниченным каналом: управляющие
    // сообщения не стоят за многогигабайтной передачей.
    let (data_tx, mut data_rx) = mpsc::channel::<super::sync::SessionData>(8);
    let (cancel_tx, mut cancel_rx) = mpsc::channel::<super::sync::CancelRequest>(super::sync::SYNC_CANCEL_QUEUE);
    let (reset_tx, mut reset_rx) = mpsc::channel::<()>(super::sync::SYNC_RESET_QUEUE);
    let mut cancelled = CancelledTransfers::default();
    let mut retained_commands = VecDeque::new();
    let mut sync_error = None;
    if let Some(sync) = &sync {
        if let Err(error) = sync.try_send(super::sync::Input::AgentOnline {
            agent_id: hello.agent_id.clone(),
            session_id: session,
            file_transfer: hello.capabilities.file_transfer,
            raster_slides: hello.capabilities.raster_slides,
            resume_transfer: hello.capabilities.resume_transfer,
            io: super::sync::SessionIo {
                ctrl: out_tx,
                data: data_tx,
                cancel: cancel_tx,
                reset: reset_tx,
                session_id: session,
            },
        }) {
            presentator_diagnostics::jlog_critical!(
                "[FleetController] SYNC_AGENT_ONLINE_REJECTED agent={} session={session} reason={error}",
                hello.agent_id,
            );
            sync_error = Some(format!("Sync не принял AgentOnline: {error}"));
        }
    }
    let mut last_seen = Instant::now();
    let mut last_activity_sent: Option<Instant> = None;
    let mut interactive_window = Instant::now();
    let mut interactive_count = 0usize;
    let mut interval = tokio::time::interval(Duration::from_millis(500));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let result = 'session: loop {
        if let Some(error) = sync_error {
            break Err(error);
        }
        tokio::select! {
            biased;
            _ = &mut kick_rx => {
                // Приоритетно отправляем типизированное завершение. Ещё не
                // отправленные команды этой сессии отбрасываются: после начала
                // принудительного завершения они не должны уходить агенту.
                let reason = kick_rx.await.unwrap_or(DisconnectReason::OperatorDisconnected);
                let msg = ControllerToAgent::Disconnect { reason };
                if let Ok(text) = encode(&msg) {
                    let _ = sink_send(&mut sink, Message::Text(text.into())).await;
                }
                break Err(format!("сессия завершена: {}", reason.label()));
            }
            Some(()) = reset_rx.recv() => {
                break Err("сессия сброшена: отмена не подтверждена Agent".to_string());
            }
            Some(ack) = ack_rx.recv() => {
                if let ControllerToAgent::PresentationCommand {
                    command: PresentationCommand::ForceReset { operation_id, show_id },
                    ..
                } = &ack
                {
                    let mut cancelled_commands = Vec::new();
                    while let Ok(queued) = out_rx.try_recv() {
                        match queued {
                            ControllerToAgent::PresentationCommand { command, .. }
                                if reset_cancels_command(&command, *show_id, *operation_id) =>
                            {
                                cancelled_commands.push(command);
                            }
                            other => retained_commands.push_back(other),
                        }
                    }
                    for command in cancelled_commands {
                        let mut status = PresentationStatus::idle();
                        status.session_id = session;
                        status.operation_id = command.operation_id();
                        status.show_id = command.show_id();
                        status.phase = PresentationPhase::Failed;
                        status.error = Some("команда отменена последующим аварийным сбросом".into());
                        if internal.send(Internal::Presentation {
                            agent_id: hello.agent_id.clone(),
                            session_id: session,
                            status,
                        }).await.is_err() {
                            break 'session Err("сервер остановлен".into());
                        }
                    }
                }
                if let Ok(text) = encode(&ack) {
                    if let Err(e) = sink_send(&mut sink, Message::Text(text.into())).await {
                        break Err(format!("не удалось отправить interactive ACK: {e}"));
                    }
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        last_seen = Instant::now();
                        match super::protocol::decode_agent::<AgentToController>(text.as_str()) {
                            Ok(AgentToController::Heartbeat { agent_id }) if agent_id == hello.agent_id => {
                                let now = Instant::now();
                                if last_activity_sent.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1)) {
                                    let _ = activity.try_send(Internal::Activity {
                                        agent_id: agent_id.clone(), session_id: session, heartbeat: true,
                                    });
                                    last_activity_sent = Some(now);
                                }
                                if suppress_heartbeat_ack {
                                    // Диагностика: сервер читает heartbeat, но не отвечает.
                                } else if let Err(e) = sink_send(&mut sink, Message::Text(encode(&ControllerToAgent::HeartbeatAck).unwrap_or_default().into())).await {
                                    break Err(format!("heartbeat ack: {e}"));
                                }
                            }
                            Ok(AgentToController::CommandResult { command_id, agent_id, status, message }) if agent_id == hello.agent_id => {
                                if internal.send(Internal::Result {
                                    agent_id, session_id: session, command_id, status, message,
                                }).await.is_err() {
                                    break Err("сервер остановлен".to_string());
                                }
                            }
                            Ok(AgentToController::PresentationState { mut status }) => {
                                if status.session_id == session {
                                    status.confirmed = true;
                                    if internal.send(Internal::Presentation {
                                        agent_id: hello.agent_id.clone(), session_id: session, status,
                                    }).await.is_err() {
                                        break Err("сервер остановлен".to_string());
                                    }
                                }
                            }
                            Ok(AgentToController::SceneStatus { session_id, operation_id, accepted, applied, scene, error }) => {
                                if session_id == session && hello.capabilities.supports_scene_control() {
                                    if internal.send(Internal::SceneStatus {
                                        agent_id: hello.agent_id.clone(),
                                        session_id,
                                        operation_id,
                                        accepted,
                                        applied,
                                        scene,
                                        error,
                                    }).await.is_err() {
                                        break Err("сервер остановлен".to_string());
                                    }
                                }
                            }
                            Ok(AgentToController::ShowReturnRequest { session_id, show_id, intent_seq }) => {
                                if session_id == session && hello.capabilities.show_return {
                                    if internal.send(Internal::ShowReturnRequest {
                                        agent_id: hello.agent_id.clone(), session_id, show_id, intent_seq,
                                    }).await.is_err() {
                                        break Err("сервер остановлен".to_string());
                                    }
                                }
                            }
                            Ok(AgentToController::ChairmanNavigation { session_id, event }) => {
                                if session_id == session && hello.capabilities.supports_chairman_control() {
                                    if internal.send(Internal::ChairmanNavigation {
                                        agent_id: hello.agent_id.clone(), session_id, event,
                                    }).await.is_err() {
                                        break Err("сервер остановлен".to_string());
                                    }
                                }
                            }
                            Ok(AgentToController::InteractiveIntent { session_id, intent }) => {
                                if session_id != session || intent.session_id != session {
                                    continue;
                                }
                                if !hello.capabilities.supports_interactive_intent() {
                                    continue;
                                }
                                let now = Instant::now();
                                if now.saturating_duration_since(interactive_window) >= INTERACTIVE_INTENT_RATE_WINDOW {
                                    interactive_window = now;
                                    interactive_count = 0;
                                }
                                interactive_count = interactive_count.saturating_add(1);
                                if interactive_count > INTERACTIVE_INTENT_RATE_LIMIT {
                                    let ack = InteractiveIntentAck {
                                        intent_id: intent.intent_id,
                                        source_sequence: intent.source_sequence,
                                        show_id: intent.show_id,
                                        authority_epoch: intent.authority_epoch,
                                        controller_sequence: 0,
                                        target_revision: 0,
                                        operation_id: None,
                                        outcome: super::protocol::InteractiveIntentOutcome::Busy,
                                        reason: Some("превышен bounded rate explicit intents".into()),
                                    };
                                    let message = ControllerToAgent::InteractiveIntentAck { session_id, ack };
                                    if let Ok(text) = encode(&message) {
                                        if sink_send(&mut sink, Message::Text(text.into())).await.is_err() {
                                            break Err("не удалось отклонить чрезмерный explicit intent".into());
                                        }
                                    }
                                    continue;
                                }
                                jlog!(
                                    "[FleetController] INTERACTIVE_INTENT_RECEIVED agent={} session={session} intent={} source_seq={} action={:?}",
                                    hello.agent_id,
                                    intent.intent_id,
                                    intent.source_sequence,
                                    intent.action
                                );
                                if internal.send(Internal::InteractiveIntent {
                                    agent_id: hello.agent_id.clone(), session_id, intent,
                                }).await.is_err() {
                                    break Err("сервер остановлен".to_string());
                                }
                            }
                            Ok(AgentToController::ChairmanVideoCommand { session_id, command }) => {
                                if session_id == session && hello.capabilities.supports_video_chairman() {
                                    if internal.send(Internal::ChairmanVideoCommand {
                                        agent_id: hello.agent_id.clone(), session_id, command,
                                    }).await.is_err() {
                                        break Err("сервер остановлен".to_string());
                                    }
                                }
                            }
                            Ok(AgentToController::ChairmanMediaCommand { session_id, command }) => {
                                if session_id == session
                                    && hello.capabilities.supports_chairman_control()
                                    && hello.capabilities.supports_embedded_media()
                                {
                                    if internal.send(Internal::ChairmanMediaCommand {
                                        agent_id: hello.agent_id.clone(), session_id, command,
                                    }).await.is_err() {
                                        break Err("сервер остановлен".to_string());
                                    }
                                }
                            }
                            Ok(AgentToController::ChairmanAuthorityAck { session_id, ack, input_mode }) => {
                                if session_id == session && hello.capabilities.supports_chairman_ack() {
                                    if internal.send(Internal::ChairmanAuthorityAck {
                                        agent_id: hello.agent_id.clone(), session_id, ack, input_mode,
                                    }).await.is_err() {
                                        break Err("сервер остановлен".to_string());
                                    }
                                }
                            }
                            Ok(AgentToController::PresentationRejected { session_id, operation_id, show_id, error }) => {
                                if session_id == session {
                                    if internal.send(Internal::PresentationRejected {
                                        agent_id: hello.agent_id.clone(), session_id, operation_id, show_id, error,
                                    }).await.is_err() {
                                        break Err("сервер остановлен".to_string());
                                    }
                                }
                            }
                            Ok(AgentToController::Heartbeat { .. }) | Ok(AgentToController::CommandResult { .. }) => {
                                // Чужой AgentId в сообщении авторизованной сессии.
                                break Err("некорректный AgentId в сообщении".to_string());
                            }
                            Ok(AgentToController::FileOfferResult { transfer_id, agent_id, result }) if agent_id == hello.agent_id => {
                                if let Some(sync) = &sync {
                                    if let Err(error) = sync.try_send(super::sync::Input::Response {
                                        agent_id,
                                        session_id: session,
                                        response: super::sync::TransferResponse::OfferResult { transfer_id, result },
                                    }) {
                                        presentator_diagnostics::jlog_critical!(
                                            "[FleetController] SYNC_OFFER_RESULT_UNCONFIRMED session={session} transfer={transfer_id} reason={error}"
                                        );
                                    }
                                }
                            }
                            Ok(AgentToController::FileReady { transfer_id, agent_id, sha256 }) if agent_id == hello.agent_id => {
                                if let Some(sync) = &sync {
                                    if let Err(error) = sync.try_send(super::sync::Input::Response {
                                        agent_id,
                                        session_id: session,
                                        response: super::sync::TransferResponse::Ready { transfer_id, sha256 },
                                    }) {
                                        presentator_diagnostics::jlog_critical!(
                                            "[FleetController] SYNC_FILE_READY_UNCONFIRMED session={session} transfer={transfer_id} reason={error}"
                                        );
                                    }
                                }
                            }
                            Ok(AgentToController::FileFailed { transfer_id, agent_id, reason }) if agent_id == hello.agent_id => {
                                if let Some(sync) = &sync {
                                    if let Err(error) = sync.try_send(super::sync::Input::Response {
                                        agent_id,
                                        session_id: session,
                                        response: super::sync::TransferResponse::Failed { transfer_id, reason },
                                    }) {
                                        presentator_diagnostics::jlog_critical!(
                                            "[FleetController] SYNC_FILE_FAILED_UNCONFIRMED session={session} transfer={transfer_id} reason={error}"
                                        );
                                    }
                                }
                            }
                            Ok(AgentToController::FileOfferResult { .. })
                            | Ok(AgentToController::FileReady { .. })
                            | Ok(AgentToController::FileFailed { .. }) => {
                                break Err("некорректный AgentId в сообщении передачи".to_string());
                            }
                            Ok(AgentToController::Hello(_)) | Ok(AgentToController::Authenticate { .. })
                            | Ok(AgentToController::EnrollmentRequest { .. })
                            | Ok(AgentToController::CancelEnrollment { .. }) => {
                                break Err("повторный handshake в сессии".to_string());
                            }
                            Err(_) => break Err("некорректное сообщение".to_string()),
                        }
                    }
                    Some(Ok(Message::Ping(p))) => {
                        if let Err(e) = sink_send(&mut sink, Message::Pong(p)).await {
                            break Err(format!("pong: {e}"));
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break Ok(()),
                    Some(Ok(_)) => {}
                    Some(Err(e)) => break Err(format!("соединение: {e}")),
                }
            }
            Some(req) = cancel_rx.recv() => {
                presentator_diagnostics::queue::register(
                    "fleet.sync.cancel",
                    super::sync::SYNC_CANCEL_QUEUE,
                )
                .dequeued();
                cancelled.mark(req.transfer_id);
                let msg = ControllerToAgent::FileCancel {
                    transfer_id: req.transfer_id,
                    reason: req.reason,
                };
                if let Ok(text) = encode(&msg) {
                    if let Err(e) = sink_send(&mut sink, Message::Text(text.into())).await {
                        break Err(format!("не удалось отправить отмену передачи: {e}"));
                    }
                }
            }
            Some(msg) = async {
                if let Some(msg) = retained_commands.pop_front() {
                    Some(msg)
                } else {
                    out_rx.recv().await
                }
            } => {
                if !cancelled.drops_message(&msg) {
                    if let Ok(text) = encode(&msg) {
                        if let Err(e) = sink_send(&mut sink, Message::Text(text.into())).await {
                            break Err(format!("не удалось отправить команду: {e}"));
                        }
                    }
                }
            }
            Some(data) = data_rx.recv() => {
                if cancelled.drops_data(&data) {
                    continue;
                }
                let out = match data {
                    super::sync::SessionData::Chunk(bytes) => Message::Binary(bytes.into()),
                    super::sync::SessionData::Control(msg) => match encode(&msg) {
                        Ok(text) => Message::Text(text.into()),
                        Err(_) => continue,
                    },
                };
                if let Err(e) = sink_send(&mut sink, out).await {
                    break Err(format!("не удалось отправить данные сессии: {e}"));
                }
            }
            _ = interval.tick() => {
                // Активность обновляет только реальный heartbeat/результат; здесь
                // лишь проверяем тайм-аут, без событий в GUI каждые 500 мс.
                if last_seen.elapsed() > Duration::from_secs(INACTIVITY_TIMEOUT_SECS) {
                    break Err("нет heartbeat".to_string());
                }
            }
        }
    };
    // Прежде чем менеджер начнёт ждать завершения worker-потока, освобождаем
    // приёмники: заблокированная отправка разблокируется и не оставит поток.
    drop(data_rx);
    drop(out_rx);
    if let Some(sync) = &sync {
        let _ = sync.try_send(super::sync::Input::AgentOffline {
            agent_id: hello.agent_id.clone(),
            session_id: session,
        });
    }
    let reason = result.err().unwrap_or_else(|| "соединение закрыто".to_string());
    lease.set_reason(&reason);
    lease.mark_offline();
    if internal
        .send(Internal::Closed {
            agent_id: hello.agent_id.clone(),
            session_id: session,
            error: reason.clone(),
        })
        .await
        .is_ok()
    {
        lease.disarm();
    }
    sink_close(&mut sink).await;
    Ok(())
}

async fn send_msg(ws: &mut ServerWs, msg: &ControllerToAgent) -> Result<(), String> {
    let text = encode(msg)?;
    ws.send(Message::Text(text.into())).await.map_err(|e| e.to_string())
}

async fn recv_text(ws: &mut ServerWs) -> Result<String, String> {
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(text))) => return Ok(text.to_string()),
            Some(Ok(Message::Ping(p))) => {
                let _ = ws.send(Message::Pong(p)).await;
            }
            Some(Ok(Message::Close(_))) | None => return Err("соединение закрыто до завершения handshake".into()),
            Some(Ok(_)) => continue,
            Some(Err(e)) => return Err(format!("websocket: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn snapshot_keeps_shown_b_when_late_idle_a_arrives() {
        use crate::protocol::{PresentationPhase, PresentationStatus};
        let snapshot: SharedSnapshot = Arc::new(Mutex::new(ControllerSnapshot::default()));
        let mut record = Record::new("agent-a", "Agent A");
        record.session_id = 7;
        snapshot_lock(&snapshot).agents.insert("agent-a".into(), record);
        let mut b = PresentationStatus::idle();
        b.session_id = 7;
        b.show_id = 20;
        b.operation_id = 200;
        b.phase = PresentationPhase::Shown;
        b.current_slide = Some(1);
        snapshot_presentation(&snapshot, "agent-a", 7, b.clone());
        let mut a_idle = PresentationStatus::idle();
        a_idle.session_id = 7;
        a_idle.show_id = 10;
        a_idle.operation_id = 300;
        snapshot_presentation(&snapshot, "agent-a", 7, a_idle);
        let stored = snapshot_lock(&snapshot).presentations.get("agent-a").cloned().unwrap();
        assert_eq!(stored.show_id, 20);
        assert_eq!(stored.phase, PresentationPhase::Shown);
        let mut a_failed = PresentationStatus::idle();
        a_failed.session_id = 7;
        a_failed.show_id = 10;
        a_failed.phase = PresentationPhase::Failed;
        snapshot_presentation(&snapshot, "agent-a", 7, a_failed);
        let stored = snapshot_lock(&snapshot).presentations.get("agent-a").cloned().unwrap();
        assert_eq!(stored.show_id, 20, "Failed A также не подменяет B");
        let mut b_idle = PresentationStatus::idle();
        b_idle.session_id = 7;
        b_idle.show_id = 20;
        snapshot_presentation(&snapshot, "agent-a", 7, b_idle);
        assert_eq!(snapshot_lock(&snapshot).presentations["agent-a"].phase, PresentationPhase::Idle);
    }

    #[test]
    fn cancelled_offer_is_dropped_and_next_transfer_proceeds() {
        use crate::protocol::FileMeta;
        use crate::sync::SessionData;
        let t = Instant::now();
        let mut cancelled = CancelledTransfers::default();
        cancelled.mark_at(7, t);
        let meta = FileMeta { sha256: "a".repeat(64), size: 3, name: "x.pdf".into() };
        assert!(cancelled.drops_message(&ControllerToAgent::FileOffer {
            transfer_id: 7,
            file: meta.clone(),
            raster: None,
        }));
        // Следующая передача не должна отбрасываться.
        assert!(!cancelled.drops_message(&ControllerToAgent::FileOffer {
            transfer_id: 8,
            file: meta,
            raster: None,
        }));
        let old_chunk = crate::transfer::encode_chunk(7, 0, b"abc");
        assert!(cancelled.drops_data(&SessionData::Chunk(old_chunk)));
        let next_chunk = crate::transfer::encode_chunk(8, 0, b"abc");
        assert!(!cancelled.drops_data(&SessionData::Chunk(next_chunk)));
        assert!(cancelled.drops_data(&SessionData::Control(ControllerToAgent::FileFinish {
            transfer_id: 7,
        })));
        assert!(!cancelled.drops_data(&SessionData::Control(ControllerToAgent::FileFinish {
            transfer_id: 8,
        })));
        // Срок и объём служебного состояния ограничены.
        assert!(cancelled.contains_at(7, t + crate::sync::CANCELLED_TTL));
        assert!(!cancelled.contains_at(7, t + crate::sync::CANCELLED_TTL + Duration::from_millis(1)));
        for i in 0..(crate::sync::CANCELLED_MAX + 20) {
            cancelled.mark_at(1000 + i as u64, t);
        }
        assert!(cancelled.entries.len() <= crate::sync::CANCELLED_MAX);
    }

    #[test]
    fn rate_limit_boundary_and_sliding_window() {
        let mut r = RateLimiter::default();
        let t0 = Instant::now();
        let a = ip("192.0.2.10");
        for n in 0..MAX_FAILS_PER_WINDOW {
            assert!(!r.blocked_at(a, t0 + Duration::from_secs(n as u64)), "попытка {n} ещё допустима");
            r.record_failure_at(a, t0 + Duration::from_secs(n as u64));
        }
        // Пятая неудача зарегистрирована — шестая попытка блокируется.
        assert!(r.blocked_at(a, t0 + Duration::from_secs(6)));
        // Другой IP не страдает.
        assert!(!r.blocked_at(ip("192.0.2.11"), t0 + Duration::from_secs(6)));
        // Через 60 секунд от самой старой отметки запись истекает.
        assert!(!r.blocked_at(a, t0 + FAIL_WINDOW + Duration::from_millis(1)));
    }

    #[test]
    fn rate_limit_ignores_source_port_and_normalizes_mapped_ipv6() {
        let mut r = RateLimiter::default();
        let t = Instant::now();
        // Разные TCP-соединения с одного IP уже приходят без порта в ключе.
        for _ in 0..MAX_FAILS_PER_WINDOW {
            r.record_failure_at(IpAddr::V4(Ipv4Addr::LOCALHOST), t);
        }
        assert!(r.blocked_at(IpAddr::V4(Ipv4Addr::LOCALHOST), t));
        let mapped = Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0x7f00, 0x0001);
        assert!(r.blocked_at(IpAddr::V6(mapped), t), "::ffff:127.0.0.1 — тот же адрес");
        assert_eq!(RateLimiter::normalize(IpAddr::V6(mapped)), IpAddr::V4(Ipv4Addr::LOCALHOST));
    }

    #[test]
    fn rate_limit_table_is_bounded_and_expires() {
        let mut r = RateLimiter::default();
        let t = Instant::now();
        for i in 0..(MAX_FAIL_IPS + 50) {
            let a = IpAddr::V4(Ipv4Addr::new(10, 0, (i >> 8) as u8, i as u8));
            r.record_failure_at(a, t);
        }
        assert!(r.tracked_ips() <= MAX_FAIL_IPS);
        // Всё истекло — таблица очищается, память не растёт.
        r.record_failure_at(IpAddr::V4(Ipv4Addr::LOCALHOST), t + FAIL_WINDOW + Duration::from_secs(1));
        assert!(r.tracked_ips() <= 1);
    }

    fn handle_for_test(control_tx: std::sync::mpsc::SyncSender<ControllerReq>) -> ControllerHandle {
        ControllerHandle {
            req: mpsc::channel(1).0,
            emergency_req: mpsc::channel(EMERGENCY_QUEUE).0,
            control_tx,
            control_results: Arc::new(Mutex::new(VecDeque::new())),
            control_ops: Arc::new(Mutex::new(HashMap::new())),
            next_op: Arc::new(AtomicU64::new(0)),
            manual_policy: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(NotifyWrapper(tokio::sync::Notify::new())),
            done: Arc::new(AtomicBool::new(false)),
            snapshot: Arc::new(Mutex::new(ControllerSnapshot::default())),
        }
    }

    #[test]
    fn full_ordinary_request_queue_accepts_bounded_emergency_reset() {
        let (control_tx, _control_rx) = std::sync::mpsc::sync_channel(1);
        let (ordinary, ordinary_rx) = mpsc::channel(1);
        ordinary
            .try_send(ControllerReq::Presentation {
                targets: vec![("a".into(), 1)],
                command: PresentationCommand::Close { operation_id: 1, show_id: 2 },
            })
            .unwrap();
        let (emergency, mut emergency_rx) = mpsc::channel(EMERGENCY_QUEUE);
        let mut handle = handle_for_test(control_tx);
        handle.req = ordinary;
        handle.emergency_req = emergency;
        handle
            .force_reset_presentation("a".into(), 1, 100, 2)
            .expect("Reset не зависит от заполненного ordinary ControllerReq");
        let request = emergency_rx.try_recv().unwrap();
        assert!(matches!(
            request,
            ControllerReq::Presentation {
                command: PresentationCommand::ForceReset { operation_id: 100, show_id: 2 },
                ..
            }
        ));
        drop(ordinary_rx);
    }

    #[test]
    fn emergency_request_queue_is_bounded_and_reports_overflow() {
        let (control_tx, _control_rx) = std::sync::mpsc::sync_channel(1);
        let (emergency, _emergency_rx) = mpsc::channel(EMERGENCY_QUEUE);
        let mut handle = handle_for_test(control_tx);
        handle.emergency_req = emergency;
        for operation in 1..=EMERGENCY_QUEUE as u64 {
            handle.force_reset_presentation("a".into(), 1, operation, 2).unwrap();
        }
        assert!(handle
            .force_reset_presentation("a".into(), 1, 999, 2)
            .is_err());
    }

    #[test]
    fn reset_cancellation_preserves_newer_start_and_other_show() {
        let old_next = PresentationCommand::GoToSlide {
            operation_id: 10,
            show_id: 5,
            slide_number: 2,
        };
        let new_start = PresentationCommand::Open {
            operation_id: 101,
            show_id: 5,
            file: FileMeta { name: "new.pptx".into(), sha256: "a".repeat(64), size: 1 },
            display_mode: DisplayMode::Pse,
        };
        let other = PresentationCommand::GoToSlide {
            operation_id: 10,
            show_id: 6,
            slide_number: 2,
        };
        assert!(reset_cancels_command(&old_next, 5, 100));
        assert!(!reset_cancels_command(&new_start, 5, 100));
        assert!(!reset_cancels_command(&other, 5, 100));
    }

    #[test]
    fn full_control_queue_returns_error_without_blocking() {
        let (control_tx, _control_rx) = std::sync::mpsc::sync_channel(1);
        control_tx
            .try_send(ControllerReq::Disconnect { op_id: 0, agent_id: "a".into(), reply: None })
            .unwrap();
        let h = handle_for_test(control_tx);
        assert!(h
            .control_send(
                1,
                "disconnect",
                "b",
                ControllerReq::Disconnect { op_id: 1, agent_id: "b".into(), reply: None }
            )
            .is_err());
        assert!(h.drain_control_results().is_empty(), "отклонённая операция не оставляет ожидания");
    }

    #[test]
    fn control_result_survives_full_gui_event_queue() {
        let (control_tx, _control_rx) = std::sync::mpsc::sync_channel(1);
        let h = handle_for_test(control_tx);
        let (ev_tx, ev_rx) = std::sync::mpsc::sync_channel(1);
        ev_tx.try_send(FleetEvent::ServerStopped).unwrap(); // очередь событий заполнена
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        h.control_ops
            .lock()
            .unwrap()
            .insert(7, ("disconnect".into(), "agent".into()));
        emit_control_result(
            &h.control_results,
            &h.control_ops,
            &ev_tx,
            &wake,
            ControlResultRecord {
                op_id: 7,
                agent_id: "agent".into(),
                action: "disconnect".into(),
                ok: true,
                message: "готово".into(),
            },
        );
        assert!(ev_rx.try_recv().is_ok());
        assert!(ev_rx.try_recv().is_err(), "событие не доставлено из-за переполнения");
        let drained = h.drain_control_results();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].op_id, 7);
        assert!(drained[0].ok);
        assert!(h.control_ops.lock().unwrap().is_empty());
    }

    #[test]
    fn stop_gives_pending_control_operation_terminal_status() {
        let (control_tx, _control_rx) = std::sync::mpsc::sync_channel(1);
        let h = handle_for_test(control_tx);
        h.control_ops
            .lock()
            .unwrap()
            .insert(3, ("remove".into(), "agent".into()));
        h.stop();
        let drained = h.drain_control_results();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].op_id, 3);
        assert!(!drained[0].ok);
        assert!(drained[0].message.contains("остановлен"));
    }

    #[test]
    fn session_guard_marks_snapshot_offline_even_when_cleanup_channel_is_closed() {
        let snapshot: SharedSnapshot = Arc::new(Mutex::new(ControllerSnapshot::default()));
        let mut rec = Record::new("guard-agent", "Guard");
        rec.state = AgentConnectionState::Online;
        rec.session_id = 7;
        snapshot_upsert(&snapshot, rec);
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        let lease = SessionLease::new("guard-agent".into(), 7, tx, snapshot.clone());
        drop(lease);
        let s = snapshot_lock(&snapshot);
        let rec = s.agents.get("guard-agent").unwrap();
        assert_eq!(rec.state, AgentConnectionState::Offline);
        assert_eq!(rec.session_id, 0);
    }

    #[test]
    fn operational_snapshot_is_bounded_and_keeps_online() {
        let snapshot: SharedSnapshot = Arc::new(Mutex::new(ControllerSnapshot::default()));
        let mut online = Record::new("online", "Online");
        online.state = AgentConnectionState::Online;
        online.session_id = 1;
        snapshot_upsert(&snapshot, online);
        for i in 0..(MAX_OPERATIONAL_AGENTS + 100) {
            let mut r = Record::new(&format!("off-{i}"), &format!("off-{i:05}"));
            r.state = AgentConnectionState::Offline;
            r.last_seen = Some(Instant::now());
            snapshot_upsert(&snapshot, r);
        }
        let s = snapshot_lock(&snapshot);
        assert!(s.agents.len() <= MAX_OPERATIONAL_AGENTS);
        assert!(s.agents.contains_key("online"), "Online-запись не вытесняется");
    }
}

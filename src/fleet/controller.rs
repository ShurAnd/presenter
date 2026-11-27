//! Управляющий сервер агентов: один Tokio runtime на сервер, по задаче на
//! соединение, ограниченные очереди, handshake + HMAC-авторизация, heartbeat,
//! диагностические команды и тайм-ауты результатов.
//!
//! Лабораторный режим первого этапа: транспорт ws:// (без TLS), только для
//! доверенной локальной сети. Сообщения ограничены по размеру.

use super::auth;
use super::protocol::{
    encode, AgentToController, AuthRejectCode, CommandOutcome, ControllerToAgent, FleetCommand, FLEET_PROTOCOL_VERSION,
    COMMAND_TIMEOUT_SECS, HANDSHAKE_TIMEOUT_SECS, HEARTBEAT_SECS, INACTIVITY_TIMEOUT_SECS, MAX_MESSAGE_BYTES,
};
use super::registry::{AgentConnectionState, AgentRecord as Record};
use super::ControllerSettings;
use crate::jlog;
use futures_util::{SinkExt, StreamExt};
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, OwnedSemaphorePermit, Semaphore};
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
/// Heartbeat-активность можно терять при переполнении — это не критическое событие.
const ACTIVITY_QUEUE: usize = 256;

/// События сервера → GUI.
pub enum FleetEvent {
    ServerStarted { address: String },
    ServerError { message: String },
    ServerStopped,
    AgentUpsert(Record),
    AgentOffline { agent_id: String, session_id: u64, error: String },
    AgentActivity { agent_id: String, session_id: u64, heartbeat: bool },
    AgentRejected { agent_id: String, name: String, address: String, reason: String, incompatible: bool },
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
}

type SharedSnapshot = Arc<Mutex<ControllerSnapshot>>;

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
    s.server_error.clear();
    for rec in s.agents.values_mut() {
        if rec.state == AgentConnectionState::Online {
            rec.state = AgentConnectionState::Offline;
            rec.session_id = 0;
            rec.last_error = "сервер остановлен".into();
        }
    }
}

fn snapshot_upsert(shared: &SharedSnapshot, record: Record) {
    let mut s = snapshot_lock(shared);
    s.agents.insert(record.agent_id.clone(), record);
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
        }
    }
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

/// Ограниченная доставка в GUI: критические состояния всё равно доступны через
/// `ControllerSnapshot`, поэтому переполнение не теряет итоговый статус.
fn emit(ev: &SyncSender<FleetEvent>, wake: &Arc<dyn Fn() + Send + Sync>, event: FleetEvent) {
    match ev.try_send(event) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => jlog!("[FleetController] Очередь событий GUI переполнена; состояние доступно в снимке"),
        Err(TrySendError::Disconnected(_)) => {}
    }
    (wake)();
}

enum ControllerReq {
    Send { agents: Vec<String>, command: FleetCommand },
}

/// Ручка сервера для GUI. Отмена приоритетная (AtomicBool + Notify), без ожидания.
pub struct ControllerHandle {
    req: mpsc::Sender<ControllerReq>,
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

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.notify.0.notify_waiters();
    }

    pub fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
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
pub fn start(
    settings: ControllerSettings,
    secret: String,
    ev: SyncSender<FleetEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> ControllerHandle {
    let (req_tx, req_rx) = mpsc::channel(128);
    let cancel = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(NotifyWrapper(tokio::sync::Notify::new()));
    let done = Arc::new(AtomicBool::new(false));
    let snapshot: SharedSnapshot = Arc::new(Mutex::new(ControllerSnapshot::default()));
    let (c, n, d, s) = (cancel.clone(), notify.clone(), done.clone(), snapshot.clone());
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                let message = format!("не удалось создать runtime: {e}");
                snapshot_server_failed(&s, &message);
                emit(&ev, &wake, FleetEvent::ServerError { message });
                d.store(true, Ordering::SeqCst);
                return;
            }
        };
        runtime.block_on(run_server(settings, secret, ev, wake, req_rx, c, n, s));
        d.store(true, Ordering::SeqCst);
    });
    ControllerHandle { req: req_tx, cancel, notify, done, snapshot }
}

enum Internal {
    Register {
        record: Record,
        tx: mpsc::Sender<ControllerToAgent>,
        reply: oneshot::Sender<Result<u64, (AuthRejectCode, String)>>,
    },
    Activity { agent_id: String, session_id: u64, heartbeat: bool },
    Closed { agent_id: String, session_id: u64, error: String },
    Result { agent_id: String, session_id: u64, command_id: u64, status: CommandOutcome, message: String },
    Rejected { agent_id: String, name: String, address: String, reason: String, incompatible: bool },
    AuthFail { ip: IpAddr },
}

struct Session {
    session_id: u64,
    tx: mpsc::Sender<ControllerToAgent>,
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
    secret: String,
    ev: SyncSender<FleetEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    mut req_rx: mpsc::Receiver<ControllerReq>,
    cancel: Arc<AtomicBool>,
    notify: Arc<NotifyWrapper>,
    snapshot: SharedSnapshot,
) {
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
    jlog!("[FleetController] Сервер запущен на {local}");
    jlog!("[FleetController] FLEET_SERVER_STARTED address={local}");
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
    let mut limiter = RateLimiter::default();
    let mut sweep = tokio::time::interval(COMMAND_SWEEP);
    sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        tokio::select! {
            _ = notify.0.notified() => {}
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else { continue };
                let ip = RateLimiter::normalize(peer.ip());
                if limiter.blocked_at(ip, Instant::now()) {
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
                let secret = secret.clone();
                let snapshot = snapshot.clone();
                tokio::spawn(async move {
                    let _ = handle_conn(stream, peer.to_string(), ip, secret, tx, activity, permit, ip_slot, snapshot).await;
                });
            }
            Some(internal) = internal_rx.recv() => {
                match internal {
                    Internal::AuthFail { ip } => limiter.record_failure_at(ip, Instant::now()),
                    Internal::Register { mut record, tx, reply } => {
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
                        let sid = next_session;
                        next_session = next_session.saturating_add(1);
                        record.session_id = sid;
                        record.state = AgentConnectionState::Online;
                        record.connected_at = Some(Instant::now());
                        record.last_seen = Some(Instant::now());
                        record.last_heartbeat = Some(Instant::now());
                        sessions.insert(record.agent_id.clone(), Session { session_id: sid, tx });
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
                        emit(&ev, &wake, FleetEvent::CommandResult {
                            command_id, agent_id, session_id, command: p.command, outcome: status,
                            message, rtt_ms: Some(rtt),
                        });
                        (wake)();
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
            Some(req) = req_rx.recv() => {
                match req {
                    ControllerReq::Send { agents, command } => {
                        for id in agents {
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
    jlog!("[FleetController] Сервер остановлен");
    jlog!("[FleetController] FLEET_SERVER_STOPPED");
    emit(&ev, &wake, FleetEvent::ServerStopped);
    (wake)();
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES)).max_frame_size(Some(MAX_MESSAGE_BYTES))
}

type ServerWs = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;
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

/// Одно соединение: весь путь от TCP до регистрации ограничен одним абсолютным
/// deadline. Слот неавторизованного соединения освобождается Drop-ом permit-а
/// после успешной регистрации, ошибки, тайм-аута или отмены задачи.
#[allow(clippy::too_many_arguments)]
async fn handle_conn(
    stream: tokio::net::TcpStream,
    address: String,
    ip: IpAddr,
    secret: String,
    internal: mpsc::Sender<Internal>,
    activity: mpsc::Sender<Internal>,
    permit: OwnedSemaphorePermit,
    ip_slot: IpSlot,
    snapshot: SharedSnapshot,
) -> Result<(), String> {
    let established = tokio::time::timeout(
        Duration::from_secs(HANDSHAKE_TIMEOUT_SECS),
        establish(stream, &address, ip, &secret, &internal, &snapshot),
    )
    .await;
    let (hello, session, ws, out_rx, lease) = match established {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return Err(e),
        Err(_) => {
            jlog!("[FleetController] Тайм-аут handshake: {address}");
            return Err("тайм-аут handshake".into());
        }
    };
    // Авторизованная сессия больше не занимает слот неавторизованных.
    drop(permit);
    drop(ip_slot);
    session_loop(hello, session, ws, out_rx, internal, activity, lease).await
}

/// WebSocket handshake, Hello, challenge, Authenticate, регистрация и отправка
/// AuthResult/Registered — всё внутри одного внешнего timeout.
async fn establish(
    stream: tokio::net::TcpStream,
    address: &str,
    ip: IpAddr,
    secret: &str,
    internal: &mpsc::Sender<Internal>,
    snapshot: &SharedSnapshot,
) -> Result<(super::protocol::AgentHello, u64, ServerWs, mpsc::Receiver<ControllerToAgent>, SessionLease), String> {
    let mut ws = tokio_tungstenite::accept_async_with_config(stream, Some(ws_config()))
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
    let ack = ControllerToAgent::HelloAck { protocol_version: FLEET_PROTOCOL_VERSION, challenge: challenge.clone() };
    send_msg(&mut ws, &ack).await?;

    let text = recv_text(&mut ws).await?;
    let AgentToController::Authenticate { agent_id, proof } = super::protocol::decode_agent::<AgentToController>(&text)?
    else {
        return Err("ожидался Authenticate".into());
    };
    if agent_id != hello.agent_id {
        let _ = internal.send(Internal::AuthFail { ip }).await;
        let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
            ok: false, code: Some(AuthRejectCode::ProtocolError), reason: "AgentId не совпадает с Hello".into(),
        }).await;
        return Err("AgentId не совпадает с Hello".into());
    }
    if !auth::verify_proof(secret, &challenge, &agent_id, FLEET_PROTOCOL_VERSION, &proof) {
        // Сначала учитываем неудачу, затем отвечаем: следующая попытка уже
        // увидит обновлённый rate limit.
        let _ = internal.send(Internal::AuthFail { ip }).await;
        let _ = send_msg(&mut ws, &ControllerToAgent::AuthResult {
            ok: false, code: Some(AuthRejectCode::InvalidCredentials), reason: "неверный секрет подключения".into(),
        })
        .await;
        jlog!("[FleetController] Отказ авторизации агента {agent_id}");
        return Err("авторизация".into());
    }

    // Регистрация: сервер решает, не занят ли AgentId.
    let (out_tx, out_rx) = mpsc::channel::<ControllerToAgent>(32);
    let mut record = Record::new(&hello.agent_id, &hello.name);
    record.address = address.to_string();
    record.app_version = hello.app_version.clone();
    record.protocol_version = hello.protocol_version;
    record.capabilities = hello.capabilities.clone();
    record.computer = hello.computer.clone();
    record.os_version = hello.os_version.clone();
    record.arch = hello.arch.clone();
    record.primary_screen = hello.primary_screen.clone().unwrap_or_default();
    let (reply_tx, reply_rx) = oneshot::channel();
    if internal.send(Internal::Register { record, tx: out_tx, reply: reply_tx }).await.is_err() {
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
    if let Err(e) = send_msg(&mut ws, &ControllerToAgent::Registered { session_id: session, heartbeat_secs: HEARTBEAT_SECS }).await {
        // Сессия уже зарегистрирована в реестре — обязательно снимаем её.
        lease.set_reason("не удалось отправить Registered");
        lease.mark_offline();
        let _ = internal.send(Internal::Closed {
            agent_id: hello.agent_id.clone(), session_id: session, error: "не удалось отправить Registered".into(),
        }).await;
        lease.disarm();
        return Err(e);
    }
    jlog!("[FleetController] SESSION_OPEN id={} session={session}", hello.agent_id);
    Ok((hello, session, ws, out_rx, lease))
}

async fn session_loop(
    hello: super::protocol::AgentHello,
    session: u64,
    ws: ServerWs,
    mut out_rx: mpsc::Receiver<ControllerToAgent>,
    internal: mpsc::Sender<Internal>,
    activity: mpsc::Sender<Internal>,
    mut lease: SessionLease,
) -> Result<(), String> {
    let (mut sink, mut stream) = ws.split();
    let mut last_seen = Instant::now();
    let mut last_activity_sent: Option<Instant> = None;
    let mut interval = tokio::time::interval(Duration::from_millis(500));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let result = loop {
        tokio::select! {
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
                                if let Err(e) = sink_send(&mut sink, Message::Text(encode(&ControllerToAgent::HeartbeatAck).unwrap_or_default().into())).await {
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
                            Ok(AgentToController::Heartbeat { .. }) | Ok(AgentToController::CommandResult { .. }) => {
                                // Чужой AgentId в сообщении авторизованной сессии.
                                break Err("некорректный AgentId в сообщении".to_string());
                            }
                            Ok(AgentToController::Hello(_)) | Ok(AgentToController::Authenticate { .. }) => {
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
            Some(msg) = out_rx.recv() => {
                if let Ok(text) = encode(&msg) {
                    if let Err(e) = sink_send(&mut sink, Message::Text(text.into())).await {
                        break Err(format!("не удалось отправить команду: {e}"));
                    }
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
}

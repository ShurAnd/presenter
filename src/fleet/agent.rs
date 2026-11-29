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
    decode_controller, encode, AgentCapabilities, AgentHello, AgentToController, AuthRejectCode, Capability, CommandOutcome,
    ControllerToAgent, FleetCommand, FLEET_PROTOCOL_VERSION, INACTIVITY_TIMEOUT_SECS, MAX_MESSAGE_BYTES,
};
use super::tls;
use crate::jlog;
use futures_util::{SinkExt, StreamExt};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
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
        }
    }
}

pub const AGENT_EVENT_QUEUE: usize = 128;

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
        }
    }
    let _ = ev.try_send(event);
    (wake)();
}

pub struct AgentHandle {
    cancel: Arc<AtomicBool>,
    drop_requested: Arc<AtomicBool>,
    retry_requested: Arc<AtomicBool>,
    skip_next_command: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
    done: Arc<AtomicBool>,
    snapshot: SharedAgentSnapshot,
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
}

impl Drop for AgentHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Явное подключение агента. Постоянного автозапуска при старте программы нет;
/// `--auto-connect` включает его только для явно лабораторного экземпляра.
pub fn start(settings: AgentSettings, secret: String, ev: SyncSender<AgentEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> AgentHandle {
    let signals = Signals {
        cancel: Arc::new(AtomicBool::new(false)),
        drop: Arc::new(AtomicBool::new(false)),
        retry: Arc::new(AtomicBool::new(false)),
        skip_next: Arc::new(AtomicBool::new(false)),
        notify: Arc::new(tokio::sync::Notify::new()),
    };
    let done = Arc::new(AtomicBool::new(false));
    let snapshot: SharedAgentSnapshot = Arc::new(std::sync::Mutex::new(AgentSnapshot::default()));
    let (thread_signals, done_thread, snapshot_thread) = (signals.clone(), done.clone(), snapshot.clone());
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
        runtime.block_on(run_agent(settings, secret, ev, wake, thread_signals, snapshot_thread));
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

async fn run_agent(
    settings: AgentSettings,
    mut secret: String,
    ev: SyncSender<AgentEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    signals: Signals,
    snapshot: SharedAgentSnapshot,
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
                mark_untrusted(&settings);
                if let Err(e) = rotate_secret(&settings, &mut secret, &ev, &wake, &snapshot) {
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
                    mark_untrusted(&settings);
                    if let Err(e) = rotate_secret(&settings, &mut secret, &ev, &wake, &snapshot) {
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
            let _ = cancel_pending_request(&settings, &secret, &request_id).await;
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
async fn cancel_pending_request(settings: &AgentSettings, secret: &str, request_id: &str) -> Result<(), String> {
    let work = async {
        let mut ws = connect_wss(settings).await.map_err(|_| "нет соединения".to_string())?;
        let text = encode(&AgentToController::Hello(build_hello(settings, false))).map_err(|e| e.to_string())?;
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

fn build_hello(settings: &AgentSettings, manual: bool) -> AgentHello {
    AgentHello {
        agent_id: settings.agent_id.clone(),
        name: if settings.name.trim().is_empty() { "Агент".into() } else { settings.name.clone() },
        computer: std::env::var("COMPUTERNAME").unwrap_or_default(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        protocol_version: FLEET_PROTOCOL_VERSION,
        arch: std::env::consts::ARCH.into(),
        os_version: os_version(),
        primary_screen: primary_screen(),
        capabilities: capabilities(),
        manual,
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
) -> RunOutcome {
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
    let hello = build_hello(settings, manual);
    if let Err(f) = send_full(&mut ws, &AgentToController::Hello(hello), signals).await {
        return fail(f, trusted);
    }
    let ack = match recv_full(&mut ws, signals).await {
        Ok(v) => v,
        Err(f) => return fail(f, trusted),
    };
    let challenge = match ack {
        ControllerToAgent::HelloAck { protocol_version, challenge } => {
            if protocol_version != FLEET_PROTOCOL_VERSION {
                return fail(Failure::Incompatible(format!(
                    "несовместимая версия протокола сервера: {protocol_version} (нужна {FLEET_PROTOCOL_VERSION})"
                )), trusted);
            }
            challenge
        }
        ControllerToAgent::Error { reason } => return fail(Failure::Incompatible(reason), trusted),
        _ => return fail(Failure::Network("ожидался HelloAck".into()), trusted),
    };

    let token = settings.enrollment_token();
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
                        mark_untrusted(settings);
                        match rotate_secret(settings, secret, ev, wake, snapshot) {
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
        Ok(ControllerToAgent::Registered { session_id, heartbeat_secs }) => (session_id, heartbeat_secs),
        Ok(ControllerToAgent::Disconnect { reason }) => return fail(Failure::RemoteStop(reason), trusted),
        Ok(_) => return fail(Failure::Network("ожидался Registered".into()), trusted),
        Err(f) => return fail(f, trusted),
    };
    *pending_request = None;
    if let Some(path) = settings.source_path.as_deref() {
        if let Err(e) = crate::fleet::config::persist_agent_trusted(path, true) {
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
    let heartbeat = Duration::from_secs(heartbeat_secs.clamp(2, 60));
    let mut tick = tokio::time::interval(heartbeat);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_rx = Instant::now();
    let mut seen: VecDeque<u64> = VecDeque::new();
    let mut tick_cancel = tokio::time::interval(Duration::from_millis(200));
    tick_cancel.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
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
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match decode_controller::<ControllerToAgent>(&text) {
                            Ok(ControllerToAgent::Command { command_id, command }) => {
                                last_rx = Instant::now();
                                emit_agent_event(snapshot, ev, wake, AgentEvent::Activity);
                                (wake)();
                                if seen.contains(&command_id) {
                                    let _ = send_split(&mut sink, &AgentToController::CommandResult {
                                        command_id, agent_id: settings.agent_id.clone(),
                                        status: CommandOutcome::Rejected, message: "повторная команда".into(),
                                    }).await;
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
                                let (status, message) = execute(settings, ev, &command, wake, snapshot);
                                let _ = send_split(&mut sink, &AgentToController::CommandResult {
                                    command_id, agent_id: settings.agent_id.clone(), status, message,
                                }).await;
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
                    Some(Ok(Message::Ping(p))) => {
                        let _ = tokio::time::timeout(AGENT_WRITE_TIMEOUT, sink.send(Message::Pong(p))).await;
                    }
                    Some(Ok(Message::Close(_))) | None => return session_outcome_none(true),
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return session_outcome(Failure::Network(format!("соединение: {e}")), true),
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

fn mark_untrusted(settings: &AgentSettings) {
    if let Some(path) = settings.source_path.as_deref() {
        if let Err(e) = crate::fleet::config::persist_agent_trusted(path, false) {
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
) -> Result<(), String> {
    let new_secret = auth::generate_secret();
    let secret_blob = crate::vinteo::credentials::protect(&new_secret)
        .map_err(|e| format!("не удалось защитить новый индивидуальный секрет: {e}"))?;
    // Критично: сохранить секрет до отправки EnrollmentRequest. При ошибке
    // Controller не должен узнать новый секрет.
    if let Some(path) = settings.source_path.as_deref() {
        crate::fleet::config::persist_agent_secret(path, &secret_blob, false, &settings.controller_id)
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
                primary_screen().unwrap_or_else(|| "неизвестен".into())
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

fn capabilities() -> AgentCapabilities {
    AgentCapabilities {
        powerpoint: detect_powerpoint(),
        pdf: true,
        video: true,
        image: true,
        remote_show: false, // первый этап: удалённый показ ещё не реализован
    }
}

/// Безопасная проверка наличия PowerPoint без запуска приложения.
fn detect_powerpoint() -> Capability {
    let candidates = [
        r"C:\Program Files\Microsoft Office\root\Office16\POWERPNT.EXE",
        r"C:\Program Files (x86)\Microsoft Office\root\Office16\POWERPNT.EXE",
    ];
    if candidates.iter().any(|p| std::path::Path::new(p).is_file()) {
        return Capability::Detected;
    }
    #[cfg(windows)]
    {
        if crate::registry::get(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\POWERPNT.EXE", "").is_some() {
            return Capability::Detected;
        }
    }
    Capability::Unknown
}

fn os_version() -> String {
    #[cfg(windows)]
    {
        let name = crate::registry::get(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "ProductName").unwrap_or_default();
        let build = crate::registry::get(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").unwrap_or_default();
        if !name.is_empty() {
            return format!("{name} {build}").trim().to_string();
        }
    }
    std::env::consts::OS.into()
}

fn primary_screen() -> Option<String> {
    crate::display::list().first().map(|m| m.label(1))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let cfg = crate::fleet::config::FleetConfig { agent: settings.clone(), ..Default::default() };
        crate::fleet::config::save_to(&path, &cfg).unwrap();
        let (tx, _rx) = std::sync::mpsc::sync_channel(1);
        tx.try_send(AgentEvent::Activity).unwrap(); // очередь событий заполнена
        let snapshot = Arc::new(std::sync::Mutex::new(AgentSnapshot::default()));
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        let mut secret = "old".repeat(16);
        rotate_secret(&settings, &mut secret, &tx, &wake, &snapshot).unwrap();
        let disk = crate::fleet::config::load_from(&path);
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

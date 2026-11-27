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
use crate::jlog;
use futures_util::{SinkExt, StreamExt};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AgentLinkState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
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
}

/// Авторитетное состояние Agent для GUI: даже если ограниченная очередь
/// событий переполнена, окно показывает фактическое состояние.
#[derive(Clone, Debug)]
pub struct AgentSnapshot {
    pub state: AgentLinkState,
    pub note: String,
    pub last_activity: Option<Instant>,
    pub identify: Option<(String, Instant)>,
}

impl Default for AgentSnapshot {
    fn default() -> Self {
        Self { state: AgentLinkState::Disconnected, note: "не подключено".into(), last_activity: None, identify: None }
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
    Busy(AuthRejectCode, String),
    Cancelled,
}

struct RunOutcome {
    /// Регистрация и handshake успешно завершились (backoff нужно сбросить).
    connected: bool,
    /// Ручная остановка оператором, а не сетевой сбой.
    manual_stop: bool,
    failure: Option<Failure>,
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
/// Ограниченное время сетевой записи Agent: Close/Heartbeat/Result не должны
/// навсегда блокировать проверку отмены.
const AGENT_WRITE_TIMEOUT: Duration = Duration::from_secs(3);
const AGENT_CLOSE_TIMEOUT: Duration = Duration::from_secs(1);

fn backoff_delay(attempt: usize) -> Duration {
    let base = BACKOFF[attempt.min(BACKOFF.len() - 1)];
    // Ограниченный jitter 0..500 мс.
    let jitter = (auth::random_bytes(2)[0] as u64 * 4) % 500;
    Duration::from_millis(base * 1000 + jitter)
}

async fn run_agent(
    settings: AgentSettings,
    secret: String,
    ev: SyncSender<AgentEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    signals: Signals,
    snapshot: SharedAgentSnapshot,
) {
    let mut attempt = 0usize;
    let mut busy_streak = 0u32;
    let mut final_state: Option<(AgentLinkState, String)> = None;
    loop {
        if signals.cancel.load(Ordering::SeqCst) {
            break;
        }
        final_state = None;
        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Connecting, note: "подключение…".into() });
        (wake)();
        let outcome = run_once(&settings, &secret, &ev, &wake, &signals, &snapshot).await;
        if outcome.connected {
            // Успешный handshake и регистрация сбрасывают backoff.
            attempt = 0;
            busy_streak = 0;
        }
        if signals.cancel.load(Ordering::SeqCst) || outcome.manual_stop {
            break;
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
            Some(Failure::Incompatible(reason)) => {
                emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Incompatible, note: reason.clone() });
                jlog!("[FleetAgent] {reason}");
                final_state = Some((AgentLinkState::Incompatible, reason));
                break;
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
        let delay = backoff_delay(attempt);
        attempt = attempt.saturating_add(1);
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
    if let Some((state, note)) = final_state {
        // Не заменяем конкретную причину (неверный секрет, несовместимость)
        // общей надписью «отключено».
        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state, note });
    } else {
        emit_agent_event(&snapshot, &ev, &wake, AgentEvent::State { state: AgentLinkState::Disconnected, note: "отключено".into() });
    }
    jlog!("[FleetAgent] Агент остановлен");
    jlog!("[FleetAgent] AGENT_STOPPED");
    (wake)();
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES)).max_frame_size(Some(MAX_MESSAGE_BYTES))
}

fn url(settings: &AgentSettings) -> String {
    let server = settings.server.trim().trim_end_matches('/');
    let (scheme, rest) = if let Some(rest) = server.strip_prefix("ws://") {
        ("ws", rest)
    } else if let Some(rest) = server.strip_prefix("wss://") {
        ("wss", rest)
    } else {
        ("ws", server)
    };
    // Явный порт в поле «сервер» не дублируем. IPv6 без скобок оборачиваем.
    let has_port = if let Some(r) = rest.strip_prefix('[') {
        r.split_once("]:").is_some_and(|(_, p)| p.parse::<u16>().is_ok())
    } else {
        rest.rsplit_once(':').is_some_and(|(h, p)| !h.contains(':') && p.parse::<u16>().is_ok())
    };
    let host = if rest.starts_with('[') || !rest.contains(':') || has_port {
        rest.to_string()
    } else {
        format!("[{rest}]")
    };
    if has_port {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}:{}", settings.port)
    }
}

async fn run_once(
    settings: &AgentSettings,
    secret: &str,
    ev: &SyncSender<AgentEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    signals: &Signals,
    snapshot: &SharedAgentSnapshot,
) -> RunOutcome {
    // Подключение можно отменить на любом этапе, не дожидаясь системного
    // тайм-аута TCP/DNS.
    let mut connect = Box::pin(tokio_tungstenite::connect_async_with_config(url(settings), Some(ws_config()), false));
    let (mut ws, _) = loop {
        if let Some(f) = signals.poll() {
            return failure(f);
        }
        tokio::select! {
            res = &mut connect => {
                match res {
                    Ok(v) => break v,
                    Err(e) => return failure(Failure::Network(format!("connect: {e}"))),
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(150)) => {}
            _ = signals.notify.notified() => {}
        }
    };
    let hello = AgentHello {
        agent_id: settings.agent_id.clone(),
        name: if settings.name.trim().is_empty() { "Агент".into() } else { settings.name.clone() },
        computer: std::env::var("COMPUTERNAME").unwrap_or_default(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        protocol_version: FLEET_PROTOCOL_VERSION,
        arch: std::env::consts::ARCH.into(),
        os_version: os_version(),
        primary_screen: primary_screen(),
        capabilities: capabilities(),
    };
    if let Err(f) = send_full(&mut ws, &AgentToController::Hello(hello), signals).await {
        return failure(f);
    }
    let ack = match recv_full(&mut ws, signals).await {
        Ok(v) => v,
        Err(f) => return failure(f),
    };
    let challenge = match ack {
        ControllerToAgent::HelloAck { protocol_version, challenge } => {
            if protocol_version != FLEET_PROTOCOL_VERSION {
                return failure(Failure::Incompatible(format!(
                    "несовместимая версия протокола сервера: {protocol_version} (нужна {FLEET_PROTOCOL_VERSION})"
                )));
            }
            challenge
        }
        ControllerToAgent::Error { reason } => return failure(Failure::Incompatible(reason)),
        _ => return failure(Failure::Network("ожидался HelloAck".into())),
    };
    let proof = auth::proof(secret, &challenge, &settings.agent_id, FLEET_PROTOCOL_VERSION);
    if let Err(f) = send_full(&mut ws, &AgentToController::Authenticate { agent_id: settings.agent_id.clone(), proof }, signals).await {
        return failure(f);
    }
    let auth = match recv_full(&mut ws, signals).await {
        Ok(v) => v,
        Err(f) => return failure(f),
    };
    match auth {
        ControllerToAgent::AuthResult { ok: true, .. } => {}
        ControllerToAgent::AuthResult { ok: false, reason, code } => {
            return failure(match code {
                Some(AuthRejectCode::InvalidCredentials) | None => Failure::Auth(reason),
                Some(AuthRejectCode::UnsupportedProtocol) | Some(AuthRejectCode::ProtocolError) => Failure::Incompatible(reason),
                Some(code) if code.retryable() => Failure::Busy(code, reason),
                // Новые коды, которых нет в этой сборке, безопаснее считать
                // окончательным отказом, чем зацикливать переподключение.
                Some(code) => Failure::Incompatible(format!("{reason} ({})", code.label())),
            });
        }
        ControllerToAgent::Error { reason } => return failure(Failure::Incompatible(reason)),
        _ => return failure(Failure::Network("ожидался AuthResult".into())),
    }
    let (session_id, heartbeat_secs) = match recv_full(&mut ws, signals).await {
        Ok(ControllerToAgent::Registered { session_id, heartbeat_secs }) => (session_id, heartbeat_secs),
        Ok(_) => return failure(Failure::Network("ожидался Registered".into())),
        Err(f) => return failure(f),
    };
    jlog!("[FleetAgent] Подключено к серверу, сессия {session_id}");
    jlog!("[FleetAgent] AGENT_CONNECTED session={session_id}");
    emit_agent_event(snapshot, ev, wake, AgentEvent::State { state: AgentLinkState::Connected, note: format!("сессия {session_id}") });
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
            return RunOutcome { connected: true, manual_stop: matches!(f, Failure::Cancelled), failure: Some(f) };
        }
        tokio::select! {
            _ = tick.tick() => {
                let msg = AgentToController::Heartbeat { agent_id: settings.agent_id.clone() };
                if send_split(&mut sink, &msg).await.is_err() {
                    return RunOutcome { connected: true, manual_stop: false, failure: Some(Failure::Network("heartbeat не отправлен".into())) };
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
                            Ok(ControllerToAgent::Error { reason }) => {
                                return RunOutcome { connected: true, manual_stop: false, failure: Some(Failure::Network(reason)) };
                            }
                            Ok(_) => {
                                return RunOutcome { connected: true, manual_stop: false, failure: Some(Failure::Network("неожиданное сообщение сервера".into())) };
                            }
                            Err(e) => {
                                return RunOutcome { connected: true, manual_stop: false, failure: Some(Failure::Network(format!("некорректное сообщение: {e}"))) };
                            }
                        }
                    }
                    Some(Ok(Message::Ping(p))) => {
                        let _ = tokio::time::timeout(AGENT_WRITE_TIMEOUT, sink.send(Message::Pong(p))).await;
                    }
                    Some(Ok(Message::Close(_))) | None => return RunOutcome { connected: true, manual_stop: false, failure: None },
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return RunOutcome { connected: true, manual_stop: false, failure: Some(Failure::Network(format!("соединение: {e}"))) },
                }
            }
            _ = tick_cancel.tick() => {
                if signals.cancel.load(Ordering::SeqCst) {
                    jlog!("[FleetAgent] MANUAL_TRANSPORT_CLOSE session={session_id}");
                    close_agent_sink(&mut sink).await;
                    return RunOutcome { connected: true, manual_stop: true, failure: None };
                }
                if last_rx.elapsed() > Duration::from_secs(INACTIVITY_TIMEOUT_SECS) {
                    return RunOutcome { connected: true, manual_stop: false, failure: Some(Failure::Network("сервер не отвечает".into())) };
                }
            }
            _ = signals.notify.notified() => {}
        }
    }
}

fn failure(f: Failure) -> RunOutcome {
    let manual_stop = matches!(f, Failure::Cancelled);
    RunOutcome { connected: false, manual_stop, failure: Some(f) }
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
    ws: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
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
    ws: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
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

type AgentSink = futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Message,
>;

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
    fn urls_handle_ipv4_ipv6_and_explicit_ports() {
        let mut s = AgentSettings { server: "127.0.0.1".into(), port: 15900, ..AgentSettings::default() };
        assert_eq!(url(&s), "ws://127.0.0.1:15900");
        s.server = "127.0.0.1:15901".into();
        assert_eq!(url(&s), "ws://127.0.0.1:15901");
        s.server = "::1".into();
        s.port = 15900;
        assert_eq!(url(&s), "ws://[::1]:15900");
        s.server = "[::1]:15902".into();
        assert_eq!(url(&s), "ws://[::1]:15902");
        s.server = "wss://controller.example".into();
        s.port = 443;
        assert_eq!(url(&s), "wss://controller.example:443");
    }
}

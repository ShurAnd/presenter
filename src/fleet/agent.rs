//! Клиент агента: подключение к управляющему серверу, HMAC-авторизация,
//! heartbeat, безопасные диагностические команды и автоматическое
//! переподключение с backoff+jitter, пока оператор не отключился.

use super::auth;
use super::config::AgentSettings;
use super::protocol::{
    decode_controller, encode, AgentCapabilities, AgentHello, AgentToController, Capability, CommandOutcome, ControllerToAgent,
    FleetCommand, FLEET_PROTOCOL_VERSION, INACTIVITY_TIMEOUT_SECS, MAX_MESSAGE_BYTES,
};
use crate::jlog;
use futures_util::{SinkExt, StreamExt};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentLinkState {
    Disconnected,
    Connecting,
    Connected,
    Error,
    Incompatible,
}

/// События агента → GUI.
pub enum AgentEvent {
    State { state: AgentLinkState, note: String },
    /// Команда Identify: показать заметное временное уведомление.
    Identify { name: String },
}

pub struct AgentHandle {
    cancel: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
    done: Arc<AtomicBool>,
}

impl AgentHandle {
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
    }
}

impl Drop for AgentHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Явное подключение агента. Постоянного автозапуска при старте программы нет.
pub fn start(settings: AgentSettings, secret: String, ev: Sender<AgentEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> AgentHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(tokio::sync::Notify::new());
    let done = Arc::new(AtomicBool::new(false));
    let (c, n, d) = (cancel.clone(), notify.clone(), done.clone());
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                let _ = ev.send(AgentEvent::State { state: AgentLinkState::Error, note: format!("runtime: {e}") });
                (wake)();
                d.store(true, Ordering::SeqCst);
                return;
            }
        };
        runtime.block_on(run_agent(settings, secret, ev, wake, c, n));
        d.store(true, Ordering::SeqCst);
    });
    AgentHandle { cancel, notify, done }
}

enum Failure {
    Network(String),
    Auth(String),
    Incompatible(String),
}

async fn run_agent(
    settings: AgentSettings,
    secret: String,
    ev: Sender<AgentEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    cancel: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
) {
    const BACKOFF: [u64; 6] = [1, 2, 4, 8, 15, 30];
    let mut attempt = 0usize;
    loop {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let _ = ev.send(AgentEvent::State { state: AgentLinkState::Connecting, note: "подключение…".into() });
        (wake)();
        let outcome = run_once(&settings, &secret, &ev, &wake, &cancel).await;
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        match outcome {
            Ok(()) => {
                attempt = 0;
                let _ = ev.send(AgentEvent::State { state: AgentLinkState::Disconnected, note: "соединение закрыто".into() });
                jlog!("[FleetAgent] Соединение закрыто сервером");
            }
            Err(Failure::Auth(reason)) => {
                let _ = ev.send(AgentEvent::State { state: AgentLinkState::Error, note: reason.clone() });
                jlog!("[FleetAgent] Авторизация не пройдена: {reason}");
                break; // не перебираем секрет бесконечно
            }
            Err(Failure::Incompatible(reason)) => {
                let _ = ev.send(AgentEvent::State { state: AgentLinkState::Incompatible, note: reason.clone() });
                jlog!("[FleetAgent] {reason}");
                break;
            }
            Err(Failure::Network(reason)) => {
                let _ = ev.send(AgentEvent::State { state: AgentLinkState::Disconnected, note: reason.clone() });
                jlog!("[FleetAgent] Соединение потеряно: {reason}");
            }
        }
        (wake)();
        if !settings.auto_reconnect {
            break;
        }
        let base = BACKOFF[attempt.min(BACKOFF.len() - 1)];
        attempt = attempt.saturating_add(1);
        let jitter = (auth::random_bytes(2)[0] as u64 * 4) % 500; // 0..500 мс
        let delay = Duration::from_millis(base * 1000 + jitter);
        let _ = ev.send(AgentEvent::State {
            state: AgentLinkState::Disconnected,
            note: format!("повтор через {:.1} с", delay.as_secs_f64()),
        });
        (wake)();
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = notify.notified() => { break; }
        }
    }
    let _ = ev.send(AgentEvent::State { state: AgentLinkState::Disconnected, note: "отключено".into() });
    jlog!("[FleetAgent] Агент остановлен");
    (wake)();
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES)).max_frame_size(Some(MAX_MESSAGE_BYTES))
}

fn url(settings: &AgentSettings) -> String {
    let server = settings.server.trim().trim_end_matches('/');
    if server.starts_with("ws://") || server.starts_with("wss://") {
        format!("{server}:{}", settings.port)
    } else {
        format!("ws://{server}:{}", settings.port)
    }
}

async fn run_once(
    settings: &AgentSettings,
    secret: &str,
    ev: &Sender<AgentEvent>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    cancel: &Arc<AtomicBool>,
) -> Result<(), Failure> {
    // Подключение можно отменить, не дожидаясь системного тайм-аута TCP.
    let mut connect = Box::pin(tokio_tungstenite::connect_async_with_config(url(settings), Some(ws_config()), false));
    let (mut ws, _) = loop {
        tokio::select! {
            res = &mut connect => break res.map_err(|e| Failure::Network(format!("connect: {e}")))?,
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                if cancel.load(Ordering::SeqCst) {
                    return Ok(());
                }
            }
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
    send(&mut ws, &AgentToController::Hello(hello)).await?;
    let ack = recv(&mut ws).await?;
    let challenge = match ack {
        ControllerToAgent::HelloAck { protocol_version, challenge } => {
            if protocol_version != FLEET_PROTOCOL_VERSION {
                return Err(Failure::Incompatible(format!(
                    "несовместимая версия протокола сервера: {protocol_version} (нужна {FLEET_PROTOCOL_VERSION})"
                )));
            }
            challenge
        }
        ControllerToAgent::Error { reason } => return Err(Failure::Incompatible(reason)),
        _ => return Err(Failure::Network("ожидался HelloAck".into())),
    };
    let proof = auth::proof(secret, &challenge, &settings.agent_id, FLEET_PROTOCOL_VERSION);
    send(&mut ws, &AgentToController::Authenticate { agent_id: settings.agent_id.clone(), proof }).await?;
    match recv(&mut ws).await? {
        ControllerToAgent::AuthResult { ok: true, .. } => {}
        ControllerToAgent::AuthResult { ok: false, reason } => return Err(Failure::Auth(reason)),
        ControllerToAgent::Error { reason } => return Err(Failure::Incompatible(reason)),
        _ => return Err(Failure::Network("ожидался AuthResult".into())),
    }
    let (session_id, heartbeat_secs) = match recv(&mut ws).await? {
        ControllerToAgent::Registered { session_id, heartbeat_secs } => (session_id, heartbeat_secs),
        _ => return Err(Failure::Network("ожидался Registered".into())),
    };
    jlog!("[FleetAgent] Подключено к серверу, сессия {session_id}");
    let _ = ev.send(AgentEvent::State { state: AgentLinkState::Connected, note: format!("сессия {session_id}") });
    (wake)();

    let (mut sink, mut stream) = ws.split();
    let heartbeat = Duration::from_secs(heartbeat_secs.clamp(2, 60));
    let mut tick = tokio::time::interval(heartbeat);
    let mut last_rx = Instant::now();
    let mut seen: VecDeque<u64> = VecDeque::new();
    let mut tick_cancel = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let msg = AgentToController::Heartbeat { agent_id: settings.agent_id.clone() };
                if send_split(&mut sink, &msg).await.is_err() {
                    return Err(Failure::Network("heartbeat не отправлен".into()));
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        last_rx = Instant::now();
                        match decode_controller::<ControllerToAgent>(&text) {
                            Ok(ControllerToAgent::Command { command_id, command }) => {
                                if seen.contains(&command_id) {
                                    let _ = send_split(&mut sink, &AgentToController::CommandResult {
                                        command_id, agent_id: settings.agent_id.clone(),
                                        status: CommandOutcome::Rejected, message: "повторная команда".into(),
                                    }).await;
                                    continue;
                                }
                                seen.push_back(command_id);
                                while seen.len() > 128 { seen.pop_front(); }
                                let (status, message) = execute(settings, ev, &command, wake);
                                let _ = send_split(&mut sink, &AgentToController::CommandResult {
                                    command_id, agent_id: settings.agent_id.clone(), status, message,
                                }).await;
                            }
                            Ok(ControllerToAgent::HeartbeatAck) => {}
                            Ok(ControllerToAgent::Error { reason }) => {
                                return Err(Failure::Network(reason));
                            }
                            _ => {}
                        }
                    }
                    Some(Ok(Message::Ping(p))) => { let _ = sink.send(Message::Pong(p)).await; }
                    Some(Ok(Message::Close(_))) | None => return Ok(()),
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return Err(Failure::Network(format!("соединение: {e}"))),
                }
            }
            _ = tick_cancel.tick() => {
                if cancel.load(Ordering::SeqCst) {
                    let _ = sink.close().await;
                    return Ok(());
                }
                if last_rx.elapsed() > Duration::from_secs(INACTIVITY_TIMEOUT_SECS) {
                    return Err(Failure::Network("нет ответа сервера".into()));
                }
            }
        }
    }
}

fn execute(settings: &AgentSettings, ev: &Sender<AgentEvent>, command: &FleetCommand, wake: &Arc<dyn Fn() + Send + Sync>) -> (CommandOutcome, String) {
    match command {
        FleetCommand::Ping => (CommandOutcome::Ok, format!("pong от {}", settings.agent_id)),
        FleetCommand::Identify => {
            let _ = ev.send(AgentEvent::Identify { name: settings.name.clone() });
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

async fn send(ws: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>, msg: &AgentToController) -> Result<(), Failure> {
    let text = encode(msg).map_err(|e| Failure::Network(e))?;
    ws.send(Message::Text(text.into())).await.map_err(|e| Failure::Network(e.to_string()))
}

async fn send_split(
    sink: &mut futures_util::stream::SplitSink<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>, Message>,
    msg: &AgentToController,
) -> Result<(), ()> {
    let text = encode(msg).map_err(|_| ())?;
    sink.send(Message::Text(text.into())).await.map_err(|_| ())
}

async fn recv(ws: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>) -> Result<ControllerToAgent, Failure> {
    let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
        .await
        .map_err(|_| Failure::Network("тайм-аут handshake".into()))?
        .ok_or_else(|| Failure::Network("соединение закрыто".into()))?;
    let msg = msg.map_err(|e| Failure::Network(e.to_string()))?;
    let Message::Text(text) = msg else { return Err(Failure::Network("ожидался текст".into())) };
    decode_controller(&text).map_err(Failure::Network)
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

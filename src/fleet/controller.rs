//! Управляющий сервер агентов: один Tokio runtime на сервер, по задаче на
//! соединение, ограниченные очереди, handshake + HMAC-авторизация, heartbeat,
//! диагностические команды и тайм-ауты результатов.
//!
//! Лабораторный режим первого этапа: транспорт ws:// (без TLS), только для
//! доверенной локальной сети. Сообщения ограничены по размеру.

use super::auth;
use super::protocol::{
    decode_agent, encode, AgentToController, CommandOutcome, ControllerToAgent, FleetCommand, FLEET_PROTOCOL_VERSION,
    COMMAND_TIMEOUT_SECS, HANDSHAKE_TIMEOUT_SECS, HEARTBEAT_SECS, INACTIVITY_TIMEOUT_SECS, MAX_MESSAGE_BYTES,
};
use super::registry::{AgentConnectionState, AgentRecord as Record};
use super::ControllerSettings;
use crate::jlog;
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, Notify};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

const MAX_UNAUTH: usize = 32;
const MAX_PENDING_COMMANDS: usize = 512;
const FAIL_WINDOW: Duration = Duration::from_secs(60);
const MAX_FAILS_PER_WINDOW: u32 = 5;

/// События сервера → GUI.
pub enum FleetEvent {
    ServerStarted { address: String },
    ServerError { message: String },
    ServerStopped,
    AgentUpsert(Record),
    AgentOffline { agent_id: String, session_id: u64, error: String },
    AgentActivity { agent_id: String, session_id: u64, heartbeat: bool },
    AgentRejected { agent_id: String, name: String, address: String, reason: String },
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

enum ControllerReq {
    Send { agents: Vec<String>, command: FleetCommand },
}

/// Ручка сервера для GUI. Отмена приоритетная (AtomicBool + Notify), без ожидания.
pub struct ControllerHandle {
    req: mpsc::Sender<ControllerReq>,
    cancel: Arc<AtomicBool>,
    notify: Arc<Notify>,
    done: Arc<AtomicBool>,
}

impl ControllerHandle {
    pub fn send_command(&self, agents: Vec<String>, command: FleetCommand) -> Result<(), String> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("сервер остановлен".into());
        }
        self.req.try_send(ControllerReq::Send { agents, command }).map_err(|_| "очередь сервера заполнена".to_string())
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn finished(&self) -> bool {
        self.done.load(Ordering::SeqCst)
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
    ev: Sender<FleetEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> ControllerHandle {
    let (req_tx, req_rx) = mpsc::channel(128);
    let cancel = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(Notify::new());
    let done = Arc::new(AtomicBool::new(false));
    let (c, n, d) = (cancel.clone(), notify.clone(), done.clone());
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                let _ = ev.send(FleetEvent::ServerError { message: format!("не удалось создать runtime: {e}") });
                (wake)();
                d.store(true, Ordering::SeqCst);
                return;
            }
        };
        runtime.block_on(run_server(settings, secret, ev, wake, req_rx, c, n));
        d.store(true, Ordering::SeqCst);
    });
    ControllerHandle { req: req_tx, cancel, notify, done }
}

enum Internal {
    Register {
        record: Record,
        tx: mpsc::Sender<ControllerToAgent>,
        reply: oneshot::Sender<Result<u64, String>>,
    },
    Activity { agent_id: String, session_id: u64, heartbeat: bool },
    Closed { agent_id: String, session_id: u64, error: String },
    Result { agent_id: String, session_id: u64, command_id: u64, status: CommandOutcome, message: String },
    Rejected { agent_id: String, name: String, address: String, reason: String },
    AuthFail { address: String },
    HandshakeDone,
}

struct Session {
    session_id: u64,
    tx: mpsc::Sender<ControllerToAgent>,
}

struct Pending {
    session_id: u64,
    command: FleetCommand,
    deadline: Instant,
    sent_at: Instant,
}

async fn run_server(
    settings: ControllerSettings,
    secret: String,
    ev: Sender<FleetEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    mut req_rx: mpsc::Receiver<ControllerReq>,
    cancel: Arc<AtomicBool>,
    notify: Arc<Notify>,
) {
    let listen = if settings.listen.trim().is_empty() { "0.0.0.0".to_string() } else { settings.listen.trim().to_string() };
    let addr = format!("{listen}:{}", settings.port);
    let listener = match TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            jlog!("[FleetController] Не удалось занять {addr}: {e}");
            let _ = ev.send(FleetEvent::ServerError { message: format!("не удалось занять {addr}: {e}") });
            (wake)();
            return;
        }
    };
    let local = listener.local_addr().map(|a| a.to_string()).unwrap_or(addr.clone());
    jlog!("[FleetController] Сервер запущен на {local}");
    let _ = ev.send(FleetEvent::ServerStarted { address: local.clone() });
    (wake)();

    let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<Internal>();
    let mut sessions: HashMap<String, Session> = HashMap::new();
    let mut pending: HashMap<(String, u64), Pending> = HashMap::new();
    let mut next_session = 1u64;
    let mut next_command = 1u64;
    let mut unauth = 0usize;
    let mut failures: HashMap<String, (u32, Instant)> = HashMap::new();

    loop {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        tokio::select! {
            _ = notify.notified() => {}
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else { continue };
                let ip = peer.ip().to_string();
                let recent = failures.get(&ip).is_some_and(|(n, at)| at.elapsed() < FAIL_WINDOW && *n >= MAX_FAILS_PER_WINDOW);
                if unauth >= MAX_UNAUTH || recent {
                    jlog!("[FleetController] Соединение отклонено (лимит неавторизованных/частоты): {ip}");
                    drop(stream);
                    continue;
                }
                unauth += 1;
                let tx = internal_tx.clone();
                let secret = secret.clone();
                tokio::spawn(async move {
                    let _ = handle_conn(stream, peer.to_string(), secret, tx).await;
                });
            }
            Some(internal) = internal_rx.recv() => {
                match internal {
                    Internal::HandshakeDone => unauth = unauth.saturating_sub(1),
                    Internal::AuthFail { address } => {
                        let e = failures.entry(address).or_insert((0, Instant::now()));
                        if e.1.elapsed() >= FAIL_WINDOW { *e = (0, Instant::now()); }
                        e.0 = e.0.saturating_add(1);
                    }
                    Internal::Register { mut record, tx, reply } => {
                        if sessions.contains_key(&record.agent_id) {
                            let reason = "этот AgentId уже подключён".to_string();
                            let _ = ev.send(FleetEvent::AgentRejected {
                                agent_id: record.agent_id.clone(),
                                name: record.name.clone(),
                                address: record.address.clone(),
                                reason: reason.clone(),
                            });
                            (wake)();
                            let _ = reply.send(Err(reason));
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
                        jlog!("[FleetController] Агент зарегистрирован: {} ({})", record.agent_id, record.address);
                        let _ = ev.send(FleetEvent::AgentUpsert(record));
                        (wake)();
                        let _ = reply.send(Ok(sid));
                    }
                    Internal::Activity { agent_id, session_id, heartbeat } => {
                        if let Some(s) = sessions.get(&agent_id) {
                            if s.session_id == session_id {
                                // Только отметки активности, без полного снимка.
                                let _ = ev.send(FleetEvent::AgentActivity { agent_id, session_id, heartbeat });
                                (wake)();
                            }
                        }
                    }
                    Internal::Closed { agent_id, session_id, error } => {
                        if let Some(s) = sessions.get(&agent_id) {
                            if s.session_id == session_id {
                                sessions.remove(&agent_id);
                                // Не ждём тайм-аута: незавершённые команды этого
                                // агента сразу получают результат «офлайн».
                                let lost: Vec<(String, u64)> = pending.keys().filter(|(id, _)| id == &agent_id).cloned().collect();
                                for key in lost {
                                    if let Some(p) = pending.remove(&key) {
                                        let _ = ev.send(FleetEvent::CommandResult {
                                            command_id: key.1, agent_id: agent_id.clone(), session_id,
                                            command: p.command, outcome: CommandOutcome::Offline,
                                            message: "агент отключился".into(), rtt_ms: None,
                                        });
                                    }
                                }
                                jlog!("[FleetController] Агент отключён: {agent_id} ({error})");
                                let _ = ev.send(FleetEvent::AgentOffline { agent_id, session_id, error });
                                (wake)();
                            }
                        }
                    }
                    Internal::Result { agent_id, session_id, command_id, status, message } => {
                        let Some(p) = pending.remove(&(agent_id.clone(), command_id)) else { continue };
                        if p.session_id != session_id { continue; }
                        let rtt = p.sent_at.elapsed().as_millis() as u64;
                        jlog!("[FleetController] Результат команды {command_id} от {agent_id}: {}", status.label());
                        let _ = ev.send(FleetEvent::CommandResult {
                            command_id, agent_id, session_id, command: p.command, outcome: status,
                            message, rtt_ms: Some(rtt),
                        });
                        (wake)();
                    }
                    Internal::Rejected { agent_id, name, address, reason } => {
                        jlog!("[FleetController] Агент отклонён: {agent_id} — {reason}");
                        let _ = ev.send(FleetEvent::AgentRejected { agent_id, name, address, reason });
                        (wake)();
                    }
                }
            }
            Some(req) = req_rx.recv() => {
                match req {
                    ControllerReq::Send { agents, command } => {
                        for id in agents {
                            let Some(session) = sessions.get(&id) else {
                                let _ = ev.send(FleetEvent::CommandResult {
                                    command_id: 0, agent_id: id, session_id: 0, command: command.clone(),
                                    outcome: CommandOutcome::Offline, message: "агент офлайн".into(), rtt_ms: None,
                                });
                                (wake)();
                                continue;
                            };
                            if pending.len() >= MAX_PENDING_COMMANDS {
                                let _ = ev.send(FleetEvent::CommandResult {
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
                                    let _ = ev.send(FleetEvent::CommandResult {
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
            _ = tokio::time::sleep(Duration::from_millis(500)) => {
                let now = Instant::now();
                let expired: Vec<(String, u64)> = pending.iter().filter(|(_, p)| now >= p.deadline).map(|(k, _)| k.clone()).collect();
                for key in expired {
                    if let Some(p) = pending.remove(&key) {
                        jlog!("[FleetController] Тайм-аут команды {} у {}", key.1, key.0);
                        let _ = ev.send(FleetEvent::CommandResult {
                            command_id: key.1, agent_id: key.0, session_id: p.session_id, command: p.command,
                            outcome: CommandOutcome::Timeout, message: "агент не ответил вовремя".into(), rtt_ms: None,
                        });
                        (wake)();
                    }
                }
            }
        }
    }
    // Остановка: закрываем соединения, чистим реестр.
    sessions.clear();
    pending.clear();
    jlog!("[FleetController] Сервер остановлен");
    let _ = ev.send(FleetEvent::ServerStopped);
    (wake)();
}

struct UnauthGuard(Option<mpsc::UnboundedSender<Internal>>);
impl UnauthGuard {
    fn new(tx: mpsc::UnboundedSender<Internal>) -> Self {
        Self(Some(tx))
    }

    /// Handshake завершён: соединение больше не считается неавторизованным.
    fn done(&mut self) {
        self.0 = None;
    }
}
impl Drop for UnauthGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.send(Internal::HandshakeDone);
        }
    }
}

fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES)).max_frame_size(Some(MAX_MESSAGE_BYTES))
}

async fn handle_conn(
    stream: tokio::net::TcpStream,
    address: String,
    secret: String,
    internal: mpsc::UnboundedSender<Internal>,
) -> Result<(), String> {
    let mut guard = UnauthGuard::new(internal.clone());
    let mut ws = tokio_tungstenite::accept_async_with_config(stream, Some(ws_config()))
        .await
        .map_err(|e| format!("websocket: {e}"))?;

    let handshake = tokio::time::timeout(Duration::from_secs(HANDSHAKE_TIMEOUT_SECS), async {
        let msg = ws.next().await.ok_or_else(|| "нет Hello".to_string())?.map_err(|e| e.to_string())?;
        let Message::Text(text) = msg else { return Err("ожидался Hello".to_string()) };
        let AgentToController::Hello(hello) = decode_agent::<AgentToController>(text.as_str())? else {
            return Err("первым должно быть Hello".into());
        };
        if hello.protocol_version != FLEET_PROTOCOL_VERSION {
            let _ = ws.send(Message::Text(encode(&ControllerToAgent::Error {
                reason: format!("несовместимая версия протокола: {} (нужна {})", hello.protocol_version, FLEET_PROTOCOL_VERSION),
            }).map_err(|e| e.to_string())?.into())).await;
            let _ = internal.send(Internal::Rejected {
                agent_id: hello.agent_id.clone(), name: hello.name.clone(), address: address.clone(),
                reason: "несовместимая версия протокола".into(),
            });
            return Err("версия протокола".into());
        }
        let challenge = auth::hex(&auth::random_bytes(32));
        let ack = ControllerToAgent::HelloAck { protocol_version: FLEET_PROTOCOL_VERSION, challenge: challenge.clone() };
        ws.send(Message::Text(encode(&ack).map_err(|e| e.to_string())?.into())).await.map_err(|e| e.to_string())?;
        let msg = ws.next().await.ok_or_else(|| "нет Authenticate".to_string())?.map_err(|e| e.to_string())?;
        let Message::Text(text) = msg else { return Err("ожидался Authenticate".into()) };
        let AgentToController::Authenticate { agent_id, proof } = decode_agent::<AgentToController>(text.as_str())? else {
            return Err("ожидался Authenticate".into());
        };
        if agent_id != hello.agent_id {
            return Err("AgentId не совпадает с Hello".into());
        }
        if !auth::verify_proof(&secret, &challenge, &agent_id, FLEET_PROTOCOL_VERSION, &proof) {
            let _ = ws.send(Message::Text(encode(&ControllerToAgent::AuthResult {
                ok: false, reason: "неверный секрет подключения".into(),
            }).map_err(|e| e.to_string())?.into())).await;
            let _ = internal.send(Internal::AuthFail { address: address.clone() });
            jlog!("[FleetController] Отказ авторизации агента {agent_id}");
            return Err("авторизация".into());
        }
        Ok((hello, ws))
    })
    .await;

    let (hello, mut ws) = match handshake {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return Err(e),
        Err(_) => return Err("тайм-аут handshake".into()),
    };
    guard.done();

    // Регистрация: сервер решает, не занят ли AgentId.
    let (out_tx, out_rx) = mpsc::channel::<ControllerToAgent>(32);
    let mut record = Record::new(&hello.agent_id, &hello.name);
    record.address = address.clone();
    record.app_version = hello.app_version.clone();
    record.protocol_version = hello.protocol_version;
    record.capabilities = hello.capabilities.clone();
    let (reply_tx, reply_rx) = oneshot::channel();
    if internal.send(Internal::Register { record, tx: out_tx, reply: reply_tx }).is_err() {
        return Err("сервер остановлен".into());
    }
    let session = match tokio::time::timeout(Duration::from_secs(3), reply_rx).await {
        Ok(Ok(Ok(sid))) => sid,
        _ => {
            let _ = ws.send(Message::Text(encode(&ControllerToAgent::AuthResult {
                ok: false, reason: "агент с таким AgentId уже подключён".into(),
            }).map_err(|e| e.to_string())?.into())).await;
            return Err("AgentId занят".into());
        }
    };
    ws.send(Message::Text(encode(&ControllerToAgent::AuthResult { ok: true, reason: String::new() }).map_err(|e| e.to_string())?.into()))
        .await
        .map_err(|e| e.to_string())?;
    ws.send(Message::Text(encode(&ControllerToAgent::Registered { session_id: session, heartbeat_secs: HEARTBEAT_SECS }).map_err(|e| e.to_string())?.into()))
        .await
        .map_err(|e| e.to_string())?;

    let (mut sink, mut stream) = ws.split();
    let mut out_rx = out_rx;
    let mut last_seen = Instant::now();
    let mut interval = tokio::time::interval(Duration::from_millis(500));
    let result = loop {
        tokio::select! {
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        last_seen = Instant::now();
                        match decode_agent::<AgentToController>(text.as_str()) {
                            Ok(AgentToController::Heartbeat { agent_id }) if agent_id == hello.agent_id => {
                                let _ = internal.send(Internal::Activity { agent_id: agent_id.clone(), session_id: session, heartbeat: true });
                                let _ = sink.send(Message::Text(encode(&ControllerToAgent::HeartbeatAck).unwrap_or_default().into())).await;
                            }
                            Ok(AgentToController::CommandResult { command_id, agent_id, status, message }) if agent_id == hello.agent_id => {
                                let _ = internal.send(Internal::Result { agent_id, session_id: session, command_id, status, message });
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
                    Some(Ok(Message::Ping(p))) => { let _ = sink.send(Message::Pong(p)).await; }
                    Some(Ok(Message::Close(_))) | None => break Ok(()),
                    Some(Ok(_)) => {}
                    Some(Err(e)) => break Err(format!("соединение: {e}")),
                }
            }
            Some(msg) = out_rx.recv() => {
                if let Ok(text) = encode(&msg) {
                    if sink.send(Message::Text(text.into())).await.is_err() {
                        break Err("не удалось отправить команду".into());
                    }
                }
            }
            _ = interval.tick() => {
                // Активность обновляет только реальный heartbeat/результат; здесь
                // лишь проверяем тайм-аут, без событий в GUI каждые 500 мс.
                if last_seen.elapsed() > Duration::from_secs(INACTIVITY_TIMEOUT_SECS) {
                    break Err("нет heartbeat".into());
                }
            }
        }
    };
    let reason = result.err().unwrap_or_default();
    let _ = internal.send(Internal::Closed { agent_id: hello.agent_id.clone(), session_id: session, error: reason });
    let _ = sink.close().await;
    Ok(())
}

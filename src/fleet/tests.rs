//! Тесты подсистемы агентов: протокол/авторизация/реестр — в своих модулях,
//! здесь — реальные loopback WebSocket-сценарии Controller ↔ Agent.

use super::*;
use crate::fleet::protocol::{
    AgentCapabilities, AgentHello, AgentToController, AuthRejectCode, CommandOutcome, ControllerToAgent, FleetCommand,
    FLEET_PROTOCOL_VERSION, HANDSHAKE_TIMEOUT_SECS,
};
use crate::fleet::registry::AgentConnectionState;
use futures_util::{SinkExt, StreamExt};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

fn wait_controller(rx: &Receiver<FleetEvent>, secs: f64, f: impl Fn(&FleetEvent) -> bool) -> Option<FleetEvent> {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(ev) if f(&ev) => return Some(ev),
            Ok(_) => continue,
            Err(_) => continue,
        }
    }
    None
}

fn wait_agent(rx: &Receiver<AgentEvent>, secs: f64, f: impl Fn(&AgentEvent) -> bool) -> Option<AgentEvent> {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(ev) if f(&ev) => return Some(ev),
            Ok(_) => continue,
            Err(_) => continue,
        }
    }
    None
}

fn wait_snapshot(
    h: &ControllerHandle,
    secs: f64,
    f: impl Fn(&crate::fleet::controller::ControllerSnapshot) -> bool,
) -> Option<crate::fleet::controller::ControllerSnapshot> {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        let s = h.snapshot();
        if f(&s) {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    None
}

fn start_controller(port: u16) -> (ControllerHandle, Receiver<FleetEvent>, String) {
    let settings = ControllerSettings { listen: "127.0.0.1".into(), port, secret_blob: None };
    let (tx, rx) = std::sync::mpsc::sync_channel(controller::EVENT_QUEUE);
    let h = controller::start(settings, "test-secret-0123456789abcdef".into(), tx, Arc::new(|| {}));
    let addr = match wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::ServerStarted { .. })) {
        Some(FleetEvent::ServerStarted { address }) => address,
        _ => panic!("сервер не запустился"),
    };
    (h, rx, addr)
}

fn addr_port(addr: &str) -> u16 {
    addr.rsplit(':').next().unwrap().parse().unwrap()
}

fn agent_settings(port: u16, id: &str, name: &str, auto: bool) -> AgentSettings {
    AgentSettings {
        server: "127.0.0.1".into(),
        port,
        name: name.into(),
        agent_id: id.into(),
        secret_blob: None,
        auto_reconnect: auto,
        heartbeat_secs: 5,
        command_timeout_secs: 6,
    }
}

fn start_agent(settings: AgentSettings, secret: &str) -> (AgentHandle, Receiver<AgentEvent>) {
    let (tx, rx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let h = agent::start(settings, secret.into(), tx, Arc::new(|| {}));
    (h, rx)
}

const SECRET: &str = "test-secret-0123456789abcdef";

type ClientWs = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct RawAuth {
    ws: Option<ClientWs>,
    session: u64,
    code: Option<AuthRejectCode>,
    reason: String,
}

impl RawAuth {
    fn ok(&self) -> bool {
        self.session > 0 && self.code.is_none()
    }
}

/// Сырой клиент проходит обычный handshake. Возвращает AuthResult как есть,
/// чтобы тесты проверяли типизированную причину отказа.
async fn raw_auth(addr: &str, id: &str, secret: &str) -> Result<RawAuth, String> {
    raw_auth_inner(addr, id, secret, true).await
}

async fn raw_auth_inner(addr: &str, id: &str, secret: &str, wait_registered: bool) -> Result<RawAuth, String> {
    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}")).await.map_err(|e| e.to_string())?;
    let hello = AgentHello {
        agent_id: id.into(),
        name: format!("raw-{id}"),
        computer: "PC".into(),
        app_version: "test".into(),
        protocol_version: FLEET_PROTOCOL_VERSION,
        arch: "x86_64".into(),
        os_version: "test".into(),
        primary_screen: Some("1920x1080".into()),
        capabilities: AgentCapabilities::default(),
    };
    ws.send(Message::Text(serde_json::to_string(&AgentToController::Hello(hello)).unwrap().into()))
        .await
        .map_err(|e| e.to_string())?;
    let ack = ws.next().await.ok_or("нет HelloAck")?.map_err(|e| e.to_string())?;
    let Message::Text(text) = ack else { return Err("ожидался HelloAck".into()) };
    let challenge = match serde_json::from_str::<ControllerToAgent>(text.as_str()).map_err(|e| e.to_string())? {
        ControllerToAgent::HelloAck { challenge, .. } => challenge,
        ControllerToAgent::Error { reason } => return Err(reason),
        _ => return Err("ожидался HelloAck".into()),
    };
    let proof = auth::proof(secret, &challenge, id, FLEET_PROTOCOL_VERSION);
    ws.send(Message::Text(serde_json::to_string(&AgentToController::Authenticate { agent_id: id.into(), proof }).unwrap().into()))
        .await
        .map_err(|e| e.to_string())?;
    let auth_msg = ws.next().await.ok_or("нет AuthResult")?.map_err(|e| e.to_string())?;
    let Message::Text(text) = auth_msg else { return Err("ожидался AuthResult".into()) };
    match serde_json::from_str::<ControllerToAgent>(text.as_str()).map_err(|e| e.to_string())? {
        ControllerToAgent::AuthResult { ok: false, reason, code } => {
            Ok(RawAuth { ws: Some(ws), session: 0, code, reason })
        }
        ControllerToAgent::AuthResult { ok: true, .. } => {
            if !wait_registered {
                return Ok(RawAuth { ws: Some(ws), session: 1, code: None, reason: String::new() });
            }
            let reg = ws.next().await.ok_or("нет Registered")?.map_err(|e| e.to_string())?;
            let Message::Text(text) = reg else { return Err("ожидался Registered".into()) };
            let session = match serde_json::from_str::<ControllerToAgent>(text.as_str()).map_err(|e| e.to_string())? {
                ControllerToAgent::Registered { session_id, .. } => session_id,
                _ => return Err("ожидался Registered".into()),
            };
            Ok(RawAuth { ws: Some(ws), session, code: None, reason: String::new() })
        }
        _ => Err("ожидался AuthResult".into()),
    }
}

async fn close_raw(mut raw: RawAuth) {
    if let Some(mut ws) = raw.ws.take() {
        let _ = ws.close(None).await;
    }
}

/// Повторять авторизацию, пока освобождаются слоты после шторма соединений.
/// Нужно только тестам; в рабочем коде такого обхода нет.
fn raw_auth_until(rt: &tokio::runtime::Runtime, addr: &str, id: &str, secs: u64) -> RawAuth {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        match rt.block_on(raw_auth(addr, id, SECRET)) {
            Ok(raw) if raw.ok() => return raw,
            Ok(raw) => {
                rt.block_on(close_raw(raw));
            }
            Err(_) => {}
        }
        assert!(Instant::now() < end, "слоты не освободились за {secs} с");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn one_controller_one_agent_ping_identify_status() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "agent-one", "Планшет 01", false), SECRET);
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    match wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.agent_id == "agent-one" && r.state == AgentConnectionState::Online)) {
        Some(FleetEvent::AgentUpsert(rec)) => {
            assert_eq!(rec.computer, std::env::var("COMPUTERNAME").unwrap_or_default(), "метаданные Hello сохранены");
            assert_eq!(rec.arch, std::env::consts::ARCH);
            assert!(!rec.os_version.is_empty());
        }
        _ => panic!("агент не появился в реестре"),
    }

    h.send_command(vec!["agent-one".into()], FleetCommand::Ping).unwrap();
    let ping = wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::CommandResult { agent_id, outcome, .. } if agent_id == "agent-one" && *outcome == CommandOutcome::Ok)).unwrap();
    match ping {
        FleetEvent::CommandResult { command_id, rtt_ms, .. } => {
            assert!(command_id > 0);
            assert!(rtt_ms.is_some());
        }
        _ => unreachable!(),
    }

    h.send_command(vec!["agent-one".into()], FleetCommand::Identify).unwrap();
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::Identify { name } if name == "Планшет 01")).is_some());
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::CommandResult { outcome: CommandOutcome::Ok, .. })).is_some());

    h.send_command(vec!["agent-one".into()], FleetCommand::RequestStatus).unwrap();
    match wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::CommandResult { command: FleetCommand::RequestStatus, .. })) {
        Some(FleetEvent::CommandResult { message, .. }) => assert!(message.contains("онлайн")),
        _ => panic!("нет ответа на RequestStatus"),
    }
    ah.stop();
    h.stop();
}

#[test]
fn ten_agents_connect_and_receive_broadcast() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let mut handles = Vec::new();
    let mut ids = Vec::new();
    for i in 0..10 {
        let id = format!("agent-{i}");
        ids.push(id.clone());
        let (ah, _arx) = start_agent(agent_settings(port, &id, &format!("Планшет {i:02}"), false), SECRET);
        handles.push(ah);
    }
    let mut online = std::collections::HashSet::new();
    let end = Instant::now() + Duration::from_secs(20);
    while online.len() < 10 && Instant::now() < end {
        if let Some(FleetEvent::AgentUpsert(r)) = wait_controller(&rx, 1.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.state == AgentConnectionState::Online)) {
            online.insert(r.agent_id);
        }
    }
    assert_eq!(online.len(), 10, "подключились все десять агентов");
    h.send_command(ids.clone(), FleetCommand::Ping).unwrap();
    let mut results = std::collections::HashSet::new();
    let end = Instant::now() + Duration::from_secs(10);
    while results.len() < 10 && Instant::now() < end {
        if let Some(FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Ok, .. }) =
            wait_controller(&rx, 1.0, |e| matches!(e, FleetEvent::CommandResult { outcome: CommandOutcome::Ok, .. }))
        {
            results.insert(agent_id);
        }
    }
    assert_eq!(results.len(), 10, "Ping получили все агенты");
    for h in handles { h.stop(); }
    h.stop();
}

#[test]
fn hundred_sequential_connections_do_not_leak_unauth_slots() {
    let (h, _rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for i in 0..100 {
        let id = format!("seq-{i:03}");
        let raw = rt.block_on(raw_auth(&addr, &id, SECRET)).unwrap_or_else(|e| panic!("соединение {i}: {e}"));
        assert!(raw.ok(), "соединение {i} авторизовано");
        rt.block_on(close_raw(raw));
    }
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "after-100", "После ста", false), SECRET);
    assert!(
        wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some(),
        "после 100 подключений слоты не исчерпаны"
    );
    ah.stop();
    h.stop();
}

#[test]
fn failed_websocket_handshake_releases_slots() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    for _ in 0..40 {
        let mut stream = std::net::TcpStream::connect(&addr).unwrap();
        use std::io::Write;
        let _ = stream.write_all(b"GET /not-websocket HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let _ = stream.shutdown(std::net::Shutdown::Both);
    }
    std::thread::sleep(Duration::from_millis(300));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let raw = raw_auth_until(&rt, &addr, "after-bad-handshake", 5);
    assert!(raw.ok());
    rt.block_on(close_raw(raw));
    h.stop();
    let _ = port;
}

#[test]
fn concurrent_bad_handshakes_do_not_leak_slots() {
    let (h, _rx, addr) = start_controller(0);
    // Больше, чем MAX_UNAUTH, одновременно: лишние отклоняются сразу, а
    // завершившиеся/отвалившиеся освобождают слоты через RAII.
    let mut threads = Vec::new();
    for _ in 0..48 {
        let addr = addr.clone();
        threads.push(std::thread::spawn(move || {
            use std::io::Write;
            if let Ok(mut stream) = std::net::TcpStream::connect(&addr) {
                let _ = stream.write_all(b"not a websocket\r\n\r\n");
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }));
    }
    for t in threads {
        t.join().unwrap();
    }
    std::thread::sleep(Duration::from_millis(400));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let raw = raw_auth_until(&rt, &addr, "after-concurrent-bad", 5);
    assert!(raw.ok());
    rt.block_on(close_raw(raw));
    h.stop();
}

#[test]
fn partial_handshake_and_challenge_timeout_are_closed() {
    let (h, _rx, addr) = start_controller(0);
    // Один клиент замолчал на середине HTTP/WebSocket handshake.
    let mut partial = std::net::TcpStream::connect(&addr).unwrap();
    use std::io::Write;
    let _ = partial.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n");
    // Второй дошёл до challenge, но не отвечает на него.
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let mut ws = rt.block_on(async {
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}")).await.unwrap();
        let hello = AgentHello {
            agent_id: "challenge-timeout".into(),
            name: "Молчащий challenge".into(),
            computer: "PC".into(),
            app_version: "test".into(),
            protocol_version: FLEET_PROTOCOL_VERSION,
            arch: "x86_64".into(),
            os_version: "test".into(),
            primary_screen: None,
            capabilities: AgentCapabilities::default(),
        };
        ws.send(Message::Text(serde_json::to_string(&AgentToController::Hello(hello)).unwrap().into()))
            .await
            .unwrap();
        let ack = ws.next().await.unwrap().unwrap();
        assert!(matches!(ack, Message::Text(_)));
        ws
    });
    std::thread::sleep(Duration::from_secs(HANDSHAKE_TIMEOUT_SECS + 1));
    let closed = rt.block_on(async {
        matches!(
            tokio::time::timeout(Duration::from_secs(2), ws.next()).await,
            Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_))))
        )
    });
    assert!(closed, "сервер закрыл соединение на этапе challenge по тайм-ауту");
    let raw = raw_auth_until(&rt, &addr, "after-partial", 5);
    assert!(raw.ok());
    rt.block_on(close_raw(raw));
    drop(partial);
    h.stop();
}

#[test]
fn handshake_timeout_releases_slots() {
    let (h, _rx, addr) = start_controller(0);
    // Все слоты одного IP заняты незавершёнными TCP-соединениями.
    let mut silent = Vec::new();
    for _ in 0..controller::MAX_UNAUTH_PER_IP {
        silent.push(std::net::TcpStream::connect(&addr).unwrap());
    }
    // Через полный тайм-аут все слоты обязаны освободиться.
    std::thread::sleep(Duration::from_secs(HANDSHAKE_TIMEOUT_SECS + 1));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let raw = rt.block_on(raw_auth(&addr, "after-timeout", SECRET)).expect("слоты освобождены после тайм-аута");
    assert!(raw.ok());
    rt.block_on(close_raw(raw));
    drop(silent);
    h.stop();
}

#[test]
fn controller_stop_during_handshake_finishes_promptly() {
    let (h, _rx, addr) = start_controller(0);
    let _silent = std::net::TcpStream::connect(&addr).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    h.stop();
    while !h.finished() && started.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(h.finished(), "сервер остановился, не дожидаясь handshake");
}

#[test]
fn concurrent_failed_auth_is_bounded_per_ip() {
    let (h, _rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let attempts = rt.block_on(async {
        let mut tasks = Vec::new();
        for i in 0..20 {
            let addr = addr.clone();
            tasks.push(tokio::spawn(async move {
                raw_auth(&addr, &format!("parallel-{i}"), "wrong-secret").await.is_ok()
            }));
        }
        let mut started = 0;
        for t in tasks {
            if let Ok(true) = t.await {
                started += 1;
            }
        }
        started
    });
    assert!(attempts >= 5, "часть параллельных попыток дошла до проверки");
    assert!(
        attempts <= controller::MAX_UNAUTH_PER_IP,
        "параллельные handshake с одного IP ограничены ({attempts} <= {})",
        controller::MAX_UNAUTH_PER_IP
    );
    std::thread::sleep(Duration::from_millis(200));
    // После пяти неудач корректный секрет с того же IP ждёт окно rate limit.
    assert!(rt.block_on(raw_auth(&addr, "parallel-valid", SECRET)).is_err());
    h.stop();
}

#[test]
fn rate_limit_counts_ip_not_source_port() {
    let (h, _rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for i in 0..5 {
        let raw = rt
            .block_on(raw_auth(&addr, &format!("wrong-{i}"), "wrong-secret"))
            .unwrap_or_else(|e| panic!("попытка {i}: {e}"));
        assert_eq!(raw.code, Some(AuthRejectCode::InvalidCredentials));
        assert!(!raw.reason.is_empty());
        rt.block_on(close_raw(raw));
    }
    std::thread::sleep(Duration::from_millis(150));
    // Шестая (и следующие) попытки отклоняются ещё до WebSocket handshake,
    // хотя TCP-порт источника у каждого соединения свой.
    let mut blocked = false;
    for _ in 0..10 {
        let result = rt.block_on(async {
            tokio::time::timeout(Duration::from_secs(2), tokio_tungstenite::connect_async(format!("ws://{addr}")))
                .await
                .map(|r| r.is_err())
                .unwrap_or(true)
        });
        if result {
            blocked = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(blocked, "после пяти неудач новые попытки с этого IP отклоняются");
    // И корректный секрет с того же IP тоже ждёт окончания окна.
    assert!(rt.block_on(raw_auth(&addr, "blocked-good", SECRET)).is_err());
    h.stop();
}

#[test]
fn command_timeout_under_heartbeat_load() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let mut handles = Vec::new();
    let mut ids = Vec::new();
    for i in 0..10 {
        let id = format!("load-{i}");
        ids.push(id.clone());
        let (ah, _arx) = start_agent(agent_settings(port, &id, &format!("Нагрузка {i:02}"), false), SECRET);
        handles.push(ah);
    }
    let mut online = std::collections::HashSet::new();
    let end = Instant::now() + Duration::from_secs(15);
    while online.len() < 10 && Instant::now() < end {
        if let Some(FleetEvent::AgentUpsert(r)) = wait_controller(&rx, 1.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.state == AgentConnectionState::Online)) {
            online.insert(r.agent_id);
        }
    }
    assert_eq!(online.len(), 10);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let silent = rt.block_on(raw_auth(&addr, "silent-load", SECRET)).expect("сырой клиент авторизован");
    assert!(silent.ok());

    let started = Instant::now();
    let mut targets = ids.clone();
    targets.push("silent-load".into());
    h.send_command(targets, FleetCommand::Ping).unwrap();
    let mut ok = 0;
    let mut timeout = false;
    let end = Instant::now() + Duration::from_secs(10);
    while (!timeout || ok < 10) && Instant::now() < end {
        match wait_controller(&rx, 1.0, |e| matches!(e, FleetEvent::CommandResult { .. })) {
            Some(FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Ok, .. }) if agent_id != "silent-load" => ok += 1,
            Some(FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Timeout, .. }) if agent_id == "silent-load" => timeout = true,
            _ => {}
        }
    }
    assert_eq!(ok, 10, "остальные агенты ответили при молчащем агенте");
    assert!(timeout, "тайм-аут проблемной команды зафиксирован");
    assert!(started.elapsed() < Duration::from_secs(9), "тайм-аут не зависит от интенсивности heartbeat");
    rt.block_on(close_raw(silent));
    for h in handles { h.stop(); }
    h.stop();
}

#[test]
fn reconnect_before_old_session_removed_uses_typed_busy_reason() {
    let (h, rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let first = rt.block_on(raw_auth(&addr, "dup-session", SECRET)).expect("первая сессия");
    assert!(first.ok());
    let second = rt.block_on(raw_auth(&addr, "dup-session", SECRET)).expect("вторая попытка");
    assert_eq!(second.code, Some(AuthRejectCode::DuplicateAgentId));
    assert!(!second.ok());
    rt.block_on(close_raw(second));
    // Резкий обрыв первой сессии: Controller должен удалить её и принять повтор.
    drop(first);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "dup-session", "Повтор", true), SECRET);
    assert!(
        wait_agent(&arx, 10.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some(),
        "агент переподключился до истечения heartbeat старой сессии"
    );
    // Позднее отключение старой сессии не должно удалить новую.
    std::thread::sleep(Duration::from_millis(400));
    h.send_command(vec!["dup-session".into()], FleetCommand::Ping).unwrap();
    assert!(
        wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Ok, .. } if agent_id == "dup-session")).is_some(),
        "новая сессия жива после позднего события старой"
    );
    ah.stop();
    h.stop();
}

#[test]
fn duplicate_agent_id_is_rejected_safely() {
    let (h, rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let first = rt.block_on(raw_auth(&addr, "same-raw", SECRET)).expect("первая сессия");
    assert!(first.ok());
    let second = rt.block_on(raw_auth(&addr, "same-raw", SECRET)).expect("вторая попытка");
    assert!(!second.ok());
    assert_eq!(second.code, Some(AuthRejectCode::DuplicateAgentId));
    assert!(wait_controller(&rx, 3.0, |e| matches!(e, FleetEvent::AgentRejected { agent_id, .. } if agent_id == "same-raw")).is_some());
    rt.block_on(close_raw(second));
    rt.block_on(close_raw(first));
    h.stop();
}

#[test]
fn duplicate_agent_id_does_not_block_first_but_retries_with_backoff() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (a1, _r1) = start_agent(agent_settings(port, "same-id", "Первый", false), SECRET);
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.agent_id == "same-id" && r.state == AgentConnectionState::Online)).is_some());
    let (a2, r2) = start_agent(agent_settings(port, "same-id", "Второй", true), SECRET);
    assert!(
        wait_agent(&r2, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Disconnected, ref note } if note.contains("AgentId")))
            .is_some(),
        "второй агент получает понятную временную причину"
    );
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::AgentRejected { agent_id, .. } if agent_id == "same-id")).is_some());
    // Первый продолжает работать, запись не испорчена отказом.
    h.send_command(vec!["same-id".into()], FleetCommand::Ping).unwrap();
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Ok, .. } if agent_id == "same-id")).is_some());
    // Освободили AgentId — второй должен подключиться автоматически.
    a1.stop();
    assert!(
        wait_agent(&r2, 10.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some(),
        "автоматическое переподключение не потеряно из-за временно занятого AgentId"
    );
    let snap = wait_snapshot(&h, 3.0, |s| {
        s.agents.get("same-id").is_some_and(|r| r.state == AgentConnectionState::Online && r.session_id > 0)
    })
    .expect("существующая запись восстановлена новой сессией");
    assert_eq!(snap.agents.get("same-id").unwrap().agent_id, "same-id");
    a2.stop();
    h.stop();
}

#[test]
fn wrong_secret_is_not_accepted_or_retried() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (_ah, arx) = start_agent(agent_settings(port, "bad-secret", "Ошибочный", true), "wrong-secret");
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Error, ref note } if note.contains("секрет"))).is_some());
    // Терминальная ошибка не заменяется общей надписью «отключено» и не
    // превращается в быстрый цикл переподключений.
    std::thread::sleep(Duration::from_millis(1500));
    while let Ok(ev) = arx.recv_timeout(Duration::from_millis(20)) {
        if let AgentEvent::State { state, note } = ev {
            assert_eq!(state, AgentLinkState::Error, "состояние осталось ошибкой: {note}");
        }
    }
    h.stop();
}

#[test]
fn abrupt_close_of_registered_session_is_cleaned_up() {
    let (h, _rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    // Не читаем Registered — соединение обрывается сразу после AuthResult.
    let raw = rt.block_on(raw_auth_inner(&addr, "abrupt", SECRET, false)).expect("авторизация");
    drop(raw);
    let mut accepted = None;
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        let raw = rt.block_on(raw_auth(&addr, "abrupt", SECRET)).unwrap();
        if raw.ok() {
            accepted = Some(raw);
            break;
        }
        rt.block_on(close_raw(raw));
        std::thread::sleep(Duration::from_millis(100));
    }
    let accepted = accepted.expect("сессия с оборванной отправкой Registered очищена");
    rt.block_on(close_raw(accepted));
    h.stop();
}

#[test]
fn heartbeat_ack_updates_agent_activity() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "hb", "Heartbeat", false), SECRET);
    assert!(wait_agent(&arx, 6.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(
        wait_agent(&arx, 10.0, |e| matches!(e, AgentEvent::HeartbeatAck)).is_some(),
        "HeartbeatAck от сервера обновляет активность"
    );
    ah.stop();
    h.stop();
}

#[test]
fn agent_detects_hung_server_without_tcp_close() {
    // Сервер проходит handshake, но перестаёт отвечать на heartbeat, не
    // закрывая TCP. Агент обязан заметить молчание, а не ждать вечно.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let fake = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let (stream, _) = tokio::net::TcpListener::from_std(listener).unwrap().accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let _hello = ws.next().await.unwrap().unwrap();
            ws.send(Message::Text(
                serde_json::to_string(&ControllerToAgent::HelloAck {
                    protocol_version: FLEET_PROTOCOL_VERSION, challenge: "00".into(),
                })
                .unwrap()
                .into(),
            ))
            .await
            .unwrap();
            let _auth = ws.next().await.unwrap().unwrap();
            ws.send(Message::Text(
                serde_json::to_string(&ControllerToAgent::AuthResult { ok: true, reason: String::new(), code: None })
                    .unwrap()
                    .into(),
            ))
            .await
            .unwrap();
            ws.send(Message::Text(
                serde_json::to_string(&ControllerToAgent::Registered { session_id: 1, heartbeat_secs: 2 }).unwrap().into(),
            ))
            .await
            .unwrap();
            // Читаем heartbeat, но не отвечаем и не закрываем соединение.
            while let Some(Ok(_)) = ws.next().await {}
        });
    });
    let (ah, arx) = start_agent(agent_settings(port, "hung-server", "Зависший сервер", false), SECRET);
    assert!(
        wait_agent(&arx, 20.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Disconnected, ref note } if note.contains("не отвечает"))).is_some(),
        "агент обнаружил зависший сервер"
    );
    ah.stop();
    let _ = fake.join();
}

#[test]
fn cancel_during_connect_stops_promptly() {
    let settings = agent_settings(1, "cancel-connect", "Отмена", true);
    let mut settings = settings;
    settings.server = "203.0.113.1".into();
    settings.port = 15900;
    let (ah, arx) = start_agent(settings, SECRET);
    assert!(wait_agent(&arx, 2.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connecting, .. })).is_some());
    std::thread::sleep(Duration::from_millis(250));
    let started = Instant::now();
    ah.stop();
    while !ah.finished() && started.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(ah.finished(), "отмена прерывает ожидание TCP/DNS");
}

#[test]
fn agent_reconnects_after_server_restart() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "reconnect", "Планшет", true), SECRET);
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    h.stop();
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Disconnected, .. })).is_some());
    // Дать ОС освободить порт после остановки runtime.
    std::thread::sleep(Duration::from_millis(400));
    let (h2, rx2, addr2) = start_controller(port);
    assert_eq!(addr2, addr);
    assert!(wait_controller(&rx2, 15.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.agent_id == "reconnect" && r.state == AgentConnectionState::Online)).is_some());
    // Вторая потеря после успешного восстановления должна снова ждать ~1 с,
    // а не продолжать старый backoff.
    h2.stop();
    let note = wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Disconnected, ref note } if note.starts_with("повтор через")));
    match note {
        Some(AgentEvent::State { note, .. }) => {
            let secs: f64 = note.split_whitespace().nth(2).and_then(|s| s.parse().ok()).unwrap_or(99.0);
            assert!(secs <= 2.0, "backoff сброшен после успешной регистрации: {note}");
        }
        _ => panic!("нет сообщения о паузе переподключения"),
    }
    ah.stop();
}

#[test]
fn manual_disconnect_marks_controller_offline() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "manual-offline", "Ручное отключение", false), SECRET);
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.agent_id == "manual-offline" && r.state == AgentConnectionState::Online)).is_some());
    let started = Instant::now();
    ah.stop();
    assert!(
        wait_controller(&rx, 2.0, |e| matches!(e, FleetEvent::AgentOffline { agent_id, .. } if agent_id == "manual-offline")).is_some(),
        "Controller получил AgentOffline после ручного Disconnect"
    );
    assert!(started.elapsed() < Duration::from_secs(1), "Offline быстрее heartbeat-тайм-аута");
    let snap = h.snapshot();
    let rec = snap.agents.get("manual-offline").expect("отключённый агент остаётся в реестре");
    assert_eq!(rec.state, AgentConnectionState::Offline);
    assert_eq!(rec.session_id, 0);
    assert_eq!(snap.agents.values().filter(|a| a.state == AgentConnectionState::Online).count(), 0);
    h.stop();
}

#[test]
fn transport_close_marks_offline_and_keeps_record() {
    let (h, _rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let raw = rt.block_on(raw_auth(&addr, "abrupt-offline", SECRET)).expect("сессия");
    assert!(raw.ok());
    assert!(wait_snapshot(&h, 3.0, |s| s.agents.get("abrupt-offline").is_some_and(|r| r.state == AgentConnectionState::Online)).is_some());
    drop(raw);
    let snap = wait_snapshot(&h, 3.0, |s| {
        s.agents.get("abrupt-offline").is_some_and(|r| r.state == AgentConnectionState::Offline)
    })
    .expect("закрытие транспорта переводит запись в Offline");
    let rec = snap.agents.get("abrupt-offline").unwrap();
    assert_eq!(rec.session_id, 0);
    assert_eq!(snap.agents.values().filter(|a| a.state == AgentConnectionState::Online).count(), 0);
    h.stop();
}

#[test]
fn pending_command_receives_offline_on_disconnect() {
    let (h, rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let raw = rt.block_on(raw_auth(&addr, "pending-offline", SECRET)).expect("сессия");
    assert!(raw.ok());
    assert!(wait_snapshot(&h, 3.0, |s| s.agents.get("pending-offline").is_some_and(|r| r.state == AgentConnectionState::Online)).is_some());
    h.send_command(vec!["pending-offline".into()], FleetCommand::Ping).unwrap();
    // Дать команде уйти в pending, затем резко закрыть соединение.
    std::thread::sleep(Duration::from_millis(100));
    drop(raw);
    assert!(
        wait_controller(&rx, 4.0, |e| matches!(e, FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Offline, .. } if agent_id == "pending-offline")).is_some(),
        "незавершённая команда получила Offline"
    );
    h.stop();
}

#[test]
fn manual_disconnect_stops_reconnect() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "manual", "Планшет", true), SECRET);
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    ah.stop();
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Disconnected, .. })).is_some());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!wait_agent(&arx, 0.5, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    h.stop();
}

#[test]
fn command_before_authentication_is_closed() {
    let (_h, _rx, addr) = start_controller(0);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let result = runtime.block_on(async move {
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}")).await.unwrap();
        ws.send(Message::Text(
            serde_json::to_string(&AgentToController::Heartbeat { agent_id: "x".into() }).unwrap().into(),
        ))
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                match ws.next().await {
                    Some(Ok(_)) => continue,
                    Some(Err(_)) | None => return true,
                }
            }
        })
        .await
        .unwrap_or(false)
    });
    assert!(result, "соединение без handshake закрыто");
}

#[test]
fn command_timeout_is_reported() {
    // Сырой клиент проходит авторизацию, но не отвечает на команды.
    let (h, rx, addr) = start_controller(0);
    let (ready_tx, ready_rx) = channel();
    let raw = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}")).await.unwrap();
            let hello = AgentHello {
                agent_id: "silent".into(),
                name: "Молчащий".into(),
                computer: "PC".into(),
                app_version: "test".into(),
                protocol_version: FLEET_PROTOCOL_VERSION,
                arch: "x86_64".into(),
                os_version: "test".into(),
                primary_screen: None,
                capabilities: AgentCapabilities::default(),
            };
            ws.send(Message::Text(serde_json::to_string(&AgentToController::Hello(hello)).unwrap().into())).await.unwrap();
            let ack = ws.next().await.unwrap().unwrap();
            let Message::Text(text) = ack else { panic!() };
            let ControllerToAgent::HelloAck { challenge, .. } = serde_json::from_str(text.as_str()).unwrap() else { panic!() };
            let proof = auth::proof(SECRET, &challenge, "silent", FLEET_PROTOCOL_VERSION);
            ws.send(Message::Text(serde_json::to_string(&AgentToController::Authenticate { agent_id: "silent".into(), proof }).unwrap().into())).await.unwrap();
            for _ in 0..2 {
                let _ = ws.next().await;
            }
            ready_tx.send(()).unwrap();
            tokio::time::sleep(Duration::from_secs(10)).await;
        });
    });
    ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.agent_id == "silent")).is_some());
    h.send_command(vec!["silent".into()], FleetCommand::Ping).unwrap();
    assert!(wait_controller(&rx, 12.0, |e| matches!(e, FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Timeout, .. } if agent_id == "silent")).is_some());
    h.stop();
    let _ = raw.join();
}

#[test]
fn busy_port_reports_error_without_panic() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::sync_channel(controller::EVENT_QUEUE);
    let _h = controller::start(
        ControllerSettings { listen: "127.0.0.1".into(), port, secret_blob: None },
        SECRET.into(),
        tx,
        Arc::new(|| {}),
    );
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::ServerError { .. })).is_some());
}

#[test]
fn classic_mode_and_old_config_are_preserved() {
    let cfg: crate::Config = serde_json::from_str("{}").unwrap();
    assert_eq!(cfg.app_mode, "classic");
    assert_eq!(AppMode::parse("").unwrap_or(AppMode::Classic), AppMode::Classic);
    assert!(AppMode::parse("unknown").is_err());
    let a = crate::commands::flow_tests::test_app();
    assert!(a.fleet.controller.handle.is_none(), "Classic не открывает порт агентов");
    assert!(a.mode == AppMode::Classic);
}

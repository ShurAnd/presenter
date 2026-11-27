//! Тесты подсистемы агентов: протокол/авторизация/реестр — в своих модулях,
//! здесь — реальные loopback WebSocket-сценарии Controller ↔ Agent.

use super::*;
use crate::fleet::protocol::{
    AgentCapabilities, AgentHello, AgentToController, CommandOutcome, ControllerToAgent, FleetCommand, FLEET_PROTOCOL_VERSION,
};
use crate::fleet::registry::AgentConnectionState;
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

fn start_controller(port: u16) -> (ControllerHandle, Receiver<FleetEvent>, String) {
    let settings = ControllerSettings { listen: "127.0.0.1".into(), port, secret_blob: None };
    let (tx, rx) = channel();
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
    let (tx, rx) = channel();
    let h = agent::start(settings, secret.into(), tx, Arc::new(|| {}));
    (h, rx)
}

#[test]
fn one_controller_one_agent_ping_identify_status() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "agent-one", "Планшет 01", false), "test-secret-0123456789abcdef");
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.agent_id == "agent-one" && r.state == AgentConnectionState::Online)).is_some());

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
        let (ah, _arx) = start_agent(agent_settings(port, &id, &format!("Планшет {i:02}"), false), "test-secret-0123456789abcdef");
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
fn duplicate_agent_id_is_rejected_safely() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (a1, _r1) = start_agent(agent_settings(port, "same-id", "Первый", false), "test-secret-0123456789abcdef");
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.agent_id == "same-id" && r.state == AgentConnectionState::Online)).is_some());
    let (a2, r2) = start_agent(agent_settings(port, "same-id", "Второй", false), "test-secret-0123456789abcdef");
    assert!(wait_agent(&r2, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Error, .. })).is_some());
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::AgentRejected { agent_id, .. } if agent_id == "same-id")).is_some());
    a1.stop();
    a2.stop();
    h.stop();
}

#[test]
fn wrong_secret_is_not_accepted_or_retried() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (_ah, arx) = start_agent(agent_settings(port, "bad-secret", "Ошибочный", true), "wrong-secret");
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Error, ref note } if note.contains("секрет"))).is_some());
    h.stop();
}

#[test]
fn busy_port_reports_error_without_panic() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = channel();
    let _h = controller::start(
        ControllerSettings { listen: "127.0.0.1".into(), port, secret_blob: None },
        "test-secret-0123456789abcdef".into(),
        tx,
        Arc::new(|| {}),
    );
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::ServerError { .. })).is_some());
}

#[test]
fn agent_reconnects_after_server_restart() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "reconnect", "Планшет", true), "test-secret-0123456789abcdef");
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    h.stop();
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Disconnected, .. })).is_some());
    // Дать ОС освободить порт после остановки runtime.
    std::thread::sleep(Duration::from_millis(400));
    let (h2, rx2, addr2) = start_controller(port);
    assert_eq!(addr2, addr);
    assert!(wait_controller(&rx2, 15.0, |e| matches!(e, FleetEvent::AgentUpsert(r) if r.agent_id == "reconnect" && r.state == AgentConnectionState::Online)).is_some());
    ah.stop();
    h2.stop();
}

#[test]
fn manual_disconnect_stops_reconnect() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "manual", "Планшет", true), "test-secret-0123456789abcdef");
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
        use futures_util::{SinkExt, StreamExt};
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
    let secret = "test-secret-0123456789abcdef".to_string();
    let (ready_tx, ready_rx) = channel();
    let raw = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            use futures_util::{SinkExt, StreamExt};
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
            let proof = auth::proof(&secret, &challenge, "silent", FLEET_PROTOCOL_VERSION);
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
fn classic_mode_and_old_config_are_preserved() {
    let cfg: crate::Config = serde_json::from_str("{}").unwrap();
    assert_eq!(cfg.app_mode, "classic");
    assert_eq!(AppMode::parse("").unwrap_or(AppMode::Classic), AppMode::Classic);
    assert!(AppMode::parse("unknown").is_err());
    let a = crate::commands::flow_tests::test_app();
    assert!(a.fleet.controller.handle.is_none(), "Classic не открывает порт агентов");
    assert!(a.mode == AppMode::Classic);
}

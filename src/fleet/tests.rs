//! Тесты подсистемы агентов: протокол/авторизация/реестр — в своих модулях,
//! здесь — реальные loopback WebSocket-сценарии Controller ↔ Agent.

use super::*;
use crate::fleet::protocol::{
    AgentCapabilities, AgentHello, AgentToController, AuthRejectCode, CommandOutcome, ControllerToAgent, FleetCommand,
    FLEET_PROTOCOL_VERSION, HANDSHAKE_TIMEOUT_SECS,
};
use crate::fleet::registry::AgentConnectionState;
use crate::fleet::tls::ControllerIdentity;
use crate::fleet::trust::{EnrollmentDecision, EnrollmentFailure, SecurityStore};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::Message;

const SECRET: &str = "test-secret-0123456789abcdef0123456789abcdef";

fn test_identity() -> &'static ControllerIdentity {
    static ID: OnceLock<ControllerIdentity> = OnceLock::new();
    ID.get_or_init(|| crate::fleet::tls::generate("Test Controller", 0).expect("test identity"))
}

static TEST_STORES: OnceLock<Mutex<HashMap<u16, Arc<SecurityStore>>>> = OnceLock::new();

fn test_security(port: u16) -> Arc<SecurityStore> {
    let map = TEST_STORES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut g = map.lock().unwrap_or_else(|e| e.into_inner());
    g.entry(port)
        .or_insert_with(|| SecurityStore::new_in_memory(&test_identity().info.controller_id))
        .clone()
}

fn register_security(port: u16, store: Arc<SecurityStore>) {
    let map = TEST_STORES.get_or_init(|| Mutex::new(HashMap::new()));
    map.lock().unwrap_or_else(|e| e.into_inner()).insert(port, store);
}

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
    start_controller_with(port, false, false)
}

fn start_controller_with(
    port: u16,
    suppress_heartbeat_ack: bool,
    manual_approval: bool,
) -> (ControllerHandle, Receiver<FleetEvent>, String) {
    let settings = ControllerSettings {
        listen: "127.0.0.1".into(),
        port,
        secret_blob: None,
        manual_approval: Some(manual_approval),
        certificate_validity_years: 0,
        suppress_heartbeat_ack,
        max_parallel_transfers: 4,
        transfer_rate_limit_mbit: 0,
    };
    let (tx, rx) = std::sync::mpsc::sync_channel(controller::EVENT_QUEUE);
    let security = if port == 0 {
        SecurityStore::new_in_memory(&test_identity().info.controller_id)
    } else {
        test_security(port)
    };
    let h = controller::start(
        settings,
        test_identity().clone(),
        security.clone(),
        tx,
        Arc::new(|| {}),
    );
    let addr = match wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::ServerStarted { .. })) {
        Some(FleetEvent::ServerStarted { address }) => address,
        _ => panic!("сервер не запустился"),
    };
    let actual = addr_port(&addr);
    register_security(actual, security);
    (h, rx, addr)
}

fn start_controller_sync(
    port: u16,
    sync: Option<std::sync::mpsc::Sender<sync::Input>>,
) -> (ControllerHandle, Receiver<FleetEvent>, String, Arc<SecurityStore>) {
    let settings = ControllerSettings {
        listen: "127.0.0.1".into(),
        port,
        secret_blob: None,
        manual_approval: Some(false),
        certificate_validity_years: 0,
        suppress_heartbeat_ack: false,
        max_parallel_transfers: 4,
        transfer_rate_limit_mbit: 0,
    };
    let (tx, rx) = std::sync::mpsc::sync_channel(controller::EVENT_QUEUE);
    let security = if port == 0 {
        SecurityStore::new_in_memory(&test_identity().info.controller_id)
    } else {
        test_security(port)
    };
    let h = controller::start_with_sync(
        settings,
        test_identity().clone(),
        security.clone(),
        tx,
        Arc::new(|| {}),
        sync,
    );
    let addr = match wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::ServerStarted { .. })) {
        Some(FleetEvent::ServerStarted { address }) => address,
        _ => panic!("сервер не запустился"),
    };
    let actual = addr_port(&addr);
    register_security(actual, security.clone());
    (h, rx, addr, security)
}

fn addr_port(addr: &str) -> u16 {
    addr.rsplit(':').next().unwrap().parse().unwrap()
}

fn agent_settings(port: u16, id: &str, name: &str, auto: bool) -> AgentSettings {
    let idn = test_identity();
    AgentSettings {
        server: "127.0.0.1".into(),
        port,
        name: name.into(),
        agent_id: id.into(),
        secret_blob: None,
        controller_id: idn.info.controller_id.clone(),
        controller_name: "Test Controller".into(),
        certificate_der_base64: Some(base64::engine::general_purpose::STANDARD.encode(&idn.info.certificate_der)),
        certificate_sha256: idn.info.fingerprint.clone(),
        certificate_not_after: idn.info.not_after.clone(),
        enrollment_id: String::new(),
        enrollment_token_blob: None,
        enrollment_expires_at: None,
        enrollment_require_approval: false,
        agent_secret_blob: None,
        trusted: false,
        auto_reconnect: auto,
        heartbeat_secs: 5,
        command_timeout_secs: 6,
        source_path: None,
    }
}

fn enrollment_file_for(addr: &str, invite: &crate::fleet::trust::InviteSummary, token: &str) -> crate::fleet::enrollment::EnrollmentFile {
    let idn = test_identity();
    let port = addr_port(addr);
    crate::fleet::enrollment::build(
        &idn.info.controller_id,
        "Test Controller",
        "127.0.0.1",
        port,
        &idn.info.certificate_der,
        &invite.id,
        &invite.name,
        token,
        crate::fleet::enrollment::now_unix(),
        invite.expires_at,
        invite.max_registrations,
        invite.require_approval,
    )
    .unwrap()
}

fn configure_enrollment(mut settings: AgentSettings, file: &crate::fleet::enrollment::EnrollmentFile, secret: &str) -> AgentSettings {
    settings.server = file.controller.address.clone();
    settings.port = file.controller.port;
    settings.controller_id = file.controller.id.clone();
    settings.controller_name = file.controller.name.clone();
    settings.certificate_der_base64 = Some(file.controller.certificate_der_base64.clone());
    settings.certificate_sha256 = file.controller.certificate_sha256.clone();
    settings.certificate_not_after = file.controller.certificate_not_after.clone();
    settings.enrollment_id = file.enrollment.id.clone();
    settings.enrollment_expires_at = file.enrollment.expires_at;
    settings.enrollment_require_approval = file.enrollment.require_approval;
    settings.enrollment_token_blob = Some(crate::vinteo::credentials::protect(&file.enrollment.token).unwrap());
    settings.agent_secret_blob = Some(crate::vinteo::credentials::protect(secret).unwrap());
    settings.secret_blob = None;
    settings.trusted = false;
    settings
}

fn make_invite(port: u16, require_approval: bool, max: u32) -> (crate::fleet::trust::InviteSummary, String) {
    test_security(port)
        .create_invite(
            "Test invitation",
            Some(crate::fleet::enrollment::now_unix() + 3600),
            max,
            require_approval,
            Vec::new(),
            false,
        )
        .unwrap()
}

fn start_agent(mut settings: AgentSettings, secret: &str) -> (AgentHandle, Receiver<AgentEvent>) {
    if settings.enrollment_token_blob.is_none() {
        let store = test_security(settings.port);
        store.add_trusted_for_test(&settings.agent_id, SECRET).expect("trusted test device");
        settings.trusted = true;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let h = agent::start(settings, secret.into(), tx, Arc::new(|| {}));
    (h, rx)
}

#[test]
fn chairman_authority_roundtrips_real_agent_session() {
    let root = std::env::temp_dir().join(format!(
        "presentator_chair_authority_{}",
        crate::net::unique_prefix()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let cache = Arc::new(Mutex::new(crate::fleet::transfer::Cache::open(&root.join("cache")).unwrap()));
    let (controller, events, addr, _security) = start_controller_sync(0, None);
    let port = addr_port(&addr);
    let cfg = agent_settings(port, "chair-agent", "Chair Agent", false);
    let (agent, _agent_events) = start_agent_cached(cfg, SECRET, cache);
    let record = match wait_controller(&events, 10.0, |event| matches!(event, FleetEvent::AgentUpsert(_))) {
        Some(FleetEvent::AgentUpsert(record)) => record,
        _ => panic!("Agent не зарегистрировался")
    };
    assert!(record.capabilities.chairman_control);
    assert!(record.capabilities.chairman_ack);
    let state = crate::fleet::protocol::ChairmanAuthorityState {
        show_id: 44,
        presentation_sha256: "a".repeat(64),
        authority_epoch: 9,
    };
    controller
        .send_chairman_authority(record.agent_id.clone(), record.session_id, Some(state.clone()))
        .unwrap();
    match wait_controller(&events, 5.0, |event| matches!(event, FleetEvent::ChairmanAuthorityDelivery { .. })) {
        Some(FleetEvent::ChairmanAuthorityDelivery { agent_id, session_id, state: delivered, result }) => {
            assert_eq!(agent_id, "chair-agent");
            assert_eq!(session_id, record.session_id);
            assert_eq!(delivered, Some(state.clone()));
            assert!(result.is_ok(), "полномочия поставлены в очередь сессии");
        }
        _ => panic!("Controller не подтвердил постановку полномочий в очередь")
    }
    let end = Instant::now() + Duration::from_secs(5);
    while agent.chairman_authority() != Some(state.clone()) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(agent.chairman_authority(), Some(state.clone()), "право получено реальной сессией Agent");
    let navigation = crate::fleet::protocol::ChairmanNavigationEvent {
        show_id: 44,
        presentation_sha256: "a".repeat(64),
        slide: 3,
        click_index: None,
        click_count: None,
        authority_epoch: 9,
        sequence: 1,
        goto_operation_id: 0,
    };
    agent.send_chairman_navigation(navigation.clone()).unwrap();
    match wait_controller(&events, 5.0, |event| matches!(event, FleetEvent::ChairmanNavigation { .. })) {
        Some(FleetEvent::ChairmanNavigation { agent_id, session_id, event }) => {
            assert_eq!(agent_id, "chair-agent");
            assert_eq!(session_id, record.session_id);
            assert_eq!(event, navigation);
        }
        _ => panic!("Controller не получил событие председателя")
    }
    let ack = crate::fleet::protocol::ChairmanAuthorityAck {
        state: Some(state.clone()),
        applied: true,
        slide: Some(3),
        sequence: 1,
        error: None
    };
    agent.send_chairman_authority_ack(ack.clone()).unwrap();
    match wait_controller(&events, 5.0, |event| matches!(event, FleetEvent::ChairmanAuthorityAck { .. })) {
        Some(FleetEvent::ChairmanAuthorityAck { agent_id, session_id, ack: received }) => {
            assert_eq!(agent_id, "chair-agent");
            assert_eq!(session_id, record.session_id);
            assert_eq!(received, ack);
        }
        _ => panic!("Controller не получил подтверждение полномочий")
    }
    controller
        .send_chairman_authority(record.agent_id, record.session_id, None)
        .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while agent.chairman_authority().is_some() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(agent.chairman_authority().is_none(), "отзыв права доставлен");
    agent.stop();
    controller.stop();
    let _ = std::fs::remove_dir_all(root);
}

fn start_agent_cached(
    mut settings: AgentSettings,
    secret: &str,
    cache: crate::fleet::transfer::SharedCache,
) -> (AgentHandle, Receiver<AgentEvent>) {
    if settings.enrollment_token_blob.is_none() {
        let store = test_security(settings.port);
        store.add_trusted_for_test(&settings.agent_id, SECRET).expect("trusted test device");
        settings.trusted = true;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let h = agent::start_with_cache(settings, secret.into(), tx, Arc::new(|| {}), Some(cache));
    (h, rx)
}

fn wait_sync(
    handle: &sync::Handle,
    secs: f64,
    f: impl Fn(&sync::Snapshot) -> bool,
) -> Option<sync::Snapshot> {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        let s = handle.snapshot();
        if f(&s) {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    None
}

type ClientWs = tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<tokio::net::TcpStream>>;

async fn connect_test_ws(addr: &str) -> Result<ClientWs, String> {
    let idn = test_identity();
    let config = crate::fleet::tls::client_config(&idn.info.certificate_der, &idn.info.fingerprint)?;
    let tcp = tokio::net::TcpStream::connect(addr).await.map_err(|e| e.to_string())?;
    let tls = tokio_rustls::TlsConnector::from(config)
        .connect(crate::fleet::tls::server_name(), tcp)
        .await
        .map_err(|e| e.to_string())?;
    let (ws, _) = tokio_tungstenite::client_async_with_config(
        format!("wss://{addr}"),
        tls,
        Some(tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()),
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(ws)
}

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
    let _ = test_security(addr_port(addr)).add_trusted_for_test(id, SECRET);
    let mut ws = connect_test_ws(addr).await?;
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
        manual: false,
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

async fn raw_enroll(addr: &str, id: &str, token: &str, secret: &str) -> Result<(), String> {
    let mut ws = connect_test_ws(addr).await?;
    let hello = AgentHello {
        agent_id: id.into(),
        name: format!("raw-{id}"),
        computer: "PC".into(),
        app_version: "test".into(),
        protocol_version: FLEET_PROTOCOL_VERSION,
        arch: "x86_64".into(),
        os_version: "test".into(),
        primary_screen: None,
        capabilities: AgentCapabilities::default(),
        manual: false,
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
    let req = AgentToController::EnrollmentRequest {
        agent_id: id.into(),
        token: token.into(),
        secret: secret.into(),
    };
    ws.send(Message::Text(serde_json::to_string(&req).unwrap().into())).await.map_err(|e| e.to_string())?;
    let reply = ws.next().await.ok_or("нет ответа на регистрацию")?.map_err(|e| e.to_string())?;
    let Message::Text(text) = reply else { return Err("ожидался ответ на регистрацию".into()) };
    match serde_json::from_str::<ControllerToAgent>(text.as_str()).map_err(|e| e.to_string())? {
        ControllerToAgent::EnrollmentAccepted { .. } => {}
        ControllerToAgent::EnrollmentRejected { reason, .. } => return Err(reason),
        ControllerToAgent::EnrollmentPending { .. } => return Err("неожиданный pending".into()),
        other => return Err(format!("неожиданный ответ: {other:?}")),
    }
    let proof = auth::proof(secret, &challenge, id, FLEET_PROTOCOL_VERSION);
    ws.send(Message::Text(serde_json::to_string(&AgentToController::Authenticate { agent_id: id.into(), proof }).unwrap().into()))
        .await
        .map_err(|e| e.to_string())?;
    let auth_msg = ws.next().await.ok_or("нет AuthResult")?.map_err(|e| e.to_string())?;
    let Message::Text(text) = auth_msg else { return Err("ожидался AuthResult".into()) };
    match serde_json::from_str::<ControllerToAgent>(text.as_str()).map_err(|e| e.to_string())? {
        ControllerToAgent::AuthResult { ok: true, .. } => {}
        ControllerToAgent::AuthResult { reason, .. } => return Err(reason),
        other => return Err(format!("неожиданный ответ: {other:?}")),
    }
    let reg = ws.next().await.ok_or("нет Registered")?.map_err(|e| e.to_string())?;
    let Message::Text(text) = reg else { return Err("ожидался Registered".into()) };
    match serde_json::from_str::<ControllerToAgent>(text.as_str()).map_err(|e| e.to_string())? {
        ControllerToAgent::Registered { .. } => {}
        other => return Err(format!("неожиданный ответ: {other:?}")),
    }
    let _ = ws.close(None).await;
    Ok(())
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
    assert!(
        wait_snapshot(&h, 3.0, |s| s.agents.get("agent-one").is_some_and(|r| r.ping_ms.is_some())).is_some(),
        "RTT сохраняется в авторитетном snapshot"
    );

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
        let mut ws = connect_test_ws(&addr).await.unwrap();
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
            manual: false,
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
                match raw_auth(&addr, &format!("parallel-{i}"), "wrong-secret").await {
                    Ok(raw) => (true, raw.code == Some(AuthRejectCode::InvalidCredentials)),
                    Err(_) => (false, false),
                }
            }));
        }
        let mut started = 0;
        let mut invalid = 0;
        for t in tasks {
            if let Ok((true, bad)) = t.await {
                started += 1;
                if bad {
                    invalid += 1;
                }
            }
        }
        (started, invalid)
    });
    let (attempts, invalid) = attempts;
    assert!(attempts >= 5, "часть параллельных попыток дошла до проверки");
    assert!(invalid <= 5, "секрет проверялся не более пяти раз ({invalid})");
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
            tokio::time::timeout(Duration::from_secs(2), connect_test_ws(&addr))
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
    // Controller читает heartbeat, но по диагностической настройке не отвечает
    // и не закрывает TCP. Agent обязан заметить молчание.
    let (h, _rx, addr) = start_controller_with(0, true, false);
    let port = addr_port(&addr);
    let (ah, arx) = start_agent(agent_settings(port, "hung-server", "Зависший сервер", false), SECRET);
    let detected = wait_agent(&arx, 20.0, |e| {
        matches!(e, AgentEvent::State { state: AgentLinkState::Disconnected, ref note } if note.contains("не отвечает"))
    })
    .is_some();
    if !detected {
        panic!("агент не обнаружил зависший сервер: {:?}", ah.snapshot());
    }
    ah.stop();
    h.stop();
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
fn enrollment_pending_then_operator_approval_registers_agent() {
    let (h, rx, addr) = start_controller_with(0, false, true);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, true, 2);
    let file = enrollment_file_for(&addr, &invite, &token);
    let secret = crate::fleet::auth::hex(&crate::fleet::auth::random_bytes(32));
    let settings = configure_enrollment(agent_settings(port, "enroll-manual", "Новый планшет", true), &file, &secret);
    let (ah, arx) = start_agent(settings, &secret);
    assert!(
        wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::AwaitingApproval, .. })).is_some(),
        "Agent перешёл в ожидание подтверждения"
    );
    assert!(!h.snapshot().agents.get("enroll-manual").is_some_and(|r| r.state == AgentConnectionState::Online));
    let mut pending = Vec::new();
    for _ in 0..50 {
        pending = store.pending();
        if !pending.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(pending.len(), 1, "Controller создал один pending-запрос");
    assert_eq!(pending[0].agent_id, "enroll-manual");
    assert_eq!(pending[0].code.len(), 6);
    store.approve(&pending[0].request_id, Some("Планшет смены".into())).unwrap();
    assert!(
        wait_agent(&arx, 12.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some(),
        "после подтверждения Agent авторизовался индивидуальным секретом"
    );
    assert!(store.is_trusted("enroll-manual"));
    let trusted = store.trusted();
    assert_eq!(trusted[0].name, "Планшет смены");
    h.send_command(vec!["enroll-manual".into()], FleetCommand::Ping).unwrap();
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Ok, .. } if agent_id == "enroll-manual")).is_some());
    ah.stop();
    h.stop();
}

#[test]
fn one_enrollment_file_registers_two_distinct_agents() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 2);
    let file = enrollment_file_for(&addr, &invite, &token);
    let mut handles = Vec::new();
    let mut secrets = Vec::new();
    let mut ids = Vec::new();
    for i in 0..2 {
        let id = format!("bulk-{i}");
        let secret = crate::fleet::auth::hex(&crate::fleet::auth::random_bytes(32));
        ids.push(id.clone());
        secrets.push(secret.clone());
        let settings = configure_enrollment(agent_settings(port, &id, &format!("Планшет {i}"), true), &file, &secret);
        let (ah, arx) = start_agent(settings, &secret);
        assert!(
            wait_agent(&arx, 12.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some(),
            "Agent {id} зарегистрирован по общему файлу"
        );
        handles.push(ah);
    }
    assert_eq!(store.trusted_count(), 2);
    assert_ne!(ids[0], ids[1]);
    assert!(matches!(store.authenticated("bulk-0", &secrets[0]), crate::fleet::trust::AuthCheck::Trusted(_)));
    assert!(matches!(store.authenticated("bulk-0", &secrets[1]), crate::fleet::trust::AuthCheck::InvalidSecret));
    assert!(matches!(store.authenticated("bulk-1", &secrets[1]), crate::fleet::trust::AuthCheck::Trusted(_)));
    for ah in handles { ah.stop(); }
    h.stop();
}

#[test]
fn enrollment_limit_expiry_revoke_and_trust_revocation() {
    let idn = test_identity();
    let store = SecurityStore::new_in_memory(&idn.info.controller_id);
    let invite = |store: &SecurityStore, max: u32, expires: u64| {
        store
            .create_invite("unit", Some(expires), max, false, Vec::new(), false)
            .unwrap()
    };
    let attempt = |id: &str, secret: &str, token: &str| crate::fleet::trust::EnrollmentAttempt {
        agent_id: id.into(),
        name: id.into(),
        address: "127.0.0.1:1".into(),
        computer: "PC".into(),
        app_version: "test".into(),
        os_version: "test".into(),
        arch: "x86_64".into(),
        primary_screen: String::new(),
        capabilities: AgentCapabilities::default(),
        invite_token: token.into(),
        secret: secret.into(),
    };
    let now = crate::fleet::enrollment::now_unix();
    let (inv, token) = invite(&store, 1, now + 3600);
    let s1 = "a".repeat(64);
    let s2 = "b".repeat(64);
    assert!(matches!(store.enroll(attempt("one", &s1, &token), false, false), Ok(EnrollmentDecision::Accepted { .. })));
    assert!(matches!(store.enroll(attempt("two", &s2, &token), false, false), Err(EnrollmentFailure::Limit)));
    assert_eq!(inv.used, 0); // summary до фактической регистрации

    // Истечение приглашения: срок считается от свежего времени, чтобы
    // параллельная загрузка тестов не делала приглашение уже истёкшим.
    let (_, expired_token) = invite(&store, 1, crate::fleet::enrollment::now_unix() + 1);
    std::thread::sleep(Duration::from_millis(1200));
    assert!(matches!(store.enroll(attempt("late", &s2, &expired_token), false, false), Err(EnrollmentFailure::Expired)));

    // Аннулирование удаляет приглашение; старый токен неизвестен Controller.
    let (rev, rev_token) = invite(&store, 1, crate::fleet::enrollment::now_unix() + 3600);
    store.revoke_invite(&rev.id).unwrap();
    assert!(!store.invite_exists(&rev.id));
    assert!(matches!(
        store.enroll(attempt("revoked-invite", &s2, &rev_token), false, false),
        Err(EnrollmentFailure::InvalidToken)
    ));

    // Удаление доверия: старая автоматическая попытка отклоняется, явный
    // Connect создаёт новую регистрацию с новым секретом.
    store.delete_device("one").unwrap();
    assert!(matches!(store.authenticated("one", &s1), crate::fleet::trust::AuthCheck::Removed));
    assert!(matches!(store.enroll(attempt("one", &s1, &token), false, false), Err(EnrollmentFailure::DeviceRemoved)));
    let s3 = "c".repeat(64);
    let (_, token2) = invite(&store, 1, now + 3600);
    assert!(matches!(store.enroll(attempt("one", &s3, &token2), false, true), Ok(EnrollmentDecision::Accepted { .. })));
}

#[test]
fn enrollment_file_can_be_written_read_and_rejects_plain_ws() {
    let dir = std::env::temp_dir().join(format!("presentator_fleet_file_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let idn = test_identity();
    let file = crate::fleet::enrollment::build(
        &idn.info.controller_id,
        "Controller",
        "192.0.2.10",
        15900,
        &idn.info.certificate_der,
        "invite-file",
        "File",
        &"a".repeat(64),
        crate::fleet::enrollment::now_unix(),
        Some(crate::fleet::enrollment::now_unix() + 3600),
        10,
        true,
    )
    .unwrap();
    let path = dir.join("Presentator.fleet");
    crate::fleet::enrollment::write(&path, &file).unwrap();
    let back = crate::fleet::enrollment::read(&path).unwrap();
    assert_eq!(file, back);
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("private_key"));
    assert!(!text.contains("agent_id"));
    let mut bad = file.clone();
    bad.controller.transport = "ws".into();
    assert!(crate::fleet::enrollment::validate(&bad).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plain_ws_and_wrong_certificate_are_rejected() {
    let (h, _rx, addr) = start_controller(0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let plain = rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), tokio_tungstenite::connect_async(format!("ws://{addr}")))
            .await
            .map(|r| r.is_err())
            .unwrap_or(true)
    });
    assert!(plain, "незашифрованный WS отклонён TLS-сервером");
    let other = crate::fleet::tls::generate("Other Controller", 0).unwrap();
    let wrong = rt.block_on(async {
        let cfg = crate::fleet::tls::client_config(&other.info.certificate_der, &other.info.fingerprint).unwrap();
        let tcp = tokio::net::TcpStream::connect(&addr).await.unwrap();
        tokio::time::timeout(
            Duration::from_secs(3),
            tokio_rustls::TlsConnector::from(cfg).connect(crate::fleet::tls::server_name(), tcp),
        )
        .await
        .map(|r| r.is_err())
        .unwrap_or(true)
    });
    assert!(wrong, "подменённый сертификат отклонён pinning-проверкой");
    h.stop();
}

#[test]
fn agent_wrong_fingerprint_and_ws_url_stop_without_retry() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let mut settings = agent_settings(port, "wrong-pin", "Wrong pin", true);
    settings.certificate_sha256 = "0".repeat(64);
    let (ah, arx) = start_agent(settings, SECRET);
    assert!(
        wait_agent(&arx, 3.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Error, ref note } if note.contains("fingerprint") || note.contains("сертификат"))).is_some()
    );
    std::thread::sleep(Duration::from_millis(500));
    assert!(!wait_agent(&arx, 0.3, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    ah.stop();

    let mut settings = agent_settings(port, "ws-downgrade", "WS downgrade", true);
    settings.server = "ws://127.0.0.1".into();
    let (ah2, arx2) = start_agent(settings, SECRET);
    assert!(
        wait_agent(&arx2, 3.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Error, ref note } if note.contains("ws://"))).is_some()
    );
    ah2.stop();
    h.stop();
}

#[test]
fn operator_disconnect_kicks_session_and_requires_explicit_reconnect() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let mut settings = agent_settings(port, "disconnect-me", "Disconnect", true);
    settings.trusted = true;
    let (ah, arx) = start_agent(settings.clone(), SECRET);
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    h.disconnect("disconnect-me".into()).unwrap();
    assert!(
        wait_controller(&rx, 4.0, |e| matches!(e, FleetEvent::AgentOffline { agent_id, .. } if agent_id == "disconnect-me")).is_some(),
        "активная сессия завершена при отключении"
    );
    assert!(wait_snapshot(&h, 3.0, |s| s.agents.get("disconnect-me").is_some_and(|r| r.state == AgentConnectionState::Offline)).is_some());
    assert!(
        wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::StoppedByServer, .. })).is_some(),
        "Agent показывает отключение управляющим сервером"
    );
    // Без явного Connect автоматического переподключения нет.
    assert!(!wait_agent(&arx, 1.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(matches!(store.authenticated("disconnect-me", SECRET), crate::fleet::trust::AuthCheck::OperatorDisconnected));
    // После начала принудительного завершения новые обычные команды не уходят.
    h.send_command(vec!["disconnect-me".into()], FleetCommand::Ping).unwrap();
    assert!(
        wait_controller(&rx, 3.0, |e| matches!(e, FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Offline, .. } if agent_id == "disconnect-me")).is_some(),
        "команда после Disconnect не отправлена агенту"
    );
    // Доверие сохранено; явный Connect использует прежний секрет без регистрации.
    let (tx2, arx2) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let ah2 = agent::start(settings, SECRET.into(), tx2, Arc::new(|| {}));
    assert!(wait_agent(&arx2, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(matches!(store.authenticated("disconnect-me", SECRET), crate::fleet::trust::AuthCheck::Trusted(_)));
    ah.stop();
    ah2.stop();
    h.stop();
}

#[test]
fn agent_name_updates_on_reconnect_and_operator_rename_has_priority() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 1);
    let file = enrollment_file_for(&addr, &invite, &token);
    let secret = "aa".repeat(32);
    let mut settings = configure_enrollment(agent_settings(port, "name-agent", "Name A", true), &file, &secret);

    let (a1, arx1) = start_agent(settings.clone(), &secret);
    assert!(wait_agent(&arx1, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(wait_snapshot(&h, 4.0, |s| s.agents.get("name-agent").is_some_and(|a| a.name == "Name A")).is_some());
    let generation = store.session_generation("name-agent").unwrap();
    a1.stop();
    assert!(wait_controller(&rx, 6.0, |e| matches!(e, FleetEvent::AgentOffline { agent_id, .. } if agent_id == "name-agent")).is_some());

    // Agent изменил имя и переподключился без удаления доверия.
    settings.name = "Name B".into();
    settings.trusted = true;
    let (a2, arx2) = start_agent(settings.clone(), &secret);
    assert!(wait_agent(&arx2, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(
        wait_controller(&rx, 6.0, |e| matches!(e, FleetEvent::AgentUpsert(a) if a.agent_id == "name-agent" && a.name == "Name B")).is_some(),
        "Controller обновил имя с Agent"
    );
    assert_eq!(store.trusted_count(), 1, "повторная регистрация не создана");
    assert_eq!(store.session_generation("name-agent"), Some(generation));
    assert!(matches!(store.authenticated("name-agent", &secret), crate::fleet::trust::AuthCheck::Trusted(_)));

    // Явное имя оператора имеет приоритет над последующим hello.name.
    h.rename("name-agent".into(), "Operator Name".into()).unwrap();
    assert!(wait_snapshot(&h, 4.0, |s| s.agents.get("name-agent").is_some_and(|a| a.name == "Operator Name")).is_some());
    a2.stop();
    assert!(wait_controller(&rx, 6.0, |e| matches!(e, FleetEvent::AgentOffline { agent_id, .. } if agent_id == "name-agent")).is_some());
    settings.name = "Name C".into();
    settings.trusted = true;
    let (a3, arx3) = start_agent(settings, &secret);
    assert!(wait_agent(&arx3, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(wait_snapshot(&h, 4.0, |s| s.agents.get("name-agent").is_some_and(|a| a.name == "Operator Name")).is_some());

    // Сброс возвращает актуальное имя Agent (C), а не исходное A.
    h.reset_name("name-agent".into()).unwrap();
    assert!(wait_snapshot(&h, 4.0, |s| s.agents.get("name-agent").is_some_and(|a| a.name == "Name C")).is_some());
    let summary = store.trusted().into_iter().find(|d| d.agent_id == "name-agent").unwrap();
    assert!(summary.operator_name.is_none());
    assert_eq!(summary.agent_name, "Name C");
    assert_eq!(store.session_generation("name-agent"), Some(generation));

    a3.stop();
    h.stop();
}

#[test]
fn manual_approval_without_operator_edit_keeps_agent_name_authoritative() {
    let (h, rx, addr) = start_controller_with(0, false, true);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, true, 1);
    let file = enrollment_file_for(&addr, &invite, &token);
    let secret = "ea".repeat(32);
    let mut settings = configure_enrollment(agent_settings(port, "manual-name", "Name A", true), &file, &secret);
    let (a1, arx1) = start_agent(settings.clone(), &secret);
    assert!(wait_agent(&arx1, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::AwaitingApproval, .. })).is_some());
    let pending = store.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].name, "Name A");
    // GUI оставляет предзаполненное имя без изменений: это не operator_name.
    let approved = store.approve(&pending[0].request_id, None).unwrap();
    assert!(approved.operator_name.is_none());
    assert_eq!(approved.agent_name, "Name A");
    assert!(wait_agent(&arx1, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    a1.stop();
    assert!(wait_controller(&rx, 6.0, |e| matches!(e, FleetEvent::AgentOffline { agent_id, .. } if agent_id == "manual-name")).is_some());

    settings.name = "Name B".into();
    settings.trusted = true;
    let (a2, arx2) = start_agent(settings, &secret);
    assert!(wait_agent(&arx2, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(
        wait_snapshot(&h, 4.0, |s| s.agents.get("manual-name").is_some_and(|a| a.name == "Name B")).is_some(),
        "после ручного подтверждения имя Agent обновляется"
    );
    let summary = store.trusted().into_iter().find(|d| d.agent_id == "manual-name").unwrap();
    assert_eq!(summary.name, "Name B");
    assert_eq!(summary.agent_name, "Name B");
    assert!(summary.operator_name.is_none());
    assert!(matches!(store.authenticated("manual-name", &secret), crate::fleet::trust::AuthCheck::Trusted(_)));
    assert_eq!(store.session_generation("manual-name"), Some(approved.generation));
    a2.stop();
    h.stop();
}

#[test]
fn deleted_agent_persists_new_secret_before_reregistration() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 1);
    let file = enrollment_file_for(&addr, &invite, &token);
    let dir = std::env::temp_dir().join(format!("presentator_agent_persist_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("fleet_settings.json");
    let s1 = "11".repeat(32);
    let mut settings = configure_enrollment(agent_settings(port, "secret-persist", "Persist", true), &file, &s1);
    let old_blob = settings.agent_secret_blob.clone();
    settings.source_path = Some(path.clone());
    let cfg = crate::fleet::config::FleetConfig { agent: settings.clone(), ..Default::default() };
    crate::fleet::config::save_to(&path, &cfg).unwrap();
    let (ah, arx) = start_agent(settings, &s1);
    assert!(wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    h.remove("secret-persist".into()).unwrap();
    assert!(wait_agent(&arx, 6.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Removed, .. })).is_some());
    let disk = crate::fleet::config::load_from(&path);
    assert!(disk.agent.agent_secret_blob.is_some());
    assert_ne!(disk.agent.agent_secret_blob, old_blob, "на диске новый секрет");
    assert!(!disk.agent.trusted);
    assert!(disk.agent.enrollment_token_blob.is_some(), "приглашение сохранено");
    let new_secret = disk.agent.agent_secret().unwrap();
    // Ручной Connect с диском (GUI-событие не участвует) завершает регистрацию.
    let (ah2, arx2) = start_agent(disk.agent.clone(), &new_secret);
    assert!(wait_agent(&arx2, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(matches!(store.authenticated("secret-persist", &new_secret), crate::fleet::trust::AuthCheck::Trusted(_)));
    assert!(matches!(store.authenticated("secret-persist", &s1), crate::fleet::trust::AuthCheck::InvalidSecret));
    ah.stop();
    ah2.stop();
    h.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_secret_save_failure_prevents_enrollment() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    store.add_trusted_for_test("no-save", SECRET).unwrap();
    store.delete_device("no-save").unwrap();
    let dir = std::env::temp_dir().join(format!("presentator_agent_nosave_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let blocker = dir.join("blocked");
    std::fs::write(&blocker, b"not a directory").unwrap();
    let mut settings = agent_settings(port, "no-save", "NoSave", true);
    settings.trusted = true;
    settings.enrollment_token_blob = Some(crate::vinteo::credentials::protect(&"t".repeat(64)).unwrap());
    settings.source_path = Some(blocker.join("fleet_settings.json"));
    let (tx, arx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let ah = agent::start(settings, SECRET.into(), tx, Arc::new(|| {}));
    assert!(
        wait_agent(&arx, 6.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Error, ref note } if note.contains("сохранить"))).is_some(),
        "ошибка сохранения нового секрета показана"
    );
    assert_eq!(store.enroll_calls(), 0, "новый секрет не отправлен Controller");
    ah.stop();
    h.stop();
    let _ = std::fs::remove_dir_all(&dir);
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
        let mut ws = connect_test_ws(&addr).await.unwrap();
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
    let _ = test_security(addr_port(&addr)).add_trusted_for_test("silent", SECRET);
    let (ready_tx, ready_rx) = channel();
    let raw = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let mut ws = connect_test_ws(&addr).await.unwrap();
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
                manual: false,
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
        ControllerSettings {
            listen: "127.0.0.1".into(),
            port,
            secret_blob: None,
            manual_approval: Some(false),
            certificate_validity_years: 0,
            suppress_heartbeat_ack: false,
            max_parallel_transfers: 4,
            transfer_rate_limit_mbit: 0,
        },
        test_identity().clone(),
        SecurityStore::new_in_memory(&test_identity().info.controller_id),
        tx,
        Arc::new(|| {}),
    );
    assert!(wait_controller(&rx, 5.0, |e| matches!(e, FleetEvent::ServerError { .. })).is_some());
}

#[test]
fn new_controller_defaults_are_indefinite_auto_and_limit_100() {
    let ui = crate::fleet::ControllerUi::default();
    assert_eq!(ui.export_max, 100);
    assert!(ui.export_expiry_hours.is_none());
    assert!(!ui.cfg.manual_approval());
    assert_eq!(ui.cfg.certificate_validity_years, 0);
    let cfg = crate::fleet::config::FleetConfig::default();
    assert!(!cfg.controller.manual_approval());
    assert_eq!(cfg.controller.certificate_validity_years, 0);
    assert!(!cfg.agent.trusted);
}

#[test]
fn trusted_agent_with_saved_token_uses_authenticate_after_drop() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    store.add_trusted_for_test("no-reroll", SECRET).unwrap();
    let mut settings = agent_settings(port, "no-reroll", "NoReroll", true);
    settings.trusted = true;
    settings.enrollment_token_blob = Some(crate::vinteo::credentials::protect(&"t".repeat(64)).unwrap());
    let (tx, arx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let ah = agent::start(settings, SECRET.into(), tx, Arc::new(|| {}));
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.enroll_calls(), 0, "доверенный Agent не отправляет EnrollmentRequest");
    ah.simulate_drop();
    assert!(wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.enroll_calls(), 0, "после разрыва используется Authenticate");
    ah.stop();
    h.stop();
}

#[test]
fn operator_device_name_survives_hello_and_reconnect() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let (invite, token) = make_invite(port, false, 1);
    let file = enrollment_file_for(&addr, &invite, &token);
    let secret = "5".repeat(64);
    let settings = configure_enrollment(agent_settings(port, "named", "Original", true), &file, &secret);
    let (ah, arx) = start_agent(settings.clone(), &secret);
    assert!(wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    h.rename("named".into(), "Имя оператора".into()).unwrap();
    assert!(wait_snapshot(&h, 4.0, |s| s.agents.get("named").is_some_and(|r| r.name == "Имя оператора")).is_some());
    ah.stop();
    let mut settings = settings;
    settings.trusted = true;
    let (tx, arx2) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let ah2 = agent::start(settings, secret, tx, Arc::new(|| {}));
    assert!(wait_agent(&arx2, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(wait_snapshot(&h, 4.0, |s| s.agents.get("named").is_some_and(|r| r.name == "Имя оператора")).is_some());
    ah2.stop();
    h.stop();
}

#[test]
fn deleted_agent_registers_again_with_new_secret_and_keeps_id() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 1);
    let file = enrollment_file_for(&addr, &invite, &token);
    let s1 = "1".repeat(64);
    let settings = configure_enrollment(agent_settings(port, "re-del", "ReDel", true), &file, &s1);
    let (ah, arx) = start_agent(settings, &s1);
    assert!(wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.invites()[0].used, 1);
    h.remove("re-del".into()).unwrap();
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Removed, .. })).is_some());
    assert_eq!(store.trusted_count(), 0);
    assert_eq!(store.invites()[0].used, 0);

    // Повторная регистрация по сохранённому приглашению с новым секретом.
    let s2 = "2".repeat(64);
    let settings2 = configure_enrollment(agent_settings(port, "re-del", "ReDel", true), &file, &s2);
    let (ah2, arx2) = start_agent(settings2, &s2);
    assert!(wait_agent(&arx2, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.trusted_count(), 1);
    assert_eq!(store.invites()[0].used, 1);
    assert!(matches!(store.authenticated("re-del", &s1), crate::fleet::trust::AuthCheck::InvalidSecret));
    assert!(matches!(store.authenticated("re-del", &s2), crate::fleet::trust::AuthCheck::Trusted(_)));
    ah.stop();
    ah2.stop();
    h.stop();
}

#[test]
fn old_stage2_fleet_file_connects_to_current_controller() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 2);
    let mut old = enrollment_file_for(&addr, &invite, &token);
    old.format_version = 1;
    old.fleet_protocol_version = 3;
    old.enrollment.expires_at = Some(crate::fleet::enrollment::now_unix() + 3600);
    old.enrollment.require_approval = true; // не должен обходить auto-политику
    let bytes = serde_json::to_vec(&old).unwrap();
    let parsed = crate::fleet::enrollment::parse(&bytes).unwrap();
    assert_eq!(parsed.format_version, 1);
    assert_eq!(parsed.fleet_protocol_version, 3);
    let mut settings = agent_settings(port, "old-file", "Old file", true);
    crate::fleet::enrollment::apply_to_agent_settings(&mut settings, &parsed).unwrap();
    let secret = settings.agent_secret().expect("секрет создан при импорте");
    let (ah, arx) = start_agent(settings, &secret);
    assert!(
        wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some(),
        "Agent с текущим протоколом подключился по файлу этапа 2"
    );
    assert_eq!(store.trusted_count(), 1);
    assert_eq!(store.pending_count(), 0, "старый require_approval не обошёл auto-политику");
    ah.stop();

    let mut future = old;
    future.format_version = 3;
    future.fleet_protocol_version = 5;
    assert!(crate::fleet::enrollment::parse(&serde_json::to_vec(&future).unwrap()).is_err());
    h.stop();
}

#[test]
fn global_manual_policy_overrides_invite_file() {
    let (h, _rx, addr) = start_controller_with(0, false, true);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 1);
    let file = enrollment_file_for(&addr, &invite, &token);
    let secret = "3".repeat(64);
    let settings = configure_enrollment(agent_settings(port, "manual-global", "Manual", true), &file, &secret);
    let (ah, arx) = start_agent(settings, &secret);
    assert!(wait_agent(&arx, 6.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::AwaitingApproval, .. })).is_some());
    assert_eq!(store.trusted_count(), 0);
    assert_eq!(store.pending_count(), 1);
    let pending = store.pending();
    store.approve(&pending[0].request_id, None).unwrap();
    assert!(wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.trusted_count(), 1);
    ah.stop();
    h.stop();
}

#[test]
fn manual_policy_save_error_reverts_gui_and_does_not_update_server() {
    let mut app = crate::commands::flow_tests::test_app();
    app.fleet.controller.cfg.manual_approval = Some(false);
    app.fleet.cfg.controller.manual_approval = Some(false);
    let dir = std::env::temp_dir().join(format!("presentator_policy_save_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let blocker = dir.join("blocked");
    std::fs::write(&blocker, b"not a directory").unwrap();
    app.fleet.cfg_path = Some(blocker.join("fleet_settings.json"));
    let err = app.fleet_apply_manual_policy(true).unwrap_err();
    assert!(err.contains("не сохранена"), "{err}");
    assert_eq!(app.fleet.controller.cfg.manual_approval, Some(false));
    assert_eq!(app.fleet.cfg.controller.manual_approval, Some(false));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn running_controller_policy_changes_without_restart() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 5);
    let file = enrollment_file_for(&addr, &invite, &token);

    let s1 = "a1".repeat(32);
    let (a1, arx1) = start_agent(
        configure_enrollment(agent_settings(port, "policy-a", "A", true), &file, &s1),
        &s1,
    );
    assert!(wait_agent(&arx1, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());

    h.set_manual_approval(true);
    let s2 = "b2".repeat(32);
    let (a2, arx2) = start_agent(
        configure_enrollment(agent_settings(port, "policy-b", "B", true), &file, &s2),
        &s2,
    );
    assert!(wait_agent(&arx2, 6.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::AwaitingApproval, .. })).is_some());
    assert_eq!(store.pending_count(), 1);

    h.set_manual_approval(false);
    let s3 = "c3".repeat(32);
    let (a3, arx3) = start_agent(
        configure_enrollment(agent_settings(port, "policy-c", "C", true), &file, &s3),
        &s3,
    );
    assert!(wait_agent(&arx3, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.pending_count(), 1, "старый pending не подтверждён автоматически");
    assert!(matches!(store.authenticated("policy-a", &s1), crate::fleet::trust::AuthCheck::Trusted(_)), "политика не отключила доверенного агента");

    let pending = store.pending();
    store.approve(&pending[0].request_id, None).unwrap();
    assert!(wait_agent(&arx2, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.trusted_count(), 3);
    a1.stop();
    a2.stop();
    a3.stop();
    h.stop();
}

#[test]
fn auto_policy_ignores_invite_require_approval_flag() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, true, 1);
    let file = enrollment_file_for(&addr, &invite, &token);
    let secret = "4".repeat(64);
    let settings = configure_enrollment(agent_settings(port, "auto-global", "Auto", true), &file, &secret);
    let (ah, arx) = start_agent(settings, &secret);
    assert!(wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.trusted_count(), 1);
    assert_eq!(store.pending_count(), 0);
    ah.stop();
    h.stop();
}

#[test]
fn hundred_agents_enroll_sequentially_and_limit_frees_on_delete() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 100);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    for i in 0..100u32 {
        let secret = format!("{:064x}", i + 1);
        rt.block_on(raw_enroll(&addr, &format!("load-{i}"), &token, &secret))
            .unwrap_or_else(|e| panic!("агент {i}: {e}"));
    }
    assert_eq!(store.trusted_count(), 100);
    assert_eq!(store.invites()[0].used, 100);
    let over = rt.block_on(raw_enroll(&addr, "load-101", &token, &format!("{:064x}", 101)));
    assert!(over.is_err(), "101-й агент должен получить отказ");
    assert_eq!(store.trusted_count(), 100);
    store.delete_device("load-0").unwrap();
    assert_eq!(store.invites()[0].used, 99);
    rt.block_on(raw_enroll(&addr, "load-101", &token, &format!("{:064x}", 101))).unwrap();
    assert_eq!(store.trusted_count(), 100);
    assert_eq!(store.invites()[0].used, 100);
    assert_eq!(invite.max_registrations, 100);
    h.stop();
}

#[test]
fn identity_backup_survives_failed_recovery_then_restores_originals() {
    let dir = std::env::temp_dir().join(format!("presentator_identity_backup_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let identity_path = dir.join("fleet_identity.json");
    let trust_path = dir.join("fleet_trust.json");
    std::fs::write(&identity_path, b"damaged identity").unwrap();
    std::fs::write(&trust_path, b"old trust registry").unwrap();
    assert!(crate::fleet::backup_file(&identity_path).unwrap());
    assert!(crate::fleet::backup_file(&trust_path).unwrap());
    // Разрушительная часть: новая идентичность записана, новый реестр не создан.
    std::fs::write(&identity_path, b"new identity").unwrap();
    std::fs::remove_file(&trust_path).unwrap();
    let blocker = dir.join("blocked");
    std::fs::write(&blocker, b"not a directory").unwrap();
    assert!(SecurityStore::create_empty(&blocker.join("fleet_trust.json"), "controller-1").is_err());
    // Откат возвращает повреждённый оригинал и прежний реестр.
    crate::fleet::restore_file(&identity_path).unwrap();
    crate::fleet::restore_file(&trust_path).unwrap();
    assert_eq!(std::fs::read(&identity_path).unwrap(), b"damaged identity");
    assert_eq!(std::fs::read(&trust_path).unwrap(), b"old trust registry");
    assert!(crate::fleet::backup_path(&identity_path).exists(), "резервная копия остаётся");
    assert!(crate::fleet::backup_path(&trust_path).exists(), "резервная копия остаётся");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn successful_recovery_publishes_consistent_identity_and_empty_trust() {
    let dir = std::env::temp_dir().join(format!("presentator_identity_recover_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let identity_path = dir.join("fleet_identity.json");
    let trust_path = dir.join("fleet_trust.json");
    let identity = crate::fleet::tls::generate("Recovered Controller", 0).unwrap();
    crate::fleet::tls::save(&identity_path, &identity).unwrap();
    SecurityStore::create_empty(&trust_path, &identity.info.controller_id).unwrap();
    let loaded_identity = crate::fleet::tls::load(&identity_path).unwrap();
    assert_eq!(loaded_identity.info.controller_id, identity.info.controller_id);
    assert_eq!(loaded_identity.info.fingerprint, identity.info.fingerprint);
    let store = SecurityStore::load(&trust_path, &identity.info.controller_id).unwrap();
    assert_eq!(store.trusted_count(), 0);
    assert!(store.pending().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn revoked_invite_does_not_disconnect_trusted_agent_or_allow_new_enrollment() {
    let (h, rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    let (invite, token) = make_invite(port, false, 2);
    let file = enrollment_file_for(&addr, &invite, &token);
    let secret = "bc".repeat(32);
    let mut settings = configure_enrollment(agent_settings(port, "revoked-live", "Live", true), &file, &secret);
    let (a1, arx1) = start_agent(settings.clone(), &secret);
    assert!(wait_agent(&arx1, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());

    store.revoke_invite(&invite.id).unwrap();
    assert!(store.invites().is_empty());
    // Активное подключение не прерывается.
    h.send_command(vec!["revoked-live".into()], FleetCommand::Ping).unwrap();
    assert!(wait_controller(&rx, 5.0, |e| matches!(
        e,
        FleetEvent::CommandResult { agent_id, outcome: CommandOutcome::Ok, .. } if agent_id == "revoked-live"
    ))
    .is_some());
    a1.stop();
    assert!(wait_controller(&rx, 6.0, |e| matches!(e, FleetEvent::AgentOffline { agent_id, .. } if agent_id == "revoked-live")).is_some());

    // Доверенный Agent переподключается индивидуальным секретом без приглашения.
    settings.trusted = true;
    let (a2, arx2) = start_agent(settings, &secret);
    assert!(wait_agent(&arx2, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.trusted_count(), 1);
    assert!(matches!(store.authenticated("revoked-live", &secret), crate::fleet::trust::AuthCheck::Trusted(_)));

    // Старый файл/токен больше не создаёт новую регистрацию.
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    assert!(rt.block_on(raw_enroll(&addr, "late-device", &token, &"cd".repeat(32))).is_err());
    assert_eq!(store.trusted_count(), 1);
    a2.stop();
    h.stop();
}

#[test]
fn legacy_classic_config_migrates_to_controller_without_losing_settings() {
    let cfg: crate::Config = serde_json::from_str(
        r#"{"app_mode":"classic","ip":"10.0.0.5","port":"16001","reserve":"10.0.0.6:14999","mirror":false,"audio_volume":42,"background":"bg.png","dark":true}"#,
    )
    .unwrap();
    assert_eq!(AppMode::parse(&cfg.app_mode).unwrap(), AppMode::Controller);
    assert_eq!(cfg.ip, "10.0.0.5");
    assert_eq!(cfg.port, "16001");
    assert_eq!(cfg.reserve, "10.0.0.6:14999");
    assert!(!cfg.mirror);
    assert_eq!(cfg.audio_volume, 42);
    assert_eq!(cfg.background, "bg.png");
    assert!(cfg.dark);

    // Отсутствующая настройка и пустое значение означают Controller.
    let missing: crate::Config = serde_json::from_str("{}").unwrap();
    assert_eq!(missing.app_mode, "controller");
    assert!(!missing.dark);
    for dark in [false, true] {
        let config = crate::Config { dark, ..Default::default() };
        let saved = serde_json::to_string(&config).unwrap();
        assert_eq!(serde_json::from_str::<crate::Config>(&saved).unwrap().dark, dark);
    }
    assert_eq!(AppMode::parse("").unwrap(), AppMode::Controller);
    assert_eq!(AppMode::parse("classic").unwrap(), AppMode::Controller);
    assert_eq!(AppMode::parse("controller").unwrap(), AppMode::Controller);
    assert_eq!(AppMode::parse("agent").unwrap(), AppMode::Agent);
    assert!(AppMode::parse("unknown").is_err());

    // Controller — основной интерфейс, но Fleet-сервер не стартует автоматически.
    let a = crate::commands::flow_tests::test_app();
    assert!(a.mode == AppMode::Controller);
    assert_eq!(a.ui.tab, crate::Tab::List, "открывается привычный список презентаций");
    assert!(a.fleet.controller.handle.is_none(), "Fleet запускается только вручную");
}

#[test]
fn stopping_fleet_keeps_classic_subsystems_untouched() {
    let mut a = crate::commands::flow_tests::test_app();
    a.net.connected = true;
    a.net.server_online = true;
    a.cfg.port = "14999".into();
    a.cfg.ip = "10.0.0.7".into();
    a.session.items.push(crate::Item {
        id: 77,
        name: "Классическая презентация.pdf".into(),
        kind: "PDF".into(),
        src: std::path::PathBuf::from("not_created_77.pdf"),
        pdf: None,
        pages: 3,
        status: crate::Status::Ready,
        slides: None,
        repeat: false,
        linked: Vec::new(),
    });
    let items_before = a.session.items.len();
    let port_before = a.cfg.port.clone();
    let ip_before = a.cfg.ip.clone();

    a.fleet_controller_stop();

    assert!(a.net.connected, "остановка Fleet не рвёт классический клиент");
    assert!(a.net.server_online, "остановка Fleet не останавливает классический сервер");
    assert_eq!(a.cfg.port, port_before);
    assert_eq!(a.cfg.ip, ip_before);
    assert_eq!(a.session.items.len(), items_before);
}

#[test]
fn cancelled_during_finish_waits_for_ack_then_transfers_next_file() {
    use crate::fleet::transfer::{hex, Cache};
    use sha2::{Digest, Sha256};

    agent::test_reset_finish_delay();
    let root = std::env::temp_dir().join(format!("presentator_finish_cancel_{}", crate::net::unique_prefix()));
    std::fs::create_dir_all(&root).unwrap();
    let a = root.join("finish_delay_source.pptx");
    let b = root.join("next.pdf");
    let a_data: Vec<u8> = (0..30_000).map(|i| (i % 199) as u8).collect();
    let b_data = b"next file payload".to_vec();
    std::fs::write(&a, &a_data).unwrap();
    std::fs::write(&b, &b_data).unwrap();
    let cache = Arc::new(Mutex::new(Cache::open(&root.join("cache")).unwrap()));
    let sync = sync::Handle::start(Arc::new(|| {}));
    let (controller, _events, addr, _security) = start_controller_sync(0, Some(sync.sender()));
    let port = addr_port(&addr);
    sync.set_materials(vec![sync::MaterialSource {
        key: "i:1".into(),
        name: "__finish_delay__.pptx".into(),
        path: a,
    }]);
    let cfg = agent_settings(port, "finish-cancel-agent", "Finish Cancel Agent", false);
    let (agent, _rx) = start_agent_cached(cfg, SECRET, cache.clone());
    let end = Instant::now() + Duration::from_secs(10);
    while !agent::test_finish_delay_started() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(agent::test_finish_delay_started(), "Finish не начался");

    // Отменяем A во время sync_all/проверки и сразу ставим B.
    sync.set_materials(vec![sync::MaterialSource {
        key: "i:2".into(),
        name: "next.pdf".into(),
        path: b,
    }]);
    let early = Instant::now() + Duration::from_millis(400);
    while Instant::now() < early {
        let snap = sync.snapshot();
        assert!(
            snap.files.get("i:2").is_none_or(|f| f.ready == 0),
            "B не должен начаться до подтверждения освобождения Agent"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let snap = wait_sync(&sync, 15.0, |s| s.files.get("i:2").is_some_and(|f| f.ready == 1 && !f.active))
        .expect("B не передан после отмены Finish");
    assert_eq!(snap.errors, 0);
    let b_sha = hex(&Sha256::digest(&b_data));
    {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        assert!(c.is_ready(&b_sha, b_data.len() as u64));
    }

    agent.stop();
    controller.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !controller.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    if let Some(done) = sync.stop_async() {
        let _ = done.recv_timeout(Duration::from_secs(5));
    }
    agent::test_reset_finish_delay();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cancelled_during_verify_allows_next_file_and_keeps_valid_cache() {
    use crate::fleet::transfer::{hex, Cache};
    use sha2::{Digest, Sha256};

    let root = std::env::temp_dir().join(format!("presentator_verify_cancel_{}", crate::net::unique_prefix()));
    std::fs::create_dir_all(&root).unwrap();
    let a = root.join("cached.pptx");
    let b = root.join("next.pdf");
    let a_data = b"cached valid payload".to_vec();
    let b_data = b"next payload".to_vec();
    std::fs::write(&a, &a_data).unwrap();
    std::fs::write(&b, &b_data).unwrap();
    let a_sha = hex(&Sha256::digest(&a_data));
    let cache = Arc::new(Mutex::new(Cache::open(&root.join("cache")).unwrap()));
    {
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut inc = c.begin(1, &a_sha, a_data.len() as u64, "cached.pptx").unwrap();
        inc.append(0, &a_data).unwrap();
        inc.verify().unwrap().publish(&mut c).unwrap();
    }
    agent::test_set_verify_delay(Some(a_sha.clone()));
    let sync = sync::Handle::start(Arc::new(|| {}));
    let (controller, _events, addr, _security) = start_controller_sync(0, Some(sync.sender()));
    let port = addr_port(&addr);
    sync.set_materials(vec![
        sync::MaterialSource { key: "i:1".into(), name: "cached.pptx".into(), path: a },
        sync::MaterialSource { key: "i:2".into(), name: "next.pdf".into(), path: b },
    ]);
    let cfg = agent_settings(port, "verify-cancel-agent", "Verify Cancel Agent", false);
    let (agent, _rx) = start_agent_cached(cfg, SECRET, cache.clone());
    let end = Instant::now() + Duration::from_secs(10);
    while !agent::test_verify_delay_started() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(agent::test_verify_delay_started(), "Verify не начался");

    // Убираем A во время проверки кэша; B должен передаться без ожидания 1,5 с.
    sync.set_materials(vec![sync::MaterialSource {
        key: "i:2".into(),
        name: "next.pdf".into(),
        path: root.join("next.pdf"),
    }]);
    let snap = wait_sync(&sync, 10.0, |s| s.files.get("i:2").is_some_and(|f| f.ready == 1 && !f.active))
        .expect("B не передан после отмены Verify");
    assert_eq!(snap.errors, 0);
    {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        assert!(c.is_ready(&a_sha, a_data.len() as u64), "валидный объект A не удалён");
    }
    agent::test_set_verify_delay(None);
    agent.stop();
    controller.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !controller.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    if let Some(done) = sync.stop_async() {
        let _ = done.recv_timeout(Duration::from_secs(5));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn offline_pack_import_is_reused_by_network_without_content_transfer() {
    use crate::fleet::offline;
    use crate::fleet::transfer::Cache;
    use sha2::{Digest, Sha256};

    let root = std::env::temp_dir().join(format!(
        "presentator_offline_e2e_{}",
        crate::net::unique_prefix()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let deck = root.join("deck.pptx");
    let pdf = root.join("handout.pdf");
    let deck_data = b"offline deck payload";
    let pdf_data = b"offline pdf payload";
    std::fs::write(&deck, deck_data).unwrap();
    std::fs::write(&pdf, pdf_data).unwrap();
    let pack = root.join("event.presentatorpack");
    let cancel = std::sync::atomic::AtomicBool::new(false);
    offline::export_pack(
        &pack,
        &offline::ExportRequest {
            materials: vec![
                offline::ExportMaterial { name: "deck.pptx".into(), path: deck.clone() },
                offline::ExportMaterial { name: "handout.pdf".into(), path: pdf.clone() },
            ],
            raster: Vec::new(),
            warnings: Vec::new(),
        },
        &cancel,
        &mut |_| {},
    )
    .expect("export pack");
    let cache = Arc::new(Mutex::new(Cache::open(&root.join("cache")).unwrap()));
    let imported = offline::import_paths(&cache, &[pack], &cancel, &mut |_| {});
    assert_eq!(imported.added, 2, "errors: {:?}", imported.errors);
    assert_eq!(imported.failed, 0);
    let deck_sha = crate::fleet::transfer::hex(&Sha256::digest(deck_data));
    let pdf_sha = crate::fleet::transfer::hex(&Sha256::digest(pdf_data));
    let (deck_before, pdf_before) = {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        (
            std::fs::metadata(cache.object_path(&deck_sha, "pptx")).unwrap().modified().unwrap(),
            std::fs::metadata(cache.object_path(&pdf_sha, "pdf")).unwrap().modified().unwrap(),
        )
    };

    let sync = sync::Handle::start(Arc::new(|| {}));
    let (controller, _events, addr, _security) = start_controller_sync(0, Some(sync.sender()));
    let port = addr_port(&addr);
    sync.set_materials(vec![
        sync::MaterialSource { key: "i:1".into(), name: "deck.pptx".into(), path: deck },
        sync::MaterialSource { key: "i:2".into(), name: "handout.pdf".into(), path: pdf },
    ]);
    let cfg = agent_settings(port, "offline-e2e-agent", "Offline E2E Agent", false);
    let (agent, _rx) = start_agent_cached(cfg, SECRET, cache.clone());
    let snap = wait_sync(&sync, 15.0, |s| {
        ["i:1", "i:2"].iter().all(|key| {
            s.files
                .get(*key)
                .is_some_and(|file| file.ready == 1 && !file.active)
        }) && s.active_transfers == 0
    })
    .expect("Controller не подтвердил Cached после офлайн-импорта");
    assert_eq!(snap.errors, 0);
    {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(cache.stats(), (2, (deck_data.len() + pdf_data.len()) as u64));
        let deck_after = std::fs::metadata(cache.object_path(&deck_sha, "pptx")).unwrap().modified().unwrap();
        let pdf_after = std::fs::metadata(cache.object_path(&pdf_sha, "pdf")).unwrap().modified().unwrap();
        assert_eq!(deck_before, deck_after, "PPTX не передавался повторно");
        assert_eq!(pdf_before, pdf_after, "PDF не передавался повторно");
    }
    let incoming = std::fs::read_dir(root.join("cache").join("incoming"))
        .unwrap()
        .flatten()
        .count();
    assert_eq!(incoming, 0, "после Cached не осталось незавершённых передач");

    agent.stop();
    controller.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !controller.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    if let Some(done) = sync.stop_async() {
        let _ = done.recv_timeout(Duration::from_secs(5));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn interrupted_transfer_resumes_from_confirmed_offset() {
    use crate::fleet::transfer::{hex, Cache, CHUNK_BYTES};
    use sha2::{Digest, Sha256};

    let root = std::env::temp_dir().join(format!(
        "presentator_resume_e2e_{}",
        crate::net::unique_prefix()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("deck.pptx");
    let data: Vec<u8> = (0..(CHUNK_BYTES * 100))
        .map(|index| (index % 251) as u8)
        .collect();
    std::fs::write(&source, &data).unwrap();
    let sha = hex(&Sha256::digest(&data));
    let cache = Arc::new(Mutex::new(Cache::open(&root.join("cache")).unwrap()));
    let sync = sync::Handle::start(Arc::new(|| {}));
    let (controller, _events, addr, _security) = start_controller_sync(0, Some(sync.sender()));
    let port = addr_port(&addr);
    sync.set_materials(vec![sync::MaterialSource {
        key: "i:1".into(),
        name: "deck.pptx".into(),
        path: source,
    }]);
    sync::test_set_send_delay(5);
    let cfg = agent_settings(port, "resume-agent", "Resume Agent", false);
    let (agent, _rx) = start_agent_cached(cfg.clone(), SECRET, cache.clone());
    let stop_at = Instant::now() + Duration::from_secs(10);
    loop {
        let percent = sync
            .snapshot()
            .files
            .get("i:1")
            .map_or(0, |file| file.percent);
        if percent >= 20 || Instant::now() >= stop_at {
            assert!(percent >= 20, "передача не началась");
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    agent.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !agent.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    sync::test_set_send_delay(0);
    let saved = {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        c.partial_offset(&sha, data.len() as u64)
            .expect("сохранённое смещение докачки")
    };
    assert!(saved > 0 && saved < data.len() as u64);
    let (agent2, _rx2) = start_agent_cached(cfg, SECRET, cache.clone());
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut seen_resume = false;
    loop {
        let snap = sync.snapshot();
        if let Some(file) = snap.files.get("i:1") {
            if file.resumed_from == saved {
                seen_resume = true;
            }
            if file.ready == 1 && !file.active {
                break;
            }
        }
        assert!(Instant::now() < deadline, "докачка не завершилась: {:?}", sync.snapshot());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(seen_resume, "Controller начал отправку не с сохранённого смещения");
    let object = {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        c.object_path(&sha, "pptx")
    };
    assert_eq!(std::fs::read(object).unwrap(), data);
    let retransmitted = data.len() as u64 - saved;
    assert!(retransmitted < data.len() as u64, "повторно передана только хвостовая часть");
    println!(
        "RESUME_BYTES total={} saved={} retransmitted={}",
        data.len(),
        saved,
        retransmitted
    );
    agent2.stop();
    controller.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !controller.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    if let Some(done) = sync.stop_async() {
        let _ = done.recv_timeout(Duration::from_secs(5));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn agent_cache_verifies_sha_and_repairs_corruption_after_reconnect() {
    use crate::fleet::transfer::{hex, Cache};
    use sha2::{Digest, Sha256};
    use std::io::Write as _;

    let root = std::env::temp_dir().join(format!("presentator_cache_verify_e2e_{}", crate::net::unique_prefix()));
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("deck.pptx");
    let data: Vec<u8> = (0..20_000).map(|i| (i % 233) as u8).collect();
    std::fs::write(&source, &data).unwrap();
    let sha = hex(&Sha256::digest(&data));
    let cache = Arc::new(Mutex::new(Cache::open(&root.join("cache")).unwrap()));
    let sync = sync::Handle::start(Arc::new(|| {}));
    let (controller, _events, addr, _security) = start_controller_sync(0, Some(sync.sender()));
    let port = addr_port(&addr);
    sync.set_materials(vec![sync::MaterialSource {
        key: "i:1".into(),
        name: "deck.pptx".into(),
        path: source.clone(),
    }]);
    let cfg = agent_settings(port, "verify-agent", "Verify Agent", false);
    let (agent, _rx) = start_agent_cached(cfg.clone(), SECRET, cache.clone());
    wait_sync(&sync, 15.0, |s| s.files.get("i:1").is_some_and(|f| f.ready == 1 && !f.active))
        .expect("первичная передача");

    let object = {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        c.object_path(&sha, "pptx")
    };
    let first_mtime = std::fs::metadata(&object).unwrap().modified().unwrap();

    // Повторное подключение: Cached только после фактической проверки SHA-256.
    agent.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !agent.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    let (agent2, _rx2) = start_agent_cached(cfg.clone(), SECRET, cache.clone());
    wait_sync(&sync, 15.0, |s| s.files.get("i:1").is_some_and(|f| f.ready == 1 && !f.active))
        .expect("Cached после переподключения");
    assert_eq!(std::fs::metadata(&object).unwrap().modified().unwrap(), first_mtime, "валидный объект не перезаписан");

    // Порча с сохранением размера и mtime; новый Agent должен не поверить индексу.
    let original_mtime = std::fs::metadata(&object).unwrap().modified().unwrap();
    let mut broken: Vec<u8> = data.clone();
    broken[0] ^= 0xff;
    let mut f = std::fs::OpenOptions::new().write(true).open(&object).unwrap();
    f.write_all(&broken).unwrap();
    f.set_modified(original_mtime).unwrap();
    drop(f);
    agent2.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !agent2.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    let (agent3, _rx3) = start_agent_cached(cfg, SECRET, cache.clone());
    wait_sync(&sync, 15.0, |s| {
        s.files.get("i:1").is_some_and(|f| f.ready == 1 && !f.active) && s.errors == 0
    })
    .expect("повреждённый кэш не восстановлен");
    assert_eq!(std::fs::read(&object).unwrap(), data, "повреждённый объект заменён источником");

    agent3.stop();
    controller.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !controller.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    if let Some(done) = sync.stop_async() {
        let _ = done.recv_timeout(Duration::from_secs(5));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn automatic_file_sync_delivers_verified_materials_to_agent_cache() {
    use crate::fleet::transfer::{hex, Cache};
    use sha2::{Digest, Sha256};

    let root = std::env::temp_dir().join(format!("presentator_sync_e2e_{}", crate::net::unique_prefix()));
    std::fs::create_dir_all(&root).unwrap();
    let deck = root.join("Доклад.pptx");
    let deck_data: Vec<u8> = (0..(crate::fleet::transfer::CHUNK_BYTES * 3 + 17)).map(|i| (i % 239) as u8).collect();
    std::fs::write(&deck, &deck_data).unwrap();
    let pdf = root.join("Плакат.pdf");
    let pdf_data: Vec<u8> = (0..70_000).map(|i| (i % 241) as u8).collect();
    std::fs::write(&pdf, &pdf_data).unwrap();

    let cache = Arc::new(Mutex::new(Cache::open(&root.join("cache")).unwrap()));
    let sync = sync::Handle::start(Arc::new(|| {}));
    let (controller, _events, addr, _security) = start_controller_sync(0, Some(sync.sender()));
    let port = addr_port(&addr);
    sync.set_materials(vec![sync::MaterialSource {
        key: "i:1".into(),
        name: "Доклад.pptx".into(),
        path: deck.clone(),
    }]);
    let agent_cfg = agent_settings(port, "file-agent", "File Agent", false);
    let (agent, _agent_events) = start_agent_cached(agent_cfg, SECRET, cache.clone());

    let snap = wait_sync(&sync, 15.0, |s| {
        s.files.get("i:1").is_some_and(|f| f.ready == 1 && !f.active)
    })
    .expect("первый материал не синхронизирован");
    assert_eq!(snap.capable_agents, 1);

    let deck_sha = hex(&Sha256::digest(&deck_data));
    {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        assert!(c.is_ready(&deck_sha, deck_data.len() as u64));
        let path = c.object_path(&deck_sha, "pptx");
        assert_eq!(std::fs::read(&path).unwrap(), deck_data, "содержимое кэша совпадает с источником");
    }
    let resolved = agent.resolve_material(crate::fleet::protocol::FileMeta {
        sha256: deck_sha.clone(),
        size: deck_data.len() as u64,
        name: "Доклад.ppsx".into(),
    });
    let resolved = resolved.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(resolved.extension().unwrap(), "ppsx");
    assert_eq!(std::fs::read(resolved).unwrap(), deck_data);

    // Второй материал добавляется в тот же список — передача начинается сама.
    sync.set_materials(vec![
        sync::MaterialSource { key: "i:1".into(), name: "Доклад.pptx".into(), path: deck },
        sync::MaterialSource { key: "i:2".into(), name: "Плакат.pdf".into(), path: pdf },
    ]);
    let snap = wait_sync(&sync, 15.0, |s| {
        s.files.get("i:1").is_some_and(|f| f.ready == 1)
            && s.files.get("i:2").is_some_and(|f| f.ready == 1 && !f.active)
    })
    .expect("второй материал не синхронизирован");
    assert_eq!(snap.files.get("i:2").unwrap().ready, 1);
    let pdf_sha = hex(&Sha256::digest(&pdf_data));
    {
        let c = cache.lock().unwrap_or_else(|e| e.into_inner());
        assert!(c.is_ready(&pdf_sha, pdf_data.len() as u64));
        assert_eq!(std::fs::read(c.object_path(&pdf_sha, "pdf")).unwrap(), pdf_data);
        assert_eq!(c.stats().0, 2);
    }

    agent.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !agent.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    controller.stop();
    let end = Instant::now() + Duration::from_secs(5);
    while !controller.finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(25));
    }
    if let Some(done) = sync.stop_async() {
        let _ = done.recv_timeout(Duration::from_secs(5));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn resolve_material_rejects_substituted_pinned_pdf_alias() {
    use crate::fleet::protocol::FileMeta;
    use crate::fleet::transfer::{hex, Cache};
    use sha2::{Digest, Sha256};

    let root = std::env::temp_dir().join(format!("presentator_pdf_alias_substitute_{}", crate::net::unique_prefix()));
    let cache = Arc::new(Mutex::new(Cache::open(&root).unwrap()));
    let data = b"verified pdf bytes";
    let sha = hex(&Sha256::digest(data));
    {
        let mut c = cache.lock().unwrap();
        let incoming = c.begin(1, &sha, data.len() as u64, "deck.pptx").unwrap();
        let mut incoming = incoming;
        incoming.append(0, data).unwrap();
        incoming.verify().unwrap().publish(&mut c).unwrap();
        c.pin(&sha);
        let alias = c.object_path(&sha, "pdf");
        std::fs::write(alias, b"forged pdf bytes!!").unwrap();
    }
    assert_eq!(data.len(), b"forged pdf bytes!!".len());
    let (agent, _events) = start_agent_cached(agent_settings(1, "pdf-alias-agent", "PDF Alias Agent", false), SECRET, cache.clone());
    let file = FileMeta { sha256: sha.clone(), size: data.len() as u64, name: "document.pdf".into() };
    let rejected = agent.resolve_material(file.clone()).recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(rejected.is_err(), "подменённый pinned PDF alias нельзя открывать по имени");
    cache.lock().unwrap().unpin(&sha);
    let resolved = agent.resolve_material(file).recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(std::fs::read(resolved).unwrap(), data);
    agent.stop();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !agent.finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = std::fs::remove_dir_all(root);
}

#[path = "presentation_tests.rs"]
mod presentation_tests;


#[test]
fn resolve_material_rejects_substituted_pinned_alias() {
    use crate::fleet::protocol::FileMeta;
    use crate::fleet::transfer::{hex, Cache};
    use sha2::{Digest, Sha256};

    let root = std::env::temp_dir().join(format!("presentator_alias_substitute_{}", crate::net::unique_prefix()));
    let cache = Arc::new(Mutex::new(Cache::open(&root).unwrap()));
    let data = b"verified presentation bytes";
    let sha = hex(&Sha256::digest(data));
    {
        let mut c = cache.lock().unwrap();
        let incoming = c.begin(1, &sha, data.len() as u64, "deck.pptx").unwrap();
        let mut incoming = incoming;
        incoming.append(0, data).unwrap();
        incoming.verify().unwrap().publish(&mut c).unwrap();
        c.pin(&sha);
        let alias = c.object_path(&sha, "ppsx");
        std::fs::write(alias, b"forged! presentation bytes!").unwrap();
    }
    assert_eq!(data.len(), b"forged! presentation bytes!".len());
    let (agent, _events) = start_agent_cached(agent_settings(1, "alias-agent", "Alias Agent", false), SECRET, cache.clone());
    let file = FileMeta { sha256: sha.clone(), size: data.len() as u64, name: "deck.ppsx".into() };
    let rejected = agent.resolve_material(file.clone()).recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(rejected.is_err(), "подменённый pinned alias нельзя открывать по имени");
    cache.lock().unwrap().unpin(&sha);
    let resolved = agent.resolve_material(file).recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    assert_eq!(std::fs::read(resolved).unwrap(), data);
    agent.stop();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !agent.finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    let _ = std::fs::remove_dir_all(root);
}


#[cfg(test)]
fn wait_raster_native_event(
    rx: &Receiver<(u64, crate::ppt::PptEvent)>,
    generation: u64,
) -> crate::ppt::PptEvent {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "тайм-аут PowerPoint Raster smoke");
        let (actual, event) = rx.recv_timeout(left).unwrap();
        if actual == generation {
            return event;
        }
    }
}

#[cfg(test)]
fn drive_raster_native_actions(
    engine: &mut crate::preview::PreviewEngine,
    host: &crate::ppt::Host,
    rx: &Receiver<(u64, crate::ppt::PptEvent)>,
    ctx: &eframe::egui::Context,
    png_exports: &mut usize,
) {
    use crate::ppt::PptEvent;
    use crate::preview::PreviewAction;
    for action in engine.tick() {
        match action {
            PreviewAction::Open { generation, request_id, path, sha256 } => {
                host.preview_open(generation, request_id, &path, &sha256).unwrap();
                match wait_raster_native_event(rx, generation) {
                    PptEvent::PreviewOpened { request_id: actual, result } => {
                        assert_eq!(actual, request_id);
                        engine.on_open(generation, actual, result);
                    }
                    _other => panic!("ожидался PreviewOpened"),
                }
            }
            PreviewAction::Export {
                generation,
                request_id,
                slide,
                width,
                height,
                format,
                path,
            } => {
                if format == crate::preview::PreviewImageFormat::Png {
                    *png_exports += 1;
                }
                host.preview_export(
                    generation,
                    request_id,
                    slide as usize,
                    width,
                    height,
                    format,
                    &path,
                ).unwrap();
                match wait_raster_native_event(rx, generation) {
                    PptEvent::PreviewExported { request_id: actual, result, .. } => {
                        assert_eq!(actual, request_id);
                        engine.on_export(generation, actual, result);
                    }
                    _other => panic!("ожидался PreviewExported"),
                }
            }
            PreviewAction::VerifyRaster {
                generation,
                request_id,
                key,
                path,
                expected_size,
                total_slides,
            } => {
                let result = crate::preview::verify_raster_image(
                    &key,
                    &path,
                    expected_size,
                    total_slides,
                    &std::sync::atomic::AtomicBool::new(false),
                );
                engine.on_raster_verified(generation, request_id, &key, result);
            }
            PreviewAction::Decode { generation, request_id, key, path } => {
                let result = image::open(&path)
                    .map_err(|error| error.to_string())
                    .map(|image| {
                        let rgba = image.to_rgba8();
                        eframe::egui::ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_raw(),
                        )
                    });
                engine.on_decode(generation, request_id, ctx, &key, result);
            }
            PreviewAction::Close { generation, request_id } => {
                host.preview_close(generation, request_id).unwrap();
                match wait_raster_native_event(rx, generation) {
                    PptEvent::PreviewClosed { request_id: actual, result } => {
                        assert_eq!(actual, request_id);
                        engine.on_close(generation, actual, result);
                    }
                    _other => panic!("ожидался PreviewClosed"),
                }
            }
        }
    }
}

#[test]
#[ignore = "real Windows video + two loopback Agents; PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage642_video_fleet_smoke() {
    use crate::fleet::protocol::{FileMeta, VideoControl, VideoPhase};
    use crate::fleet::transfer::{sha256_file_cancellable, Cache};
    use std::sync::atomic::AtomicBool;

    assert_eq!(
        std::env::var("PRESENTATOR_STAGE12_NATIVE").ok().as_deref(),
        Some("I_UNDERSTAND")
    );
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/3.0/video_10s.mp4");
    assert!(fixture.is_file());
    let root = std::env::temp_dir().join(format!("presentator_stage642_{}", crate::net::unique_prefix()));
    std::fs::create_dir_all(&root).unwrap();
    let source_sha = sha256_file_cancellable(&fixture, &AtomicBool::new(false)).unwrap();
    let source_size = std::fs::metadata(&fixture).unwrap().len();
    let sync = sync::Handle::start(Arc::new(|| {}));
    let (controller, _events, addr, _security) = start_controller_sync(0, Some(sync.sender()));
    let port = addr_port(&addr);
    sync.set_materials(vec![sync::MaterialSource {
        key: "i:1".into(),
        name: "video_10s.mp4".into(),
        path: fixture.clone(),
    }]);
    let cache_a = Arc::new(Mutex::new(Cache::open(&root.join("cache-a")).unwrap()));
    let cache_b = Arc::new(Mutex::new(Cache::open(&root.join("cache-b")).unwrap()));
    let (agent_a, _events_a) = start_agent_cached(agent_settings(port, "video-a", "Video A", false), SECRET, cache_a.clone());
    let (agent_b, _events_b) = start_agent_cached(agent_settings(port, "video-b", "Video B", false), SECRET, cache_b.clone());
    wait_sync(&sync, 20.0, |snapshot| {
        ["video-a", "video-b"].iter().all(|id| {
            snapshot.materials.get("i:1").is_some_and(|material| {
                material.agents.get(*id).is_some_and(|agent| agent.ready)
            })
        })
    }).expect("video transferred to both Agents");

    let id_a = "video-a".to_string();
    let id_b = "video-b".to_string();
    let session_a = agent_a.current_session();
    let session_b = agent_b.current_session();
    assert!(session_a != 0 && session_b != 0);
    let mut show_a = crate::agent_show::AgentShow::new(0, Some(cache_a));
    let mut show_b = crate::agent_show::AgentShow::new(0, Some(cache_b));
    let next_video_id = || {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(900_000);
        NEXT.fetch_add(1, Ordering::SeqCst)
    };
    let file = FileMeta {
        sha256: source_sha,
        size: source_size,
        name: "video_10s.mp4".into()
    };
    let show_id = next_video_id();
    controller.open_presentation(
        vec![(id_a.clone(), session_a), (id_b.clone(), session_b)],
        next_video_id(),
        show_id,
        file
    ).unwrap();

    let pump = |shows: &mut [&mut crate::agent_show::AgentShow],
                agents: &[&crate::fleet::AgentHandle]| {
        for index in 0..shows.len() {
            for (session, command) in agents[index].drain_presentation_commands() {
                shows[index].handle(session, command, agents[index]);
            }
            shows[index].poll_video_test();
            if shows[index].take_dirty() {
                agents[index].publish_presentation(shows[index].status().clone());
            }
            for released in shows[index].take_released() {
                agents[index].publish_presentation_release(released);
            }
        }
    };
    let mut shows = [&mut show_a, &mut show_b];
    let agents = [&agent_a, &agent_b];
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        pump(&mut shows, &agents);
        let snapshot = controller.snapshot();
        let ready = [&id_a, &id_b].iter().all(|id| {
            snapshot.presentations.get(*id).is_some_and(|status| {
                status.phase == crate::fleet::protocol::PresentationPhase::Shown
                    && status.video.as_ref().is_some_and(|video| video.state == VideoPhase::Ready)
            })
        });
        if ready { break; }
        assert!(Instant::now() < deadline, "video did not become Ready");
        std::thread::sleep(Duration::from_millis(25));
    }

    let command = |control: VideoControl, targets: Vec<(String, u64)>| {
        controller.video_control(targets, next_video_id(), show_id, control).unwrap();
    };
    command(VideoControl::Start, vec![(id_a.clone(), session_a), (id_b.clone(), session_b)]);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        pump(&mut shows, &agents);
        let snapshot = controller.snapshot();
        let playing = [&id_a, &id_b].iter().all(|id| {
            snapshot.presentations.get(*id).is_some_and(|status| {
                status.video.as_ref().is_some_and(|video| video.state == VideoPhase::Playing)
            })
        });
        if playing { break; }
        assert!(Instant::now() < deadline, "video did not start on both Agents");
        std::thread::sleep(Duration::from_millis(25));
    }
    command(VideoControl::Pause, vec![(id_a.clone(), session_a), (id_b.clone(), session_b)]);
    command(VideoControl::Resume, vec![(id_a.clone(), session_a), (id_b.clone(), session_b)]);
    command(VideoControl::SetMuted(true), vec![(id_a.clone(), session_a)]);
    command(VideoControl::SetMuted(false), vec![(id_b.clone(), session_b)]);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        pump(&mut shows, &agents);
        let snapshot = controller.snapshot();
        let a_muted = snapshot.presentations.get(&id_a)
            .and_then(|status| status.video.as_ref())
            .is_some_and(|video| video.muted_confirmed == Some(true));
        let b_unmuted = snapshot.presentations.get(&id_b)
            .and_then(|status| status.video.as_ref())
            .is_some_and(|video| video.muted_confirmed == Some(false));
        if a_muted && b_unmuted { break; }
        assert!(Instant::now() < deadline, "individual mute was not confirmed independently");
        std::thread::sleep(Duration::from_millis(25));
    }
    command(VideoControl::SetMuted(true), vec![(id_a.clone(), session_a), (id_b.clone(), session_b)]);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        pump(&mut shows, &agents);
        let snapshot = controller.snapshot();
        let all_muted = [&id_a, &id_b].iter().all(|id| {
            snapshot.presentations.get(*id)
                .and_then(|status| status.video.as_ref())
                .is_some_and(|video| video.muted_confirmed == Some(true))
        });
        if all_muted { break; }
        assert!(Instant::now() < deadline, "group mute was not confirmed");
        std::thread::sleep(Duration::from_millis(25));
    }
    command(VideoControl::SetMuted(false), vec![(id_a.clone(), session_a), (id_b.clone(), session_b)]);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        pump(&mut shows, &agents);
        let snapshot = controller.snapshot();
        let all_unmuted = [&id_a, &id_b].iter().all(|id| {
            snapshot.presentations.get(*id)
                .and_then(|status| status.video.as_ref())
                .is_some_and(|video| video.muted_confirmed == Some(false))
        });
        if all_unmuted { break; }
        assert!(Instant::now() < deadline, "group unmute was not confirmed");
        std::thread::sleep(Duration::from_millis(25));
    }
    command(VideoControl::Stop, vec![(id_a.clone(), session_a), (id_b.clone(), session_b)]);
    std::thread::sleep(Duration::from_millis(250));
    pump(&mut shows, &agents);
    command(VideoControl::Restart, vec![(id_a.clone(), session_a), (id_b.clone(), session_b)]);
    std::thread::sleep(Duration::from_millis(500));
    pump(&mut shows, &agents);
    controller.close_presentation(
        vec![(id_a.clone(), session_a), (id_b.clone(), session_b)],
        next_video_id(),
        show_id
    ).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        pump(&mut shows, &agents);
        let snapshot = controller.snapshot();
        let idle = [&id_a, &id_b].iter().all(|id| {
            snapshot.presentations.get(*id).is_none_or(|status| {
                status.phase == crate::fleet::protocol::PresentationPhase::Idle
            })
        });
        if idle { break; }
        assert!(Instant::now() < deadline, "video did not close on both Agents");
        std::thread::sleep(Duration::from_millis(25));
    }
    drop(shows);
    drop(show_a);
    drop(show_b);
    agent_a.stop();
    agent_b.stop();
    controller.stop();
    if let Some(done) = sync.stop_async() {
        let _ = done.recv_timeout(Duration::from_secs(10));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[ignore = "real PowerPoint + one loopback Agent; scripts/test_raster_stage7_img2.ps1"]
fn stage7_img2_native_raster_fleet_smoke() {
    use crate::fleet::raster::{RasterSlideQuery, RASTER_EXPORT_VERSION, RASTER_PROFILE_1920X1080};
    use crate::fleet::transfer::{sha256_file_cancellable, verify_object_file, Cache};
    use crate::preview::{PreviewCache, PreviewEngine, RASTER_1920X1080_PNG};
    use std::sync::atomic::AtomicBool;

    assert_eq!(
        std::env::var("PRESENTATOR_STAGE12_NATIVE").ok().as_deref(),
        Some("I_UNDERSTAND")
    );
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/stage12_three_slides.pptx");
    assert!(fixture.is_file());
    let root = std::env::temp_dir().join(format!(
        "presentator_stage7_img2_{}",
        crate::net::unique_prefix()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let source_sha = sha256_file_cancellable(&fixture, &AtomicBool::new(false)).unwrap();
    let cache_root = root.join("agent-cache");
    let cache = Arc::new(Mutex::new(Cache::open(&cache_root).unwrap()));
    let sync = sync::Handle::start(Arc::new(|| {}));
    let (controller, _events, addr, _security) = start_controller_sync(0, Some(sync.sender()));
    let port = addr_port(&addr);
    sync.set_materials(vec![sync::MaterialSource {
        key: "i:1".into(),
        name: "stage12_three_slides.pptx".into(),
        path: fixture.clone(),
    }]);
    let agent_cfg = agent_settings(port, "raster-native-agent", "Raster Native Agent", false);
    let (agent, _agent_rx) = start_agent_cached(agent_cfg.clone(), SECRET, cache.clone());
    wait_sync(&sync, 20.0, |snapshot| {
        snapshot.materials.get("i:1").is_some_and(|material| {
            material.agents.get("raster-native-agent").is_some_and(|agent| agent.ready)
        })
    }).expect("оригинальный PPTX не передан");
    {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        let original = cache.object_path(&source_sha, "pptx");
        assert_eq!(std::fs::read(original).unwrap(), std::fs::read(&fixture).unwrap());
    }

    let (ppt_tx, ppt_rx) = channel();
    let host = crate::ppt::Host::new(move |generation, event| {
        let _ = ppt_tx.send((generation, event));
    });
    let preview_root = root.join("preview-cache");
    let mut engine = PreviewEngine::new(PreviewCache::open(&preview_root).unwrap());
    engine.select_material(&source_sha, "stage12_three_slides.pptx", &fixture);
    let mut preparation = crate::raster::RasterPreparation::new(engine.cache().root());
    preparation.prepare_all(1);
    let ctx = eframe::egui::Context::default();
    let mut png_exports = 0usize;
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        drive_raster_native_actions(&mut engine, &host, &ppt_rx, &ctx, &mut png_exports);
        preparation.tick(Some(1), &mut engine, Some(&sync));
        let complete = sync.snapshot().raster.values().any(|status| {
            status.agents.get("raster-native-agent").is_some_and(|agent| {
                agent.ready == 3 && agent.total == 3 && !agent.active && agent.failed == 0
            })
        });
        if complete {
            break;
        }
        assert!(Instant::now() < deadline, "Raster не подготовлен/не передан: {:?}", sync.snapshot());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(png_exports, 3, "каждый из трёх слайдов экспортирован один раз");

    let mut mtimes = std::collections::BTreeMap::new();
    for slide in 1..=3 {
        let key = engine.raster_key(slide, RASTER_1920X1080_PNG).unwrap();
        let controller = engine.raster_image(&key).unwrap();
        let query = RasterSlideQuery::new(
            source_sha.clone(),
            slide,
            RASTER_PROFILE_1920X1080,
            RASTER_EXPORT_VERSION,
        );
        let candidate = {
            let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.raster_candidate(&query).unwrap()
        };
        assert_eq!(candidate.metadata.presentation_sha256, source_sha);
        assert_eq!(candidate.metadata.image_sha256, controller.image_sha256);
        assert_eq!(candidate.metadata.image_size, controller.file_size);
        assert!(verify_object_file(
            &candidate.path,
            &candidate.metadata.image_sha256,
            candidate.metadata.image_size,
            &AtomicBool::new(false),
        ).unwrap());
        assert_eq!(
            sha256_file_cancellable(&candidate.path, &AtomicBool::new(false)).unwrap(),
            sha256_file_cancellable(&controller.path, &AtomicBool::new(false)).unwrap()
        );
        mtimes.insert(candidate.path.clone(), std::fs::metadata(&candidate.path).unwrap().modified().unwrap());
    }

    // Явный повтор использует Ready/staging и не добавляет COM-экспорты.
    preparation.prepare_all(1);
    drive_raster_native_actions(&mut engine, &host, &ppt_rx, &ctx, &mut png_exports);
    preparation.tick(Some(1), &mut engine, Some(&sync));
    assert_eq!(png_exports, 3);

    agent.stop();
    let stop_deadline = Instant::now() + Duration::from_secs(10);
    while !agent.finished() && Instant::now() < stop_deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(agent.finished());
    let reopened_cache = Arc::new(Mutex::new(Cache::open(&cache_root).unwrap()));
    let (agent2, _agent_rx2) = start_agent_cached(agent_cfg, SECRET, reopened_cache.clone());
    wait_sync(&sync, 20.0, |snapshot| {
        snapshot.raster.values().any(|status| {
            status.agents.get("raster-native-agent").is_some_and(|agent| {
                agent.ready == 3 && !agent.active && agent.failed == 0
            })
        })
    }).expect("готовый Raster-кэш не использован после reconnect");
    for (path, modified) in mtimes {
        assert_eq!(std::fs::metadata(path).unwrap().modified().unwrap(), modified, "готовый PNG не перезаписан");
    }
    let resolved = agent2
        .resolve_raster_slide(RasterSlideQuery::new(
            source_sha.clone(),
            2,
            RASTER_PROFILE_1920X1080,
            RASTER_EXPORT_VERSION,
        ))
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    assert_eq!(resolved.metadata.slide, 2);
    assert!(verify_object_file(
        &resolved.path,
        &resolved.metadata.image_sha256,
        resolved.metadata.image_size,
        &AtomicBool::new(false),
    ).unwrap());

    agent2.stop();
    controller.stop();
    if let Some(done) = sync.stop_async() {
        let _ = done.recv_timeout(Duration::from_secs(10));
    }

    // После подтверждённого закрытия preview обычный Native PPTX запускается тем же Host.
    engine.shutdown();
    drive_raster_native_actions(&mut engine, &host, &ppt_rx, &ctx, &mut png_exports);
    const SHOW_ID: u64 = 7702;
    host.open(SHOW_ID, &fixture, true, "", None, 480).unwrap();
    loop {
        let (_generation, event) = ppt_rx.recv_timeout(Duration::from_secs(30)).unwrap();
        match event {
            crate::ppt::PptEvent::Ready(3, hwnd) => {
                assert_ne!(hwnd, 0);
                break;
            }
            crate::ppt::PptEvent::Error(error) => panic!("обычный PPTX не запущен: {error}"),
            _ => {}
        }
    }
    host.goto(2);
    loop {
        let (_generation, event) = ppt_rx.recv_timeout(Duration::from_secs(30)).unwrap();
        match event {
            crate::ppt::PptEvent::Pos(2, 3) => break,
            crate::ppt::PptEvent::Error(error) => panic!("обычный PPTX не перешёл на слайд 2: {error}"),
            _ => {}
        }
    }
    host.close();
    host.shutdown();
    drop(preparation);
    drop(engine);
    let _ = std::fs::remove_dir_all(&root);
    println!("Stage 7.IMG.2 native Fleet smoke PASS: PPTX + 3 PNG + reconnect + Native show");
}

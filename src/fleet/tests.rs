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
        .or_insert_with(|| SecurityStore::new_in_memory(
            &test_identity().info.controller_id,
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ))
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
        SecurityStore::new_in_memory(
            &test_identity().info.controller_id,
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        )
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
        SecurityStore::new_in_memory(
            &test_identity().info.controller_id,
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        )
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
        pptx_display_mode: presentator_core::material::DisplayMode::Native,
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
    settings.enrollment_token_blob = Some(presentator_platform_windows::protect(&file.enrollment.token).unwrap());
    settings.agent_secret_blob = Some(presentator_platform_windows::protect(secret).unwrap());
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

fn start_agent(settings: AgentSettings, secret: &str) -> (AgentHandle, Receiver<AgentEvent>) {
    start_agent_with_platform(settings, secret, Default::default())
}

fn start_agent_with_platform(
    mut settings: AgentSettings,
    secret: &str,
    platform: agent::AgentPlatformInfo,
) -> (AgentHandle, Receiver<AgentEvent>) {
    if settings.enrollment_token_blob.is_none() {
        let store = test_security(settings.port);
        store.add_trusted_for_test(&settings.agent_id, SECRET).expect("trusted test device");
        settings.trusted = true;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let h = agent::start(
        settings,
        secret.into(),
        tx,
        Arc::new(|| {}),
        Arc::new(presentator_platform_windows::DpapiSecretProtector),
        Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        platform,
    );
    (h, rx)
}

fn start_agent_cached(
    settings: AgentSettings,
    secret: &str,
    cache: crate::fleet::transfer::SharedCache,
) -> (AgentHandle, Receiver<AgentEvent>) {
    start_agent_cached_with_platform(settings, secret, cache, Default::default())
}

fn start_agent_cached_with_platform(
    mut settings: AgentSettings,
    secret: &str,
    cache: crate::fleet::transfer::SharedCache,
    platform: crate::fleet::agent::AgentPlatformInfo,
) -> (AgentHandle, Receiver<AgentEvent>) {
    if settings.enrollment_token_blob.is_none() {
        let store = test_security(settings.port);
        store.add_trusted_for_test(&settings.agent_id, SECRET).expect("trusted test device");
        settings.trusted = true;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let h = agent::start_with_cache(
        settings,
        secret.into(),
        tx,
        Arc::new(|| {}),
        Some(cache),
        Arc::new(presentator_platform_windows::DpapiSecretProtector),
        Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        platform,
    );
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
        preferred_display_mode: presentator_core::material::DisplayMode::Native,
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
        preferred_display_mode: presentator_core::material::DisplayMode::Native,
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

#[path = "presentation_tests.rs"]
mod presentation_tests;

#[cfg(test)]
fn wait_raster_native_event(
    rx: &Receiver<(u64, crate::engines::powerpoint::PptEvent)>,
    generation: u64,
) -> crate::engines::powerpoint::PptEvent {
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
    engine: &mut crate::materials::preview::PreviewEngine,
    host: &crate::engines::powerpoint::Host,
    rx: &Receiver<(u64, crate::engines::powerpoint::PptEvent)>,
    ctx: &eframe::egui::Context,
    png_exports: &mut usize,
) {
    use crate::engines::powerpoint::PptEvent;
    use crate::materials::preview::PreviewAction;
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
                if format == crate::materials::preview::PreviewImageFormat::Png {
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
                let result = crate::materials::preview::verify_raster_image(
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

mod application;
mod connection;
mod presentation;
mod security;
mod transfer;

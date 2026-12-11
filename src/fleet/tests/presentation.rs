use super::*;

#[test]
fn chairman_authority_roundtrips_real_agent_session() {
    let root = std::env::temp_dir().join(format!(
        "presentator_chair_authority_{}",
        crate::network::net::unique_prefix()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let cache = Arc::new(Mutex::new(crate::fleet::transfer::Cache::open(&root.join("cache"), std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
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
    let a = crate::test_support::test_app();
    assert!(a.mode == AppMode::Controller);
    assert_eq!(a.ui.tab, crate::Tab::List, "открывается привычный список презентаций");
    assert!(a.fleet.controller.handle.is_none(), "Fleet запускается только вручную");
}

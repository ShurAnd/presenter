use super::*;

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
fn enrollment_limit_expiry_revoke_and_trust_revocation() {
    let idn = test_identity();
    let store = SecurityStore::new_in_memory(
        &idn.info.controller_id,
        std::sync::Arc::new(presentator_platform_windows::DpapiSecretProtector),
        std::sync::Arc::new(presentator_platform_windows::WindowsFileLockProvider),
    );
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
fn stopping_fleet_keeps_classic_subsystems_untouched() {
    let mut a = crate::test_support::test_app();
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

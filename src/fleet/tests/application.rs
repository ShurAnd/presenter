use super::*;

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
    let new_secret = disk.agent.agent_secret(&presentator_platform_windows::DpapiSecretProtector).unwrap();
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
    settings.enrollment_token_blob = Some(presentator_platform_windows::protect(&"t".repeat(64)).unwrap());
    settings.source_path = Some(blocker.join("fleet_settings.json"));
    let (tx, arx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let ah = agent::start(
        settings,
        SECRET.into(),
        tx,
        Arc::new(|| {}),
        std::sync::Arc::new(presentator_platform_windows::DpapiSecretProtector),
        std::sync::Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        Default::default(),
    );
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
fn trusted_agent_with_saved_token_uses_authenticate_after_drop() {
    let (h, _rx, addr) = start_controller(0);
    let port = addr_port(&addr);
    let store = test_security(port);
    store.add_trusted_for_test("no-reroll", SECRET).unwrap();
    let mut settings = agent_settings(port, "no-reroll", "NoReroll", true);
    settings.trusted = true;
    settings.enrollment_token_blob = Some(presentator_platform_windows::protect(&"t".repeat(64)).unwrap());
    let (tx, arx) = std::sync::mpsc::sync_channel(agent::AGENT_EVENT_QUEUE);
    let ah = agent::start(
        settings,
        SECRET.into(),
        tx,
        Arc::new(|| {}),
        std::sync::Arc::new(presentator_platform_windows::DpapiSecretProtector),
        std::sync::Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        Default::default(),
    );
    assert!(wait_agent(&arx, 5.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.enroll_calls(), 0, "доверенный Agent не отправляет EnrollmentRequest");
    ah.simulate_drop();
    assert!(wait_agent(&arx, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert_eq!(store.enroll_calls(), 0, "после разрыва используется Authenticate");
    ah.stop();
    h.stop();
}

#[test]
fn manual_policy_save_error_reverts_gui_and_does_not_update_server() {
    let mut app = crate::test_support::test_app();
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
    assert!(SecurityStore::create_empty(&blocker.join("fleet_trust.json"), "controller-1", &presentator_platform_windows::WindowsFileLockProvider).is_err());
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
    crate::fleet::tls::save(
        &identity_path,
        &identity,
        &presentator_platform_windows::DpapiSecretProtector,
    ).unwrap();
    SecurityStore::create_empty(&trust_path, &identity.info.controller_id, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
    let loaded_identity = crate::fleet::tls::load(
        &identity_path,
        &presentator_platform_windows::DpapiSecretProtector,
    ).unwrap();
    assert_eq!(loaded_identity.info.controller_id, identity.info.controller_id);
    assert_eq!(loaded_identity.info.fingerprint, identity.info.fingerprint);
    let store = SecurityStore::load(
        &trust_path,
        &identity.info.controller_id,
        std::sync::Arc::new(presentator_platform_windows::DpapiSecretProtector),
        std::sync::Arc::new(presentator_platform_windows::WindowsFileLockProvider),
    ).unwrap();
    assert_eq!(store.trusted_count(), 0);
    assert!(store.pending().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

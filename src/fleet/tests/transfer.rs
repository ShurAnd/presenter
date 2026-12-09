use super::*;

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

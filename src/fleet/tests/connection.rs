use super::*;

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
            preferred_display_mode: presentator_core::material::DisplayMode::Native,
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
    let ah2 = agent::start(
        settings,
        SECRET.into(),
        tx2,
        Arc::new(|| {}),
        std::sync::Arc::new(presentator_platform_windows::DpapiSecretProtector),
        std::sync::Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        Default::default(),
    );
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
        SecurityStore::new_in_memory(
            &test_identity().info.controller_id,
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        ),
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
    let ah2 = agent::start(
        settings,
        secret,
        tx,
        Arc::new(|| {}),
        std::sync::Arc::new(presentator_platform_windows::DpapiSecretProtector),
        std::sync::Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        Default::default(),
    );
    assert!(wait_agent(&arx2, 8.0, |e| matches!(e, AgentEvent::State { state: AgentLinkState::Connected, .. })).is_some());
    assert!(wait_snapshot(&h, 4.0, |s| s.agents.get("named").is_some_and(|r| r.name == "Имя оператора")).is_some());
    ah2.stop();
    h.stop();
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
    let root = std::env::temp_dir().join(format!("presentator_stage642_{}", crate::network::net::unique_prefix()));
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
    let cache_a = Arc::new(Mutex::new(Cache::open(&root.join("cache-a"), std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
    let cache_b = Arc::new(Mutex::new(Cache::open(&root.join("cache-b"), std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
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
    let mut show_a = crate::ui::agent::show::AgentShow::new(0, Some(cache_a));
    let mut show_b = crate::ui::agent::show::AgentShow::new(0, Some(cache_b));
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

    let pump = |shows: &mut [&mut crate::ui::agent::show::AgentShow],
                agents: &[&crate::fleet::AgentHandle]| {
        for index in 0..shows.len() {
            for (session, epoch, command) in agents[index].drain_presentation_commands() {
                shows[index].handle(session, epoch, command, agents[index]);
            }
            shows[index].poll_video_test();
            if shows[index].take_dirty() {
                agents[index].publish_presentation(shows[index].status().clone());
            }
            for released in shows[index].take_released() {
                let _ = agents[index].publish_presentation_release(released);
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
    use crate::materials::preview::{PreviewCache, PreviewEngine, RASTER_1920X1080_PNG};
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
        crate::network::net::unique_prefix()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let source_sha = sha256_file_cancellable(&fixture, &AtomicBool::new(false)).unwrap();
    let cache_root = root.join("agent-cache");
    let cache = Arc::new(Mutex::new(Cache::open(&cache_root, std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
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
    let host = crate::engines::powerpoint::Host::new(move |generation, event| {
        let _ = ppt_tx.send((generation, event));
    });
    let preview_root = root.join("preview-cache");
    let mut engine = PreviewEngine::new(PreviewCache::open(&preview_root).unwrap());
    engine.select_material(&source_sha, "stage12_three_slides.pptx", &fixture);
    let mut preparation = crate::materials::raster::RasterPreparation::new(engine.cache().root());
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
    let reopened_cache = Arc::new(Mutex::new(Cache::open(&cache_root, std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap()));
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
            crate::engines::powerpoint::PptEvent::Ready(3, hwnd) => {
                assert_ne!(hwnd, 0);
                break;
            }
            crate::engines::powerpoint::PptEvent::Error(error) => panic!("обычный PPTX не запущен: {error}"),
            _ => {}
        }
    }
    host.goto(2);
    loop {
        let (_generation, event) = ppt_rx.recv_timeout(Duration::from_secs(30)).unwrap();
        match event {
            crate::engines::powerpoint::PptEvent::Pos(2, 3) => break,
            crate::engines::powerpoint::PptEvent::Error(error) => panic!("обычный PPTX не перешёл на слайд 2: {error}"),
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

use super::*;

#[test]
fn disabled_by_default_and_no_worker_without_network() {
    // Интеграция выключена по умолчанию: vinteo_sync не запускает исполнителя,
    // то есть при выключенной интеграции нет ни одного сетевого запроса.
    let mut a = test_app();
    assert!(!a.vinteo.enabled, "интеграция должна быть выключена по умолчанию");
    let ctx = egui::Context::default();
    a.vinteo_sync(&ctx);
    assert!(!a.vinteo.worker_present);
    assert_eq!(a.vinteo.avail, Availability::Disabled);
}

#[test]
fn backoff_grows_for_each_stage_and_is_capped() {
    // Ошибки любого этапа увеличивают интервал; успех этапа сбрасывает только свой счётчик.
    assert_eq!(worker::backoff_steps(0, 0, 0), 0);
    assert_eq!(worker::backoff_steps(1, 0, 0), 1);
    assert_eq!(worker::backoff_steps(0, 3, 0), 3);
    assert_eq!(worker::backoff_steps(0, 0, 2), 2);
    assert_eq!(worker::backoff_steps(7, 7, 9), worker::MAX_BACKOFF_STEPS, "backoff ограничен");
    let poll = Duration::from_secs(2);
    assert_eq!(worker::poll_delay(poll, 0), poll, "успешный цикл — обычный интервал");
    assert_eq!(worker::poll_delay(poll, 2), Duration::from_secs(6));
    assert_eq!(worker::poll_delay(poll, 99), Duration::from_secs(12), "не больше 6× базового");
    // Срок подтверждения команды: разумные границы, без длинных ожиданий в тестах.
    assert_eq!(worker::confirm_timeout(0.1), Duration::from_secs(2));
    assert_eq!(worker::confirm_timeout(2.0), Duration::from_secs(6));
    assert_eq!(worker::confirm_timeout(600.0), Duration::from_secs(15));
}

#[test]
fn worker_network_errors_increase_delay() {
    let device = MockDevice::online();
    device.set_online(false);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(wait_event(&rx, 3.0, &|e| matches!(e, VinteoEvent::Availability { state: Availability::Offline, .. })).is_some());
    let before = device.probe_count();
    std::thread::sleep(Duration::from_millis(700));
    let probes = device.probe_count() - before;
    // Без backoff было бы ~7 опросов; с накоплением ошибок — заметно меньше.
    assert!(probes <= 5, "backoff должен сокращать частоту опроса, было {probes}");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_state_errors_increase_delay_even_when_probe_ok() {
    let device = MockDevice::online();
    device.fail_state_times(20, "сбой чтения состояния");
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(wait_event(&rx, 3.0, &|e| matches!(e, VinteoEvent::Availability { state: Availability::Online, .. })).is_some());
    assert!(wait_event(&rx, 3.0, &|e| matches!(e, VinteoEvent::Call { fresh: Freshness::Stale, .. })).is_some(), "ошибка состояния помечает данные устаревшими");
    assert!(device.state_count() > 0);
    let before = device.state_count();
    std::thread::sleep(Duration::from_millis(700));
    let polls = device.state_count() - before;
    assert!(polls <= 5, "ошибки состояния включают backoff: было {polls} опросов");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_recovers_normal_interval_after_errors() {
    let device = MockDevice::online();
    device.fail_state_times(2, "временный сбой");
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    // Дождаться восстановления: свежие данные приходят, даже если состояние не изменилось.
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Call { fresh: Freshness::Fresh, .. })).is_some());
    let before = device.state_count();
    std::thread::sleep(Duration::from_millis(550));
    let polls = device.state_count() - before;
    assert!(polls >= 3, "после восстановления интервал вернулся к обычному: {polls}");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_connects_and_sees_idle() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Availability { state: Availability::Online, .. })).is_some());
    // Подтверждённое «нет вызова» — только после опроса состояния.
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some());
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_authenticates_and_recovers_expired_session() {
    let device = MockDevice::online();
    device.set_password("pw");
    let (h, rx) = spawn_mock(&device, mock_cfg(), Some("pw".into()));
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Authenticated, .. })).is_some());
    // Перезапуск кодека: сессия истекла — исполнитель входит заново и продолжает
    // работать; разговор он не трогает.
    device.restart();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Expired, .. })).is_some());
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Authenticated, .. })).is_some());
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Call { fresh: Freshness::Fresh, .. })).is_some(), "после входа состояние снова свежее");
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_auth_network_error_backs_off() {
    let device = MockDevice::online();
    device.set_password("pw");
    device.set_auth_network_error(true);
    let (h, rx) = spawn_mock(&device, mock_cfg(), Some("pw".into()));
    assert!(wait_event(&rx, 3.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Unknown, ref note, .. } if note.contains("сеть"))).is_some());
    std::thread::sleep(Duration::from_millis(500));
    let attempts = device.auth_count();
    assert!(attempts <= 4, "сетевые ошибки входа не должны вызывать шквал попыток: {attempts}");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_dial_accepted_then_confirmed_connected() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    // Принятая команда — не соединение: Connected только от опроса состояния.
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: true, .. })).is_some());
    assert_eq!(device.last_protocol(), "auto", "протокол передан в команду");
    let ev = call_state(&rx, CallState::Connected, 5.0).unwrap();
    match ev {
        VinteoEvent::Call { peer, started, fresh, .. } => {
            assert_eq!(peer, ADDR);
            assert!(started.is_some(), "начало разговора — от кодека");
            assert_eq!(fresh, Freshness::Fresh);
        }
        _ => panic!("ожидлось событие вызова"),
    }
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_dial_timeout_is_never_resent() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: false, uncertain: true, ref note, .. } if note.contains("тайм-аут"))).is_some());
    // Неизвестно, принял ли кодек вызов, — команду не повторяем, состояние уточняем.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(device.dial_count(), 1, "повторной отправки команды вызова нет");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_dial_refused_shows_failed_with_reason() {
    let device = MockDevice::online();
    device.set_script(DialScript::Refuse);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    match call_state(&rx, CallState::Failed, 5.0) {
        Some(VinteoEvent::Call { note, .. }) => assert!(note.contains("отказ"), "причина отказа видна оператору: {note}"),
        _ => panic!("отказ абонента должен давать Failed"),
    }
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_dial_blocked_when_call_is_active() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    // Существующую конференцию новым вызовом не прерываем.
    h.send(VinteoRequest::Call { address: "10.9.9.9".into(), op: 2, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: false, ref note, .. } if note.contains("уже идёт"))).is_some());
    assert_eq!(device.dial_count(), 1);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_rejects_conflicting_direct_commands() {
    // Даже в обход GUI (прямо в канал исполнителя) конфликтующая команда не уходит.
    // Тайм-аут вызова: результат неизвестен, ждём сверки — завершение в этот момент
    // недопустимо (можно завершить чужой вызов).
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(
        wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, ref note, .. } if note.contains("не подтверждена"))).is_some(),
        "завершение до подтверждения вызова отклонено"
    );
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_hangup_confirmed_as_idle() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: true, .. })).is_some());
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some());
    assert!(!call_state(&rx, CallState::Failed, 0.5).is_some(), "наше завершение — не Failed");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_rejects_hangup_in_multi_participant_conference() {
    // Даже прямое обращение к исполнителю не завершает конференцию.
    let device = MockDevice::online();
    device.set_two_participants(true);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(
        wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, ref note, .. } if note.contains("несколько участников"))).is_some(),
        "конференция не завершается из Presentator"
    );
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_rejects_hangup_when_participant_changed() {
    // Между показом состояния и нажатием «Завершить» абонент сменился (внешний
    // вызов): завершать нового чужого участника нельзя.
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    device.external_hangup("завершён");
    device.external_call("10.77.77.77");
    assert!(call_state(&rx, CallState::Connected, 5.0).is_some());
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(
        wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, ref note, .. } if note.contains("изменился"))).is_some(),
        "завершение сменившегося участника отклонено"
    );
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_detects_external_call_and_external_hangup() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    // Кто-то позвонил на кодек сам — оператор это видит.
    device.external_call("10.55.55.55");
    match call_state(&rx, CallState::Connected, 5.0) {
        Some(VinteoEvent::Call { peer, .. }) => assert_eq!(peer, "10.55.55.55"),
        _ => panic!("внешний вызов не обнаружен"),
    }
    // Внешнее завершение — чистый Idle с причиной, без ложного Failed.
    device.external_hangup("дальняя сторона завершила");
    match call_state(&rx, CallState::Idle, 5.0) {
        Some(VinteoEvent::Call { note, .. }) => assert!(note.contains("завершила"), "причина видна: {note}"),
        _ => panic!("внешнее завершение не обнаружено"),
    }
    assert!(!call_state(&rx, CallState::Failed, 0.5).is_some());
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_stop_never_hangs_up_the_call() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    // Остановка исполнителя (смена настроек, роли, выход из программы):
    // разговор на кодеке продолжает жить.
    h.send(VinteoRequest::Stop).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Stopped { .. })).is_some());
    drop(h);
    std::thread::sleep(Duration::from_millis(200)); // поток успевает выйти
    assert_eq!(device.hangup_count(), 0, "остановка исполнителя не завершает разговор");
    assert!(device.call_is_connected(), "разговор на кодеке продолжается");
}

#[test]
fn app_vinteo_sync_stops_worker_when_window_becomes_server() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    let ctx = egui::Context::default();
    assert!(a.vinteo.worker_present);
    // Окно стало машиной показа (toggle_server) — исполнителя останавливаем:
    // серверу не нужен фоновый трафик к кодеку.
    let (state_tx, _state_rx) = tokio::sync::watch::channel(String::new());
    let (health_tx, _health_rx) = tokio::sync::watch::channel(String::new());
    let (thumbs_tx, _thumbs_rx) = tokio::sync::watch::channel(crate::network::net::Thumbs::default());
    let (stop_tx, _stop_rx) = tokio::sync::oneshot::channel::<()>();
    a.net.server = Some(crate::network::net::ServerHandle {
        state_tx,
        health_tx: Arc::new(health_tx),
        thumbs_tx,
        _stop: stop_tx,
    });
    a.vinteo_sync(&ctx);
    assert!(!a.vinteo.worker_present, "на машине показа исполнитель не работает");
    assert!(!a.vinteo.requested, "смена роли снимает намерение подключения");
    assert_eq!(device.hangup_count(), 0, "смена роли не завершает разговор");
    // Роль вернули, но автоматического подключения больше нет: нужно нажать
    // «Подключиться» заново.
    a.net.server = None;
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!a.vinteo.worker_present, "автоматического подключения после смены роли нет");
    assert!(!a.vinteo.requested);
}

#[test]
fn auth_expired_marks_call_state_stale() {
    let (mut a, tx, _req_rx) = app_with_events();
    set_call(&mut a, CallState::Connected);
    set_call_fresh(&mut a, Freshness::Fresh);
    let _ = tx.send(VinteoEvent::Auth { gen: 1, state: AuthState::Expired, note: "сессия истекла".into() });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.call_fresh, Freshness::Stale);
}

#[test]
fn successful_poll_updates_time_even_without_state_change() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle && a.vinteo.call_fresh.is_fresh(), 5.0));
    let first = a.vinteo.call_ok_text.clone();
    assert!(!first.is_empty());
    std::thread::sleep(Duration::from_millis(1100));
    assert!(wait_until(&mut a, |a| a.vinteo.call_ok_text != first, 5.0), "время подтверждения обновляется при неизменившемся состоянии");
    a.vinteo_stop();
}

#[test]
fn invalid_poll_interval_is_reported() {
    let dir = temp_dir("bad_poll");
    let mut a = test_app();
    set_cfg_path(&mut a, dir.join("vinteo_settings.json"));
    a.vinteo.form.base_url = "http://10.1.1.1".into();
    a.vinteo.form.poll_interval = "0.2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.status.contains("интервал опроса"), "{}", a.vinteo.status);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn startup_and_tab_do_not_connect_or_send_requests() {
    let device = MockDevice::online();
    device.set_password("pw");
    let mut a = manual_app(&device, "pw");
    set_enabled(&mut a, true);
    let ctx = egui::Context::default();
    a.vinteo_sync(&ctx);
    a.ui.tab = Tab::Vinteo;
    let _ = a.view();
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!a.vinteo.worker_present && !a.vinteo.requested);
    assert_eq!((device.probe_count(), device.state_count(), device.auth_count()), (0, 0, 0), "до Connect нет ни одного запроса");
}

#[test]
fn connect_starts_single_worker_and_authorizes() {
    let device = MockDevice::online();
    device.set_password("pw");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(a.vinteo.requested && a.vinteo.worker_present);
    let gen = a.vinteo.generation;
    a.vinteo_connect(&ctx); // повторное нажатие не создаёт второй исполнитель
    assert_eq!(a.vinteo.generation, gen);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0), "вход и состояние после Connect");
    assert_eq!(device.auth_count(), 1, "авторизация выполнена после явного подключения");
    a.vinteo_disconnect();
}

#[test]
fn disconnect_stops_polling_without_hanging_up() {
    let device = MockDevice::online();
    device.external_call("10.55.55.55");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    a.vinteo_disconnect();
    assert!(!a.vinteo.requested && !a.vinteo.worker_present);
    for _ in 0..50 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        if !a.vinteo_is_closing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let states = device.state_count();
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(device.state_count(), states, "после Disconnect новых запросов нет");
    assert_eq!(device.hangup_count(), 0, "Disconnect не завершает разговор");
    assert!(device.has_call(), "конференция не тронута");
}

#[test]
fn disconnect_during_outage_stops_reconnect_and_no_auto_after() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.avail == Availability::Offline, 5.0));
    a.vinteo_disconnect();
    for _ in 0..50 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        if !a.vinteo_is_closing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let probes = device.probe_count();
    device.set_online(true);
    for _ in 0..20 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!a.vinteo.worker_present && !a.vinteo.requested, "после Disconnect нет автоподключения");
    assert_eq!(device.probe_count(), probes, "после Disconnect попытки прекращены");
}

#[test]
fn tab_switch_keeps_connection_and_polling() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    let gen = a.vinteo.generation;
    a.ui.tab = Tab::List;
    let states = device.state_count();
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(a.vinteo.generation, gen);
    assert!(a.vinteo.requested && a.vinteo.worker_present);
    assert!(device.state_count() > states, "опрос продолжается на другой вкладке");
    a.vinteo_disconnect();
}

#[test]
fn one_shot_check_does_not_start_periodic_polling() {
    let device = MockDevice::online();
    device.set_password("pw");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_check_once(&ctx);
    assert!(a.vinteo.diagnostic && a.vinteo.worker_present);
    assert!(wait_until(&mut a, |a| !a.vinteo.diagnostic, 5.0), "диагностика завершается сама");
    assert!(!a.vinteo.requested);
    let states = device.state_count();
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(device.state_count(), states, "постоянного опроса после разовой проверки нет");
    assert!((1..=2).contains(&states), "разовая проверка делает один снимок состояния, было {states}");
}

#[test]
fn controls_unavailable_without_connection() {
    let device = MockDevice::online();
    let a = manual_app(&device, "pw");
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_err());
    assert!(a.vinteo.can_check().is_ok(), "разовая проверка доступна без подключения");
}

#[test]
fn external_call_is_seen_after_connect() {
    let device = MockDevice::online();
    device.external_call("10.77.77.77");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected && a.vinteo.call_peer == "10.77.77.77", 5.0));
    a.vinteo_disconnect();
}

#[test]
fn websocket_loss_does_not_disconnect_vinteo() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.net.connected = false;
    a.vinteo_sync(&ctx);
    assert!(a.vinteo.requested && a.vinteo.worker_present, "ВКС независима от WebSocket ПК1");
    a.vinteo_disconnect();
}

#[test]
fn address_change_disconnects_and_clears_old_session() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let dir = temp_dir("manual_addr");
    set_cfg_path(&mut a, dir.join("vinteo_settings.json"));
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.vinteo.form.base_url = "http://10.9.9.9".into();
    a.vinteo.form.username = "op".into();
    a.vinteo.form.poll_interval = "2".into();
    a.vinteo_apply(&ctx);
    assert!(!a.vinteo.requested, "смена устройства переводит в отключённое состояние");
    assert!(!a.vinteo.worker_present);
    assert!(secret_for_start(&mut a).is_none(), "старый пароль не переносится");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn favorites_change_does_not_restart_connected_worker() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let dir = temp_dir("manual_fav");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &service_cfg(&mut a)).unwrap();
    set_cfg_path(&mut a, path);
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    let gen = a.vinteo.generation;
    a.vinteo_fav_save(None, Favorite { name: "Зал".into(), address: "10.1.1.1".into() }).unwrap();
    assert_eq!(a.vinteo.generation, gen);
    assert!(a.vinteo.requested && a.vinteo.worker_present, "избранное не перезапускает исполнитель");
    a.vinteo_disconnect();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_connect_stops_worker_and_allows_single_reconnect() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(a.vinteo.worker_present);
    // Отмена подключения до готовности.
    a.vinteo_disconnect();
    assert!(!a.vinteo.requested && !a.vinteo.worker_present);
    for _ in 0..50 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        if !a.vinteo_is_closing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let gen = a.vinteo.generation;
    a.vinteo_connect(&ctx);
    assert!(a.vinteo.requested && a.vinteo.worker_present);
    assert!(a.vinteo.generation > gen, "после отмены создаётся один новый исполнитель");
    a.vinteo_disconnect();
}

#[test]
fn app_close_stops_polling() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.vinteo_stop(); // то же, что делает on_exit
    let states = device.state_count();
    for _ in 0..10 {
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(device.state_count(), states, "после закрытия опрос прекращён");
    assert_eq!(device.hangup_count(), 0, "закрытие не завершает разговор");
}

#[test]
fn restart_does_not_restore_connection_automatically() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    set_enabled(&mut a, true);
    let ctx = egui::Context::default();
    // Как новый запуск: намерения подключения нет, хотя адрес/пароль сохранены.
    set_requested(&mut a, false);
    a.vinteo_sync(&ctx);
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!a.vinteo.worker_present && !a.vinteo.requested);
    assert_eq!(device.probe_count(), 0);
}

#[test]
fn unresolved_call_survives_disconnect_and_requires_ack_after_reconnect() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    let op = a.vinteo.pending_id;
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    let origin = client::origin_key(&a.vinteo.base_url).unwrap();
    assert!(has_unresolved(&mut a, &origin), "неподтверждённый вызов сохранён");
    // Повторное подключение: Reconcile, промежуточный Idle не снимает.
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    std::thread::sleep(Duration::from_millis(500));
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::Reconcile, "Idle после переподключения не разблокирует");
    // Acknowledge после перезапуска Worker.
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert_eq!(device.dial_count(), 1, "POST вызова не повторялся");
    assert_eq!(a.vinteo.pending_id, op, "идентификатор операции сохранён");
    a.vinteo_disconnect();
}

#[test]
fn unresolved_hangup_survives_disconnect() {
    let device = MockDevice::online();
    device.set_hangup_script(HangupScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    a.act_vinteo(VinteoAction::HangUp);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitHangUp, 5.0));
    disconnect_and_wait(&mut a);
    let origin = client::origin_key(&a.vinteo.base_url).unwrap();
    assert!(has_unresolved(&mut a, &origin));
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert_eq!(device.hangup_count(), 1, "POST завершения не повторялся");
    assert_eq!(device.hangup_count(), 1);
    a.vinteo_disconnect();
}

#[test]
fn disconnect_during_blocking_dial_keeps_uncertainty() {
    let device = MockDevice::online();
    device.set_delays(0, 0, 0, 400, 0);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    std::thread::sleep(Duration::from_millis(80));
    disconnect_and_wait(&mut a);
    let origin = client::origin_key(&a.vinteo.base_url).unwrap();
    assert!(has_unresolved(&mut a, &origin), "результат блокирующего POST неизвестен");
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    // Команда успела дойти: после переподключения ждём безопасное состояние.
    assert!(wait_until(&mut a, |a| matches!(a.vinteo.call, CallState::Connected | CallState::Idle), 5.0));
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert_eq!(device.dial_count(), 1);
    a.vinteo_disconnect();
}

#[test]
fn diagnostic_auth_error_is_preserved() {
    let device = MockDevice::online();
    device.set_password("pw");
    let mut a = test_app();
    set_cfg(&mut a, mock_cfg());
    set_requested(&mut a, false);
    let d = device.clone();
    set_test_api(&mut a, Arc::new(move |_, _| Ok(Box::new(d.api()))));
    let ctx = egui::Context::default();
    a.vinteo_check_once(&ctx);
    assert!(wait_until(&mut a, |a| !a.vinteo.diagnostic && !a.vinteo.worker_present, 5.0));
    assert_eq!(a.vinteo.auth, AuthState::Failed);
    assert_eq!(a.vinteo.last_check_ok, Some(false));
    assert!(a.vinteo.status.contains("авторизация"), "причина не перекрыта: {}", a.vinteo.status);
    assert!(!a.vinteo.requested);
}

#[test]
fn poll_vinteo_caps_events_per_frame() {
    let (mut a, tx, _req_rx) = app_with_events();
    for i in 0..600 {
        let _ = tx.send(VinteoEvent::Call {
            gen: 1,
            state: CallState::Connected,
            peer: format!("10.1.{}.{}", i / 250, i % 250),
            started: Some(Duration::from_secs(1)),
            fresh: Freshness::Fresh,
            note: String::new(),
            protocol: String::new(),
            participant: String::new(),
            participants: 0,
        });
    }
    // Один кадр не должен обрабатывать всю очередь: интерфейс не блокируется.
    drain_vinteo(&mut a);
    assert_ne!(a.vinteo.call_peer, "10.1.2.99", "очередь обработана порциями");
    // Несколько кадров — очередь разбирается полностью.
    for _ in 0..4 {
        drain_vinteo(&mut a);
    }
    assert_eq!(a.vinteo.call_peer, "10.1.2.99");
}

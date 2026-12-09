use super::*;

#[test]
fn repeated_check_does_not_flood_requests() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some());
    let before = device.probe_count();
    for _ in 0..12 {
        let _ = h.send(VinteoRequest::Check);
    }
    std::thread::sleep(Duration::from_millis(300));
    let probes = device.probe_count() - before;
    assert!(probes <= 3, "частые «Проверить» не создают поток запросов, было {probes}");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn corrupted_dpapi_blob_is_reported_and_not_destroyed() {
    let dir = temp_dir("pw_bad");
    let path = dir.join("vinteo_settings.json");
    let cfg = VinteoConfig { credential: Some("не-base64!!!".into()), save_password: true, base_url: "http://10.0.0.1".into(), ..mock_cfg() };
    config::save_to(&path, &cfg).unwrap();
    let mut a = test_app();
    a.vinteo.cfg_path = Some(path.clone());
    a.vinteo.cfg = config::load_from(&path);
    a.vinteo.cfg.enabled = false;
    a.vinteo.form = VinteoForm::from_cfg(&a.vinteo.cfg);
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.status.contains("расшифровать"), "ошибка DPAPI видна оператору: {}", a.vinteo.status);
    assert!(a.vinteo.status.contains("введите пароль"));
    assert!(a.vinteo.cfg.credential.is_some(), "повреждённый blob не уничтожается молча");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hanging_up_with_timeout_is_never_resent() {
    let device = MockDevice::online();
    device.set_hangup_script(HangupScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, uncertain: true, .. })).is_some());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(device.hangup_count(), 1, "неоднозначное завершение не повторяем");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn acknowledge_success_releases_reconcile() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 7, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: false, uncertain: true, .. })).is_some());
    // Переводим в Reconcile (в бою — по тайм-ауту подтверждения).
    h.send(VinteoRequest::ForceReconcile { op: 7 }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Operation { op: 7, state: PendingOp::Reconcile, .. })).is_some());
    // Повторный вызов при неопределённости отклоняется.
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 8, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, op: 8, ok: false, .. })).is_some());
    // Явная сверка: Idle безопасен — блокировка снимается, вызов не повторялся.
    h.send(VinteoRequest::Acknowledge { op: 7 }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Reconcile, op: 7, ok: true, .. })).is_some());
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Operation { op: 7, state: PendingOp::None, .. })).is_some());
    assert_eq!(device.dial_count(), 1, "автоматического повтора вызова нет");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn stop_with_full_queue_completes() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    // Набиваем очередь: часть команд может не поместиться — это нормально.
    for i in 0..40 {
        let _ = h.send(VinteoRequest::Call { address: format!("10.0.0.{i}"), op: 100 + i, protocol: CallProtocol::Auto });
    }
    let started = Instant::now();
    h.stop();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Stopped { .. })).is_some(), "остановка не зависит от очереди");
    assert!(started.elapsed() < Duration::from_secs(4), "остановка не ждёт разбора очереди");
    assert_eq!(device.hangup_count(), 0);
}

#[test]
fn stop_during_slow_probe_prevents_new_requests() {
    let device = MockDevice::online();
    device.set_delays(300, 0, 0, 0, 0);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    // Даём исполнителю войти в медленный probe и сразу останавливаем.
    std::thread::sleep(Duration::from_millis(50));
    h.stop();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Stopped { .. })).is_some());
    let after_stop = device.probe_count();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(device.probe_count(), after_stop, "отменённый исполнитель не делает новых запросов");
}

#[test]
fn stopped_handle_rejects_new_commands() {
    let device = MockDevice::online();
    let (h, _rx) = spawn_mock(&device, mock_cfg(), None);
    h.stop();
    assert!(h.send(VinteoRequest::Call { address: ADDR.into(), op: 9, protocol: CallProtocol::Auto }).is_err(), "остановленная ручка не принимает команды");
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(device.dial_count(), 0);
}

#[test]
fn app_vinteo_commands_do_not_touch_show_state() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    a.session.dirty = false;
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    // Команды ВКС не выставляют session.dirty и не уходят на сервер презентаций:
    // они не проходят через App::act/apply вовсе.
    assert!(!a.session.dirty, "Vinteo не трогает session.dirty");
    assert!(a.net.srv_rx.try_recv().is_err(), "на сервер презентаций ничего не ушло");
    // Команда реально дошла до исполнителя (счётчик Mock-кодека растёт).
    assert!(wait_until(&mut a, |_| device.dial_count() >= 1, 5.0));
    assert_eq!(device.dial_count(), 1, "команда дошла до исполнителя");
    a.vinteo_stop();
}

#[test]
fn app_ignores_events_of_stale_generation() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.gen = 2; // настройки уже сменились — поколение 1 устарело
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Connected, peer: "чужой".into(), started: None, fresh: Freshness::Fresh, note: String::new(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_ne!(a.vinteo.call, CallState::Connected, "события старого поколения отбрасываются");
    // Своё поколение — применяется.
    let _ = tx.send(VinteoEvent::Call { gen: 2, state: CallState::Connected, peer: ADDR.into(), started: Some(Duration::from_secs(5)), fresh: Freshness::Fresh, note: String::new(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.call, CallState::Connected);
    assert_eq!(a.vinteo.call_peer, ADDR);
    // Начало от кодека (5 с назад) — длительность уже не нулевая и без «примерно».
    let d = a.vinteo_duration().unwrap();
    assert!(d.starts_with("00:0") && !d.contains("примерно"), "длительность от кодека: {d}");
    a.vinteo_stop();
}

#[test]
fn app_vinteo_tab_disables_show_hotkeys() {
    let mut a = test_app();
    // Набранный номер слайда сбрасывается при переходе на вкладку ВКС, и ввод
    // (адрес абонента, логин, пароль) не управляет показом.
    a.ui.tab = Tab::Vinteo;
    a.ui.goto_buf = "12".into();
    a.ui.goto_at = Some(Instant::now());
    let ctx = egui::Context::default();
    let view = a.view();
    a.keys(&ctx, &view);
    assert!(a.ui.goto_buf.is_empty(), "незавершённый номер слайда сброшен");
}

#[test]
fn app_vinteo_form_apply_roundtrip_and_bad_url() {
    let mut a = test_app();
    // Сохранение — во временный файл, не в настройки пользователя.
    let dir = temp_dir("apply");
    a.vinteo.cfg_path = Some(dir.join("vinteo_settings.json"));
    a.vinteo.form.base_url = "10.1.2.3".into();
    a.vinteo.form.username = "op".into();
    a.vinteo.form.password = "pw".into();
    a.vinteo.form.poll_interval = "7".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.cfg.base_url.starts_with("http://10.1.2.3"), "адрес нормализован");
    assert_eq!(a.vinteo.cfg.username, "op");
    assert_eq!(a.vinteo.cfg.poll_interval, 7.0);
    assert!(a.vinteo.cfg.credential.is_some(), "пароль зашифрован и сохранён");
    assert!(a.vinteo.form.password.is_empty(), "открытый пароль стёрт из формы");
    // Плохой адрес не применяется.
    a.vinteo.form.base_url = "ws://плохо".into();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.status.contains("Vinteo"));
    a.vinteo_stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn state_error_after_successful_command_keeps_waiting() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    let op = a.vinteo.pending_id;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op, what: VinteoWhat::Call, ok: true, uncertain: false, note: String::new() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::AwaitDial });
    drain_vinteo(&mut a);
    // Первый опрос состояния не удался — данные устарели, но команда не отменяется.
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Idle, peer: String::new(), started: None, fresh: Freshness::Stale, note: "состояние неизвестно: сеть".into(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial);
    assert_eq!(a.vinteo.call_fresh, Freshness::Stale);
}

#[test]
fn recovery_with_same_state_marks_data_fresh() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh.is_fresh(), 5.0));
    let state = a.vinteo.call;
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh == Freshness::Stale, 5.0));
    device.set_online(true);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh.is_fresh(), 5.0), "восстановление снимает устаревание, даже если состояние то же");
    assert_eq!(a.vinteo.call, state);
    a.vinteo_stop();
}

#[test]
fn stale_timer_is_not_shown_as_current_duration() {
    let (mut a, _tx, _req_rx) = app_with_events();
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Stale;
    a.vinteo.call_at = Some((Instant::now() - Duration::from_secs(30), true));
    a.vinteo.call_confirmed_at = Some(Instant::now() - Duration::from_secs(20));
    let text = a.vinteo_duration().unwrap();
    assert!(text.contains("по последним данным"), "{text}");
    assert!(text.contains("00:10"), "показано значение на момент подтверждения: {text}");
    // Свежие данные снова показывают текущую длительность.
    a.vinteo.call_fresh = Freshness::Fresh;
    let text = a.vinteo_duration().unwrap();
    assert!(!text.contains("по последним данным"));
}

#[test]
fn huge_started_duration_does_not_panic() {
    let (mut a, tx, _req_rx) = app_with_events();
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Connected, peer: ADDR.into(), started: Some(Duration::from_secs(u64::MAX)), fresh: Freshness::Fresh, note: String::new(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.call, CallState::Connected);
    let text = a.vinteo_duration().unwrap();
    assert!(text.contains("примерно"), "некорректная длительность не выдаётся за точную: {text}");
}

#[test]
fn device_change_resets_freshness_and_timer() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    assert!(a.vinteo.call_at.is_some());
    a.vinteo_stop();
    assert_eq!(a.vinteo.pending, PendingOp::None);
    assert_eq!(a.vinteo.call_fresh, Freshness::Stale);
}

#[test]
fn availability_matrix_is_shared_by_gui_and_actions() {
    let (mut a, _tx, req_rx) = app_with_events();
    // Готов к вызову, но не к завершению.
    assert!(a.vinteo.can_dial().is_ok());
    assert!(a.vinteo.can_hangup().is_err());
    // Активный вызов с одним участником: вызов запрещён, завершение разрешено.
    a.vinteo.call = CallState::Connected;
    a.vinteo.participants = 1;
    a.vinteo.call_participant = PARTICIPANT.into();
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_ok());
    // В конференции участник не выбирается произвольно.
    a.vinteo.participants = 2;
    assert!(a.vinteo.can_hangup().is_err());
    a.vinteo.participants = 1;
    // Неизвестное состояние — запрещены обе.
    a.vinteo.call = CallState::Unknown;
    a.vinteo.call_fresh = Freshness::Unknown;
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_err());
    // Устаревшее состояние — тоже.
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Stale;
    assert!(a.vinteo.can_hangup().is_err());
    // Нет авторизации при требовании входа.
    a.vinteo.call_fresh = Freshness::Fresh;
    a.vinteo.auth_required = true;
    a.vinteo.auth = AuthState::Unknown;
    assert!(a.vinteo.can_hangup().is_err());
    // Неподтверждённый протокол.
    a.vinteo.auth_required = false;
    a.vinteo.confirmed = false;
    assert!(a.vinteo.can_dial().is_err());
    // Кодек недоступен.
    a.vinteo.confirmed = true;
    a.vinteo.avail = Availability::Offline;
    assert!(a.vinteo.can_dial().is_err());
    // Операция в полёте.
    a.vinteo.avail = Availability::Online;
    a.vinteo.call = CallState::Idle;
    a.vinteo.pending = PendingOp::DialRequest;
    assert!(a.vinteo.can_dial().is_err());
    // Проверка доступна даже во время операции.
    assert!(a.vinteo.can_check().is_ok());
    // Команда через act_vinteo подчиняется тем же правилам: в канал ничего не ушло.
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(req_rx.try_recv().is_err(), "запрещённая команда не отправлена исполнителю");
    // Выключенная интеграция.
    a.vinteo.pending = PendingOp::None;
    a.vinteo.cfg.enabled = false;
    assert!(a.vinteo.can_dial().is_err());
}

#[test]
fn check_rejected_too_often() {
    let (mut a, _tx, req_rx) = app_with_events();
    a.act_vinteo(VinteoAction::Check);
    assert!(req_rx.try_recv().is_ok(), "первая проверка отправлена");
    a.act_vinteo(VinteoAction::Check);
    assert!(req_rx.try_recv().is_err(), "повторная проверка сразу — не отправляется");
    assert!(a.vinteo.status.contains("только что"));
}

#[test]
fn two_instances_merge_different_fields() {
    let dir = temp_dir("merge");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &VinteoConfig::default()).unwrap();
    let a = config::update(&path, |c| c.favorites.push(Favorite { name: "Зал".into(), address: "10.1.1.1".into() })).unwrap();
    let b = config::update(&path, |c| c.credential = Some("blob".into())).unwrap();
    assert_eq!(a.favorites.len(), 1);
    assert!(b.credential.is_some());
    let fin = config::load_from(&path);
    assert_eq!(fin.favorites.len(), 1, "избранное первой копии сохранено");
    assert!(fin.credential.is_some(), "пароль второй копии сохранён");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_updates_do_not_lose_changes() {
    let dir = temp_dir("concurrent");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &VinteoConfig::default()).unwrap();
    let p1 = path.clone();
    let t1 = std::thread::spawn(move || {
        for i in 0..10 {
            config::update(&p1, |c| c.favorites.push(Favorite { name: format!("A{i}"), address: format!("10.0.1.{i}") })).unwrap();
        }
    });
    let p2 = path.clone();
    let t2 = std::thread::spawn(move || {
        for i in 0..10 {
            config::update(&p2, |c| c.favorites.push(Favorite { name: format!("B{i}"), address: format!("10.0.2.{i}") })).unwrap();
        }
    });
    t1.join().unwrap();
    t2.join().unwrap();
    assert_eq!(config::load_from(&path).favorites.len(), 20, "ни одно изменение не потеряно");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enable_toggle_does_not_revert_other_instance_address() {
    let dir = temp_dir("enable");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &VinteoConfig::default()).unwrap();
    config::update(&path, |c| c.base_url = "http://10.9.9.9".into()).unwrap();
    config::update(&path, |c| c.enabled = true).unwrap();
    let fin = config::load_from(&path);
    assert_eq!(fin.base_url, "http://10.9.9.9", "включение не откатило новый адрес");
    assert!(fin.enabled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn repeated_check_is_throttled() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_check_once(&ctx);
    let gen = a.vinteo.gen;
    assert!(a.vinteo.handle.is_some());
    a.vinteo_check_once(&ctx);
    assert_eq!(a.vinteo.gen, gen, "второй диагностический исполнитель не создаётся");
}

#[test]
fn unresolved_belongs_to_origin_not_login() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    // Смена логина на том же origin: неопределённость остаётся.
    a.vinteo.cfg.username = "other".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    disconnect_and_wait(&mut a);
    // Другой origin: старое состояние не блокирует управление другим кодеком.
    a.vinteo.cfg.base_url = "http://other-mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    assert_ne!(a.vinteo.pending, PendingOp::Reconcile, "другой кодек не блокируется");
    disconnect_and_wait(&mut a);
    // Возврат к прежнему origin: неопределённость снова доступна.
    a.vinteo.cfg.base_url = "http://mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    a.vinteo_disconnect();
}

#[test]
fn diagnostic_reports_history_and_freezes_timer() {
    let device = MockDevice::online();
    device.external_call("10.66.66.66");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_check_once(&ctx);
    assert!(wait_until(&mut a, |a| !a.vinteo.diagnostic && a.vinteo.handle.is_none(), 5.0));
    assert_eq!(a.vinteo.last_check_ok, Some(true));
    assert!(!a.vinteo.last_check_text.is_empty());
    assert_eq!(a.vinteo.call, CallState::Connected, "историческое состояние сохранено");
    assert_eq!(a.vinteo.call_fresh, Freshness::Stale, "снимок больше не свежий");
    assert!(!a.vinteo.requested);
    let d1 = a.vinteo_duration().unwrap();
    assert!(d1.contains("по последним данным"), "{d1}");
    std::thread::sleep(Duration::from_millis(1200));
    let d2 = a.vinteo_duration().unwrap();
    assert_eq!(d1, d2, "таймер не продолжает идти после диагностики");
    assert!(a.vinteo.can_dial().is_err() && a.vinteo.can_hangup().is_err());
}

#[test]
fn diagnostic_status_text_is_historical_not_active() {
    let ok = crate::ui_vinteo::diagnostic_status_text(true, AuthState::Authenticated);
    assert!(ok.contains("Последняя проверка") && ok.contains("Постоянное подключение отсутствует"));
    assert!(!ok.contains("Авторизация выполнена"));
    let bad = crate::ui_vinteo::diagnostic_status_text(false, AuthState::Failed);
    assert!(bad.contains("ошибка авторизации") && bad.contains("Постоянное подключение отсутствует"));
    // Формулировка действующей сессии отличается.
    assert_ne!(ok, "Авторизация выполнена");
}

use super::*;

#[test]
fn app_keeps_last_confirmed_call_when_codec_disappears() {
    // Кодек пропал во время разговора: оператор видит последнее подтверждённое
    // состояние (Connected), а не «нет вызова» и не «завершён»; кодеку мы
    // ничего не шлём. Состояние помечено устаревшим — это видно интерфейсу.
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.avail == Availability::Offline && a.vinteo.call_fresh == Freshness::Stale, 5.0));
    assert_eq!(a.vinteo.call, CallState::Connected, "последнее подтверждённое состояние сохранено");
    assert_eq!(device.hangup_count(), 0, "разговор не завершаем сами");
    assert!(!a.vinteo.can_hangup().is_ok(), "при неизвестном состоянии завершать нельзя");
    a.vinteo_stop();
}

#[test]
fn accepted_dial_with_timeout_is_confirmed_by_state() {
    // Кодек фактически принял вызов, но клиент получил тайм-аут: команда не
    // повторяется, а состояние подтверждает вызов.
    let device = MockDevice::online();
    device.set_script(DialScript::AcceptedTimeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: false, uncertain: true, .. })).is_some());
    assert!(call_state(&rx, CallState::Connected, 5.0).is_some(), "вызов подтверждён опросом");
    assert_eq!(device.dial_count(), 1);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn accepted_hangup_with_timeout_is_confirmed_by_state() {
    // Завершение выполнено кодеком, но ответ потерян: повторной команды нет,
    // состояние подтверждает Idle.
    let device = MockDevice::online();
    device.set_hangup_script(HangupScript::AcceptedTimeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, uncertain: true, .. })).is_some());
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some(), "завершение подтверждено опросом");
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(device.hangup_count(), 1, "повторного завершения нет");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn rejected_commands_send_their_own_operation_none() {
    let device = MockDevice::online();
    device.set_password("pw");
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Failed, .. })).expect("нет пароля");
    // Пустой адрес.
    h.send(VinteoRequest::Call { address: String::new(), op: 5, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 5, PendingOp::None), "отказ имеет собственный op=5");
    // Нет авторизации.
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 6, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 6, PendingOp::None));
    assert_eq!(device.dial_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn rejection_does_not_clear_running_operation() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, op: 1, .. })).is_some());
    // Конфликтующая команда получает свой отказ, но op1 остаётся в ожидании.
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 2, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 2, PendingOp::None));
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 3, protocol: CallProtocol::Auto }).unwrap();
    assert!(
        wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, op: 3, ok: false, ref note, .. } if note.contains("не подтверждена"))).is_some(),
        "первая операция всё ещё блокирует новые команды"
    );
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn call_rejected_when_codec_busy_or_state_fails() {
    let device = MockDevice::online();
    device.external_call("10.44.44.44");
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 10, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 10, PendingOp::None), "занятый кодек: отказ разблокирует команду");
    device.external_hangup("конец");
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    let _ = h.send(VinteoRequest::Stop);

    let device2 = MockDevice::online();
    let (h2, rx2) = spawn_mock(&device2, mock_cfg(), None);
    call_state(&rx2, CallState::Idle, 5.0).unwrap();
    device2.fail_state_times(10, "сбой");
    h2.send(VinteoRequest::Call { address: ADDR.into(), op: 11, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx2, 11, PendingOp::None), "ошибка сверки: отказ разблокирует команду");
    assert_eq!(device2.dial_count(), 0);
    let _ = h2.send(VinteoRequest::Stop);
}

#[test]
fn hangup_rejections_send_operation_none() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    // Нет активного вызова.
    h.send(VinteoRequest::HangUp { op: 20, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_operation(&rx, 20, PendingOp::None));
    // Активный вызов, но состояние не читается.
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 21, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    device.fail_state_times(10, "сбой");
    h.send(VinteoRequest::HangUp { op: 22, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_operation(&rx, 22, PendingOp::None));
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn after_rejection_operator_can_call_again() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: String::new(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 1, PendingOp::None));
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 2, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, op: 2, ok: true, .. })).is_some());
    assert_eq!(device.dial_count(), 1);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn gui_unblocks_after_rejected_operation_events() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.pending = PendingOp::DialRequest;
    a.vinteo.pending_id = 77;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op: 77, what: VinteoWhat::Call, ok: false, uncertain: false, note: "кодек занят".into() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op: 77, state: PendingOp::None });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::None, "отказ разблокировал собственную команду");
    assert!(a.vinteo.can_dial().is_ok(), "после отказа можно вызвать снова");
}

#[test]
fn stop_before_dial_prevents_call() {
    let device = MockDevice::online();
    device.set_delays(0, 250, 0, 0, 0); // медленная сверка перед вызовом
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    // Команда уже в работе (сверка состояния), отменяем до dial.
    std::thread::sleep(Duration::from_millis(60));
    h.stop();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Stopped { .. })).is_some());
    assert_eq!(device.dial_count(), 0, "после отмены вызов не отправляется");
    assert!(!device.has_call());
}

#[test]
fn app_blocks_call_when_state_unknown_and_double_press() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    // «Новый» исполнитель: состояние ещё не подтверждено — вызов не делаем.
    a.vinteo.call = CallState::Unknown;
    a.vinteo.call_fresh = Freshness::Unknown;
    assert_eq!(a.vinteo.call, CallState::Unknown);
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(a.vinteo.status.contains("не подтверждено"), "{}", a.vinteo.status);
    assert_eq!(device.dial_count(), 0);
    // Ждём подтверждённого Idle, вызываем; команда в полёте — вторая не уходит.
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle && a.vinteo.call_fresh.is_fresh(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(a.vinteo.pending.busy());
    a.act_vinteo(VinteoAction::HangUp); // pending — защищает от повторного нажатия
    assert!(a.vinteo.status.contains("выполняется"), "двойное нажатие блокируется: {}", a.vinteo.status);
    a.vinteo_stop();
}

#[test]
fn check_done_does_not_clear_call_or_hangup_lock() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.pending = PendingOp::AwaitHangUp;
    a.vinteo.pending_id = 7;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op: 0, what: VinteoWhat::Check, ok: true, uncertain: false, note: String::new() });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitHangUp, "Check не снимает блокировку");
    assert_eq!(a.vinteo.pending_id, 7);
}

#[test]
fn dial_http_accept_still_waits_for_codec_confirmation() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    let op = a.vinteo.pending_id;
    assert!(op > 0);
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op, what: VinteoWhat::Call, ok: true, uncertain: false, note: String::new() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::AwaitDial });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial);
    // Повторный вызов до подтверждения состояния запрещён.
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(a.vinteo.status.contains("выполняется"));
    // Участник появился, но terminal ещё не активен — это не подтверждение.
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Dialing, peer: ADDR.into(), started: None, fresh: Freshness::Fresh, note: String::new(), protocol: "H323".into(), participant: PARTICIPANT.into(), participants: 1 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial, "промежуточное состояние не подтверждает вызов");
    // Активное соединение с нашим участником — подтверждение.
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Connected, peer: ADDR.into(), started: Some(Duration::from_secs(1)), fresh: Freshness::Fresh, note: String::new(), protocol: "H323".into(), participant: PARTICIPANT.into(), participants: 1 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial, "GUI не снимает блокировку сам");
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::None });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::None, "worker подтвердил соединение");
}

#[test]
fn intermediate_idle_does_not_unlock_awaiting_dial() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    let op = a.vinteo.pending_id;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op, what: VinteoWhat::Call, ok: true, uncertain: false, note: String::new() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::AwaitDial });
    drain_vinteo(&mut a);
    // Промежуточный Idle, пока команда ещё обрабатывается кодеком.
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Idle, peer: String::new(), started: None, fresh: Freshness::Fresh, note: String::new(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial, "промежуточный Idle не разрешает новый вызов");
    // Worker по тайм-ауту переводит операцию в сверку — GUI не угадывает сам.
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::Reconcile });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::Reconcile);
    assert!(a.vinteo.can_dial().is_err());
}

#[test]
fn late_command_done_of_previous_operation_is_ignored() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.pending = PendingOp::AwaitDial;
    a.vinteo.pending_id = 10;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op: 9, what: VinteoWhat::Call, ok: false, uncertain: false, note: "старая операция".into() });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial, "запоздалое событие не разблокирует текущую операцию");
}

#[test]
fn hangup_timeout_requires_reconcile_before_new_commands() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Fresh;
    a.vinteo.participants = 1;
    a.vinteo.call_participant = PARTICIPANT.into();
    a.act_vinteo(VinteoAction::HangUp);
    let op = a.vinteo.pending_id;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op, what: VinteoWhat::HangUp, ok: true, uncertain: false, note: String::new() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::AwaitHangUp });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitHangUp);
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::Reconcile });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::Reconcile);
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_err());
    // Автоматически неопределённость не снимается: только worker после Acknowledge.
    a.vinteo.call = CallState::Idle;
    a.vinteo.call_fresh = Freshness::Fresh;
    assert_eq!(a.vinteo.pending, PendingOp::Reconcile);
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::None });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::None);
}

#[test]
fn probe_error_marks_call_state_stale() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh == Freshness::Stale, 5.0));
    assert!(a.vinteo.call_note.contains("неизвестно") || a.vinteo.call_note.contains("сеть"), "причина видна: {}", a.vinteo.call_note);
    a.vinteo_stop();
}

#[test]
fn call_state_error_marks_stale_even_when_probe_ok() {
    // После входа отдельный probe не выполняется: ошибка состояния сама помечает
    // данные устаревшими (страница логина больше не подтверждает актуальность).
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh.is_fresh(), 5.0));
    device.fail_state_times(3, "сбой состояния");
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh == Freshness::Stale, 5.0));
    a.vinteo_stop();
}

#[test]
fn stale_state_blocks_dial_and_hangup() {
    let (mut a, _tx, _req_rx) = app_with_events();
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Stale;
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_err());
    a.vinteo.call = CallState::Idle;
    assert!(a.vinteo.can_dial().is_err(), "устаревший Idle — не разрешение на вызов");
}

#[test]
fn external_hangup_while_offline_is_seen_after_recovery() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh == Freshness::Stale, 5.0));
    device.external_hangup("внешнее завершение");
    device.set_online(true);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle && a.vinteo.call_fresh.is_fresh(), 6.0));
    assert!(a.vinteo.call_note.contains("внешнее"), "причина видна: {}", a.vinteo.call_note);
    assert_eq!(device.hangup_count(), 0, "мы вызов не завершали");
    a.vinteo_stop();
}

#[test]
fn diagnostic_does_not_clear_unresolved_operation() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    let origin = client::origin_key(&a.vinteo.cfg.base_url).unwrap();
    let saved = a.vinteo.unresolved.get(&origin).cloned().unwrap();
    a.vinteo_check_once(&ctx);
    assert!(wait_until(&mut a, |a| !a.vinteo.diagnostic && a.vinteo.handle.is_none(), 5.0));
    assert!(a.vinteo.unresolved.get(&origin).is_some(), "диагностика не снимает неопределённость");
    assert_eq!(a.vinteo.unresolved.get(&origin).unwrap().op, saved.op);
    assert_eq!(a.vinteo.pending, PendingOp::None);
}

#[test]
fn unresolved_operations_are_independent_per_origin() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    let origins = |a: &App| client::origin_key(&a.vinteo.cfg.base_url).unwrap();

    // Кодек A: неопределённый вызов.
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    let origin_a = origins(&a);
    // Эквивалентное представление origin (завершающий слеш) — та же запись.
    assert_eq!(client::origin_key("http://mock/").as_deref(), Some(origin_a.as_str()));
    let op_a = a.vinteo.unresolved.get(&origin_a).unwrap().op;

    // Кодек B: своя неопределённая операция, запись A не затирается.
    a.vinteo.cfg.base_url = "http://b-mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: "10.9.9.9".into() });
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    let origin_b = origins(&a);
    assert_ne!(origin_a, origin_b);
    assert_eq!(a.vinteo.unresolved.len(), 2, "записи двух устройств независимы");
    let op_b = a.vinteo.unresolved.get(&origin_b).unwrap().op;

    // Возврат к A: восстанавливается именно A, Acknowledge удаляет только A.
    a.vinteo.cfg.base_url = "http://mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    assert_eq!(a.vinteo.pending_id, op_a);
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert!(a.vinteo.unresolved.get(&origin_a).is_none());
    assert!(a.vinteo.unresolved.get(&origin_b).is_some(), "запись B сохранена");
    disconnect_and_wait(&mut a);

    // Возврат к B: его Reconcile восстанавливается и снимается отдельно.
    a.vinteo.cfg.base_url = "http://b-mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    assert_eq!(a.vinteo.pending_id, op_b);
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert!(a.vinteo.unresolved.is_empty());
    assert_eq!(device.dial_count(), 2, "переключение устройства не повторяет POST");
    a.vinteo_disconnect();
}

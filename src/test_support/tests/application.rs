use super::*;

/// Новое поле состояния не ломает чтение состояния от старого сервера.
#[test]
fn ppt_focus_backward_compatible() {
    let mut old = serde_json::to_value(StateMsg::default()).unwrap();
    old.as_object_mut().unwrap().remove("ppt_focus");
    let decoded: StateMsg = serde_json::from_value(old).unwrap();
    assert_eq!(decoded.ppt_focus, PptFocus::Unknown);
}

#[test]
fn ppt_focus_roundtrip_and_command() {
    let state = PptFocus::Lost { window: "Microsoft Office".into() };
    let mut msg = StateMsg::default();
    msg.ppt_focus = state.clone();
    let decoded: StateMsg = serde_json::from_str(&serde_json::to_string(&msg).unwrap()).unwrap();
    assert_eq!(decoded.ppt_focus, state);
    let cmd: Cmd = serde_json::from_str(&serde_json::to_string(&Cmd::RestorePptFocus).unwrap()).unwrap();
    assert!(matches!(cmd, Cmd::RestorePptFocus));
}

#[test]
fn shutdown_barrier_waits_for_flags_and_threads() {
    let mut barrier = ShutdownBarrier::new_with_timeout(Duration::from_secs(1));
    assert_eq!(barrier.poll(), ShutdownStatus::Completed, "нечего ждать — сразу готово");

    let mut barrier = ShutdownBarrier::new_with_timeout(Duration::from_secs(1));
    let flag = Arc::new(AtomicBool::new(false));
    barrier.add_flag("Flag", flag.clone());
    assert_eq!(barrier.poll(), ShutdownStatus::Pending);
    flag.store(true, Ordering::SeqCst);
    assert_eq!(barrier.poll(), ShutdownStatus::Completed);

    let mut barrier = ShutdownBarrier::new_with_timeout(Duration::from_secs(1));
    barrier.add_thread("Thread", || std::thread::sleep(Duration::from_millis(30)));
    assert_eq!(barrier.poll(), ShutdownStatus::Pending);
    let deadline = Instant::now() + Duration::from_secs(1);
    while barrier.poll() != ShutdownStatus::Completed && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(barrier.poll(), ShutdownStatus::Completed, "поток завершился — барьер закрыт");
}

#[test]
fn shutdown_barrier_timeout_is_not_completion_and_can_finish_later() {
    let mut barrier = ShutdownBarrier::new_with_timeout(Duration::from_millis(30));
    let flag = Arc::new(AtomicBool::new(false));
    barrier.add_flag("Stuck", flag.clone());
    assert_eq!(barrier.poll(), ShutdownStatus::Pending);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        barrier.poll(),
        ShutdownStatus::TimedOut(vec!["Stuck"]),
        "предел ожидания — не подтверждённое завершение"
    );
    // Повторный опрос не выдаёт TimedOut снова: ожидание можно продолжать.
    assert_eq!(barrier.poll(), ShutdownStatus::Pending);
    flag.store(true, Ordering::SeqCst);
    assert_eq!(barrier.poll(), ShutdownStatus::Completed, "позднее подтверждение принимается");
}

#[test]
fn shutdown_barrier_disconnected_channel_is_not_success() {
    let mut barrier = ShutdownBarrier::new_with_timeout(Duration::from_millis(30));
    let (tx, rx) = std::sync::mpsc::channel();
    barrier.add_done("Broken", rx);
    drop(tx); // канал закрылся без подтверждения
    assert_eq!(barrier.poll(), ShutdownStatus::Pending, "разрыв канала не считается завершением");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(barrier.poll(), ShutdownStatus::TimedOut(vec!["Broken"]));
}

#[test]
fn shutdown_barrier_requires_preview_release_separately() {
    let mut barrier = ShutdownBarrier::new_with_timeout(Duration::from_secs(1));
    let show = Arc::new(AtomicBool::new(true));
    let preview = Arc::new(AtomicBool::new(false));
    barrier.add_flag("PowerPoint", show);
    barrier.add_flag("PreviewPowerPoint", preview.clone());
    assert_eq!(barrier.poll(), ShutdownStatus::Pending, "показ закрыт, предпросмотр — нет");
    preview.store(true, Ordering::SeqCst);
    assert_eq!(barrier.poll(), ShutdownStatus::Completed);
}

#[test]
fn repeated_close_is_cancelled_without_new_barrier() {
    assert_eq!(close_step(false, true, false), CloseStep::CancelAndBegin);
    assert_eq!(
        close_step(false, true, true),
        CloseStep::CancelOnly,
        "повторный крестик отменяется, новый барьер не создаётся"
    );
    assert_eq!(close_step(false, false, true), CloseStep::Ignore);
    assert_eq!(close_step(true, true, true), CloseStep::Ignore, "окно уже закрывается");
    assert_eq!(close_step(true, true, false), CloseStep::Ignore);
}

#[test]
fn shutdown_status_timeout_never_creates_new_runtime() {
    assert_eq!(switch_action(&ShutdownStatus::Completed), SwitchAction::Proceed);
    assert_eq!(switch_action(&ShutdownStatus::Pending), SwitchAction::Wait);
    assert_eq!(
        switch_action(&ShutdownStatus::TimedOut(vec!["PowerPoint"])),
        SwitchAction::Wait,
        "при таймауте новый runtime не создаётся"
    );
    assert_eq!(close_action(&ShutdownStatus::Pending), CloseAction::Wait);
    assert_eq!(close_action(&ShutdownStatus::Completed), CloseAction::Close);
    assert_eq!(
        close_action(&ShutdownStatus::TimedOut(vec!["FleetLab"])),
        CloseAction::Close,
        "приложение можно безопасно закрыть без нового runtime"
    );
}

#[test]
fn controller_shutdown_is_idempotent_and_seen_by_focus_policy() {
    let mut app = crate::test_support::test_app();
    assert!(!app.shutdown_begun);
    let mut barrier = app.begin_shutdown_controller();
    assert!(app.shutdown_begun);
    assert!(app.stage.auto_focus_paused, "авто-фокус выключается на время завершения");
    assert!(!app.show_auto_focus_eligible());
    // Повторный вызов не запускает подсистемы заново и не блокирует.
    let mut again = app.begin_shutdown_controller();
    assert_eq!(again.poll(), ShutdownStatus::Completed);
    let deadline = Instant::now() + Duration::from_secs(2);
    while barrier.poll() != ShutdownStatus::Completed && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(barrier.poll(), ShutdownStatus::Completed, "первое завершение подтвердилось");
}

#[test]
fn controller_startup_forces_pdfium_and_agent_keeps_saved_engine() {
    assert_eq!(
        startup_pdf_engine(fleet::AppMode::Controller, "hayro"),
        "pdfium",
        "сохранённый Hayro не мешает требованию владельца"
    );
    assert_eq!(
        startup_pdf_engine(fleet::AppMode::Agent, "hayro"),
        "hayro",
        "политика PDF-движка Agent не меняется"
    );
}

#[test]
fn controller_initial_width_reaches_operator_wide_layout() {
    assert!(
        CONTROLLER_INITIAL_WIDTH - 52.0 - 20.0 >= ui_operator::OPERATOR_WIDE_MIN_WIDTH,
        "начальная ширина Controller должна открывать все три панели"
    );
    let fitted = fit_initial_size(
        egui::vec2(CONTROLLER_INITIAL_WIDTH, CONTROLLER_INITIAL_HEIGHT),
        egui::vec2(1920.0, 1040.0),
        egui::vec2(640.0, 430.0),
    );
    assert_eq!(fitted.x, CONTROLLER_INITIAL_WIDTH);
    let small = fit_initial_size(
        egui::vec2(CONTROLLER_INITIAL_WIDTH, CONTROLLER_INITIAL_HEIGHT),
        egui::vec2(800.0, 600.0),
        egui::vec2(640.0, 430.0),
    );
    assert!(small.x <= 780.0 && small.y <= 545.0, "окно не выходит за рабочую область");
    assert!(small.x >= 640.0 && small.y >= 430.0, "минимальный размер сохранён");
}

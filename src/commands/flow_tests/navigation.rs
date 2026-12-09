use super::*;

#[test]
fn command_pdf_navigation_clamps_boundaries_and_resets_zoom() {
    let mut a = test_app();
    open_pdf(&mut a, 1, 3);
    a.apply(Cmd::Prev);
    assert_eq!(a.session.show.as_ref().unwrap().page, 0);
    a.apply(Cmd::Next);
    assert_eq!(a.session.show.as_ref().unwrap().page, 1);
    a.apply(Cmd::Zoom { step: 1 });
    assert!(a.session.show.as_ref().unwrap().zoom > 1.0);
    a.apply(Cmd::Next);
    assert_eq!(a.session.show.as_ref().unwrap().page, 2);
    assert_eq!(a.session.show.as_ref().unwrap().zoom, 1.0);
    a.apply(Cmd::Next);
    assert_eq!(a.session.show.as_ref().unwrap().page, 2);
    a.apply(Cmd::GoTo { page: usize::MAX });
    assert_eq!(a.session.show.as_ref().unwrap().page, 2);
    a.apply(Cmd::GoTo { page: 0 });
    assert_eq!(a.session.show.as_ref().unwrap().page, 0);
}

#[test]
fn command_zoom_and_pan_never_expose_area_outside_pdf() {
    let mut a = test_app();
    open_pdf(&mut a, 1, 1);
    for _ in 0..20 { a.apply(Cmd::Zoom { step: 1 }); }
    assert_eq!(a.session.show.as_ref().unwrap().zoom, 4.0);
    for _ in 0..25 { a.apply(Cmd::Pan { dx: 1, dy: -1 }); }
    let view = a.slide_view();
    assert!(view[0] >= 0.0 && view[1] >= 0.0, "{view:?}");
    assert!(view[2] <= 1.0 && view[3] <= 1.0, "{view:?}");
    a.apply(Cmd::Zoom { step: 0 });
    assert_eq!(a.session.show.as_ref().unwrap().zoom, 1.0);
    assert_eq!(a.session.show.as_ref().unwrap().center, (0.5, 0.5));
    assert_eq!(a.slide_view(), [0.0, 0.0, 1.0, 1.0]);
}

#[test]
fn single_escape_does_not_close_powerpoint() {
    let mut a = test_app();
    stage8_ppt(&mut a, 961);
    a.stage.visible = true;
    a.esc_press();
    assert!(a.session.show.is_some(), "одиночный Esc не закрывает PowerPoint");
    a.esc_press();
    assert!(a.session.show.is_none(), "двойной Esc закрывает PowerPoint");
}

#[test]
fn ui_thumbnail_window_includes_previous_current_two_ahead() {
    assert!(!thumb_near(0, 2));
    assert!(thumb_near(1, 2));
    assert!(thumb_near(2, 2));
    assert!(thumb_near(3, 2));
    assert!(thumb_near(4, 2));
    assert!(!thumb_near(5, 2));
}

#[test]
fn ui_goto_number_uses_one_based_slide_numbers() {
    let mut a = test_app();
    open_pdf(&mut a, 10, 8);
    let view = a.view();
    a.goto_number("3", &view);
    assert_eq!(a.session.show.as_ref().unwrap().page, 2);
    a.goto_number("8", &view);
    assert_eq!(a.session.show.as_ref().unwrap().page, 7);
    a.goto_number("1", &view);
    assert_eq!(a.session.show.as_ref().unwrap().page, 0);
}

#[test]
fn ui_goto_number_rejects_zero_oversized_and_nonnumeric_input() {
    let mut a = test_app();
    open_pdf(&mut a, 10, 5);
    let view = a.view();
    for invalid in ["0", "6", "-1", "xyz", "999999999999999999999"] {
        a.goto_number(invalid, &view);
        assert!(a.ui.status.contains("Нет слайда"));
        assert_eq!(a.session.show.as_ref().unwrap().page, 0);
    }
    a.ui.status.clear();
    a.goto_number("", &view);
    assert!(a.ui.status.is_empty());
}

#[test]
fn ui_goto_typed_buffers_digits_until_enter_and_clears_them() {
    let mut a = test_app();
    open_pdf(&mut a, 10, 30);
    let view = a.view();
    assert!(!a.goto_typed("1", false, &view));
    assert!(!a.goto_typed("2", false, &view));
    assert_eq!(a.ui.goto_buf, "12");
    assert_eq!(a.session.show.as_ref().unwrap().page, 0);
    assert!(a.goto_typed("", true, &view));
    assert_eq!(a.session.show.as_ref().unwrap().page, 11);
    assert!(a.ui.goto_buf.is_empty());
}

#[test]
fn ui_goto_typed_limits_length_and_discards_expired_buffer() {
    let mut a = test_app();
    let view = stage7_remote_pdf(0, 999);
    assert!(!a.goto_typed("123456", false, &view));
    assert_eq!(a.ui.goto_buf, "1234");
    a.ui.goto_at = Some(Instant::now() - GOTO_TIMEOUT - Duration::from_secs(1));
    assert!(!a.goto_typed("7", false, &view));
    assert_eq!(a.ui.goto_buf, "7");
}

#[test]
fn ui_draw_preview_pdf_first_middle_and_last_pages() {
    for (page, pages, zoom) in [(0, 5, 1.0), (2, 5, 2.0), (4, 5, 4.0)] {
        let mut a = test_app();
        a.net.connected = true;
        a.net.remote = stage7_remote_pdf(page, pages);
        a.net.remote.zoom = zoom;
        a.net.remote.view = [0.25, 0.25, 0.75, 0.75];
        stage7_frame(&mut a, |a, ui, state| a.preview_bar(ui, state));
        assert!(a.session.show.is_none());
    }
}

#[test]
fn ui_draw_preview_ignores_inactive_presentation() {
    let mut a = test_app();
    stage7_frame(&mut a, |a, ui, state| a.preview_bar(ui, state));
    assert!(a.render.previews.is_empty());
}

#[test]
fn ui_draw_preview_media_icons_and_zoom_panel() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote = stage7_remote_pdf(1, 5);
    a.net.remote.items[0].kind = "PPTX".into();
    a.net.remote.media = vec![
        stage7_media(1, 0, true),
        stage7_media(2, 1, true),
        stage7_media(3, 2, false),
        stage7_media(4, 3, false),
    ];
    a.net.remote.zoom = 2.0;
    a.net.remote.view = [0.1, 0.2, 0.8, 0.9];
    stage7_frame(&mut a, |a, ui, state| a.preview_bar(ui, state));
    assert!(a.ui.confirm.is_none());
}

#[test]
fn ui_draw_zoom_panel_when_zooming_is_and_is_not_possible() {
    for zoom in [1.0, 1.5, 4.0] {
        let mut a = test_app();
        a.net.connected = true;
        a.net.remote = stage7_remote_pdf(1, 6);
        a.net.remote.zoom = zoom;
        a.net.remote.view = if zoom > 1.0 { [0.1, 0.1, 0.9, 0.9] } else { [0.0, 0.0, 1.0, 1.0] };
        stage7_frame(&mut a, |a, ui, state| a.zoom_panel(ui, state));
    }
}

#[test]
fn ui_keyboard_navigation_next_prev_zoom_and_home_end() {
    let state = stage7_remote_pdf(3, 10);
    let keys = [
        egui::Key::ArrowDown, egui::Key::ArrowUp,
        egui::Key::Plus, egui::Key::Minus,
        egui::Key::Home, egui::Key::End, egui::Key::Space,
    ];
    let cmds = stage7_key_commands(&state, &keys, egui::Modifiers::NONE);
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Next)));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Prev)));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Zoom { step: 1 })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Zoom { step: -1 })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::GoTo { page: 0 })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::GoTo { page: usize::MAX })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Play)));
}

#[test]
fn ui_keyboard_ctrl_arrows_pan_instead_of_changing_slides() {
    let state = stage7_remote_pdf(2, 6);
    let mods = egui::Modifiers { ctrl: true, ..Default::default() };
    let cmds = stage7_key_commands(&state, &[
        egui::Key::ArrowLeft, egui::Key::ArrowRight,
        egui::Key::ArrowUp, egui::Key::ArrowDown,
    ], mods);
    assert_eq!(cmds.len(), 4);
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Pan { dx: -1, dy: 0 })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Pan { dx: 1, dy: 0 })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Pan { dx: 0, dy: -1 })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Pan { dx: 0, dy: 1 })));
    assert!(!cmds.iter().any(|c| matches!(c, Cmd::Next | Cmd::Prev)));
}

#[test]
fn ui_keyboard_shift_number_opens_only_ready_item_and_shift_zero_closes() {
    let mut state = stage7_remote_pdf(0, 5);
    state.items.push(ItemInfo { id: 20, name: "loading".into(), ready: false, ..Default::default() });
    let mods = egui::Modifiers { shift: true, ..Default::default() };
    let cmds = stage7_key_commands(&state, &[
        egui::Key::Num1, egui::Key::Num2, egui::Key::Num0,
    ], mods);
    assert_eq!(cmds.len(), 2);
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Open { id: 10 })));
    assert!(cmds.iter().any(|c| matches!(c, Cmd::Close)));
}

#[test]
fn ui_keyboard_without_active_show_ignores_slide_arrows_and_esc() {
    let state = StateMsg::default();
    let cmds = stage7_key_commands(&state, &[
        egui::Key::ArrowRight, egui::Key::ArrowLeft,
        egui::Key::Escape, egui::Key::Space,
    ], egui::Modifiers::NONE);
    assert!(cmds.is_empty());
}

#[test]
fn presentation_group_nav_takes_priority_over_independent_local_show() {
    let mut app = test_app();
    app.show_service
        .transitional_mut().start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    open_pdf(&mut app, 32, 5);
    let local_page = app.session.show.as_ref().unwrap().page;
    app.presentation_next();
    assert_eq!(
        app.show_service.active().unwrap().target_slide,
        crate::material::ShowPosition::Indexed(2)
    );
    assert_eq!(app.session.show.as_ref().unwrap().page, local_page);
}

#[test]
fn local_powerpoint_ignores_stale_click_from_previous_slide_and_generation() {
    let mut app = test_app();
    stage8_ppt(&mut app, 7);
    let gen = app.session.show_gen;
    stage8_out(&mut app, Out::Ppt { gen, ev: ppt::PptEvent::Pos(1, 2) });
    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 1, click_index: Some(0), click_count: Some(0) }
    });
    let first = app.preview_navigation_availability(&app.local_state());
    assert_eq!((first.prev, first.next), (false, true));

    // Переход на последний слайд: старый шаг 0/0 не должен отключать Next.
    stage8_out(&mut app, Out::Ppt { gen, ev: ppt::PptEvent::Pos(2, 2) });
    assert!(app.ppt.click.is_none(), "шаг предыдущего слайда сброшен");
    let unknown = app.preview_navigation_availability(&app.local_state());
    assert_eq!(
        (unknown.prev, unknown.next),
        (true, true),
        "неизвестный шаг не считается нулевым и не блокирует переход"
    );

    // Запоздавшее событие предыдущего слайда не принимается.
    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 1, click_index: Some(0), click_count: Some(0) }
    });
    assert!(app.ppt.click.is_none(), "событие чужого слайда проигнорировано");

    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 2, click_index: Some(0), click_count: Some(0) }
    });
    assert!(!app.preview_navigation_availability(&app.local_state()).next);

    // Новый материал и поколение: прежний шаг не применяется.
    stage8_ppt(&mut app, 8);
    let next_gen = app.session.show_gen;
    assert_ne!(gen, next_gen);
    app.session.show.as_mut().unwrap().pages = 1;
    let new_material = app.preview_navigation_availability(&app.local_state());
    assert_eq!(
        (new_material.prev, new_material.next),
        (true, true),
        "шаг старого поколения не блокирует новый материал"
    );
}

#[test]
fn local_pdf_buttons_keep_page_boundaries() {
    let mut app = test_app();
    open_pdf(&mut app, 34, 3);
    let first = app.preview_navigation_availability(&app.local_state());
    assert_eq!((first.prev, first.next), (false, true));
    app.session.show.as_mut().unwrap().page = 2;
    let last = app.preview_navigation_availability(&app.local_state());
    assert_eq!((last.prev, last.next), (true, false));
}

#[test]
fn command_removing_active_item_closes_show_but_keeps_other_items() {
    let mut a = test_app();
    open_pdf(&mut a, 10, 6);
    a.session.items.push(pdf_item(20, 3));
    a.apply(Cmd::Remove { id: 10 });
    assert!(a.session.show.is_none());
    assert_eq!(a.session.items.len(), 1);
    assert_eq!(a.session.items[0].id, 20);
    assert!(a.stage.visible);
}

#[test]
fn fix4_closing_blocks_new_open_and_keeps_runtime_identity() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    a.ppt.closing = Some(PptClosing {
        gen,
        path: None,
        started: Instant::now(),
        attempts: 1,
        retry_at: Some(Instant::now() + Duration::from_millis(750)),
        recovery_at: None,
    });
    a.session.items.push(Item {
        id: 970,
        name: "next.pptx".into(),
        kind: "PPTX".into(),
        src: std::env::temp_dir().join("fix4_next.pptx"),
        pdf: None,
        pages: 3,
        status: Status::Ready,
        slides: None,
        repeat: false,
        linked: Vec::new(),
    });
    a.apply(Cmd::Open { id: 970 });
    assert_eq!(a.session.show.as_ref().map(|show| show.gen), Some(gen));
    assert_eq!(a.ppt.pending_open, Some(970));
    assert!(a.ppt.closing.is_some(), "Closing сохраняет идентичность runtime");
}

#[test]
fn fix4_finish_closing_releases_show_and_runs_pending_open() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    a.ppt.closing = Some(PptClosing {
        gen,
        path: None,
        started: Instant::now(),
        attempts: 1,
        retry_at: None,
        recovery_at: None,
    });
    a.ppt.pending_open = Some(971);
    a.session.items.push(Item {
        id: 971,
        name: "after.pptx".into(),
        kind: "PPTX".into(),
        src: std::env::temp_dir().join("fix4_after.pptx"),
        pdf: None,
        pages: 3,
        status: Status::Ready,
        slides: None,
        repeat: false,
        linked: Vec::new(),
    });
    assert!(a.finish_ppt_close(gen));
    assert!(a.ppt.closing.is_none());
    assert!(a.ppt.closed_gens.contains(&gen));
    assert_eq!(a.session.show.as_ref().map(|show| show.id), Some(971));
}

#[test]
fn activation_confirmation_from_previous_generation_is_ignored() {
    let mut a = test_app();
    com_waiting(&mut a, 17);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt {
        gen: gen - 1,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 17, result: Ok(()) },
    });
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::WaitingComActivation { request_id: 17, .. }));
    assert_eq!(a.ppt.activate_seq, 0, "устаревшее подтверждение не активирует новый показ");
}

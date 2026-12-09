use super::*;

#[test]
fn command_local_state_marks_ready_preparing_and_failed_items() {
    let mut a = test_app();
    a.session.items.push(pdf_item(1, 3));
    a.session.items.push(Item { status: Status::Preparing, ..pdf_item(2, 5) });
    a.session.items.push(Item { status: Status::Error("bad PDF".into()), ..pdf_item(3, 2) });
    let state = a.local_state();
    assert_eq!(state.items.len(), 3);
    assert!(state.items[0].ready);
    assert!(!state.items[1].ready);
    assert!(state.items[1].status.contains("обработка"));
    assert!(!state.items[2].ready);
    assert!(state.items[2].status.contains("bad PDF"));
    assert!(state.active.is_none());
}

#[test]
fn controller_mode_switch_request_does_not_change_current_mode_before_confirmation() {
    let mut a = test_app();
    let before = a.cfg.app_mode.clone();
    a.request_mode_switch(fleet::AppMode::Agent);
    assert_eq!(a.switch_to, Some(fleet::AppMode::Agent));
    assert_eq!(a.mode, fleet::AppMode::Controller);
    assert_eq!(a.cfg.app_mode, before, "режим сохраняется только после фактического переключения");
    assert!(a.ui.status.contains("Переключение режима"));
}

#[test]
fn esc_autorepeat_is_not_a_second_press() {
    let mut held = false;
    assert!(crate::esc_key_edge(true, false, &mut held), "первое нажатие");
    assert!(!crate::esc_key_edge(true, false, &mut held), "автоповтор удержания");
    assert!(!crate::esc_key_edge(true, false, &mut held), "автоповтор удержания");
    assert!(!crate::esc_key_edge(false, true, &mut held));
    assert!(crate::esc_key_edge(true, false, &mut held), "новое нажатие после отпускания");
}

#[test]
fn ui_time_renders_unknown_duration_and_hours_without_truncating() {
    assert_eq!(audio_time(0, 0), "00:00");
    assert_eq!(audio_time(59, 0), "00:59");
    assert_eq!(audio_time(61, 125), "01:01 / 02:05");
    assert_eq!(audio_time(3601, 7200), "60:01 / 120:00");
}

#[test]
fn ui_now_playing_silent_and_paused_have_distinct_labels() {
    let mut a = AudioInfo::default();
    assert!(now_playing(&a).is_none());
    a.tracks.push(net::TrackInfo { id: 7, name: "Марш".into() });
    a.current = Some(7);
    a.state = AudioState::Paused;
    let (label, color) = now_playing(&a).unwrap();
    assert!(label.contains("Марш") && label.contains("паузе"));
    assert_eq!(color, BLUE);
}

#[test]
fn ui_now_playing_music_and_fade_have_expected_presentation() {
    let mut a = AudioInfo::default();
    a.current = Some(9);
    a.tracks.push(net::TrackInfo { id: 9, name: "Вальс".into() });
    a.pos = 81;
    a.dur = 245;
    a.state = AudioState::Playing;
    let (label, color) = now_playing(&a).unwrap();
    assert!(label.contains("Вальс") && label.contains("01:21 / 04:05"));
    assert_eq!(color, GREEN);
    a.state = AudioState::Stopping;
    let (label, color) = now_playing(&a).unwrap();
    assert!(label.contains("затихает"));
    assert_eq!(color, GRAY);
}

#[test]
fn ui_now_playing_insertion_overrides_music_only_while_active() {
    let mut a = AudioInfo::default();
    a.tracks = vec![
        net::TrackInfo { id: 1, name: "Фон".into() },
        net::TrackInfo { id: 2, name: "Фанфары".into() },
    ];
    a.current = Some(1);
    a.state = AudioState::Playing;
    a.insert = Some(2);
    a.insert_state = AudioState::Playing;
    a.insert_pos = 4;
    a.insert_dur = 20;
    let (label, color) = now_playing(&a).unwrap();
    assert!(label.contains("Вставка: Фанфары 00:04 / 00:20"));
    assert_eq!(color, INSERT);
    a.insert_state = AudioState::Stopped;
    assert!(now_playing(&a).unwrap().0.contains("Фон"));
}

#[test]
fn ui_now_playing_unknown_track_does_not_panic() {
    let mut a = AudioInfo::default();
    a.current = Some(999);
    a.state = AudioState::Playing;
    assert!(now_playing(&a).unwrap().0.starts_with("Музыка:"));
}

#[test]
fn ui_thumbnail_window_handles_page_zero() {
    assert!(thumb_near(0, 0));
    assert!(thumb_near(1, 0));
    assert!(thumb_near(2, 0));
    assert!(!thumb_near(3, 0));
}

#[test]
fn ui_draw_local_presentations_with_badges_and_selection() {
    let mut a = test_app();
    a.session.items.push(pdf_item(11, 5));
    a.session.items.push(Item { status: Status::Preparing, ..pdf_item(12, 0) });
    a.session.items.push(Item { status: Status::Error("Неверный формат".into()), ..pdf_item(13, 0) });
    a.session.items.push(Item { kind: "ВИДЕО".into(), repeat: true, linked: vec!["x.mp4".into()], ..pdf_item(14, 0) });
    a.ui.selected = Some(12);
    stage7_frame(&mut a, |a, ui, state| {
        a.list(ui, state);
        a.bottom_bar(ui, state);
    });
    assert_eq!(a.ui.selected, Some(12));
}

#[test]
fn ui_draw_bottom_bar_countdown_running_and_stopped() {
    for running in [false, true] {
        let mut a = test_app();
        a.net.connected = true;
        a.net.remote.screen = Screen::Timer;
        a.net.remote.timer.countdown = true;
        a.net.remote.timer.total = 65;
        a.net.remote.timer.running = running;
        a.net.remote.timer.elapsed = 30_000;
        stage7_frame(&mut a, |a, ui, state| a.bottom_bar(ui, state));
        assert_eq!(a.net.remote.timer.total, 65);
    }
}

#[test]
fn ui_draw_bottom_bar_stopwatch_overtime_and_clock() {
    for (countdown, elapsed) in [(false, 4_500), (true, 190_000)] {
        let mut a = test_app();
        a.net.connected = true;
        a.net.remote.screen = Screen::Timer;
        a.net.remote.timer.countdown = countdown;
        a.net.remote.timer.total = 120;
        a.net.remote.timer.elapsed = elapsed;
        stage7_frame(&mut a, |a, ui, state| a.bottom_bar(ui, state));
    }
    let mut a = test_app();
    a.stage.screen = Screen::Clock;
    stage7_frame(&mut a, |a, ui, state| a.bottom_bar(ui, state));
}

#[test]
fn ui_draw_help_window() {
    let mut a = test_app();
    a.ui.help_open = true;
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.help_window(&ctx); });
    assert!(a.ui.help_open);
}

#[test]
fn ui_draw_confirmation_dialog_without_clicking_buttons() {
    let mut a = test_app();
    a.ui.confirm = Some(("Очистить список?".into(), "Очистить", Cmd::Clear));
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.confirm_window(&ctx); });
    assert!(a.ui.confirm.is_some());
}

#[test]
fn ui_draw_media_labels_for_playing_paused_stopped_and_unstarted() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote = stage7_remote_pdf(0, 5);
    let media = vec![
        stage7_media(1, 0, true),
        stage7_media(2, 1, false),
        stage7_media(3, 2, true),
        stage7_media(4, 3, false),
    ];
    stage7_frame(&mut a, |a, ui, _| a.media_list(ui, &media));
}

#[test]
fn presentation_arrows_route_group_first_and_one_press_one_step() {
    let mut group = test_app();
    group
        .show_service
        .transitional_mut().start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    assert!(press_presentation_arrow(&mut group, egui::Key::ArrowRight));
    assert_eq!(
        group.show_service.active().unwrap().target_slide,
        crate::material::ShowPosition::Indexed(2),
        "одно нажатие — один шаг группы"
    );
    assert!(press_presentation_arrow(&mut group, egui::Key::ArrowLeft));
    assert_eq!(
        group.show_service.active().unwrap().target_slide,
        crate::material::ShowPosition::Indexed(1)
    );

    let mut local = test_app();
    open_pdf(&mut local, 31, 5);
    assert!(press_presentation_arrow(&mut local, egui::Key::ArrowRight));
    assert_eq!(local.session.show.as_ref().unwrap().page, 1);
    assert!(press_presentation_arrow(&mut local, egui::Key::ArrowLeft));
    assert_eq!(local.session.show.as_ref().unwrap().page, 0);
}

#[test]
fn presentation_arrows_do_not_change_slides_while_typing() {
    let mut app = test_app();
    open_pdf(&mut app, 33, 5);
    let ctx = egui::Context::default();
    let mut text = String::new();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add(egui::TextEdit::singleline(&mut text)).request_focus();
        });
    });
    let mut raw = egui::RawInput::default();
    raw.events = vec![egui::Event::Key {
        key: egui::Key::ArrowRight,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE
    }];
    let mut handled = false;
    let _ = ctx.run(raw, |ctx| handled = app.handle_presentation_arrows(ctx));
    assert!(!handled, "стрелка в поле ввода не является навигацией показа");
    assert_eq!(app.session.show.as_ref().unwrap().page, 0);
}

#[test]
fn local_powerpoint_buttons_follow_animation_steps_at_slide_boundaries() {
    let mut app = test_app();
    stage8_ppt(&mut app, 7);
    let gen = app.session.show_gen;
    stage8_out(&mut app, Out::Ppt { gen, ev: ppt::PptEvent::Pos(1, 3) });
    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 1, click_index: Some(0), click_count: Some(3) }
    });
    let first = app.preview_navigation_availability(&app.local_state());
    assert!(!first.prev, "на первом слайде до анимаций назад нельзя");
    assert!(first.next, "на первом слайде есть следующий шаг анимации");

    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 1, click_index: Some(2), click_count: Some(3) }
    });
    let stepped = app.preview_navigation_availability(&app.local_state());
    assert!(stepped.prev, "после нескольких шагов можно вернуться назад");
    assert!(stepped.next, "остался ещё один шаг анимации");

    stage8_out(&mut app, Out::Ppt { gen, ev: ppt::PptEvent::Pos(3, 3) });
    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 3, click_index: Some(1), click_count: Some(3) }
    });
    let last_remaining = app.preview_navigation_availability(&app.local_state());
    assert!(last_remaining.prev);
    assert!(last_remaining.next, "на последнем слайде остались анимации");

    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 3, click_index: Some(3), click_count: Some(3) }
    });
    let last_done = app.preview_navigation_availability(&app.local_state());
    assert!(last_done.prev);
    assert!(!last_done.next, "после последней анимации последнего слайда вперёд нельзя");
}

#[test]
fn local_single_slide_powerpoint_buttons_use_actual_animation_step() {
    let mut app = test_app();
    stage8_ppt(&mut app, 7);
    let gen = app.session.show_gen;
    stage8_out(&mut app, Out::Ppt { gen, ev: ppt::PptEvent::Pos(1, 1) });
    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 1, click_index: Some(0), click_count: Some(2) }
    });
    let first = app.preview_navigation_availability(&app.local_state());
    assert_eq!((first.prev, first.next), (false, true));

    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 1, click_index: Some(2), click_count: Some(2) }
    });
    let done = app.preview_navigation_availability(&app.local_state());
    assert_eq!((done.prev, done.next), (true, false));

    stage8_out(&mut app, Out::Ppt {
        gen,
        ev: ppt::PptEvent::Click { slide: 1, click_index: Some(0), click_count: Some(0) }
    });
    let none = app.preview_navigation_availability(&app.local_state());
    assert_eq!(
        (none.prev, none.next),
        (false, false),
        "единственный слайд без анимаций не должен листаться"
    );
}

#[test]
fn ui_typing_digits_ignores_modifiers_and_detects_enter() {
    for (mods, expected) in [
        (egui::Modifiers::NONE, "123"),
        (egui::Modifiers { shift: true, ..Default::default() }, ""),
        (egui::Modifiers { ctrl: true, ..Default::default() }, ""),
        (egui::Modifiers { alt: true, ..Default::default() }, ""),
    ] {
        let ctx = egui::Context::default();
        let mut input = egui::RawInput::default();
        input.modifiers = mods;
        input.events = vec![
            egui::Event::Text("a1b2c3".into()),
            egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: mods },
        ];
        let mut actual = (String::new(), false);
        let _ = ctx.run(input, |ctx| actual = typed_digits(ctx));
        assert_eq!(actual.0, expected);
        assert!(actual.1);
    }
}

#[test]
fn ui_monitor_label_marks_primary_display_and_dimensions() {
    let main = display::Monitor {
        device: "DISPLAY_PRIMARY".into(), rect: (0, 0, 1920, 1080), primary: true,
    };
    let second = display::Monitor {
        device: "DISPLAY_OTHER".into(), rect: (1920, 0, 2560, 1440), primary: false,
    };
    let p = main.label(1);
    let s = second.label(2);
    assert!(p.contains("1920x1080") && p.contains("основной"));
    assert!(s.contains("2560x1440") && !s.contains("основной"));
}

#[test]
fn command_move_reorders_without_losing_items_or_ids() {
    let mut a = test_app();
    for id in [10, 20, 30] { a.session.items.push(pdf_item(id, 3)); }
    a.apply(Cmd::Move { id: 20, up: true });
    assert_eq!(a.session.items.iter().map(|it| it.id).collect::<Vec<_>>(), vec![20, 10, 30]);
    a.apply(Cmd::Move { id: 20, up: false });
    assert_eq!(a.session.items.iter().map(|it| it.id).collect::<Vec<_>>(), vec![10, 20, 30]);
}

#[test]
fn redesign_tabs_keep_controls_inside_standard_window() {
    for tab in [Tab::List, Tab::Player, Tab::Vinteo, Tab::Agents, Tab::Settings] {
        let mut app = test_app();
        app.ui.tab = tab;
        app.operator.local_controls_open = true;
        app.net.connected = true;
        app.net.remote = stage7_remote_pdf(0, 3);
        app.net.remote.items[0].name = "Очень длинное название презентации ".repeat(20);
        app.cfg.name = "Очень длинное название сервера ".repeat(20);
        app.ui.selected = Some(10);
        let ctx = app.ctx.clone();
        configure_operator_style(&ctx);
        let before = serde_json::to_string(&app.net.remote).unwrap();
        let mut texts = Vec::new();
        for _ in 0..3 {
            let view = app.view();
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(750.0, 650.0))),
                ..Default::default()
            }, |ctx| {
                egui::SidePanel::left("redesign_nav").show(ctx, |ui| app.sidebar(ui, false));
                egui::TopBottomPanel::top("redesign_top").show(ctx, |ui| app.top_bar(ui));
                egui::TopBottomPanel::bottom("redesign_bottom").show(ctx, |ui| app.bottom_bar(ui, &view));
                egui::CentralPanel::default().show(ctx, |ui| {
                    app.tab_row(ui, &view);
                    match tab {
                        Tab::List => app.list(ui, &view),
                        Tab::Player => app.player_panel(ui, &view),
                        Tab::Vinteo => app.vinteo_panel(ui),
                        Tab::Agents => app.fleet_controller_panel(ui),
                        Tab::Settings => app.settings_panel(ui),
                    }
                });
            });
            texts.clear();
            for shape in &output.shapes { stage20_text_rects(&shape.shape, &mut texts); }
        }
        for label in [
            "▶ Показать", "■ Закрыть показ", "Фон", "Часы", "Таймер",
            "Презентации", "Плеер", "ВКС", "Агенты", "Настройки",
        ] {
            let (_, rect) = texts.iter().find(|(text, _)| text == label).expect(label);
            assert!(rect.left() >= 0.0 && rect.right() <= 751.0, "{label}: {rect:?}");
            assert!(rect.top() >= 0.0 && rect.bottom() <= 651.0, "{label}: {rect:?}");
        }
        assert!(
            !texts.iter().any(|(text, _)| text == "Сеть"),
            "вкладка старого сетевого подключения отсутствует"
        );
        assert_eq!(app.ui.selected, Some(10));
        assert_eq!(serde_json::to_string(&app.net.remote).unwrap(), before, "отрисовка не меняет удалённое состояние");
    }
}

#[test]
fn gui89_material_rows_fit_at_supported_dpi() {
    for (width, height) in [(1280.0, 720.0), (1366.0, 768.0), (1920.0, 1080.0), (2560.0, 1440.0)] {
        for scale in [1.0, 1.25, 1.5] {
            let mut app = test_app();
            let mut view = stage7_remote_pdf(0, 3);
            let first = view.items[0].clone();
            for id in 11..41 {
                view.items.push(ItemInfo { id, name: format!("Материал {id}.pdf"), ..first.clone() });
            }
            let ctx = app.ctx.clone();
            configure_operator_style(&ctx);
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width / scale, height / scale));
            let out = ctx.run(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| app.list(ui, &view));
            });
            let mut labels = Vec::new();
            for shape in &out.shapes { stage20_text_rects(&shape.shape, &mut labels); }
            let row = |name: &str| labels.iter().find(|(text, _)| text == name).expect("видимая строка").1;
            let a = row("Материал 11.pdf");
            let b = row("Материал 12.pdf");
            assert!((27.0..=30.5).contains(&(b.top() - a.top())));
            assert!(!a.intersects(b) && rect.contains(a.min) && rect.contains(b.max));
        }
    }
}

#[test]
fn reveal_retry_is_bounded_and_keeps_transient_window_alive() {
    assert_eq!(reveal_retry_delay(Duration::ZERO), Some(REVEAL_RETRY));
    assert_eq!(
        reveal_retry_delay(REVEAL_CONFIRM_TIMEOUT - Duration::from_millis(1)),
        Some(REVEAL_RETRY)
    );
    assert_eq!(reveal_retry_delay(REVEAL_CONFIRM_TIMEOUT), None);
    assert_eq!(reveal_retry_delay(Duration::from_secs(5)), None);
}

#[test]
fn stale_ready_event_does_not_move_new_generation() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen: gen - 1, ev: ppt::PptEvent::Ready(9, 77) });
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::PreparingPowerPoint));
    assert_eq!(stage8_ppt_info(&a).hwnd, 0);
    assert_eq!(a.session.show.as_ref().unwrap().pages, 6);
}

#[test]
fn win32_activation_is_impossible_before_com_completion() {
    let mut a = test_app();
    com_waiting(&mut a, 11);
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(
        matches!(stage8_ppt_info(&a).phase, PptPhase::WaitingComActivation { request_id: 11, .. }),
        "Win32-активация не начинается до ActivateCompleted"
    );
    assert!(!matches!(a.ppt.focus, PptFocus::Ok));
}

#[test]
fn failed_com_completion_allows_controlled_win32_fallback() {
    let mut a = test_app();
    com_waiting(&mut a, 13);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 13, result: Err("PowerPoint занят".into()) },
    });
    assert!(
        matches!(stage8_ppt_info(&a).phase, PptPhase::ActivatingFocus { .. }),
        "завершившаяся ошибкой COM-операция разрешает Win32 fallback"
    );
}

#[test]
fn com_activation_timeout_does_not_start_parallel_activation() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let now = Instant::now();
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::WaitingComActivation {
            request_id: 14,
            since: now - COM_ACTIVATION_TIMEOUT - Duration::from_millis(1),
        };
    }
    a.ppt.activation_in_flight = Some(14);
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(a.session.show.is_some(), "таймаут не закрывает видимый показ");
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::Shown));
    assert!(matches!(a.ppt.focus, PptFocus::RestoreFailed { .. }));
    assert_eq!(
        a.ppt.activation_in_flight,
        Some(14),
        "таймаут не освобождает занятую COM-операцию"
    );
}

#[test]
fn late_com_completion_after_timeout_is_ignored_but_releases_busy() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let now = Instant::now();
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::WaitingComActivation {
            request_id: 15,
            since: now - COM_ACTIVATION_TIMEOUT - Duration::from_millis(1),
        };
    }
    a.ppt.activation_in_flight = Some(15);
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::Shown));
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 15, result: Ok(()) },
    });
    assert!(
        matches!(stage8_ppt_info(&a).phase, PptPhase::Shown),
        "запоздалое подтверждение не запускает повторную активацию"
    );
    assert_eq!(a.ppt.activation_in_flight, None, "завершение освобождает занятость");
    assert!(!matches!(a.ppt.focus, PptFocus::Ok));
}

#[test]
fn old_confirmation_does_not_release_another_operation() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    a.ppt.activation_in_flight = Some(23);
    let gen = a.session.show_gen;
    // Чужой request_id.
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 24, result: Ok(()) },
    });
    assert_eq!(a.ppt.activation_in_flight, Some(23), "чужая операция не освобождает занятость");
    // Старое поколение с тем же request_id.
    stage8_out(&mut a, Out::Ppt {
        gen: gen - 1,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 23, result: Ok(()) },
    });
    assert_eq!(a.ppt.activation_in_flight, Some(23), "старое подтверждение не трогает новую операцию");
}

#[test]
fn repeated_ticks_do_not_send_duplicate_com_requests() {
    let mut a = test_app();
    com_waiting(&mut a, 16);
    let before = a.ppt.activate_seq;
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    a.tick_ppt(&ctx);
    a.tick_ppt(&ctx);
    assert_eq!(a.ppt.activate_seq, before, "координатор не шлёт повторные COM Activate");
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::WaitingComActivation { request_id: 16, .. }));
}

#[test]
fn activation_confirmation_with_wrong_request_id_is_ignored() {
    let mut a = test_app();
    com_waiting(&mut a, 18);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 19, result: Ok(()) },
    });
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::WaitingComActivation { request_id: 18, .. }));
}

#[test]
fn closing_during_com_wait_invalidates_activation() {
    let mut a = test_app();
    com_waiting(&mut a, 20);
    let gen = a.session.show_gen;
    a.close_show();
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 20, result: Ok(()) },
    });
    assert!(a.session.show.is_none());
    assert!(!matches!(a.ppt.focus, PptFocus::Ok));
}

#[test]
fn stable_ok_resets_auto_attempts() {
    let mut a = test_app();
    open_pdf(&mut a, 1007, 3);
    a.ppt.auto_attempts = 1;
    let t0 = Instant::now();
    a.handle_focus_probe(ppt::FocusProbe::Focused, t0, 0, true);
    assert_eq!(a.ppt.auto_attempts, 1);
    a.handle_focus_probe(ppt::FocusProbe::Focused, t0 + Duration::from_millis(1100), 0, true);
    assert_eq!(a.ppt.auto_attempts, 0, "устойчивый фокус закрывает эпизод");
}

use super::*;

#[test]
fn opening_pdf_after_powerpoint_reissues_stage_focus_and_clears_stale_focus_state() {
    let mut a = test_app();
    a.session.show = Some(Show {
        id: 900, page: 0, pages: 4,
        kind: ShowKind::Ppt(PptShow {
            phase: PptPhase::Shown, hwnd: 123, zoom_img: None,
            zoom_busy: None, zoom_up: false, media: (0, Vec::new()),
        }),
        gen: 1, opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5),
    });
    a.stage.sent = Some((false, true));
    a.ppt.focus = PptFocus::Lost { window: "PowerPoint".into() };
    a.ppt.focus_candidate = Some(123);
    a.ppt.focus_restore_deadline = Some(Instant::now() + Duration::from_secs(2));
    a.session.items.push(pdf_item(901, 3));

    a.apply(Cmd::Open { id: 901 });

    assert!(matches!(a.session.show.as_ref().map(|s| &s.kind), Some(ShowKind::Pdf(_))));
    assert_eq!(a.stage.sent, None, "the existing stage viewport must issue Focus again");
    assert_eq!(a.ppt.focus, PptFocus::Unknown, "old PowerPoint warning must not leak into PDF state");
    assert_eq!(a.ppt.focus_candidate, None);
    assert_eq!(a.ppt.focus_restore_deadline, None);
}

#[test]
fn command_ppt_media_is_visible_only_on_matching_slide() {
    let mut a = test_app();
    a.session.show = Some(Show {
        id: 15, page: 2, pages: 5,
        kind: ShowKind::Ppt(PptShow {
            phase: PptPhase::Shown, hwnd: 0, zoom_img: None,
            zoom_busy: None, zoom_up: false,
            media: (3, vec![ppt::Media {
                id: 17, name: "clip".into(), video: true, state: 3,
                state_known: false, pos: 0, pos_known: false, dur: 90, dur_known: true,
                rect: [0.1, 0.2, 0.7, 0.8],
            }]),
        }),
        gen: 1, opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5),
    });
    assert_eq!(a.slide_media().len(), 1);
    assert_eq!(a.slide_media()[0].id, 17);
    a.session.show.as_mut().unwrap().page = 3;
    assert!(a.slide_media().is_empty());
}

#[test]
fn command_ppt_navigation_keeps_position_until_bridge_reports_it() {
    let mut a = test_app();
    a.session.show = Some(Show {
        id: 8, page: 1, pages: 9,
        kind: ShowKind::Ppt(PptShow {
            phase: PptPhase::Shown, hwnd: 0, zoom_img: None,
            zoom_busy: None, zoom_up: false, media: (0, vec![]),
        }),
        gen: 1, opened: Instant::now(), zoom: 2.0, center: (0.7, 0.7),
    });
    a.apply(Cmd::Next);
    assert_eq!(a.session.show.as_ref().unwrap().page, 1);
    assert_eq!(a.session.show.as_ref().unwrap().zoom, 1.0);
    a.apply(Cmd::GoTo { page: 7 });
    assert_eq!(a.session.show.as_ref().unwrap().page, 1);
    a.apply(Cmd::Prev);
    assert_eq!(a.session.show.as_ref().unwrap().page, 1);
}

#[test]
fn global_escape_source_is_only_ppt_and_video() {
    let mut a = test_app();
    assert!(!a.show_uses_global_esc(), "без показа глобальный Esc не нужен");
    open_pdf(&mut a, 902, 2);
    assert!(!a.show_uses_global_esc(), "PDF обрабатывается окном сцены");
    a.close_show();
    stage8_video(&mut a, 903);
    assert!(a.show_uses_global_esc(), "видео не активирует окно, нужен общий обработчик");
    a.close_show();
    a.session.show = Some(Show {
        id: 904, page: 0, pages: 1, gen: a.session.show_gen,
        kind: ShowKind::Ppt(PptShow {
            phase: PptPhase::Shown, hwnd: 0, zoom_img: None,
            zoom_busy: None, zoom_up: false, media: (0, vec![]),
        }),
        opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5),
    });
    assert!(a.show_uses_global_esc(), "PowerPoint — отдельный процесс");
}

#[test]
fn ppt_ready_enters_pipeline_without_starting_focus_retries() {
    let mut a = test_app();
    stage8_ppt(&mut a, 950);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Ready(3, 99) });
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::WaitingSlideshow(_)));
    assert_eq!(stage8_ppt_info(&a).hwnd, 99);
    assert!(
        a.ppt.focus_restore_deadline.is_none(),
        "активацию ведёт координатор, а не фоновый опрос фокуса"
    );
}

#[test]
fn initial_fullscreen_focus_requires_stable_foreground() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let now = Instant::now();
    a.ppt.focus_restore_deadline = Some(now + Duration::from_secs(2));
    a.ppt.focus_stable_since = None;
    a.handle_focus_probe(ppt::FocusProbe::Focused, now, 123, false);
    assert!(a.ppt.focus_restore_deadline.is_some(), "один замер ещё не успех");
    assert_ne!(a.ppt.focus, PptFocus::Ok);
    a.handle_focus_probe(ppt::FocusProbe::Focused, now + Duration::from_millis(350), 123, false);
    assert!(a.ppt.focus_restore_deadline.is_none());
    assert_eq!(a.ppt.focus, PptFocus::Ok);
}

#[test]
fn windowed_local_pptx_starts_without_background_stage() {
    let mut a = test_app();
    a.cfg.windowed = true;
    a.session.items.push(Item {
        id: 960,
        name: "new.pptx".into(),
        kind: "PPTX".into(),
        src: std::env::temp_dir().join("new_not_created.pptx"),
        pdf: None,
        pages: 3,
        status: Status::Ready,
        slides: Some(std::env::temp_dir().join("new_slides")),
        repeat: false,
        linked: Vec::new(),
    });
    a.apply(Cmd::Open { id: 960 });
    assert!(!a.stage.visible, "оконному PowerPoint фоновая сцена не нужна");
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::PreparingBackground));
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(
        !matches!(stage8_ppt_info(&a).phase, PptPhase::PreparingBackground),
        "без фоновой сцены координатор переходит к запуску PowerPoint"
    );
}

#[test]
fn ui_draw_ppt_focus_info_for_unknown_lost_restoring_failed() {
    for focus in [
        PptFocus::Unknown,
        PptFocus::Ok,
        PptFocus::Lost { window: "другое окно".into() },
        PptFocus::Restoring { window: "другое окно".into() },
        PptFocus::RestoreFailed { window: "другое окно".into() },
    ] {
        let mut a = test_app();
        // Панель обязана работать локально, без классического сетевого клиента.
        a.net.connected = false;
        stage8_video(&mut a, 900);
        a.ppt.focus = focus;
        stage7_frame(&mut a, |a, _, state| { let ctx = a.ctx.clone(); a.ppt_focus_bar(&ctx, state); });
    }
}

#[test]
fn stage8_ppt_ready_updates_phase_handle_and_slide_count() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    a.ui.status = "loading".into();
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Ready(12, 99) });
    assert_eq!(a.session.show.as_ref().unwrap().pages, 12);
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::WaitingSlideshow(_)));
    assert_eq!(stage8_ppt_info(&a).hwnd, 99);
    assert!(a.ui.status.is_empty());
}

#[test]
fn stage8_ppt_ready_sanitizes_zero_slide_count() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Ready(0, 0) });
    assert_eq!(a.session.show.as_ref().unwrap().pages, 1);
}

#[test]
fn stage8_ppt_position_resets_zoom_only_on_page_change() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.session.show.as_mut().unwrap().page = 2;
    a.session.show.as_mut().unwrap().zoom = 2.0;
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Pos(3, 8) });
    assert_eq!(a.session.show.as_ref().unwrap().zoom, 2.0);
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Pos(4, 8) });
    assert_eq!(a.session.show.as_ref().unwrap().page, 3);
    assert_eq!(a.session.show.as_ref().unwrap().zoom, 1.0);
    assert_eq!(a.session.show.as_ref().unwrap().pages, 8);
}

#[test]
fn stage8_ppt_zero_based_position_never_underflows() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Pos(0, 0) });
    assert_eq!((a.session.show.as_ref().unwrap().page, a.session.show.as_ref().unwrap().pages), (0, 1));
}

#[test]
fn stage8_ppt_stale_generation_does_not_change_newer_show() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    let stale = a.session.show_gen + 2;
    stage8_out(&mut a, Out::Ppt { gen: stale, ev: ppt::PptEvent::Error("old".into()) });
    assert!(a.session.show.is_some());
    assert!(!a.ui.status.contains("old"));
}

#[test]
fn stage8_ppt_slide_event_clears_only_matching_failed_thumbnail() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.render.thumb_failed.insert((7, 1)); a.render.thumb_failed.insert((7, 3));
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Slide(2) });
    assert!(!a.render.thumb_failed.contains(&(7, 1)));
    assert!(a.render.thumb_failed.contains(&(7, 3)));
}

#[test]
fn stage8_ppt_media_event_reaches_current_slide() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    let media = ppt::Media { id: 18, name: "sound".into(), video: false, state: 3,
        state_known: false, pos: 0, pos_known: false, dur: 42, dur_known: true,
        rect: [0.0, 0.0, 1.0, 1.0] };
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Media(1, vec![media]) });
    assert_eq!(a.slide_media().len(), 1);
    assert_eq!(a.slide_media()[0].id, 18);
    a.session.show.as_mut().unwrap().page = 1;
    assert!(a.slide_media().is_empty());
}

#[test]
fn stage8_ppt_zoom_failure_clears_busy_and_reports_reason() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind { p.zoom_busy = Some(2); }
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::ZoomFailed("disk full".into()) });
    assert_eq!(stage8_ppt_info(&a).zoom_busy, None);
    assert!(a.ui.status.contains("disk full"));
}

#[test]
fn stage8_ppt_zoom_texture_matches_generation() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::PptZoom { gen: gen + 1, page: 0, image: Ok(stage8_img()) });
    assert!(stage8_ppt_info(&a).zoom_img.is_none());
    stage8_out(&mut a, Out::PptZoom { gen, page: 0, image: Ok(stage8_img()) });
    assert_eq!(stage8_ppt_info(&a).zoom_img.as_ref().unwrap().0, 0);
}

#[test]
fn stage8_ppt_zoom_read_error_keeps_show_open() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind { p.zoom_busy = Some(0); }
    stage8_out(&mut a, Out::PptZoom { gen, page: 0, image: Err("bad jpg".into()) });
    assert!(a.session.show.is_some());
    assert!(a.ui.status.contains("bad jpg"));
    assert_eq!(stage8_ppt_info(&a).zoom_busy, None);
}

#[test]
fn stage8_ppt_error_closes_show_and_preserves_error_message() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Error("COM unavailable".into()) });
    assert!(a.session.show.is_none());
    assert!(a.ui.status.contains("COM unavailable"));
}

#[test]
fn stage8_ppt_ended_closes_show_without_touching_items() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Ended });
    assert!(a.session.show.is_none());
    assert_eq!(a.session.items.len(), 1);
}

#[test]
fn stage8_ppt_waits_for_slideshow_then_returns_to_background_on_timeout() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.session.show.as_mut().unwrap().opened = Instant::now() - SWITCH_BG - Duration::from_secs(1);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.phase = PptPhase::WaitingSlideshow(Instant::now() - SLIDESHOW_PREPARE_TIMEOUT - Duration::from_millis(10));
        p.hwnd = 0;
    }
    let ctx = a.ctx.clone(); a.tick_ppt(&ctx);
    assert!(a.session.show.is_none(), "без HWND показ возвращается на фон");
    assert!(a.ui.status.contains("окно показа"));
}

#[test]
fn stage8_ppt_focus_poll_without_valid_window_resets_focus_state() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.ppt.focus = PptFocus::Lost { window: "other".into() };
    a.ppt.focus_candidate = Some(123);
    // Без ожидания интервала метод только планирует следующий опрос.
    a.ppt.focus_polled = Instant::now() - Duration::from_secs(1);
    let ctx = a.ctx.clone(); a.tick_ppt_focus(&ctx);
    assert!(a.ppt.focus_candidate.is_none());
    assert_eq!(a.ppt.focus, PptFocus::Unknown);
    assert!(a.ppt.focus_restore_deadline.is_none());
}

#[test]
fn stage8_ppt_zoom_filename_uses_one_based_slide_and_subfolder() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.session.items[0].slides = Some(PathBuf::from("slides_test"));
    assert_eq!(a.ppt_zoom_file(3), Some(PathBuf::from("slides_test").join("zoom_4.jpg")));
}

#[test]
fn stage8_ppt_zoom_requests_image_only_once_while_busy() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.session.items[0].slides = Some(std::env::temp_dir().join(format!("stage8_no_zoom_{}", net::unique_prefix())));
    a.session.show.as_mut().unwrap().zoom = 2.0;
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind { p.phase = PptPhase::Shown; }
    a.tick_ppt_zoom();
    assert_eq!(stage8_ppt_info(&a).zoom_busy, Some(0));
    a.tick_ppt_zoom();
    assert_eq!(stage8_ppt_info(&a).zoom_busy, Some(0));
}

#[test]
fn stage8_ppt_zoom_not_requested_until_show_is_visible() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.session.items[0].slides = Some(std::env::temp_dir().join(format!("stage8_missing_zoom_{}", net::unique_prefix())));
    a.session.show.as_mut().unwrap().zoom = 2.0;
    a.tick_ppt_zoom();
    assert_eq!(stage8_ppt_info(&a).zoom_busy, None);
}

#[test]
fn stage8_ppt_media_commands_keep_show_active() {
    let mut a = test_app(); stage8_ppt(&mut a, 88);
    for action in [MediaAction::Play, MediaAction::Pause, MediaAction::Stop] {
        a.apply(Cmd::PptMedia { id: 25, action });
        assert_eq!(a.session.show.as_ref().unwrap().id, 88);
    }
}

#[test]
fn stage8_ppt_position_only_changes_after_bridge_event() {
    let mut a = test_app(); stage8_ppt(&mut a, 88);
    a.apply(Cmd::GoTo { page: 5 });
    assert_eq!(a.session.show.as_ref().unwrap().page, 0);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Pos(6, 6) });
    assert_eq!(a.session.show.as_ref().unwrap().page, 5);
}

#[test]
fn stage8_ppt_focus_state_does_not_reset_on_identical_update() {
    let mut a = test_app();
    a.ppt.focus = PptFocus::Unknown;
    a.session.dirty = false;
    a.update_ppt_focus(PptFocus::Unknown);
    assert!(!a.session.dirty);
    a.update_ppt_focus(PptFocus::Lost { window: "browser".into() });
    assert!(a.session.dirty);
    assert_eq!(a.ppt.focus, PptFocus::Lost { window: "browser".into() });
}

#[test]
fn stage9_scene_ppt_zoom_draws_a_prepared_zoom_texture() {
    let mut a = test_app();
    stage8_ppt(&mut a, 912);
    let texture = a.ctx.load_texture(
        "stage9_ppt_zoom", stage8_img(), egui::TextureOptions::LINEAR,
    );
    {
        let s = a.session.show.as_mut().unwrap();
        s.opened = Instant::now() - SWITCH_BG - Duration::from_secs(1);
        s.zoom = 2.0;
        if let ShowKind::Ppt(p) = &mut s.kind {
            p.zoom_img = Some((0, texture));
            p.phase = PptPhase::Shown;
        }
    }
    stage9_scene_frame(&mut a);
    assert!(a.session.show.as_ref().unwrap().ppt_zoom_on());
}

/// Конвейер запуска PowerPoint: ровно один следующий шаг за тик.
#[test]
fn ppt_launch_pipeline_is_strictly_ordered() {
    let now = Instant::now();
    let opened = now - Duration::from_millis(10);
    let base = LaunchInput {
        now,
        opened,
        background_ready: false,
        minimize_needed: true,
        main_minimized: false,
        slideshow_ready: false,
        focus_ok: false,
        background_hold_ok: true,
    };

    // Этап 1: фон не готов — ждём, PowerPoint не стартует.
    assert_eq!(launch_step(PptPhase::PreparingBackground, base), LaunchStep::Wait(16));
    // Фон готов, окно на мониторе показа не свёрнуто — сначала сворачивание.
    let bg_ready = LaunchInput { background_ready: true, ..base };
    assert_eq!(launch_step(PptPhase::PreparingBackground, bg_ready), LaunchStep::RequestMinimize);
    // Окно на другом мониторе / оконный режим — сворачивание не требуется.
    let no_min = LaunchInput { minimize_needed: false, ..bg_ready };
    assert_eq!(launch_step(PptPhase::PreparingBackground, no_min), LaunchStep::StartPowerPoint);
    // Ожидание IsIconic: пока не подтверждено — только ожидание.
    assert_eq!(launch_step(PptPhase::WaitingMainWindow(now), bg_ready), LaunchStep::Wait(30));
    assert_eq!(
        launch_step(
            PptPhase::WaitingMainWindow(now - MINIMIZE_TIMEOUT - Duration::from_millis(1)),
            bg_ready
        ),
        LaunchStep::StartPowerPoint,
        "таймаут сворачивания не отменяет показ"
    );
    assert_eq!(
        launch_step(PptPhase::WaitingMainWindow(now), LaunchInput { main_minimized: true, ..bg_ready }),
        LaunchStep::StartPowerPoint
    );

    // Этап 3: PowerPoint уже запускается — ждём Ready, сами ничего не двигаем.
    assert_eq!(launch_step(PptPhase::PreparingPowerPoint, base), LaunchStep::Wait(250));

    // Этап 4: HWND ещё не подтверждён — ждём; подтверждён — позиционируем.
    assert_eq!(launch_step(PptPhase::WaitingSlideshow(now), base), LaunchStep::Wait(30));
    assert_eq!(
        launch_step(PptPhase::WaitingSlideshow(now), LaunchInput { slideshow_ready: true, ..base }),
        LaunchStep::PositionSlideshow
    );
    assert_eq!(
        launch_step(
            PptPhase::WaitingSlideshow(now),
            LaunchInput { slideshow_ready: true, background_hold_ok: false, ..base }
        ),
        LaunchStep::Wait(30),
        "минимальная выдержка фона не даёт короткой вспышки презентации"
    );

    // Этап 5: финальный вывод выполняется один раз.
    assert_eq!(launch_step(PptPhase::Revealing(now), base), LaunchStep::Reveal);

    // Этап 5б: до подтверждения COM — только ожидание, без Win32 и повторов.
    let com = PptPhase::WaitingComActivation { request_id: 1, since: now };
    assert_eq!(launch_step(com, base), LaunchStep::Wait(40));
    assert_eq!(
        launch_step(
            PptPhase::WaitingComActivation {
                request_id: 1,
                since: now - COM_ACTIVATION_TIMEOUT - Duration::from_millis(1),
            },
            base
        ),
        LaunchStep::ComActivationTimeout
    );

    // Этап 6: фокус проверяется до подтверждения, активация — по расписанию.
    let focus_phase = PptPhase::ActivatingFocus { since: now, next: now };
    assert_eq!(launch_step(focus_phase, base), LaunchStep::ActivateFocus);
    let waiting = PptPhase::ActivatingFocus { since: now, next: now + FOCUS_RETRY };
    assert_eq!(launch_step(waiting, base), LaunchStep::Wait(40));
    assert_eq!(launch_step(focus_phase, LaunchInput { focus_ok: true, ..base }), LaunchStep::ConfirmFocus);

    // Таймауты этапов дают корректный выход на фон.
    assert!(matches!(
        launch_step(PptPhase::PreparingBackground, LaunchInput { opened: now - STAGE_READY_TIMEOUT - Duration::from_millis(1), ..base }),
        LaunchStep::Fail(_)
    ));
    assert!(matches!(
        launch_step(PptPhase::PreparingPowerPoint, LaunchInput { opened: now - PPT_TIMEOUT - Duration::from_millis(1), ..base }),
        LaunchStep::Fail(_)
    ));
    assert!(matches!(
        launch_step(PptPhase::WaitingSlideshow(now - SLIDESHOW_PREPARE_TIMEOUT - Duration::from_millis(1)), base),
        LaunchStep::Fail(_)
    ));
    assert!(matches!(
        launch_step(PptPhase::ActivatingFocus { since: now - FOCUS_TIMEOUT - Duration::from_millis(1), next: now }, base),
        LaunchStep::Fail(_)
    ));
}

#[test]
fn fix4_closing_is_idempotent_and_blocks_navigation_and_focus() {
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
    assert!(!a.close_show());
    assert!(!a.close_show());
    assert_eq!(a.session.show.as_ref().map(|show| show.gen), Some(gen));
    a.show_next();
    assert!(a.ui.status.contains("закрывается"));
    let before = a.ppt.activate_seq;
    a.apply(Cmd::RestorePptFocus);
    assert_eq!(a.ppt.activate_seq, before, "фокус не восстанавливается при Closing");
    assert!(!matches!(a.ppt.focus, PptFocus::Restoring { .. }));
}

#[test]
fn ppt_launch_phase_change_is_bound_to_generation() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    a.set_ppt_phase(gen - 1, PptPhase::Shown);
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::PreparingPowerPoint), "старое поколение не двигает новый показ");
    a.set_ppt_phase(gen, PptPhase::PreparingBackground);
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::PreparingBackground));
}

#[test]
fn ppt_launch_background_timeout_returns_to_background() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    a.stage.visible = false;
    a.session.show.as_mut().unwrap().opened = Instant::now() - STAGE_READY_TIMEOUT - Duration::from_secs(1);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.phase = PptPhase::PreparingBackground;
    }
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(a.session.show.is_none());
    assert!(a.ui.status.contains("фоновая сцена"));
}

#[test]
fn auto_focus_policy_matrix() {
    let base = AutoFocusContext {
        windowed: false,
        eligible: true,
        com_busy: false,
        restoring: false,
        own_foreground: false,
        attempts: 0,
    };
    assert_eq!(auto_focus_decision(base), AutoFocusDecision::Request);
    assert_eq!(
        auto_focus_decision(AutoFocusContext { windowed: true, ..base }),
        AutoFocusDecision::Deferred("windowed")
    );
    assert_eq!(
        auto_focus_decision(AutoFocusContext { com_busy: true, ..base }),
        AutoFocusDecision::Deferred("com_busy")
    );
    assert_eq!(
        auto_focus_decision(AutoFocusContext { restoring: true, ..base }),
        AutoFocusDecision::Deferred("restoring")
    );
    assert_eq!(
        auto_focus_decision(AutoFocusContext { eligible: false, ..base }),
        AutoFocusDecision::Deferred("not_shown")
    );
    assert_eq!(
        auto_focus_decision(AutoFocusContext { own_foreground: true, ..base }),
        AutoFocusDecision::Deferred("controller_focus")
    );
    assert_eq!(
        auto_focus_decision(AutoFocusContext { attempts: AUTO_RESTORE_MAX, ..base }),
        AutoFocusDecision::Failed
    );
}

#[test]
fn short_focus_loss_does_not_confirm_or_activate() {
    let mut a = test_app();
    open_pdf(&mut a, 1003, 3);
    a.cfg.windowed = false;
    a.ppt.auto_foreground_override = Some(false);
    let t0 = Instant::now();
    a.handle_focus_probe(ppt::FocusProbe::Focused, t0, 0, true);
    a.handle_focus_probe(ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() }, t0, 0, true);
    a.handle_focus_probe(
        ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() },
        t0 + Duration::from_millis(150),
        0,
        true,
    );
    assert_eq!(a.ppt.focus, PptFocus::Ok, "короткое переключение не считается потерей");
    assert_eq!(a.ppt.auto_attempts, 0);
    assert!(a.ppt.focus_restore_deadline.is_none());
}

#[test]
fn closing_show_resets_auto_focus_state() {
    let mut a = test_app();
    open_pdf(&mut a, 1008, 3);
    a.ppt.auto_attempts = 1;
    a.ppt.lost_since = Some(Instant::now());
    a.ppt.auto_defer = Some("com_busy");
    a.close_show();
    assert_eq!(a.ppt.auto_attempts, 0);
    assert!(a.ppt.lost_since.is_none());
    assert!(a.ppt.auto_defer.is_none());
}

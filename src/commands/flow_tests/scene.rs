use super::*;

#[test]
fn command_open_pdf_initializes_stage_and_replaces_show() {
    let mut a = test_app();
    open_pdf(&mut a, 11, 5);
    assert!(a.stage.visible);
    assert_eq!(a.stage.screen, Screen::Background);
    assert_eq!(a.session.show.as_ref().unwrap().page, 0);
    assert_eq!(a.session.show.as_ref().unwrap().zoom, 1.0);
    let first_generation = a.session.show_gen;
    open_pdf(&mut a, 22, 3);
    assert_eq!(a.session.show.as_ref().unwrap().id, 22);
    assert!(a.session.show_gen > first_generation);
    assert_eq!(a.local_state().active, Some(22));
    a.apply(Cmd::Close);
    assert!(a.session.show.is_none());
    assert_eq!(a.local_state().active, None);
    assert!(a.stage.visible); // Closing must not tear down the stage itself.
}

#[test]
fn command_background_clock_timer_close_show_but_keep_stage() {
    let mut a = test_app();
    open_pdf(&mut a, 10, 2);
    for (cmd, screen) in [(Cmd::Clock, Screen::Clock), (Cmd::Timer, Screen::Timer), (Cmd::Background, Screen::Background)] {
        a.apply(cmd);
        assert!(a.session.show.is_none());
        assert_eq!(a.stage.screen, screen);
        assert!(a.stage.visible);
        // Reopen a PDF to ensure the following mode switch genuinely closes it.
        a.apply(Cmd::Open { id: 10 });
        assert!(a.session.show.is_some());
    }
}

#[test]
fn command_stage_layering_follows_powerpoint_phase() {
    let mut a = test_app();
    a.session.show = Some(Show {
        id: 9, page: 0, pages: 4,
        kind: ShowKind::Ppt(PptShow {
            phase: PptPhase::PreparingPowerPoint, hwnd: 0, zoom_img: None,
            zoom_busy: None, zoom_up: false, media: (0, vec![]),
        }),
        gen: 1, opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5),
    });
    assert!(a.session.show.as_ref().unwrap().stage_on_top());
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.phase = PptPhase::Shown;
    }
    assert!(!a.session.show.as_ref().unwrap().stage_on_top());
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.phase = PptPhase::RestoreReveal(Instant::now());
    }
    assert!(!a.session.show.as_ref().unwrap().stage_on_top());
}

#[test]
fn stage_single_escape_only_arms_double_escape() {
    let mut a = test_app();
    a.stage.visible = true;
    a.esc_press();
    assert!(a.stage.visible);
    assert!(a.stage.esc_at.is_some());
    assert_eq!(a.stage.screen, Screen::Background);
}

#[test]
fn stage_double_escape_hides_empty_background() {
    let mut a = test_app();
    a.stage.visible = true;
    a.esc_press();
    a.esc_press();
    assert!(!a.stage.visible);
    assert!(a.stage.esc_at.is_none());
}

#[test]
fn stage_double_escape_returns_clock_to_background_first() {
    let mut a = test_app();
    a.stage.visible = true;
    a.stage.screen = Screen::Clock;
    a.esc_press();
    a.esc_press();
    assert!(a.stage.visible);
    assert_eq!(a.stage.screen, Screen::Background);
    assert!(a.session.dirty);
}

#[test]
fn stage_double_escape_returns_timer_to_background_first() {
    let mut a = test_app();
    a.stage.visible = true;
    a.stage.screen = Screen::Timer;
    a.esc_press();
    a.esc_press();
    assert!(a.stage.visible);
    assert_eq!(a.stage.screen, Screen::Background);
}

#[test]
fn stage_double_escape_closes_show_but_preserves_stage() {
    let mut a = test_app();
    open_pdf(&mut a, 120, 3);
    a.esc_press();
    a.esc_press();
    assert!(a.session.show.is_none());
    assert!(a.stage.visible);
}

#[test]
fn stage_expired_first_escape_requires_new_double_press() {
    let mut a = test_app();
    a.stage.visible = true;
    a.stage.esc_at = Some(Instant::now() - DOUBLE_ESC - Duration::from_millis(100));
    a.esc_press();
    assert!(a.stage.visible);
    assert!(a.stage.esc_at.is_some());
    a.esc_press();
    assert!(!a.stage.visible);
}

#[test]
fn stage_minimize_releases_main_window_when_scene_is_gone() {
    let mut a = test_app();
    a.stage.visible = false;
    a.stage.main_minimized = true;
    a.stage.was_up = true;
    let ctx = a.ctx.clone();
    a.minimize_for_stage(&ctx);
    assert!(!a.stage.main_minimized);
    assert!(!a.stage.was_up);
}

#[test]
fn stage_windowed_mode_releases_previous_minimization() {
    let mut a = test_app();
    a.stage.visible = true;
    a.cfg.windowed = true;
    a.stage.main_minimized = true;
    let ctx = a.ctx.clone();
    a.minimize_for_stage(&ctx);
    assert!(!a.stage.main_minimized);
    assert!(!a.stage.was_up);
}

#[test]
fn stage_double_escape_closes_pdf_before_allowing_scene_to_hide() {
    let mut a = test_app();
    open_pdf(&mut a, 77, 3);
    a.esc_press();
    a.esc_press();
    assert!(a.session.show.is_none());
    assert!(a.stage.visible);
    a.esc_press();
    a.esc_press();
    assert!(!a.stage.visible);
}

#[test]
fn ui_draw_background_menu_when_default_or_custom_is_selected() {
    for current in ["", "stage.png"] {
        let mut a = test_app();
        stage7_frame(&mut a, |a, ui, _| a.background_menu(ui, current));
        assert!(a.ui.confirm.is_none());
    }
}

#[test]
fn ui_keyboard_timer_space_toggles_only_when_not_showing_slides() {
    let mut state = StateMsg::default();
    state.screen = Screen::Timer;
    let cmds = stage7_key_commands(&state, &[egui::Key::Space], egui::Modifiers::NONE);
    assert!(matches!(cmds.as_slice(), [Cmd::TimerRun { run: true }]));
    state.timer.running = true;
    let cmds = stage7_key_commands(&state, &[egui::Key::Space], egui::Modifiers::NONE);
    assert!(matches!(cmds.as_slice(), [Cmd::TimerRun { run: false }]));
    state.screen = Screen::Clock;
    assert!(stage7_key_commands(&state, &[egui::Key::Space], egui::Modifiers::NONE).is_empty());
}

#[test]
fn stage_screen_arrow_helper_consumes_plain_once_and_keeps_ctrl() {
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput::default();
    raw.events = vec![egui::Event::Key {
        key: egui::Key::ArrowRight,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE
    }];
    let (mut first, mut second) = (None, None);
    let _ = ctx.run(raw, |ctx| {
        first = consume_presentation_arrow(ctx);
        second = consume_presentation_arrow(ctx);
    });
    assert_eq!(first, Some(1));
    assert_eq!(second, None, "одно нажатие потребляется один раз");

    let mut raw = egui::RawInput::default();
    raw.modifiers = egui::Modifiers { ctrl: true, ..Default::default() };
    raw.events = vec![egui::Event::Key {
        key: egui::Key::ArrowRight,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: raw.modifiers
    }];
    let mut handled = Some(0);
    let _ = ctx.run(raw, |ctx| handled = consume_presentation_arrow(ctx));
    assert_eq!(handled, None, "Ctrl+стрелка остаётся для панорамирования");
}

#[test]
fn command_timer_set_run_stop_reset_and_clamp_are_consistent() {
    let mut a = test_app();
    a.apply(Cmd::TimerSet { countdown: true, secs: 0 });
    assert_eq!(a.stage.timer.info().total, 1);
    a.apply(Cmd::TimerSet { countdown: true, secs: u32::MAX });
    assert_eq!(a.stage.timer.info().total, 99 * 3600 + 59 * 60 + 59);
    a.apply(Cmd::TimerRun { run: true });
    assert!(a.stage.timer.info().running);
    a.apply(Cmd::TimerRun { run: false });
    assert!(!a.stage.timer.info().running);
    a.apply(Cmd::TimerReset);
    assert_eq!(a.stage.timer.info().elapsed, 0);
}

#[test]
fn command_timer_switching_modes_resets_elapsed_and_keeps_duration() {
    let mut a = test_app();
    a.apply(Cmd::TimerSet { countdown: false, secs: 300 });
    assert!(!a.stage.timer.info().countdown);
    assert_eq!(a.stage.timer.info().total, 300);
    a.apply(Cmd::TimerRun { run: true });
    a.apply(Cmd::TimerSet { countdown: true, secs: 120 });
    let state = a.stage.timer.info();
    assert!(state.countdown);
    assert_eq!(state.total, 120);
    assert_eq!(state.elapsed, 0);
    assert!(!state.running);
}

#[test]
fn stage84_fast_reopen_stale_runtime_and_error_release_only_their_generation() {
    let mut a = test_app();
    stage8_video(&mut a, 8402);
    let first = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen: first, ev: video::VideoEvent::Window(201) });
    a.close_show();

    stage8_video(&mut a, 8403);
    let second = a.session.show_gen;
    assert_ne!(first, second);
    stage8_out(&mut a, Out::Video { gen: second, ev: video::VideoEvent::Window(202) });
    stage8_out(&mut a, Out::Video { gen: first, ev: video::VideoEvent::Window(999) });
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().hwnd, Some(202));
    stage8_out(&mut a, Out::Video { gen: first, ev: video::VideoEvent::Closed });
    assert!(a.local_video_closing.is_empty());
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().hwnd, Some(202));

    stage8_out(&mut a, Out::Video { gen: second, ev: video::VideoEvent::Error("decoder failed".into()) });
    assert!(a.session.show.is_none());
    assert_eq!(a.local_video_closing.len(), 1);
    assert_eq!(a.local_video_closing[0].0, second);
    stage8_out(&mut a, Out::Video { gen: second, ev: video::VideoEvent::Closed });
    assert!(a.local_video_closing.is_empty(), "ошибка завершается фактическим Closed");
}

#[test]
fn stage8_image_failure_preserves_show_and_reports_error() {
    let mut a = test_app();
    a.session.show_gen += 1;
    a.session.show = Some(Show { id: 2, page: 0, pages: 1, gen: a.session.show_gen,
        kind: ShowKind::Image(None), opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5) });
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Image { gen, result: Err("corrupt image".into()) });
    assert!(a.ui.status.contains("corrupt image"));
    assert!(a.session.show.is_some());
}

#[test]
fn stage8_background_accepts_current_generation_and_ignores_old() {
    let mut a = test_app(); a.stage.bg_gen = 4;
    let frames = vec![(Arc::new(stage8_img()), Duration::ZERO)];
    stage8_out(&mut a, Out::Background { gen: 3, result: Ok(frames.clone()) });
    assert!(a.stage.bg.is_none());
    stage8_out(&mut a, Out::Background { gen: 4, result: Ok(frames) });
    assert!(a.stage.bg.is_some());
    stage8_out(&mut a, Out::Background { gen: 4, result: Err("not found".into()) });
    assert!(a.ui.status.contains("not found"));
}

#[test]
fn stage8_page_event_populates_only_current_pdf_cache() {
    let mut a = test_app(); open_pdf(&mut a, 9, 20);
    let key = PageKey { id: 9, page: 0, w: 100, h: 100, thumb: false, view: FULL_VIEW };
    stage8_out(&mut a, Out::Page { key, image: stage8_img() });
    assert!(a.render.textures.contains_key(&key));
    let old_key = PageKey { page: 12, ..key };
    stage8_out(&mut a, Out::Page { key: old_key, image: stage8_img() });
    assert!(!a.render.textures.contains_key(&old_key));
}

#[test]
fn stage8_page_error_reports_only_active_page() {
    let mut a = test_app(); open_pdf(&mut a, 9, 20);
    let key = PageKey { id: 9, page: 1, w: 100, h: 100, thumb: false, view: FULL_VIEW };
    stage8_out(&mut a, Out::PageErr { key, msg: "other page".into() });
    assert!(a.render.failed.contains(&key));
    assert!(a.render.render_error.is_none());
    let current = PageKey { page: 0, ..key };
    stage8_out(&mut a, Out::PageErr { key: current, msg: "page failure".into() });
    assert_eq!(a.render.render_error.as_deref(), Some("page failure"));
}

#[test]
fn stage8_thumbnail_near_current_slide_is_retained() {
    let mut a = test_app(); open_pdf(&mut a, 9, 20);
    a.render.thumb_busy.insert((9, 1));
    stage8_out(&mut a, Out::Thumb { id: 9, page: 1, image: stage8_img(), jpg: vec![1, 2, 3] });
    assert!(!a.render.thumb_busy.contains(&(9, 1)));
    assert!(a.render.previews.contains_key(&(9, 1)));
    assert_eq!(a.render.thumb_jpg.get(&(9, 1)).unwrap().as_ref(), &vec![1, 2, 3]);
}

#[test]
fn stage8_thumbnail_far_from_current_slide_is_not_cached() {
    let mut a = test_app(); open_pdf(&mut a, 9, 20);
    stage8_out(&mut a, Out::Thumb { id: 9, page: 12, image: stage8_img(), jpg: vec![1] });
    assert!(!a.render.previews.contains_key(&(9, 12)));
}

#[test]
fn stage8_thumbnail_failure_clears_pending_but_remembers_error() {
    let mut a = test_app(); a.render.thumb_busy.insert((9, 4));
    stage8_out(&mut a, Out::ThumbErr { id: 9, page: 4 });
    assert!(!a.render.thumb_busy.contains(&(9, 4)));
    assert!(a.render.thumb_failed.contains(&(9, 4)));
}

#[test]
fn stage8_health_event_replaces_local_snapshot() {
    let mut a = test_app();
    let h = health::HealthInfo { cpu: 71.0, monitors: vec!["screen".into()], ..Default::default() };
    stage8_out(&mut a, Out::Health(h));
    assert_eq!(a.net.local_health.as_ref().unwrap().cpu, 71.0);
}

#[test]
fn stage8_prepared_event_marks_file_ready_and_keeps_page_count() {
    let mut a = test_app(); a.session.items.push(Item { status: Status::Preparing, ..pdf_item(12, 0) });
    stage8_out(&mut a, Out::Prepared { id: 12, result: Ok((Some(PathBuf::from("ready.pdf")), 23)), linked: vec![] });
    assert_eq!(a.session.items[0].pages, 23);
    assert!(matches!(a.session.items[0].status, Status::Ready));
    assert_eq!(a.session.items[0].pdf.as_deref(), Some(Path::new("ready.pdf")));
}

#[test]
fn stage8_prepared_event_for_deleted_file_is_ignored() {
    let mut a = test_app();
    stage8_out(&mut a, Out::Prepared { id: 999, result: Ok((None, 55)), linked: vec![] });
    assert!(a.session.items.is_empty());
}

#[test]
fn stage8_role_change_resets_show_cursor() {
    let mut a = test_app();
    a.apply(Cmd::Cursor { on: true });
    assert!(a.stage.show_cursor);
    // Конец сеанса оператора («Отключиться», запуск сервера) — флаг сбрасывается,
    // иначе курсор останется видимым на показе окна, ставшего сервером.
    a.disconnect();
    assert!(!a.stage.show_cursor);
    a.apply(Cmd::Cursor { on: true });
    stage8_server(&mut a, SrvEvent::Started);
    assert!(!a.stage.show_cursor);
}

#[test]
fn stage8_trim_pages_retains_only_adjacent_cached_pages() {
    let mut a = test_app();
    for page in 0..12 {
        let key = PageKey { id: 1, page, w: 3, h: 3, thumb: false, view: FULL_VIEW };
        a.render.textures.insert(key, a.ctx.load_texture(format!("stage8_{page}"), stage8_img(), egui::TextureOptions::LINEAR));
    }
    a.trim_pages(1, 5);
    let remaining: Vec<usize> = a.render.textures.keys().map(|k| k.page).collect();
    assert!(remaining.iter().all(|&p| p + 2 >= 5 && p <= 5 + PREFETCH_AHEAD));
    assert!(!remaining.is_empty());
}

#[test]
fn stage8_reset_pages_clears_cache_failures_and_render_error() {
    let mut a = test_app();
    let key = PageKey { id: 1, page: 2, w: 3, h: 3, thumb: false, view: FULL_VIEW };
    a.render.failed.insert(key); a.render.render_error = Some("failure".into());
    a.render.textures.insert(key, a.ctx.load_texture("stage8_reset", stage8_img(), egui::TextureOptions::LINEAR));
    a.reset_pages(true);
    assert!(a.render.failed.is_empty()); assert!(a.render.render_error.is_none()); assert!(a.render.textures.is_empty());
}

#[test]
fn stage8_add_local_routes_music_and_rejects_unsupported_formats() {
    let mut a = test_app(); let ctx = a.ctx.clone();
    a.add_local(PathBuf::from("song.flac"), Some("track".into()), &ctx);
    assert!(a.session.items.is_empty());
    assert_eq!(a.player.engine.tracks[0].name, "track");
    a.add_local(PathBuf::from("script.exe"), None, &ctx);
    assert!(a.ui.status.contains("не поддерживается"));
    assert!(a.session.items.is_empty());
}

#[test]
fn stage8_file_paths_include_normalized_port_and_hash_slides() {
    let mut a = test_app(); a.cfg.port = " 9201 ".into();
    assert!(a.list_path().ends_with("list_9201.json"));
    assert!(a.audio_path().ends_with("audio_9201.json"));
    let path = PathBuf::from("unique-stage8.pptx");
    assert_eq!(a.slides_dir(&path), a.slides_dir(&path));
    assert_ne!(a.slides_dir(&path), a.slides_dir(Path::new("other-stage8.pptx")));
}

#[test]
fn stage8_previews_prunes_far_thumbnail_entries_even_when_connected() {
    let mut a = test_app(); open_pdf(&mut a, 4, 12);
    for page in [0usize, 1, 6] {
        a.render.previews.insert((4, page), a.ctx.load_texture(format!("stage8_thumb_{page}"), stage8_img(), egui::TextureOptions::LINEAR));
        a.render.thumb_jpg.insert((4, page), Arc::new(vec![page as u8]));
    }
    a.net.connected = true;
    let state = StateMsg { active: Some(4), page: 1, ..Default::default() };
    a.tick_previews(&state);
    assert!(a.render.previews.contains_key(&(4, 0)));
    assert!(!a.render.previews.contains_key(&(4, 6)));
    assert!(!a.render.thumb_jpg.contains_key(&(4, 6)));
}

#[test]
fn stage8_out_show_escape_arms_double_press_without_hiding_stage() {
    let mut a = test_app(); a.stage.visible = true;
    stage8_out(&mut a, Out::ShowEsc);
    assert!(a.stage.visible);
    assert!(a.stage.esc_at.is_some());
}

#[test]
fn stage8_prepared_background_failed_generation_does_not_change_current_background() {
    let mut a = test_app();
    a.stage.bg_gen = 5;
    stage8_out(&mut a, Out::Background { gen: 2, result: Err("old failure".into()) });
    assert!(!a.ui.status.contains("old failure"));
}

#[test]
fn stage9_scene_windowed_background_keeps_scene_alive_without_native_window() {
    let mut a = test_app();
    stage9_scene_frame(&mut a);
    assert!(a.stage.visible);
    // Фон и PDF остаются поверх других окон даже в оконном режиме.
    assert_eq!(a.stage.sent, Some((true, false)));
    assert!(a.stage.bg_checked);
    assert!(!a.stage.bg_shown); // no background texture was loaded
}

#[test]
fn stage9_scene_draws_clock_and_timer_as_separate_modes() {
    for screen in [Screen::Clock, Screen::Timer] {
        let mut a = test_app();
        a.stage.screen = screen;
        stage9_scene_frame(&mut a);
        assert_eq!(a.stage.screen, screen);
        assert!(a.session.show.is_none());
        assert!(a.stage.visible);
    }
}

#[test]
fn stage9_scene_pdf_handles_unrendered_page_without_blank_window_crash() {
    let mut a = test_app();
    open_pdf(&mut a, 907, 3);
    stage9_scene_frame(&mut a);
    assert_eq!(a.session.show.as_ref().map(|s| s.id), Some(907));
    assert!(a.stage.visible);
}

#[test]
fn stage9_scene_renders_static_background_texture() {
    let mut a = test_app();
    a.stage.bg = Some(background::Background::new(
        &a.ctx, vec![(Arc::new(stage8_img()), Duration::ZERO)],
    ));
    stage9_scene_frame(&mut a);
    assert!(a.stage.bg_shown);
}

#[test]
fn stage9_scene_pdf_can_display_previous_texture_while_page_is_prepared() {
    let mut a = test_app();
    open_pdf(&mut a, 911, 2);
    a.session.show.as_mut().unwrap().opened = Instant::now() - SWITCH_BG - Duration::from_secs(1);
    a.render.last_tex = Some(a.ctx.load_texture(
        "stage9_previous_slide", stage8_img(), egui::TextureOptions::LINEAR,
    ));
    stage9_scene_frame(&mut a);
    assert!(a.session.show.is_some());
    assert!(a.render.last_tex.is_some());
}

#[test]
fn stage19_operator_pdf_setting_does_not_change_local_renderer() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote.pdf_engine = Some("pdfium".into());
    a.act(Cmd::SetPdfEngine { engine: "pdfium".into() });
    assert_eq!(a.render.engine.engine(), render::PdfEngine::Hayro);
    assert_eq!(a.cfg.pdf_engine, "hayro");
    assert_eq!(a.view().pdf_engine.as_deref(), Some("pdfium"));
}

#[test]
fn stage19_pdf_engine_change_publishes_actual_result_and_preserves_show() {
    let mut a = test_app();
    open_pdf(&mut a, 994, 4);
    let generation = a.session.show_gen;
    a.apply(Cmd::SetPdfEngine { engine: "pdfium".into() });
    let state = a.local_state();
    assert_eq!(state.pdf_engine.as_deref(), Some(a.render.engine.engine().as_str()));
    assert_eq!(state.active, Some(994));
    assert_eq!(a.session.show_gen, generation);
    if a.render.engine.pdfium_error().is_some() {
        assert_eq!(a.render.engine.engine(), render::PdfEngine::Hayro);
        assert_eq!(a.cfg.pdf_engine, "hayro");
        assert!(state.message.contains("PDFium недоступен"));
    } else {
        assert_eq!(a.render.engine.engine(), render::PdfEngine::Pdfium);
        assert_eq!(a.cfg.pdf_engine, "pdfium");
    }
}

#[test]
fn stage20_long_row_text_is_single_line_and_clipped_to_its_column() {
    let ctx = egui::Context::default();
    let target = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(160.0, 34.0));
    let frame = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            row_label(ui.painter(), target, &"Длинное название презентации ".repeat(20), 14.0, GRAY, false);
        });
    });
    let text = frame.shapes.iter().find_map(|shape| match &shape.shape {
        egui::epaint::Shape::Text(text) if text.galley.job.text.starts_with("Длинное") => Some((shape.clip_rect, text)),
        _ => None,
    }).expect("row text rendered");
    assert_eq!(text.1.galley.rows.len(), 1);
    assert!(text.0.left() >= target.left() && text.0.right() <= target.right());
}

#[test]
fn successful_com_completion_allows_win32_stage() {
    let mut a = test_app();
    com_waiting(&mut a, 12);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 12, result: Ok(()) },
    });
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::ActivatingFocus { .. }));
}

#[test]
fn stage51_group_close_does_not_close_independent_local_show() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    open_pdf(&mut a, 24, 5);
    a.fleet_close_presentations();
    assert!(a.session.show.is_some(), "посторонний локальный PDF не закрыт");
    assert!(a.show_control.active().unwrap().closing, "удалённая группа закрывается");
}

#[test]
fn stage51_replaced_local_member_becomes_independent_show() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![
        stage51_remote_seed(),
        stage51_local_seed(100),
    ]);
    open_pdf(&mut a, 26, 5);
    a.show_control_tick();
    let active = a.show_control.active().unwrap();
    assert!(!active.participants.contains_key(show_coordinator::LOCAL_TARGET));
    assert!(active.participants.contains_key("agent-a"));
    assert!(a.session.show.is_some(), "новый локальный материал не закрыт");
}

#[test]
fn stage51_group_home_end_unknown_total_and_range_are_safe() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    a.act(Cmd::GoTo { page: usize::MAX });
    assert_eq!(a.show_control.active().unwrap().target_slide, 1);
    assert!(a.ui.status.contains("неизвестно"), "явное сообщение при неизвестном количестве");
    stage51_group_shown(&mut a, 10);
    a.act(Cmd::GoTo { page: usize::MAX });
    assert_eq!(a.show_control.active().unwrap().target_slide, 10, "End — последний слайд без переполнения");
    a.act(Cmd::GoTo { page: 0 });
    assert_eq!(a.show_control.active().unwrap().target_slide, 1, "Home — первый слайд");
    let view = a.view();
    a.goto_number("11", &view);
    assert_eq!(a.show_control.active().unwrap().target_slide, 1);
    assert!(a.ui.status.contains("Нет слайда"));
    a.goto_number("5", &view);
    assert_eq!(a.show_control.active().unwrap().target_slide, 5);
}

#[test]
fn stage51_local_home_end_outside_group_keep_previous_behavior() {
    let mut a = test_app();
    open_pdf(&mut a, 28, 5);
    a.act(Cmd::GoTo { page: usize::MAX });
    assert_eq!(a.session.show.as_ref().unwrap().page, 4);
    a.act(Cmd::GoTo { page: 0 });
    assert_eq!(a.session.show.as_ref().unwrap().page, 0);
}

#[test]
fn stage512_com_error_does_not_confirm_document_release() {
    let mut a = test_app();
    stage8_ppt(&mut a, 41);
    let gen = a.session.show_gen;
    a.ppt.opened_gens.insert(gen);
    stage8_out(&mut a, Out::Ppt { gen, ev: ppt::PptEvent::Error("COM error".into()) });
    assert!(!a.ppt.closed_gens.contains(&gen), "общая ошибка COM не подтверждает Closed");
    assert!(a.session.show.is_none());
}

#[test]
fn stage512_new_generation_open_does_not_confirm_previous_document() {
    let mut a = test_app();
    stage8_ppt(&mut a, 42);
    let gen_a = a.session.show_gen;
    a.ppt.opened_gens.insert(gen_a);
    stage8_ppt(&mut a, 43);
    let gen_b = a.session.show_gen;
    // B поставлен в COM Open, но A не получил Closed.
    a.ppt.opened_gens.insert(gen_b);
    assert!(!a.ppt.closed_gens.contains(&gen_a));
    assert_ne!(gen_a, gen_b);
    // Повторный Close адресуется именно A, даже если текущий B.
    a.ppt.host.close_generation(gen_a);
}

use super::*;

#[test]
fn command_open_warns_about_missing_linked_media_without_changing_pages() {
    let mut a = test_app();
    let mut it = pdf_item(1, 8);
    it.linked = vec!["video.mp4 (слайд 3)".into()];
    a.session.items.push(it);
    a.apply(Cmd::Open { id: 1 });
    assert_eq!(a.session.show.as_ref().unwrap().pages, 8);
    assert!(a.ui.status.contains("video.mp4"));
    assert!(a.ui.status.contains("Внимание"));
}

#[test]
fn command_linked_text_reports_all_missing_media() {
    let content = vec!["a.mp4".into(), "b.mp3".into()];
    let description = linked_text(&content);
    assert!(description.contains("2 видео"));
    assert!(description.contains("a.mp4, b.mp3"));
}

#[test]
fn local_list_survives_without_old_network_and_reloads() {
    let dir = std::env::temp_dir().join(format!("presentator_list_switch_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut a = test_app();
    a.work_dir = dir.clone();
    a.cfg.port = "switch-test".into();
    a.net.server_online = false;
    let p1 = dir.join("one.pdf");
    let p2 = dir.join("two.pdf");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&p1, b"fixture").unwrap();
    std::fs::write(&p2, b"fixture").unwrap();
    a.session.items.push(Item { src: p1.clone(), pdf: Some(p1), ..pdf_item(701, 4) });
    a.session.items.push(Item { src: p2.clone(), pdf: Some(p2), ..pdf_item(702, 2) });
    a.session.items[1].repeat = true;
    a.save_list();
    assert!(a.list_path().exists(), "список сохранён без старого сервера");

    let mut b = test_app();
    b.work_dir = dir.clone();
    b.cfg.port = "switch-test".into();
    let ctx = b.ctx.clone();
    b.load_list(&ctx);
    let names: Vec<String> = b.session.items.iter().map(|i| i.name.clone()).collect();
    assert_eq!(b.session.items.len(), 2);
    assert_eq!(names, vec!["deck_701.pdf".to_string(), "deck_702.pdf".to_string()]);
    assert!(b.session.items[1].repeat, "настройки элементов сохраняются");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rejection_history_is_not_rendered_in_agent_list() {
    let mut a = test_app();
    a.fleet.registry.note_rejection_history(
        "dup",
        "Планшет",
        "127.0.0.1:1",
        "этот AgentId уже подключён активной сессией",
    );
    let ctx = a.ctx.clone();
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| a.fleet_controller_panel(ui));
        },
    );
    let mut texts = Vec::new();
    for shape in &output.shapes {
        stage20_text_rects(&shape.shape, &mut texts);
    }
    assert!(
        !texts.iter().any(|(t, _)| t.contains("Последние отказы подключения")),
        "история отказов не показывается в основном интерфейсе"
    );
    assert!(
        !texts.iter().any(|(t, _)| t.contains("уже подключён активной сессией")),
        "технические отказы не попадают в список"
    );
}

#[test]
fn network_resume_expires_and_reports_the_missing_show() {
    let (mut a, mut rx) = mock_connected_client();
    let mut r = resume("Important deck.pdf", 17, None);
    r.since = Instant::now() - Duration::from_secs(21);
    a.net.resume = Some(r);
    a.continue_resume();
    assert!(a.net.resume.is_none());
    assert!(a.ui.status.contains("Important deck.pdf"));
    assert!(a.ui.status.contains("не удалось"));
    assert!(rx.try_recv().is_err());
}

#[test]
fn stage_hidden_resets_sent_window_state_without_loading_background() {
    let mut a = test_app();
    a.stage.visible = false;
    a.stage.sent = Some((true, false));
    a.stage.bg_checked = true;
    a.stage.bg_gen = 9;
    let ctx = a.ctx.clone();
    a.stage_window(&ctx);
    assert!(a.stage.sent.is_none());
    assert!(!a.stage.bg_checked);
    assert_eq!(a.stage.bg_gen, 9);
}

#[test]
fn ui_draw_empty_list_and_basic_controls_without_native_window() {
    let mut a = test_app();
    stage7_frame(&mut a, |a, ui, state| {
        a.tab_row(ui, state);
        a.list(ui, state);
        a.bottom_bar(ui, state);
    });
    assert!(a.session.items.is_empty());
    assert!(a.ui.confirm.is_none());
}

#[test]
fn ui_draw_remote_video_list_for_loading_ready_playing_paused() {
    for state in [VideoState::Loading, VideoState::Armed, VideoState::Playing, VideoState::Paused] {
        let mut a = test_app();
        a.net.connected = true;
        a.net.remote = stage7_remote_pdf(0, 1);
        a.net.remote.items[0].kind = "ВИДЕО".into();
        a.net.remote.video = Some(VideoInfo { state, pos: 62, dur: 180 });
        stage7_frame(&mut a, |a, ui, view| {
            a.list(ui, view);
            a.bottom_bar(ui, view);
        });
    }
}

#[test]
fn ui_draw_player_empty_and_nonempty_playlists() {
    let mut a = test_app();
    stage7_frame(&mut a, |a, ui, state| a.player_panel(ui, state));
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote.audio.tracks = vec![
        net::TrackInfo { id: 1, name: "Песня".into() },
        net::TrackInfo { id: 2, name: "Фанфары".into() },
    ];
    a.player.selected = Some(2);
    a.net.remote.audio.current = Some(1);
    a.net.remote.audio.state = AudioState::Playing;
    a.net.remote.audio.pos = 38;
    a.net.remote.audio.dur = 180;
    stage7_frame(&mut a, |a, ui, state| a.player_panel(ui, state));
    assert_eq!(a.player.selected, Some(2));
}

#[test]
fn list_double_click_without_selected_devices_does_not_open_local_show() {
    let mut app = test_app();
    let mut agent = fleet::registry::AgentRecord::new("agent-a", "Agent A");
    agent.state = fleet::registry::AgentConnectionState::Online;
    app.fleet.registry.upsert(agent);
    app.session.items.push(pdf_item(41, 5));
    app.launch_material_from_list(41);
    assert!(
        app.session.show.is_none(),
        "Controller не открывает локальный показ без выбранных устройств"
    );
    assert!(app.show_control.active().is_none());
    assert!(
        app.ui.status.contains("Выберите устройства"),
        "оператор получает понятное сообщение: {}",
        app.ui.status
    );
}

#[test]
fn list_double_click_group_error_does_not_fall_back_to_local_show() {
    let mut app = test_app();
    app.session.items.push(pdf_item(42, 5));
    app.show_control.set_target_selected("agent-a", true);
    app.launch_material_from_list(42);
    assert!(
        app.session.show.is_none(),
        "ошибка группового запуска не должна запускать локальный показ"
    );
    assert!(
        app.ui.status.contains("Fleet-сервер"),
        "оператор должен видеть причину: {}",
        app.ui.status
    );
}

#[test]
fn ui_draw_settings_panel_without_changing_persistent_configuration() {
    let mut a = test_app();
    let original = (a.cfg.windowed, a.cfg.monitor.clone(), a.cfg.pdf_engine.clone());
    stage7_frame(&mut a, |a, ui, _| a.settings_panel(ui));
    assert_eq!((a.cfg.windowed, a.cfg.monitor.clone(), a.cfg.pdf_engine.clone()), original);
}

#[test]
fn ui_draw_settings_with_missing_selected_monitor_and_keyboard_enabled() {
    let mut a = test_app();
    a.cfg.monitor = "\\\\.\\UNPLUGGED_DISPLAY".into();
    a.cfg.keyboard = true;
    stage7_frame(&mut a, |a, ui, _| a.settings_panel(ui));
    assert!(a.cfg.keyboard);
}

#[test]
fn command_move_ignores_first_last_and_missing_items() {
    let mut a = test_app();
    for id in [10, 20] { a.session.items.push(pdf_item(id, 3)); }
    for cmd in [Cmd::Move { id: 10, up: true }, Cmd::Move { id: 20, up: false }, Cmd::Move { id: 404, up: true }] {
        a.apply(cmd);
    }
    assert_eq!(a.session.items.iter().map(|it| it.id).collect::<Vec<_>>(), vec![10, 20]);
}

#[test]
fn command_clear_empties_list_and_active_show_without_hiding_stage() {
    let mut a = test_app();
    open_pdf(&mut a, 10, 8);
    a.session.items.push(pdf_item(20, 4));
    a.apply(Cmd::Clear);
    assert!(a.session.items.is_empty());
    assert!(a.session.show.is_none());
    assert!(a.stage.visible);
}

#[test]
fn command_audio_playlist_reordering_and_removal_work_without_device() {
    let mut a = test_app();
    a.player.engine.add(PathBuf::from("not_owned_by_test.mp3"), "First".into());
    a.player.engine.add(PathBuf::from("not_owned_by_test2.mp3"), "Second".into());
    a.apply(Cmd::AudioMove { id: 2, up: true });
    assert_eq!(a.player.engine.tracks[0].name, "Second");
    a.apply(Cmd::AudioRemove { id: 2 });
    assert_eq!(a.player.engine.tracks.len(), 1);
    a.apply(Cmd::AudioClear);
    assert!(a.player.engine.tracks.is_empty());
}

#[test]
fn command_audio_transport_is_harmless_with_empty_playlist() {
    let mut a = test_app();
    for cmd in [
        Cmd::AudioStop, Cmd::AudioToggle, Cmd::AudioNext, Cmd::AudioPrev,
        Cmd::AudioEndInsert, Cmd::AudioSeek { secs: 65 },
        Cmd::AudioPlay { id: 999 }, Cmd::AudioInsert { id: 999 },
    ] {
        a.apply(cmd);
    }
    assert!(a.player.engine.tracks.is_empty());
    assert_eq!(a.player.engine.info().state, AudioState::Stopped);
}

#[test]
fn stage8_video_loading_ignores_playing_flag_until_armed() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Pos { pos: 4.0, dur: 40.0, playing: true } });
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Loading);
}

#[test]
fn stage8_image_event_uploads_only_current_show() {
    let mut a = test_app();
    a.session.show_gen += 1;
    a.session.show = Some(Show { id: 2, page: 0, pages: 1, gen: a.session.show_gen,
        kind: ShowKind::Image(None), opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5) });
    let gen = a.session.show_gen;
    let frames = vec![(Arc::new(stage8_img()), Duration::ZERO)];
    stage8_out(&mut a, Out::Image { gen: gen + 1, result: Ok(frames.clone()) });
    assert!(matches!(&a.session.show.as_ref().unwrap().kind, ShowKind::Image(None)));
    stage8_out(&mut a, Out::Image { gen, result: Ok(frames) });
    assert!(matches!(&a.session.show.as_ref().unwrap().kind, ShowKind::Image(Some(_))));
}

#[test]
fn stage8_prepared_failure_and_missing_links_produce_visible_errors() {
    let mut a = test_app(); a.session.items.push(Item { status: Status::Preparing, ..pdf_item(12, 0) });
    stage8_out(&mut a, Out::Prepared { id: 12, result: Err("damaged".into()), linked: vec!["a.mp4".into()] });
    assert!(matches!(&a.session.items[0].status, Status::Error(s) if s == "damaged"));
    assert!(a.ui.status.contains("a.mp4"));
}

#[test]
fn stage8_ppt_tick_times_out_stuck_loading_without_opening_com() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.session.show.as_mut().unwrap().opened = Instant::now() - PPT_TIMEOUT - Duration::from_secs(1);
    let ctx = a.ctx.clone(); a.tick_ppt(&ctx);
    assert!(a.session.show.is_none());
    assert!(a.ui.status.contains("не отвечает"));
}

#[test]
fn stage8_client_replies_update_status_for_upload_success_and_error() {
    let mut a = test_app();
    stage8_client(&mut a, CliEvent::UploadOk("slides.pdf".into()));
    assert!(a.ui.status.contains("slides.pdf"));
    stage8_client(&mut a, CliEvent::UploadErr { name: "slides.pdf".into(), msg: "denied".into() });
    assert!(a.ui.status.contains("denied"));
}

#[test]
fn stage8_client_upload_progress_handles_empty_and_nonempty_totals() {
    let mut a = test_app();
    stage8_client(&mut a, CliEvent::Progress { name: "x.zip".into(), sent: 1, total: 4 });
    assert!(a.ui.status.contains("25%"));
    stage8_client(&mut a, CliEvent::Progress { name: "x.zip".into(), sent: 0, total: 0 });
    assert!(a.ui.status.contains("100%"));
    assert!(a.net.last_seen.is_some());
}

#[test]
fn stage8_mirror_upload_success_and_error_have_distinct_messages() {
    let mut a = test_app();
    a.net.mirror_tx.send(CliEvent::UploadOk("x.pdf".into())).unwrap();
    let ctx = a.ctx.clone(); a.poll(&ctx);
    assert!(a.ui.status.contains("резервный сервер"));
    a.net.mirror_tx.send(CliEvent::UploadErr { name: "x.pdf".into(), msg: "disk full".into() }).unwrap();
    a.poll(&ctx);
    assert!(a.ui.status.contains("disk full"));
}

#[test]
fn stage8_save_list_writes_locally_and_deduplicates() {
    let scratch = Stage8Scratch::new();
    let mut a = test_app(); a.work_dir = scratch.0.clone();
    a.player.engine.add(scratch.path("a.mp3"), "sample".into());
    a.save_list();
    assert!(a.audio_path().exists(), "локальный Controller сохраняет список без старого сервера");
    assert!(a.player.saved_audio.contains("sample"));
    let before = std::fs::read(a.audio_path()).unwrap();
    a.save_list();
    assert_eq!(before, std::fs::read(a.audio_path()).unwrap());
}

#[test]
fn stage8_load_list_restores_tracks_and_reports_missing_files() {
    let scratch = Stage8Scratch::new();
    let present = scratch.path("present.mp3");
    let missing = scratch.path("missing.mp3");
    std::fs::write(&present, b"fixture").unwrap();
    let mut a = test_app(); a.work_dir = scratch.0.clone();
    let entries = vec![
        SavedItem { name: "available".into(), src: present.clone(), repeat: false },
        SavedItem { name: "missing".into(), src: missing.clone(), repeat: false },
    ];
    std::fs::write(a.audio_path(), serde_json::to_string(&entries).unwrap()).unwrap();
    let ctx = a.ctx.clone(); a.load_list(&ctx);
    assert_eq!(a.player.engine.tracks.len(), 1);
    assert_eq!(a.player.engine.tracks[0].name, "available");
    assert!(a.ui.status.contains("не найдено: 1"));
}

#[test]
fn load_list_keeps_listed_and_unlisted_files() {
    let scratch = Stage8Scratch::new();
    let listed = scratch.path("listed.pdf");
    let unlisted = scratch.path("user-material.pdf");
    std::fs::write(&listed, b"fixture").unwrap();
    std::fs::write(&unlisted, b"user data").unwrap();
    let mut a = list_controller(&scratch.0, "keep-test");
    let entries = vec![SavedItem { name: "listed".into(), src: listed.clone(), repeat: false }];
    std::fs::write(a.list_path(), serde_json::to_string(&entries).unwrap()).unwrap();
    let ctx = a.ctx.clone();
    a.load_list(&ctx);
    assert_eq!(a.session.items.len(), 1, "файл из списка восстановлен");
    assert!(listed.exists(), "файл из списка остаётся на диске");
    assert!(unlisted.exists(), "файл вне списка нельзя удалять автоматически");
    assert!(a.list_path().exists(), "сам список остаётся");
}

#[test]
fn load_list_keeps_files_when_list_is_corrupt() {
    let scratch = Stage8Scratch::new();
    let material = scratch.path("material.pdf");
    std::fs::write(&material, b"user data").unwrap();
    let mut a = list_controller(&scratch.0, "corrupt-test");
    std::fs::write(a.list_path(), b"{ not a list").unwrap();
    let ctx = a.ctx.clone();
    a.load_list(&ctx);
    assert!(material.exists(), "повреждённый список не повод удалять файлы");
}

#[test]
fn load_list_keeps_files_when_list_is_missing() {
    let scratch = Stage8Scratch::new();
    let material = scratch.path("material.pdf");
    std::fs::write(&material, b"user data").unwrap();
    let mut a = list_controller(&scratch.0, "missing-test");
    let ctx = a.ctx.clone();
    a.load_list(&ctx);
    assert!(material.exists(), "без списка файлы не трогаем");
    assert!(a.session.items.is_empty());
}

#[test]
fn load_list_keeps_slide_image_directories() {
    let scratch = Stage8Scratch::new();
    let material = scratch.path("deck.pptx");
    std::fs::write(&material, b"fixture").unwrap();
    let mut a = list_controller(&scratch.0, "slides-test");
    let slides = a.slides_dir(&material);
    std::fs::create_dir_all(&slides).unwrap();
    std::fs::write(slides.join("slide-1.png"), b"png").unwrap();
    let ctx = a.ctx.clone();
    a.load_list(&ctx);
    assert!(slides.exists(), "каталог картинок слайдов не удаляется при load_list");
    assert!(slides.join("slide-1.png").exists());
}

#[test]
fn repeated_controller_creation_preserves_materials_and_list() {
    let scratch = Stage8Scratch::new();
    let material = scratch.path("repeated.pdf");
    std::fs::write(&material, b"fixture").unwrap();
    let mut first = list_controller(&scratch.0, "repeat-test");
    first.session.items.push(Item { src: material.clone(), pdf: Some(material.clone()), ..pdf_item(703, 2) });
    first.save_list();
    let saved = std::fs::read(first.list_path()).unwrap();

    // Agent → Controller создаёт Controller повторно и снова читает список.
    for _ in 0..3 {
        let mut next = list_controller(&scratch.0, "repeat-test");
        let ctx = next.ctx.clone();
        next.load_list(&ctx);
        assert_eq!(next.session.items.len(), 1, "список восстанавливается при каждом создании Controller");
        assert!(material.exists(), "материалы не удаляются повторным созданием Controller");
        assert_eq!(saved, std::fs::read(next.list_path()).unwrap(), "файл списка не переписан и не потерян");
    }
}

#[test]
fn stage8_delete_files_never_removes_non_owned_source() {
    let owned = Stage8Scratch::new();
    let external = Stage8Scratch::new();
    let src = external.path("external.pdf");
    std::fs::write(&src, b"keep").unwrap();
    let mut a = test_app(); a.work_dir = owned.0.clone();
    let it = Item { src: src.clone(), pdf: None, ..pdf_item(99, 2) };
    a.delete_files(&it);
    assert!(src.exists());
}

#[test]
fn stage8_delete_files_removes_owned_copy_and_unused_slide_directory() {
    let scratch = Stage8Scratch::new();
    let src = scratch.path("uploaded.pptx");
    let dir = scratch.path("slides_cache");
    std::fs::write(&src, b"uploaded").unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("slide1.jpg"), b"frame").unwrap();
    let mut a = test_app(); a.work_dir = scratch.0.clone();
    let it = Item { src: src.clone(), slides: Some(dir.clone()), ..pdf_item(99, 2) };
    a.delete_files(&it);
    assert!(!src.exists()); assert!(!dir.exists());
}

#[test]
fn stage8_add_files_local_iterates_music_and_unsupported_entries() {
    let mut a = test_app(); let ctx = a.ctx.clone();
    a.add_files(vec![PathBuf::from("song.mp3"), PathBuf::from("invalid.dat")], &ctx);
    assert_eq!(a.player.engine.tracks.len(), 1);
    assert!(a.ui.status.contains("не поддерживается"));
}

#[test]
fn stage9_scene_pdf_zoom_handles_missing_zoom_texture() {
    let mut a = test_app();
    open_pdf(&mut a, 908, 2);
    a.session.show.as_mut().unwrap().zoom = 2.5;
    stage9_scene_frame(&mut a);
    assert_eq!(a.session.show.as_ref().unwrap().zoom, 2.5);
    // Фон и PDF остаются поверх других окон даже в оконном режиме.
    assert_eq!(a.stage.sent, Some((true, false)));
}

#[test]
fn stage9_scene_ppt_loading_keeps_show_while_stage_is_drawn() {
    let mut a = test_app();
    stage8_ppt(&mut a, 909);
    stage9_scene_frame(&mut a);
    assert_eq!(a.session.show.as_ref().map(|s| s.id), Some(909));
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::PreparingPowerPoint));
}

#[test]
fn stage9_scene_displays_loaded_image_presentation() {
    let mut a = test_app();
    let img = background::Background::new(
        &a.ctx, vec![(Arc::new(stage8_img()), Duration::ZERO)],
    );
    a.session.show_gen += 1;
    a.session.show = Some(Show {
        id: 913, page: 0, pages: 1, gen: a.session.show_gen,
        kind: ShowKind::Image(Some(img)),
        opened: Instant::now() - SWITCH_BG - Duration::from_secs(1),
        zoom: 1.5, center: (0.5, 0.5),
    });
    stage9_scene_frame(&mut a);
    assert_eq!(a.session.show.as_ref().map(|s| s.id), Some(913));
}

#[test]
fn redesign_list_distinguishes_selection_from_current_show() {
    let mut app = test_app();
    let mut view = stage7_remote_pdf(0, 3);
    let mut selected = view.items[0].clone();
    selected.id = 11;
    selected.name = "Следующий файл.pdf".into();
    view.items.push(selected);
    app.ui.selected = Some(11);
    let ctx = app.ctx.clone();
    configure_operator_style(&ctx);
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| app.list(ui, &view));
    });
    let mut texts = Vec::new();
    for shape in &output.shapes { stage20_text_rects(&shape.shape, &mut texts); }
    let (_, live) = texts.iter().find(|(text, _)| text.starts_with("Текущий показ · ")).unwrap();
    let (_, next) = texts.iter().find(|(text, _)| text.starts_with("Выбрано · ")).unwrap();
    assert!(!live.intersects(*next));
    assert_eq!(app.ui.selected, Some(11));
    assert_eq!(view.active, Some(10));
}

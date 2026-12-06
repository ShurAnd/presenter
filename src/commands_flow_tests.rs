//! Stage 4: tests of the real App command dispatcher, with no PowerPoint or real files.
//! PDF entries are synthetic; no GUI window, external server or PowerPoint is used.
//! Production command logging may still append to the usual application log.
use super::*;

/// Тестовый App: без окна, PowerPoint, сети и — с 3.1 — с выключенной ВКС.
/// Используется и тестами подсистемы Vinteo (`crate::vinteo::tests`).
pub(crate) fn test_app() -> App {
    let cfg = Config { pdf_engine: "hayro".into(), ..Config::default() };
    let ctx = egui::Context::default();
    let (out_tx, out_rx) = channel();
    let renderer = Renderer::new(out_tx.clone(), || {}, &cfg.pdf_engine);
    let (srv_tx, srv_rx) = channel();
    let (mirror_tx, mirror_rx) = channel();
    let (cli_tx, cli_rx) = channel();
    let ppt_host = ppt::Host::new(|_, _| {});
    ppt_host.test_reveal_ok.store(true, std::sync::atomic::Ordering::SeqCst);
    let player = player::Player::new(cfg.audio_list, cfg.audio_repeat, cfg.audio_volume, |_| {});
    let preview_cache = {
        static NEXT_PREVIEW_DIR: AtomicU64 = AtomicU64::new(1);
        let n = NEXT_PREVIEW_DIR.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("presentator_preview_test_{}_{n}", std::process::id()));
        preview::PreviewCache::open_with_limits(&dir, 4 * 1024 * 1024, 128)
            .expect("тестовый кэш предпросмотра")
    };
    let raster = raster::RasterPreparation::new(preview_cache.root());
    let preview = preview::PreviewEngine::new(preview_cache);
    let preview_worker = preview::PreviewWorker::new(out_tx.clone(), || {});
    App {
        cfg,
        ctx: ctx.clone(),
        work_dir: std::env::temp_dir().join("presentator_stage4_tests_no_io"),
        bus: EventBus { tx: out_tx, rx: out_rx },
        session: Session {
            items: Vec::new(),
            next_id: 1,
            show: None,
            show_gen: 0,
            dirty: false,
            forgotten: HashSet::new(),
            saved_list: String::new(),
            pending_add: Vec::new(),
            last_show: None,
        },
        stage: StageState {
            visible: false,
            sent: None,
            bg: None,
            bg_checked: false,
            bg_gen: 0,
            bg_shown: false,
            esc_at: None,
            esc_held: false,
            main_hwnd: 0,
            main_minimized: false,
            was_up: false,
            auto_focus_paused: false,
            screen: Screen::Background,
            timer: screen::Timer::default(),
            timer_min: String::new(),
            timer_sec: String::new(),
            remote_at: Instant::now(),
            px: (1920.0, 1080.0),
            aspect: 16.0 / 9.0,
            show_cursor: false,
            cursor_moved: None,
        },
        ppt: PptState {
            host: ppt_host,
            focus: PptFocus::Unknown,
            focus_polled: Instant::now(),
            focus_candidate: None,
            focus_restore_deadline: None,
            focus_stable_since: None,
            activate_seq: 0,
            activation_in_flight: None,
            auto_attempts: 0,
            opened_gens: HashSet::new(),
            closed_gens: HashSet::new(),
            pos: None,
            click: None,
            media_polled: Instant::now(),
            goto_in_flight: None,
            lost_since: None,
            focus_ok_since: None,
            auto_defer: None,
            closing: None,
            pending_open: None,
            #[cfg(test)]
            auto_foreground_override: None,
        },
        net: Net {
            server: None,
            server_online: false,
            srv_tx,
            srv_rx,
            clients: 0,
            client: None,
            connected: false,
            cli_tx,
            cli_rx,
            remote: StateMsg::default(),
            collector: None,
            local_health: None,
            remote_health: None,
            rtt: None,
            last_seen: None,
            remote_live: false,
            health_at: None,
            lost: None,
            reconnect: None,
            mirror: None,
            mirror_tx,
            mirror_rx,
            resume: None,
            autostart: false,
            ui_frames: Arc::new(AtomicU64::new(0)),
        },
        render: RenderState {
            engine: renderer,
            textures: HashMap::new(),
            failed: HashSet::new(),
            last_tex: None,
            render_error: None,
            previews: HashMap::new(),
            thumb_jpg: HashMap::new(),
            thumb_busy: HashSet::new(),
            thumb_failed: HashSet::new(),
        },
        player: PlayerState {
            engine: player,
            saved_audio: String::new(),
            selected: None,
            seek: None,
        },
        ui: Ui {
            nav_compact: None,
            settings_page: 0,
            fleet_page: 0,
            tab: Tab::List,
            status: String::new(),
            net_status: String::new(),
            logged_status: String::new(),
            logged_net: String::new(),
            logged_level: None,
            awake: false,
            titlebar: false,
            confirm: None,
            force_finish_confirm: false,
            got_state: false,
            version_hidden: false,
            selected: None,
            health_open: false,
            help_open: false,
            media_hover: None,
            reserve_form: None,
            goto_buf: String::new(),
            goto_at: None,
            goto_field: String::new(),
        },
        // ВКС в тестах: интеграция выключена, файлы и сеть не читаются (Default без диска).
        vinteo: vinteo::VinteoState::default(),
        mode: fleet::AppMode::Controller,
        switch_to: None,
        fleet: fleet::FleetState::default(),
        show_control: show_coordinator::ShowCoordinator::default(),
        active_show_store: fleet::recovery::ActiveShowStore::inert(),
        recovery_prompt: None,
        recovery_load_error: None,
        recovery_enabled: false,
        recovery_finish_pending: false,
        recovery_local_pending: None,
        recovery_local_hold: false,
        recovery_local_seek: None,
        recovery_source_error: None,
        recovery_chairman_hint: None,
        recovery_material_source: None,
        recovery_material_item_id: None,
        recovery_snapshot_at: Instant::now(),
        operator: ui_operator::OperatorState::default(),
        ppt_embed: None,
        ppt_embed_detached: false,
        ppt_embed_error: None,
        ppt_embed_modal_open: false,
        ppt_embed_failed: None,
        operator_ppt_group: None,
        operator_ppt_item: None,
        operator_ppt_runtime_windowed: None,
        remote_scene: None,
        operator_ppt_restore: None,
        operator_ppt_restore_result: None,
        shutdown_begun: false,
        fleet_last_materials: Vec::new(),
        preview,
        raster,
        offline: fleet::offline::ExportUi::default(),
        pdf_preview: pdf_preview::PdfPreview::new("hayro"),
        image_preview_generations: HashSet::new(),
        preview_worker,
        pptx_analysis: pptx_analysis_app::PptxAnalysisBook::default(),
        preview_hash: None,
        preview_verified: None,
        preview_snapshot: None,
        preview_retired_snapshots: Vec::new(),
        preview_created_snapshots: HashMap::new(),
        preview_group_source: None,
        preview_material_error: None,
        preview_selected: None,
        preview_lab_auto: false,
        preview_hash_seq: 0,
        preview_cache_error: None,
        local_video_closing: Vec::new(),
    }
}

fn pdf_item(id: u64, pages: usize) -> Item {
    Item {
        id, name: format!("deck_{id}.pdf"), kind: "PDF".into(),
        src: PathBuf::from(format!("not_created_{id}.pdf")),
        pdf: Some(PathBuf::from(format!("not_created_{id}.pdf"))),
        pages, status: Status::Ready, slides: None, repeat: false, linked: vec![],
    }
}

fn open_pdf(app: &mut App, id: u64, pages: usize) {
    app.session.items.push(pdf_item(id, pages));
    app.apply(Cmd::Open { id });
    assert_eq!(app.session.show.as_ref().map(|s| s.id), Some(id));
}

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
fn command_rejects_unknown_or_not_ready_items_without_interrupting_show() {
    let mut a = test_app();
    open_pdf(&mut a, 1, 4);
    let generation = a.session.show_gen;
    a.session.items.push(Item { status: Status::Preparing, ..pdf_item(2, 10) });
    a.session.items.push(Item { status: Status::Error("invalid PDF".into()), ..pdf_item(3, 10) });
    for id in [999, 2, 3] {
        a.apply(Cmd::Open { id });
        assert_eq!(a.session.show.as_ref().unwrap().id, 1);
        assert_eq!(a.session.show_gen, generation);
    }
}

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
fn command_switches_to_remote_state_when_connected() {
    let mut a = test_app();
    a.ui.status = "local".into();
    a.net.remote.message = "remote".into();
    assert_eq!(a.view().message, "local");
    a.net.connected = true;
    assert_eq!(a.view().message, "remote");
    a.net.connected = false;
    assert_eq!(a.view().message, "local");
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
fn command_restore_focus_without_active_slideshow_is_safe() {
    let mut a = test_app();
    a.apply(Cmd::RestorePptFocus);
    assert!(a.ui.status.contains("Фокус недоступен"));
    assert_eq!(a.ppt.focus, PptFocus::Unknown);
    assert!(a.ppt.focus_restore_deadline.is_none());
}

#[test]
fn command_restore_stage_focus_requests_focus_for_active_pdf_without_reopening_it() {
    let mut a = test_app();
    open_pdf(&mut a, 901, 4);
    a.stage.sent = Some((true, true));
    let generation = a.session.show_gen;
    a.apply(Cmd::RestoreStageFocus);
    assert!(matches!(&a.ppt.focus, PptFocus::Restoring { .. }));
    assert!(a.ppt.focus_restore_deadline.is_some());
    assert!(a.stage.sent.is_none(), "next stage frame must issue a native Focus command");
    assert_eq!(a.session.show_gen, generation);
    assert_eq!(a.session.show.as_ref().unwrap().id, 901);
}

#[test]
fn command_restore_stage_focus_accepts_video_without_restarting_playback() {
    let mut a = test_app();
    stage8_video(&mut a, 902);
    a.stage.sent = Some((true, true));
    let generation = a.session.show_gen;
    a.apply(Cmd::RestoreStageFocus);
    assert!(a.stage.sent.is_none());
    assert!(matches!(a.ppt.focus, PptFocus::Restoring { .. }));
    assert_eq!(a.session.show_gen, generation);
    assert_eq!(a.session.show.as_ref().unwrap().id, 902);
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
fn command_video_repeat_changes_only_named_item() {
    let mut a = test_app();
    a.session.items.push(pdf_item(4, 1));
    a.session.items.push(pdf_item(5, 1));
    a.apply(Cmd::VideoRepeat { id: 5, on: true });
    assert!(!a.session.items[0].repeat);
    assert!(a.session.items[1].repeat);
    a.apply(Cmd::VideoRepeat { id: 999, on: true });
    assert!(!a.session.items[0].repeat);
}

#[test]
fn command_linked_text_reports_all_missing_media() {
    let content = vec!["a.mp4".into(), "b.mp3".into()];
    let description = linked_text(&content);
    assert!(description.contains("2 видео"));
    assert!(description.contains("a.mp4, b.mp3"));
}

// Stage 5: the stage Esc state machine is exercised without creating an OS window.
#[test]
fn stage_double_escape_closes_video_in_all_states() {
    for state in [VideoState::Loading, VideoState::Armed, VideoState::Playing, VideoState::Paused] {
        let mut a = test_app();
        stage8_video(&mut a, 901);
        a.stage.visible = true;
        if let Some(ShowKind::Video(v)) = a.session.show.as_mut().map(|s| &mut s.kind) {
            v.state = state;
        }
        a.esc_press();
        assert!(a.session.show.is_some(), "одиночный Esc не закрывает видео");
        a.esc_press();
        assert!(a.session.show.is_none(), "двойной Esc закрывает видео в состоянии {state:?}");
        assert!(a.stage.visible);
    }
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
fn esc_autorepeat_is_not_a_second_press() {
    let mut held = false;
    assert!(crate::esc_key_edge(true, false, &mut held), "первое нажатие");
    assert!(!crate::esc_key_edge(true, false, &mut held), "автоповтор удержания");
    assert!(!crate::esc_key_edge(true, false, &mut held), "автоповтор удержания");
    assert!(!crate::esc_key_edge(false, true, &mut held));
    assert!(crate::esc_key_edge(true, false, &mut held), "новое нажатие после отпускания");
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
fn new_local_pptx_starts_embedded_without_waiting_for_stage() {
    let mut a = test_app();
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
    assert!(!a.stage.visible, "встроенному PowerPoint фоновая сцена не нужна");
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::PreparingBackground));
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(
        !matches!(stage8_ppt_info(&a).phase, PptPhase::PreparingBackground),
        "без фоновой сцены координатор переходит к запуску PowerPoint"
    );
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

// Stage 6: network controller, failover-resume and safe stage state-machine tests.
// These reuse the synthetic App; no server, client socket, Office or stage window is started.
fn saved_server(name: &str, ip: &str, port: &str, password: &str) -> SavedServer {
    SavedServer {
        name: name.into(), ip: ip.into(), port: port.into(), password: password.into(),
    }
}

fn mock_connected_client() -> (App, tokio::sync::mpsc::UnboundedReceiver<CliReq>) {
    let mut a = test_app();
    let (client, rx) = net::mock_client_for_tests();
    a.net.client = Some(client);
    a.net.connected = true;
    (a, rx)
}

fn resume(name: &str, page: usize, opened: Option<u64>) -> Resume {
    Resume { name: name.into(), page, opened, since: Instant::now() }
}

fn healthy_snapshot() -> health::HealthInfo {
    health::HealthInfo {
        ui_ok: true,
        disk_free_mb: 32_000,
        disk_total_mb: 64_000,
        monitors: vec!["1920x1080".into()],
        monitors_max: 1,
        ..Default::default()
    }
}

#[test]
fn network_port_accepts_trimmed_numbers_and_maximum_port() {
    for (value, expected) in [(" 1 ", 1u16), (" 14999  ", 14999), ("65535", 65535)] {
        let mut a = test_app();
        a.cfg.port = value.into();
        a.ui.net_status = "untouched".into();
        assert_eq!(a.port(), Some(expected));
        assert_eq!(a.ui.net_status, "untouched");
    }
}

#[test]
fn network_port_rejects_zero_overflow_and_invalid_input() {
    for value in ["", " ", "0", "65536", "999999999999999999", "-2", "12.5", "abc"] {
        let mut a = test_app();
        a.cfg.port = value.into();
        assert_eq!(a.port(), None, "accepted invalid port {value:?}");
        assert_eq!(a.ui.net_status, "Неверный порт");
        assert!(a.net.client.is_none());
    }
}

#[test]
fn network_reserve_requires_an_exact_selected_key() {
    let mut a = test_app();
    a.cfg.servers.push(saved_server("Backup", "10.0.0.2", "15000", "secret"));
    assert!(a.reserve_server().is_none());
    a.cfg.reserve = "10.0.0.3:15000".into();
    assert!(a.reserve_server().is_none());
}

#[test]
fn network_reserve_excludes_the_current_connection_even_with_whitespace() {
    let mut a = test_app();
    a.cfg.ip = " 10.0.0.1 ".into();
    a.cfg.port = " 14999 ".into();
    a.cfg.servers.push(saved_server("Current", " 10.0.0.1", "14999 ", "secret"));
    a.cfg.reserve = "10.0.0.1:14999".into();
    assert!(a.reserve_server().is_none());
}

#[test]
fn network_reserve_selects_other_host_and_preserves_credentials() {
    let mut a = test_app();
    a.cfg.servers.push(saved_server("Current", "127.0.0.1", "14999", "old"));
    a.cfg.servers.push(saved_server("Backup", "10.0.0.2", "15000", "keep this"));
    a.cfg.reserve = "10.0.0.2:15000".into();
    let s = a.reserve_server().expect("selected backup must exist");
    assert_eq!(s.ip, "10.0.0.2");
    assert_eq!(s.port, "15000");
    assert_eq!(s.password, "keep this");
    assert_eq!(s.name, "Backup");
}

#[test]
fn network_reserve_distinguishes_servers_with_identical_labels() {
    let mut a = test_app();
    a.cfg.servers.push(saved_server("Auditorium", "10.1.1.1", "15001", "one"));
    a.cfg.servers.push(saved_server("Auditorium", "10.1.1.2", "15001", "two"));
    a.cfg.reserve = "10.1.1.2:15001".into();
    assert_eq!(a.reserve_server().unwrap().password, "two");
}

#[test]
fn network_disconnect_clears_remote_state_and_pending_reconnect() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.remote.active = Some(42);
    a.net.remote.message = "remote state".into();
    a.net.lost = Some("connection lost".into());
    a.net.reconnect = Some((2, Instant::now()));
    a.disconnect();
    assert!(a.net.client.is_none());
    assert!(!a.net.connected);
    assert!(a.net.remote.active.is_none());
    assert!(a.net.remote.items.is_empty());
    assert_eq!(a.net.remote.message, "");
    assert!(a.net.lost.is_none());
    assert!(a.net.reconnect.is_none());
    assert!(rx.try_recv().is_err());
}

#[test]
fn network_toggle_client_disconnects_existing_handle_without_dialing() {
    let (mut a, _rx) = mock_connected_client();
    a.cfg.port = "invalid".into();
    let ctx = a.ctx.clone();
    a.toggle_client(&ctx);
    assert!(a.net.client.is_none());
    assert!(!a.net.connected);
    assert_eq!(a.ui.net_status, "Отключено");
}

#[test]
fn network_toggle_client_does_not_connect_with_invalid_port() {
    let mut a = test_app();
    a.cfg.port = "0".into();
    let ctx = a.ctx.clone();
    a.toggle_client(&ctx);
    assert!(a.net.client.is_none());
    assert_eq!(a.ui.net_status, "Неверный порт");
}

#[test]
fn network_resume_waits_for_a_matching_remote_filename() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("Slides.pdf", 3, None));
    a.net.remote.items.push(ItemInfo { id: 1, name: "Other.pdf".into(), ready: true, ..Default::default() });
    a.continue_resume();
    assert_eq!(a.net.resume.as_ref().unwrap().opened, None);
    assert!(rx.try_recv().is_err());
    a.net.remote.items.push(ItemInfo { id: 2, name: "Slides.pdf".into(), ready: true, ..Default::default() });
    a.continue_resume();
    assert_eq!(a.net.resume.as_ref().unwrap().opened, Some(2));
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::Open { id: 2 }))));
}

#[test]
fn network_resume_does_not_open_a_remote_file_still_preparing() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("Slides.pdf", 0, None));
    a.net.remote.items.push(ItemInfo { id: 18, name: "Slides.pdf".into(), ready: false, ..Default::default() });
    a.continue_resume();
    assert_eq!(a.net.resume.as_ref().unwrap().opened, None);
    assert!(rx.try_recv().is_err());
    a.net.remote.items[0].ready = true;
    a.continue_resume();
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::Open { id: 18 }))));
    assert_eq!(a.net.resume.as_ref().unwrap().opened, Some(18));
}

#[test]
fn network_resume_open_command_is_issued_once_while_awaiting_activation() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("deck.pdf", 6, None));
    a.net.remote.items.push(ItemInfo { id: 31, name: "deck.pdf".into(), ready: true, ..Default::default() });
    a.continue_resume();
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::Open { id: 31 }))));
    a.continue_resume();
    assert!(rx.try_recv().is_err(), "must not re-open a pending presentation");
}

#[test]
fn network_resume_ignores_unrelated_active_presentation() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("deck.pdf", 8, Some(31)));
    a.net.remote.active = Some(99);
    a.continue_resume();
    assert_eq!(a.net.resume.as_ref().unwrap().opened, Some(31));
    assert!(rx.try_recv().is_err());
}

#[test]
fn network_resume_restores_slide_only_after_expected_presentation_appears() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("deck.pdf", 5, Some(31)));
    a.net.remote.active = Some(31);
    a.continue_resume();
    assert!(a.net.resume.is_none());
    assert!(a.ui.status.contains("deck.pdf"));
    assert!(a.ui.status.contains("слайд 6"));
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::GoTo { page: 5 }))));
    assert!(rx.try_recv().is_err());
}

#[test]
fn network_resume_does_not_seek_when_remote_active_item_is_video() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("clip.mp4", 77, Some(21)));
    a.net.remote.active = Some(21);
    a.net.remote.video = Some(VideoInfo { state: VideoState::Armed, pos: 0, dur: 120 });
    a.continue_resume();
    assert!(a.net.resume.is_none());
    assert!(rx.try_recv().is_err(), "video resume must not issue slide navigation");
}

#[test]
fn network_resume_at_first_slide_needs_no_navigation_command() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.resume = Some(resume("deck.pdf", 0, Some(31)));
    a.net.remote.active = Some(31);
    a.continue_resume();
    assert!(a.net.resume.is_none());
    assert!(a.ui.status.contains("слайд 1"));
    assert!(rx.try_recv().is_err());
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
fn network_old_remote_without_live_pings_does_not_report_communication_alarm() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote_live = false;
    a.net.last_seen = Some(Instant::now() - Duration::from_secs(90));
    let (level, rows) = a.health_rows();
    assert_eq!(level, health::Level::Ok);
    assert!(rows.is_empty());
}

#[test]
fn network_live_remote_connection_reports_stale_heartbeat() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote_live = true;
    a.net.last_seen = Some(Instant::now() - Duration::from_secs(8));
    let (level, rows) = a.health_rows();
    assert_eq!(level, health::Level::Bad);
    assert!(rows.iter().any(|r| r.name == "Связь с сервером" && r.level == health::Level::Bad));
}

#[test]
fn network_remote_health_becomes_bad_when_metrics_stop_arriving() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote_live = true;
    a.net.remote_health = Some(healthy_snapshot());
    a.net.health_at = Some(Instant::now() - Duration::from_secs(8));
    a.net.last_seen = Some(Instant::now());
    let (level, rows) = a.health_rows();
    assert_eq!(level, health::Level::Bad);
    assert!(rows.iter().any(|r| r.name == "Программа на сервере" && r.level == health::Level::Bad));
}

#[test]
fn network_disconnected_uses_local_health_without_fake_network_row() {
    let mut a = test_app();
    a.net.connected = false;
    a.net.local_health = Some(healthy_snapshot());
    a.net.remote_live = true;
    a.net.last_seen = Some(Instant::now() - Duration::from_secs(60));
    let (level, rows) = a.health_rows();
    assert_eq!(level, health::Level::Ok);
    assert!(rows.iter().any(|r| r.name == "Программа на сервере"));
    assert!(!rows.iter().any(|r| r.name == "Связь с сервером"));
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
fn stage_remote_client_does_not_minimize_local_main_window() {
    let mut a = test_app();
    a.stage.visible = true;
    a.net.connected = true;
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
fn stage_double_escape_first_restores_background_then_hides_scene() {
    let mut a = test_app();
    a.stage.visible = true;
    a.stage.screen = Screen::Clock;
    a.esc_press();
    a.esc_press();
    assert_eq!(a.stage.screen, Screen::Background);
    assert!(a.stage.visible);
    assert!(a.stage.esc_at.is_none());
    a.esc_press();
    a.esc_press();
    assert!(!a.stage.visible);
    assert!(a.stage.esc_at.is_none());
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
// Stage 7: headless egui state/interaction coverage. Rendering the operator panels here
// never opens a native viewport, starts a server or launches PowerPoint/media engines.
// Each test uses the same synthetic App established by test_app().
fn stage7_frame(app: &mut App, mut draw: impl FnMut(&mut App, &mut egui::Ui, &StateMsg)) {
    let ctx = app.ctx.clone();
    configure_operator_style(&ctx);
    let state = app.view();
    let mut input = egui::RawInput::default();
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO, egui::vec2(1400.0, 950.0),
    ));
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            draw(app, ui, &state);
        });
    });
}

fn stage7_media(id: i32, state: u8, video: bool) -> MediaInfo {
    MediaInfo {
        id, name: format!("Медиа {id}"), video, state, pos: 12, dur: 125,
        rect: [0.15, 0.2, 0.7, 0.85],
    }
}

fn stage7_remote_pdf(page: usize, pages: usize) -> StateMsg {
    StateMsg {
        active: Some(10), page, pages,
        zoom: 1.0, view: [0.0, 0.0, 1.0, 1.0],
        items: vec![ItemInfo {
            id: 10, name: "Презентация.pdf".into(), kind: "PDF".into(),
            pages, ready: true, ..Default::default()
        }],
        ..Default::default()
    }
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
fn ui_video_label_covers_all_playback_states() {
    for (state, prefix, color) in [
        (VideoState::Loading, "видео загружается", GRAY),
        (VideoState::Armed, "готово к запуску", GREEN),
        (VideoState::Playing, "▶ 01:01 / 02:05", GREEN),
        (VideoState::Paused, "пауза 01:01 / 02:05", BLUE),
    ] {
        let (label, actual) = video_label(&VideoInfo { state, pos: 61, dur: 125 });
        assert!(label.starts_with(prefix), "{label:?}");
        assert_eq!(actual, color);
    }
}

#[test]
fn ui_health_level_colors_distinguish_all_severities() {
    assert_eq!(level_color(health::Level::Ok), GREEN);
    assert_eq!(level_color(health::Level::Bad), RED);
    assert_ne!(level_color(health::Level::Warn), GREEN);
    assert_ne!(level_color(health::Level::Warn), RED);
}

#[test]
fn ui_versions_compare_numerically_not_lexicographically() {
    use std::cmp::Ordering as O;
    assert_eq!(version_cmp("2.10.0", "2.9.9"), O::Greater);
    assert_eq!(version_cmp("2.4.1", "2.4.1"), O::Equal);
    assert_eq!(version_cmp("", "1.0"), O::Less);
    assert_eq!(version_cmp("2.bad.1", "2.0.1"), O::Equal);
    assert_eq!(version_cmp("2.4", "2.4.0"), O::Less);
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
fn ui_thumbnail_window_handles_page_zero() {
    assert!(thumb_near(0, 0));
    assert!(thumb_near(1, 0));
    assert!(thumb_near(2, 0));
    assert!(!thumb_near(3, 0));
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
fn ui_goto_typed_refuses_video_and_inactive_presentations() {
    let mut a = test_app();
    let view = stage7_remote_pdf(0, 10);
    assert!(!a.goto_typed("12", false, &view));
    assert_eq!(a.ui.goto_buf, "12");
    let mut video = view.clone();
    video.video = Some(VideoInfo { state: VideoState::Armed, pos: 0, dur: 0 });
    assert!(!a.goto_typed("3", false, &video));
    assert!(a.ui.goto_buf.is_empty());
    let mut inactive = view;
    inactive.active = None;
    assert!(!a.goto_typed("2", true, &inactive));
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
fn ui_timer_extra_zero_locally_and_elapsed_on_remote() {
    let mut a = test_app();
    assert_eq!(a.timer_extra(), 0);
    a.net.connected = true;
    a.stage.remote_at = Instant::now() - Duration::from_millis(70);
    assert!(a.timer_extra() >= 60);
}

#[test]
fn ui_goto_number_forwards_remote_command_without_changing_local_show() {
    let (mut a, mut rx) = mock_connected_client();
    a.net.remote = stage7_remote_pdf(4, 9);
    let view = a.view();
    a.goto_number("9", &view);
    assert!(matches!(rx.try_recv(), Ok(CliReq::Cmd(Cmd::GoTo { page: 8 }))));
    assert!(a.session.show.is_none());
}

#[test]
fn ui_remote_only_group_supports_next_prev_goto_and_typed_navigation() {
    let mut a = test_app();
    let file = fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() };
    a.show_control.start(1, file.clone(), vec![show_coordinator::ParticipantSeed {
        agent_id: "agent-a".into(), session_id: 7, show_id: 10, slide_sync: true, chairman_control: false, raster_show: false, chairman_ack: false,
    }]);
    let mut status = fleet::protocol::PresentationStatus::idle();
    status.session_id = 7;
    status.show_id = 10;
    status.phase = fleet::protocol::PresentationPhase::Shown;
    status.current_slide = Some(1);
    status.total_slides = Some(10);
    status.state_seq = 1;
    status.file = Some(file);
    a.show_control.on_status("agent-a", &status, Instant::now());

    a.act(Cmd::Next);
    assert_eq!(a.show_control.active().unwrap().target_slide, 2);
    assert!(a.session.show.is_none());
    a.act(Cmd::Prev);
    assert_eq!(a.show_control.active().unwrap().target_slide, 1);
    let view = a.view();
    assert!(view.active.is_none());
    a.goto_number("7", &view);
    assert_eq!(a.show_control.active().unwrap().target_slide, 7);
    a.goto_number("11", &view);
    assert_eq!(a.show_control.active().unwrap().target_slide, 7);
    assert!(a.ui.status.contains("Нет слайда"));
    assert!(a.goto_typed("8", true, &view));
    assert_eq!(a.show_control.active().unwrap().target_slide, 8);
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
fn ui_draw_player_with_insertion_paused_and_fading_states() {
    for state in [AudioState::Paused, AudioState::Stopping] {
        let mut a = test_app();
        a.net.connected = true;
        a.net.remote.audio.tracks = vec![
            net::TrackInfo { id: 1, name: "Музыка".into() },
            net::TrackInfo { id: 2, name: "Вставка".into() },
        ];
        a.net.remote.audio.current = Some(1);
        a.net.remote.audio.state = state;
        a.net.remote.audio.insert = Some(2);
        a.net.remote.audio.insert_state = AudioState::Playing;
        a.net.remote.audio.pos = 45;
        a.net.remote.audio.dur = 90;
        a.net.remote.audio.insert_dur = 12;
        stage7_frame(&mut a, |a, ui, state| a.player_panel(ui, state));
    }
}

#[test]
fn controller_help_has_no_legacy_network_workflow() {
    assert!(
        !ui::HELP.iter().any(|(title, _)| title.contains("Сеть")),
        "справка не предлагает старую сетевую вкладку"
    );
    assert!(
        !ui::HELP
            .iter()
            .flat_map(|(_, rows)| rows.iter())
            .any(|(_, text)| text.contains("Резервный сервер") || text.contains("Запустить сервер")),
        "справка не предлагает классический сервер"
    );
}

#[test]
fn controller_starts_without_legacy_network_services() {
    let mut a = test_app();
    a.cfg.ip = "10.0.0.2".into();
    a.cfg.port = "15001".into();
    a.cfg.reserve = "10.0.0.2:15001".into();
    a.cfg.servers = vec![saved_server("Старый сервер", "10.0.0.2", "15001", "secret")];
    a.net.autostart = true;
    assert!(a.net.server.is_none(), "классический сервер не стартует");
    assert!(a.net.client.is_none(), "классический клиент не подключается");
    assert!(!a.net.server_online);
    assert!(!a.net.connected);
    assert!(a.fleet.controller.handle.is_none(), "Fleet также не стартует автоматически");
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
fn ui_draw_top_bar_on_client_and_local_server() {
    let mut a = test_app();
    stage7_frame(&mut a, |a, ui, _| a.top_bar(ui));
    let (mut a, _rx) = mock_connected_client();
    a.net.remote = stage7_remote_pdf(1, 4);
    a.net.remote.audio.tracks = vec![net::TrackInfo { id: 11, name: "Трек".into() }];
    a.net.remote.audio.current = Some(11);
    a.net.remote.audio.state = AudioState::Playing;
    stage7_frame(&mut a, |a, ui, state| {
        a.top_bar(ui);
        a.tab_row(ui, state);
    });
}

#[test]
fn ui_draw_health_window_empty_and_real_samples() {
    let mut a = test_app();
    a.ui.health_open = true;
    a.net.server_online = true;
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.health_window(&ctx); });
    assert!(a.ui.health_open);
    a.net.local_health = Some(healthy_snapshot());
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.health_window(&ctx); });
    assert!(a.ui.health_open);
}

#[test]
fn ui_draw_health_window_closes_when_neither_server_nor_client() {
    let mut a = test_app();
    a.ui.health_open = true;
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.health_window(&ctx); });
    assert!(!a.ui.health_open);
}

#[test]
fn ui_draw_alarm_on_connection_loss_and_reconnect_countdown() {
    let mut a = test_app();
    a.net.lost = Some("сетевой кабель отключён".into());
    a.net.reconnect = Some((3, Instant::now()));
    a.cfg.servers.push(saved_server("Резерв", "10.0.0.3", "14999", "pwd"));
    a.cfg.reserve = "10.0.0.3:14999".into();
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.alarm_bar(&ctx); });
    assert!(a.net.lost.is_some());
}

#[test]
fn ui_draw_reserve_editor_with_invalid_and_valid_port() {
    let mut a = test_app();
    a.ui.reserve_form = Some(saved_server("Тест", "10.0.0.2", "oops", "p"));
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.reserve_window(&ctx); });
    assert!(a.ui.reserve_form.is_some());
    a.ui.reserve_form = Some(saved_server("Тест", "10.0.0.2", "15000", "p"));
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.reserve_window(&ctx); });
    assert!(a.ui.reserve_form.is_some());
}

#[test]
fn ui_draw_help_window_and_version_mismatch_banners() {
    let mut a = test_app();
    a.ui.help_open = true;
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.help_window(&ctx); });
    assert!(a.ui.help_open);
    a.net.connected = true;
    a.ui.got_state = true;
    a.net.remote.version = "1.0.0".into();
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.version_bar(&ctx); });
    a.net.remote.version = "99.0.0".into();
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.version_bar(&ctx); });
    assert!(!a.ui.version_hidden);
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
fn ui_draw_background_menu_when_default_or_custom_is_selected() {
    for current in ["", "stage.png"] {
        let mut a = test_app();
        stage7_frame(&mut a, |a, ui, _| a.background_menu(ui, current));
        assert!(a.ui.confirm.is_none());
    }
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

fn stage7_key_commands(view: &StateMsg, keys: &[egui::Key], modifiers: egui::Modifiers) -> Vec<Cmd> {
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput::default();
    raw.modifiers = modifiers;
    raw.events = keys.iter().map(|&key| egui::Event::Key {
        key, physical_key: None, pressed: true, repeat: false, modifiers,
    }).collect();
    let mut cmds = Vec::new();
    let _ = ctx.run(raw, |ctx| cmds = nav_keys(ctx, view, false));
    cmds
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
fn ui_keyboard_navigation_works_for_remote_group_without_local_show() {
    let mut state = stage7_remote_pdf(0, 10);
    state.active = None;
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput::default();
    raw.events = [egui::Key::ArrowDown, egui::Key::ArrowUp, egui::Key::Home].iter().map(|&key| {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
    }).collect();
    let mut cmds = Vec::new();
    let _ = ctx.run(raw, |ctx| cmds = nav_keys(ctx, &state, true));
    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::Next)));
    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::Prev)));
    assert!(cmds.iter().any(|cmd| matches!(cmd, Cmd::GoTo { page: 0 })));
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
fn ui_keyboard_without_active_show_ignores_slide_arrows_and_esc() {
    let state = StateMsg::default();
    let cmds = stage7_key_commands(&state, &[
        egui::Key::ArrowRight, egui::Key::ArrowLeft,
        egui::Key::Escape, egui::Key::Space,
    ], egui::Modifiers::NONE);
    assert!(cmds.is_empty());
}

fn press_presentation_arrow(app: &mut App, key: egui::Key) -> bool {
    let ctx = egui::Context::default();
    let mut raw = egui::RawInput::default();
    raw.events = vec![egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE
    }];
    let mut handled = false;
    let _ = ctx.run(raw, |ctx| handled = app.handle_presentation_arrows(ctx));
    handled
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
fn presentation_arrows_route_group_first_and_one_press_one_step() {
    let mut group = test_app();
    group
        .show_control
        .start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    assert!(press_presentation_arrow(&mut group, egui::Key::ArrowRight));
    assert_eq!(
        group.show_control.active().unwrap().target_slide,
        crate::material::ShowPosition::Indexed(2),
        "одно нажатие — один шаг группы"
    );
    assert!(press_presentation_arrow(&mut group, egui::Key::ArrowLeft));
    assert_eq!(
        group.show_control.active().unwrap().target_slide,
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
fn presentation_group_nav_takes_priority_over_independent_local_show() {
    let mut app = test_app();
    app.show_control
        .start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    open_pdf(&mut app, 32, 5);
    let local_page = app.session.show.as_ref().unwrap().page;
    app.presentation_next();
    assert_eq!(
        app.show_control.active().unwrap().target_slide,
        crate::material::ShowPosition::Indexed(2)
    );
    assert_eq!(app.session.show.as_ref().unwrap().page, local_page);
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
fn local_image_and_standalone_video_do_not_offer_arrows() {
    let mut app = test_app();
    stage8_video(&mut app, 36);
    app.session.items.push(Item { kind: "видео".into(), ..pdf_item(36, 1) });
    let video = app.preview_navigation_availability(&app.local_state());
    assert_eq!(
        (video.prev, video.next),
        (false, false),
        "отдельное видео использует видеопульт, а не стрелки"
    );

    app.session.items.push(Item { kind: KIND_IMAGE.into(), ..pdf_item(37, 1) });
    app.session.show_gen += 1;
    app.session.show = Some(Show {
        id: 37,
        page: 0,
        pages: 1,
        gen: app.session.show_gen,
        kind: ShowKind::Image(None),
        opened: Instant::now(),
        zoom: 1.0,
        center: (0.5, 0.5)
    });
    let image = app.preview_navigation_availability(&app.local_state());
    assert_eq!(
        (image.prev, image.next),
        (false, false),
        "изображению стрелки не нужны"
    );
}

#[test]
fn list_double_click_uses_local_show_without_selected_remote_targets() {
    let mut app = test_app();
    let mut agent = fleet::registry::AgentRecord::new("agent-a", "Agent A");
    agent.state = fleet::registry::AgentConnectionState::Online;
    app.fleet.registry.upsert(agent);
    app.session.items.push(pdf_item(41, 5));
    app.launch_material_from_list(41);
    assert_eq!(app.session.show.as_ref().map(|show| show.id), Some(41));
    assert!(app.show_control.active().is_none());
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
fn ui_draw_health_warning_when_remote_server_is_overloaded() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote_live = true;
    a.net.last_seen = Some(Instant::now());
    a.net.remote_health = Some(health::HealthInfo {
        cpu: 99.0, disk_free_mb: 300, ..healthy_snapshot()
    });
    stage7_frame(&mut a, |a, _, _| { let ctx = a.ctx.clone(); a.alarm_bar(&ctx); });
    assert!(a.net.connected);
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
fn command_move_ignores_first_last_and_missing_items() {
    let mut a = test_app();
    for id in [10, 20] { a.session.items.push(pdf_item(id, 3)); }
    for cmd in [Cmd::Move { id: 10, up: true }, Cmd::Move { id: 20, up: false }, Cmd::Move { id: 404, up: true }] {
        a.apply(cmd);
    }
    assert_eq!(a.session.items.iter().map(|it| it.id).collect::<Vec<_>>(), vec![10, 20]);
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
fn command_removing_unrelated_item_preserves_active_show() {
    let mut a = test_app();
    open_pdf(&mut a, 10, 6);
    a.session.items.push(pdf_item(20, 3));
    a.apply(Cmd::Remove { id: 20 });
    assert_eq!(a.session.show.as_ref().unwrap().id, 10);
    a.apply(Cmd::Remove { id: 404 });
    assert_eq!(a.session.items.len(), 1);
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
fn command_audio_volume_clamps_without_needing_audio_engine() {
    let mut a = test_app();
    a.apply(Cmd::AudioVolume { volume: 200 });
    assert_eq!(a.player.engine.volume, 100);
    assert_eq!(a.cfg.audio_volume, 100);
    a.apply(Cmd::AudioVolume { volume: 27 });
    assert_eq!(a.player.engine.volume, 27);
    assert_eq!(a.cfg.audio_volume, 27);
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

// Stage 8: drive the real event dispatcher with synthetic, in-memory events.
// No COM bridge, audio device, native window, video decoding, or network port.
fn stage8_ppt(app: &mut App, id: u64) {
    app.session.items.push(Item { kind: "PPTX".into(), pdf: None, slides: None, ..pdf_item(id, 6) });
    app.session.show_gen += 1;
    app.session.show = Some(Show {
        id, page: 0, pages: 6, gen: app.session.show_gen,
        kind: ShowKind::Ppt(PptShow {
            phase: PptPhase::PreparingPowerPoint, hwnd: 0, zoom_img: None,
            zoom_busy: None, zoom_up: false, media: (0, vec![]),
        }),
        opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5),
    });
}

fn stage8_video(app: &mut App, id: u64) {
    app.session.show_gen += 1;
    app.session.show = Some(Show {
        id, page: 0, pages: 1, gen: app.session.show_gen,
        kind: ShowKind::Video(VideoShow {
            player: video::mock_for_tests(),
            hwnd: None,
            state: VideoState::Loading,
            phase: crate::fleet::protocol::VideoPhase::Preparing,
            pos: 0.0,
            dur: 0.0,
            muted_desired: false,
            muted_confirmed: None,
            mute_error: None,
            playback_error: None,
        }),
        opened: Instant::now(), zoom: 1.0, center: (0.5, 0.5),
    });
}

fn stage8_img() -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([2, 2], &[
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ])
}

fn stage8_out(app: &mut App, msg: Out) {
    app.bus.tx.send(msg).unwrap();
    let ctx = app.ctx.clone();
    app.poll(&ctx);
}

#[test]
fn stage84_local_video_window_owns_stage_until_confirmed_close() {
    let mut a = test_app();
    stage8_video(&mut a, 8401);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Window(101) });
    for state in [VideoState::Loading, VideoState::Armed, VideoState::Playing, VideoState::Paused] {
        if let ShowKind::Video(video) = &mut a.session.show.as_mut().unwrap().kind {
            video.state = state;
        }
        assert!(
            !a.session.show.as_ref().unwrap().stage_on_top_with(|_| true),
            "видео выше фона в состоянии {state:?}"
        );
    }
    assert!(
        a.session.show.as_ref().unwrap().stage_on_top_with(|_| false),
        "недействительный HWND не блокирует возврат фона"
    );
    stage8_out(&mut a, Out::Video { gen: gen + 1, ev: video::VideoEvent::Window(999) });
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().hwnd, Some(101));
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ended });
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().hwnd, Some(101));
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Stopped });
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().hwnd, Some(101));

    a.close_show();
    assert!(a.session.show.is_none());
    assert_eq!(a.local_video_closing.len(), 1);
    assert_eq!(a.local_video_closing[0].0, gen);
    assert_eq!(a.local_video_closing[0].1, Some(101));
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Closed });
    assert!(a.local_video_closing.is_empty(), "Closed возвращает фон");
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

fn stage8_client(app: &mut App, ev: CliEvent) {
    app.net.cli_tx.send(ev).unwrap();
    let ctx = app.ctx.clone();
    app.poll(&ctx);
}

fn stage8_server(app: &mut App, ev: SrvEvent) {
    app.net.srv_tx.send(ev).unwrap();
    let ctx = app.ctx.clone();
    app.poll(&ctx);
}

fn stage8_ppt_info(app: &App) -> &PptShow {
    match &app.session.show.as_ref().unwrap().kind {
        ShowKind::Ppt(p) => p,
        _ => panic!("expected PPT show"),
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
fn stage8_video_ready_transitions_to_armed() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(85.0) });
    let v = a.local_state().video.unwrap();
    assert_eq!(v.state, VideoState::Armed);
    assert_eq!(v.dur, 85);
}

#[test]
fn stage8_video_loading_ignores_playing_flag_until_armed() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Pos { pos: 4.0, dur: 40.0, playing: true } });
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Loading);
}

#[test]
fn stage8_video_playing_and_paused_follow_position_events() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    a.apply(Cmd::Play); // loading: ignored
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(100.0) });
    a.apply(Cmd::Play); // armed: starts playback without a native player
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Pos { pos: 25.5, dur: 100.0, playing: false } });
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Paused);
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Pos { pos: 26.0, dur: 100.0, playing: true } });
    let v = a.local_state().video.unwrap();
    assert_eq!(v.state, VideoState::Playing);
    assert_eq!(v.pos, 26);
}

#[test]
fn stage642_video_status_distinguishes_ready_stopped_and_ended() {
    let mut a = test_app();
    stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(30.0) });
    let phase = |a: &App| match &a.session.show.as_ref().unwrap().kind {
        ShowKind::Video(v) => v.phase,
        _ => panic!("Video expected"),
    };
    assert_eq!(phase(&a), fleet::protocol::VideoPhase::Ready);
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Stopped });
    assert_eq!(phase(&a), fleet::protocol::VideoPhase::Stopped);
    assert_eq!(a.session.show.as_ref().unwrap().video().unwrap().state, VideoState::Armed);
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ended });
    assert_eq!(phase(&a), fleet::protocol::VideoPhase::Ended);
    let v = a.session.show.as_ref().unwrap().video().unwrap();
    assert_eq!(v.pos, 0.0);
    assert_eq!(v.state, VideoState::Armed, "Classic по-прежнему Armed после Ended");
}

#[test]
fn stage642_local_video_mute_event_is_kept_for_group_status() {
    let mut a = test_app();
    stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video {
        gen,
        ev: video::VideoEvent::Mute {
            desired: true,
            confirmed: Some(true),
            error: None,
        },
    });
    let v = a.session.show.as_ref().unwrap().video().unwrap();
    assert!(v.muted_desired);
    assert_eq!(v.muted_confirmed, Some(true));
    assert!(a.session.dirty);
}

#[test]
fn stage642_local_video_group_tick_feeds_actual_status_to_coordinator() {
    let mut a = test_app();
    a.session.items.push(Item {
        id: 1,
        name: "clip.mp4".into(),
        kind: "ВИДЕО".into(),
        src: PathBuf::from("clip.mp4"),
        pdf: None,
        pages: 1,
        status: Status::Ready,
        slides: None,
        repeat: false,
        linked: Vec::new(),
    });
    stage8_video(&mut a, 1);
    let gen = a.session.show_gen;
    let plan = a.show_control.start(
        700,
        fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "clip.mp4".into() },
        vec![show_coordinator::ParticipantSeed {
            agent_id: show_coordinator::LOCAL_TARGET.into(),
            session_id: 0,
            show_id: gen,
            slide_sync: true,
            chairman_control: false,
            raster_show: false,
            chairman_ack: false,
        }],
    );
    assert!(plan.close.is_empty());
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(10.0) });
    a.show_control_tick();
    let video = a.show_control.video_status(show_coordinator::LOCAL_TARGET).unwrap();
    assert_eq!(video.state, fleet::protocol::VideoPhase::Ready);
    assert_eq!(video.material_sha256, "a".repeat(64));
    assert_eq!(
        a.show_control.active().unwrap().participants[show_coordinator::LOCAL_TARGET].phase,
        fleet::protocol::PresentationPhase::Shown
    );
    stage8_out(&mut a, Out::Video {
        gen,
        ev: video::VideoEvent::Mute {
            desired: true,
            confirmed: Some(true),
            error: None,
        },
    });
    a.show_control_tick();
    let video = a.show_control.video_status(show_coordinator::LOCAL_TARGET).unwrap();
    assert_eq!(video.muted_confirmed, Some(true));
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Stopped });
    a.show_control_tick();
    let video = a.show_control.video_status(show_coordinator::LOCAL_TARGET).unwrap();
    assert_eq!(video.state, fleet::protocol::VideoPhase::Stopped);
    assert!(a.show_control.active().is_some(), "Stop не завершает группу");
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ended });
    a.show_control_tick();
    let video = a.show_control.video_status(show_coordinator::LOCAL_TARGET).unwrap();
    assert_eq!(video.state, fleet::protocol::VideoPhase::Ended);
    assert!(a.show_control.active().is_some(), "Ended не завершает группу");
}

#[test]
fn stage642_local_video_group_commands_require_group_ownership() {
    let mut a = test_app();
    a.session.items.push(Item {
        id: 1,
        name: "clip.mp4".into(),
        kind: "ВИДЕО".into(),
        src: PathBuf::from("clip.mp4"),
        pdf: None,
        pages: 1,
        status: Status::Ready,
        slides: None,
        repeat: false,
        linked: Vec::new(),
    });
    stage8_video(&mut a, 1);
    let gen = a.session.show_gen;
    a.show_control.start(
        700,
        fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "clip.mp4".into() },
        vec![show_coordinator::ParticipantSeed {
            agent_id: show_coordinator::LOCAL_TARGET.into(),
            session_id: 0,
            show_id: gen,
            slide_sync: true,
            chairman_control: false,
            raster_show: false,
            chairman_ack: false,
        }],
    );
    for control in [
        fleet::protocol::VideoControl::Start,
        fleet::protocol::VideoControl::Pause,
        fleet::protocol::VideoControl::Resume,
        fleet::protocol::VideoControl::Stop,
        fleet::protocol::VideoControl::Restart,
        fleet::protocol::VideoControl::SetMuted(true),
    ] {
        a.apply_local_video_control(control);
        assert!(a.session.dirty);
    }
    // Другой локальный материал не получает групповые команды.
    a.session.show.as_mut().unwrap().gen = gen + 1;
    a.ui.status.clear();
    a.apply_local_video_control(fleet::protocol::VideoControl::Pause);
    assert!(a.ui.status.contains("не принадлежит активной группе"));
}

#[test]
fn stage8_video_end_arms_again_without_closing_file() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(30.0) });
    a.apply(Cmd::Play);
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ended });
    let v = a.local_state().video.unwrap();
    assert_eq!(v.state, VideoState::Armed);
    assert_eq!(v.pos, 0);
    assert!(a.ui.status.contains("готово"));
    assert!(a.session.show.is_some());
}

#[test]
fn stage8_video_error_closes_only_current_generation() {
    let mut a = test_app(); stage8_video(&mut a, 22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen: gen + 1, ev: video::VideoEvent::Error("stale".into()) });
    assert!(a.session.show.is_some());
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Error("decoder failed".into()) });
    assert!(a.session.show.is_none());
    assert!(a.ui.status.contains("decoder failed"));
}

#[test]
fn stage8_video_events_do_not_turn_pdf_into_video() {
    let mut a = test_app(); open_pdf(&mut a, 22, 4);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(100.0) });
    assert!(a.local_state().video.is_none());
    assert_eq!(a.local_state().pages, 4);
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
fn stage8_prepared_failure_and_missing_links_produce_visible_errors() {
    let mut a = test_app(); a.session.items.push(Item { status: Status::Preparing, ..pdf_item(12, 0) });
    stage8_out(&mut a, Out::Prepared { id: 12, result: Err("damaged".into()), linked: vec!["a.mp4".into()] });
    assert!(matches!(&a.session.items[0].status, Status::Error(s) if s == "damaged"));
    assert!(a.ui.status.contains("a.mp4"));
}

#[test]
fn stage8_prepared_event_for_deleted_file_is_ignored() {
    let mut a = test_app();
    stage8_out(&mut a, Out::Prepared { id: 999, result: Ok((None, 55)), linked: vec![] });
    assert!(a.session.items.is_empty());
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
fn stage8_ppt_focus_expired_restore_reports_failure_without_valid_window() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.ppt.focus = PptFocus::Restoring { window: "other".into() };
    a.ppt.focus_restore_deadline = Some(Instant::now() - Duration::from_secs(1));
    a.ppt.focus_polled = Instant::now() - Duration::from_secs(1);
    let ctx = a.ctx.clone(); a.tick_ppt_focus(&ctx);
    assert_eq!(a.ppt.focus, PptFocus::RestoreFailed { window: "other".into() });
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
fn stage8_client_rtt_and_health_restore_live_telemetry() {
    let mut a = test_app();
    stage8_client(&mut a, CliEvent::Rtt(88));
    assert_eq!(a.net.rtt, Some(88)); assert!(a.net.remote_live);
    stage8_client(&mut a, CliEvent::Health(health::HealthInfo { cpu: 12.0, ..Default::default() }));
    assert_eq!(a.net.remote_health.as_ref().unwrap().cpu, 12.0);
    assert!(a.net.health_at.is_some());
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
fn stage8_client_state_updates_active_item_and_last_show() {
    let mut a = test_app(); a.net.connected = true;
    let remote = StateMsg {
        items: vec![ItemInfo { id: 51, name: "music.pdf".into(), kind: "PDF".into(), ready: true, ..Default::default() }],
        active: Some(51), page: 4, message: "remote message".into(),
        version: env!("CARGO_PKG_VERSION").into(), ..Default::default()
    };
    stage8_client(&mut a, CliEvent::State(remote));
    assert!(a.ui.got_state);
    assert_eq!(a.session.last_show, Some(("music.pdf".into(), 4)));
    assert_eq!(a.ui.status, "remote message");
}

#[test]
fn stage8_client_close_after_connection_schedules_reconnect() {
    let mut a = test_app(); a.net.connected = true;
    stage8_client(&mut a, CliEvent::Closed("connection lost".into()));
    assert!(!a.net.connected);
    assert!(a.net.lost.is_some());
    assert!(a.net.reconnect.is_some());
    assert!(a.net.remote.items.is_empty());
    assert!(!a.net.remote_live);
}

#[test]
fn stage8_client_bad_password_disables_retries() {
    let mut a = test_app(); a.net.connected = true;
    stage8_client(&mut a, CliEvent::Closed("Неверный пароль".into()));
    assert!(a.net.reconnect.is_none());
    assert_eq!(a.ui.net_status, "Неверный пароль");
}

#[test]
fn stage8_client_voluntary_disconnect_leaves_no_alarm() {
    let mut a = test_app(); a.net.connected = true;
    stage8_client(&mut a, CliEvent::Closed(String::new()));
    assert!(a.net.lost.is_none());
    assert!(a.net.reconnect.is_none());
    assert_eq!(a.ui.net_status, "Отключено");
}

#[test]
fn stage8_client_thumbnail_is_accepted_only_for_current_remote_show() {
    let mut a = test_app(); a.net.connected = true;
    a.net.remote.active = Some(7);
    stage8_client(&mut a, CliEvent::Thumb { id: 8, page: 0, image: stage8_img() });
    assert!(a.render.previews.is_empty());
    stage8_client(&mut a, CliEvent::Thumb { id: 7, page: 1, image: stage8_img() });
    assert!(a.render.previews.contains_key(&(7, 1)));
}

#[test]
fn stage8_server_failed_and_client_count_are_reported() {
    let mut a = test_app();
    stage8_server(&mut a, SrvEvent::Clients(4));
    assert_eq!(a.net.clients, 4);
    stage8_server(&mut a, SrvEvent::Failed("occupied port".into()));
    assert!(!a.net.server_online);
    assert!(a.ui.net_status.contains("occupied port"));
}

#[test]
fn stage8_server_detects_old_protocol_client() {
    let mut a = test_app();
    stage8_server(&mut a, SrvEvent::Hello { version: String::new() });
    assert!(a.ui.status.contains("обновите"));
    a.ui.status.clear();
    stage8_server(&mut a, SrvEvent::Hello { version: env!("CARGO_PKG_VERSION").into() });
    assert!(a.ui.status.is_empty());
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
fn stage8_server_does_not_execute_commands_without_server() {
    let mut a = test_app(); a.session.items.push(pdf_item(1, 3));
    stage8_server(&mut a, SrvEvent::Cmd(Cmd::Clear));
    assert_eq!(a.session.items.len(), 1);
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
fn stage8_ppt_zoom_not_requested_until_show_is_visible() {
    let mut a = test_app(); stage8_ppt(&mut a, 7);
    a.session.items[0].slides = Some(std::env::temp_dir().join(format!("stage8_missing_zoom_{}", net::unique_prefix())));
    a.session.show.as_mut().unwrap().zoom = 2.0;
    a.tick_ppt_zoom();
    assert_eq!(stage8_ppt_info(&a).zoom_busy, None);
}

struct Stage8Scratch(PathBuf);
impl Stage8Scratch {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("presentator_stage8_state_{}", net::unique_prefix()));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn path(&self, file: &str) -> PathBuf { self.0.join(file) }
}
impl Drop for Stage8Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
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

/// FIX-04: список — только восстановление, никакой уборки чужого рабочего каталога.
fn list_controller(work: &Path, port: &str) -> App {
    let mut a = test_app();
    a.work_dir = work.to_path_buf();
    a.cfg.port = port.into();
    a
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
fn stage8_video_navigation_commands_keep_video_item_open() {
    let mut a = test_app(); stage8_video(&mut a, 41);
    let id = a.session.show.as_ref().unwrap().id;
    for cmd in [Cmd::Next, Cmd::Prev, Cmd::GoTo { page: 0 }, Cmd::GoTo { page: 99 }] {
        a.apply(cmd);
        assert_eq!(a.session.show.as_ref().unwrap().id, id);
    }
}

#[test]
fn stage8_video_transport_toggles_armed_playing_and_paused() {
    let mut a = test_app(); stage8_video(&mut a, 41);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(50.0) });
    a.apply(Cmd::Play);
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Playing);
    a.apply(Cmd::Play);
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Paused);
    a.apply(Cmd::Play);
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Playing);
}

#[test]
fn stage8_video_repeat_updates_open_player_and_item() {
    let mut a = test_app(); stage8_video(&mut a, 41);
    a.session.items.push(Item { kind: "ВИДЕО".into(), pdf: None, ..pdf_item(41, 0) });
    a.apply(Cmd::VideoRepeat { id: 41, on: true });
    assert!(a.session.items[0].repeat);
    assert!(a.session.show.is_some());
    a.apply(Cmd::VideoRepeat { id: 41, on: false });
    assert!(!a.session.items[0].repeat);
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


// Stage 9: exercise the real scene-building path with an egui context in memory.
// In windowed mode these tests do not move an OS window or contact PowerPoint.
fn stage9_scene_frame(a: &mut App) {
    a.stage.visible = true;
    a.stage.bg_checked = true; // no disk access or asynchronous background loading
    a.cfg.windowed = true;
    let ctx = a.ctx.clone();
    ctx.set_embed_viewports(true); // the stage is rendered inside the test frame
    let mut input = egui::RawInput::default();
    input.screen_rect = Some(egui::Rect::from_min_size(
        egui::Pos2::ZERO, egui::vec2(1280.0, 720.0),
    ));
    let _ = ctx.run(input, |ctx| a.stage_window(ctx));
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
fn stage9_scene_video_armed_does_not_start_native_decoder() {
    let mut a = test_app();
    stage8_video(&mut a, 910);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(100.0) });
    stage9_scene_frame(&mut a);
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Armed);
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
fn stage19_focus_loss_and_recovery_cover_pdf_video_and_image() {
    for kind in ["PDF", "VIDEO", "IMAGE"] {
        let mut a = test_app();
        open_pdf(&mut a, 991, 4);
        if kind == "VIDEO" { stage8_video(&mut a, 991); }
        if kind == "IMAGE" { a.session.show.as_mut().unwrap().kind = ShowKind::Image(None); }
        assert!(a.show_uses_stage_focus());
        a.cfg.windowed = true; // оконный режим: только ручное восстановление
        let now = Instant::now();
        a.handle_focus_probe(ppt::FocusProbe::Focused, now, 0, true);
        assert_eq!(a.local_state().ppt_focus, PptFocus::Ok);
        a.handle_focus_probe(ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() }, now, 0, true);
        a.handle_focus_probe(
            ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() },
            now + Duration::from_millis(350),
            0,
            true,
        );
        assert_eq!(a.local_state().ppt_focus, PptFocus::Lost { window: "Office".into() });
        a.apply(Cmd::RestoreFocus);
        assert!(matches!(a.local_state().ppt_focus, PptFocus::Restoring { .. }));
        a.handle_focus_probe(ppt::FocusProbe::Focused, now, 0, true);
        a.handle_focus_probe(ppt::FocusProbe::Focused, now + Duration::from_millis(350), 0, true);
        assert_eq!(a.local_state().ppt_focus, PptFocus::Ok);
        assert!(a.ppt.focus_restore_deadline.is_none());
    }
}

#[test]
fn stage19_restore_timeout_is_reported_and_unknown_is_not_ok() {
    let mut a = test_app();
    open_pdf(&mut a, 992, 3);
    a.apply(Cmd::RestoreFocus);
    a.handle_focus_probe(ppt::FocusProbe::Unknown, Instant::now() + Duration::from_secs(3), 0, true);
    assert!(matches!(a.local_state().ppt_focus, PptFocus::RestoreFailed { .. }));
    a.handle_focus_probe(ppt::FocusProbe::Unknown, Instant::now(), 0, true);
    assert_eq!(a.local_state().ppt_focus, PptFocus::Unknown);
}

#[test]
fn stage19_operator_focus_poll_preserves_remote_server_state() {
    let mut a = test_app();
    a.net.connected = true;
    a.net.remote.active = Some(993);
    a.net.remote.ppt_focus = PptFocus::Lost { window: "Server Office".into() };
    a.ppt.focus = PptFocus::Ok;
    let ctx = a.ctx.clone();
    a.tick_ppt_focus(&ctx);
    assert_eq!(a.view().ppt_focus, PptFocus::Lost { window: "Server Office".into() });
    a.act(Cmd::RestoreFocus); // absent client must never dispatch locally
    assert_eq!(a.ppt.focus, PptFocus::Ok);
}

#[test]
fn stage19_pdf_engine_invalid_request_keeps_server_renderer() {
    let mut a = test_app();
    let before = a.local_state().pdf_engine;
    a.apply(Cmd::SetPdfEngine { engine: "invalid".into() });
    assert_eq!(a.local_state().pdf_engine, before);
    assert!(a.local_state().message.contains("Неизвестный PDF-движок"));
    assert!(a.session.dirty);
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

fn stage20_text_rects(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::epaint::Shape::Text(text) => out.push((
            text.galley.job.text.clone(),
            egui::Rect::from_min_size(text.pos, text.galley.size()),
        )),
        egui::epaint::Shape::Vec(shapes) => {
            for shape in shapes { stage20_text_rects(shape, out); }
        }
        _ => {}
    }
}

#[test]
fn stage20_video_status_never_overlaps_controls_at_narrow_widths() {
    for width in [520.0, 750.0, 1000.0] {
        for state in [VideoState::Loading, VideoState::Armed, VideoState::Playing, VideoState::Paused] {
            let mut app = test_app();
            let ctx = app.ctx.clone();
            configure_operator_style(&ctx);
            let mut view = stage7_remote_pdf(0, 1);
            view.video = Some(VideoInfo { state, pos: 61, dur: 125 });
            app.ui.status = "Длинное сообщение о состоянии сервера ".repeat(10);
            app.ui.selected = Some(10);
            let mut output = Vec::new();
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 650.0))),
                    ..Default::default()
                };
                let frame = ctx.run(input, |ctx| {
                    egui::TopBottomPanel::bottom("stage20_bottom").show(ctx, |ui| {
                        app.bottom_bar(ui, &view);
                    });
                });
                output.clear();
                for shape in &frame.shapes { stage20_text_rects(&shape.shape, &mut output); }
            }
            let (_, status_rect) = output.iter().find(|(text, _)| text.starts_with("Видео · "))
                .expect("video status must remain visible");
            for label in ["◀ Назад", "Вперёд ▶", "▶ Показать", "■ Закрыть показ", "Удалить"] {
                let (_, button_rect) = output.iter().find(|(text, _)| text == label)
                    .expect("show control must remain visible");
                assert!(!status_rect.intersects(*button_rect), "overlap at width {width}: {label}");
                assert!(button_rect.left() >= 0.0 && button_rect.right() <= width + 1.0);
            }
        }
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

// Редизайн: проверяем настоящую отрисовку egui без создания окон Windows.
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

// ---------------------------------------------------------------- PptLaunch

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
fn fix4_closing_blocks_new_open_and_keeps_runtime_identity() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    a.ppt.closing = Some(PptClosing {
        gen,
        group_id: None,
        path: None,
        started: Instant::now(),
        attempts: 1,
        retry_at: Some(Instant::now() + Duration::from_millis(750)),
        detach_attempts: 0,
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
fn fix4_closing_is_idempotent_and_blocks_navigation_and_focus() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    a.ppt.closing = Some(PptClosing {
        gen,
        group_id: None,
        path: None,
        started: Instant::now(),
        attempts: 1,
        retry_at: None,
        detach_attempts: 0,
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
fn fix4_finish_closing_releases_show_and_runs_pending_open() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    let gen = a.session.show_gen;
    a.ppt.closing = Some(PptClosing {
        gen,
        group_id: None,
        path: None,
        started: Instant::now(),
        attempts: 1,
        retry_at: None,
        detach_attempts: 0,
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
    assert!(a.finish_embedded_ppt_close(gen));
    assert!(a.ppt.closing.is_none());
    assert!(a.ppt.closed_gens.contains(&gen));
    assert_eq!(a.session.show.as_ref().map(|show| show.id), Some(971));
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
fn ppt_launch_focus_failure_keeps_visible_show_for_manual_restore() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    let now = Instant::now();
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.phase = PptPhase::ActivatingFocus { since: now - FOCUS_TIMEOUT - Duration::from_millis(1), next: now };
        p.hwnd = 1;
    }
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(a.session.show.is_some(), "видимый показ не выбрасываем на фон из-за неподтверждённого фокуса");
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::Shown));
    assert!(matches!(a.ppt.focus, PptFocus::RestoreFailed { .. }));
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

// ------------------------------------------------ подтверждаемая COM-активация

fn com_waiting(app: &mut App, request_id: u64) {
    stage8_ppt(app, 7);
    if let ShowKind::Ppt(p) = &mut app.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::WaitingComActivation { request_id, since: Instant::now() };
    }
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
fn manual_focus_restore_after_timeout_does_not_queue_com_commands() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    a.ppt.activation_in_flight = Some(21);
    let before = a.ppt.activate_seq;
    a.apply(Cmd::RestorePptFocus);
    assert_eq!(a.ppt.activate_seq, before, "новый COM-запрос не отправляется");
    assert_eq!(a.ppt.activation_in_flight, Some(21));
    assert!(a.ui.status.contains("ещё выполняет"));
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::Shown), "Win32 fallback не запускается");
}

#[test]
fn manual_restore_is_available_after_late_completion() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    a.ppt.activation_in_flight = Some(22);
    let gen = a.session.show_gen;
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::ActivateCompleted { request_id: 22, result: Ok(()) },
    });
    assert_eq!(a.ppt.activation_in_flight, None);
    let before = a.ppt.activate_seq;
    a.apply(Cmd::RestorePptFocus);
    assert_eq!(a.ppt.activate_seq, before + 1, "после завершения ручное восстановление снова доступно");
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
fn manual_focus_restore_does_not_accumulate_com_requests() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    mark_controller_selected_for_fullscreen(&mut a);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    a.apply(Cmd::RestorePptFocus);
    // В тестовом Host нет канала: запрос не ушёл, координатор перешёл к Win32 fallback.
    assert_eq!(a.ppt.activate_seq, 1);
    assert!(matches!(stage8_ppt_info(&a).phase, PptPhase::ActivatingFocus { .. }));
    a.apply(Cmd::RestorePptFocus);
    assert_eq!(a.ppt.activate_seq, 1, "второй запрос не встаёт в очередь");
    assert!(a.ui.status.contains("уже выполняется"));
}

#[test]
fn restore_reveal_uses_sequential_activation_not_immediate_shown() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::RestoreReveal(Instant::now());
    }
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(
        matches!(stage8_ppt_info(&a).phase, PptPhase::ActivatingFocus { .. }),
        "возврат из увеличения идёт через подтверждаемую активацию"
    );
    assert!(!matches!(stage8_ppt_info(&a).phase, PptPhase::Shown));
}

// ------------------------------------------------ FIX-03/FIX-04: фокус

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

fn mark_controller_selected_for_fullscreen(app: &mut App) {
    app.cfg.windowed = false;
    app.show_control.set_local_selected(true);
    app.show_control.start(
        9000,
        fleet::protocol::FileMeta {
            sha256: "e".repeat(64),
            size: 1,
            name: "focus-test.pptx".into(),
        },
        vec![show_coordinator::ParticipantSeed {
            agent_id: show_coordinator::LOCAL_TARGET.into(),
            session_id: 0,
            show_id: 9001,
            slide_sync: true,
            chairman_control: false,
            raster_show: false,
            chairman_ack: false,
        }],
    );
}

#[test]
fn armed_fullscreen_video_is_eligible_for_focus_restore() {
    let mut a = test_app();
    stage8_video(&mut a, 1000);
    let gen = a.session.show_gen;
    a.stage.visible = true;
    mark_controller_selected_for_fullscreen(&mut a);
    assert!(!a.show_auto_focus_eligible(), "загрузка ещё не готова принимать Play");
    stage8_out(&mut a, Out::Video { gen, ev: video::VideoEvent::Ready(30.0) });
    assert_eq!(a.local_state().video.unwrap().state, VideoState::Armed);
    assert!(a.show_auto_focus_eligible(), "подготовленное видео должно получить клавиатурную цель до Space");
}

#[test]
fn fullscreen_lost_after_confirmation_starts_auto_restore() {
    let mut a = test_app();
    open_pdf(&mut a, 1001, 3);
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.auto_foreground_override = Some(false);
    let t0 = Instant::now();
    a.handle_focus_probe(ppt::FocusProbe::Focused, t0, 0, true);
    assert_eq!(a.ppt.focus, PptFocus::Ok);
    a.handle_focus_probe(ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() }, t0, 0, true);
    assert_eq!(a.ppt.focus, PptFocus::Ok, "одного замера недостаточно");
    assert_eq!(a.ppt.auto_attempts, 0);
    a.handle_focus_probe(
        ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() },
        t0 + Duration::from_millis(350),
        0,
        true,
    );
    assert_eq!(a.ppt.auto_attempts, 1, "устойчивый Lost запускает восстановление");
    assert!(a.ppt.focus_restore_deadline.is_some());
    assert!(matches!(a.ppt.focus, PptFocus::Restoring { .. }));
}

#[test]
fn windowed_focus_loss_does_not_auto_restore() {
    let mut a = test_app();
    open_pdf(&mut a, 1002, 3);
    a.cfg.windowed = true;
    a.ppt.auto_foreground_override = Some(false);
    let t0 = Instant::now();
    a.handle_focus_probe(ppt::FocusProbe::Focused, t0, 0, true);
    a.handle_focus_probe(ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() }, t0, 0, true);
    a.handle_focus_probe(
        ppt::FocusProbe::Away { hwnd: 123, title: "Office".into() },
        t0 + Duration::from_millis(350),
        0,
        true,
    );
    assert_eq!(a.ppt.focus, PptFocus::Lost { window: "Office".into() });
    assert_eq!(a.ppt.auto_attempts, 0);
    assert!(a.ppt.focus_restore_deadline.is_none());
    assert_eq!(a.ppt.auto_defer, Some("windowed"));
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
fn unknown_focus_does_not_start_auto_restore() {
    let mut a = test_app();
    open_pdf(&mut a, 1004, 3);
    a.cfg.windowed = false;
    a.ppt.auto_foreground_override = Some(false);
    a.handle_focus_probe(ppt::FocusProbe::Focused, Instant::now(), 0, true);
    a.handle_focus_probe(ppt::FocusProbe::Unknown, Instant::now(), 0, true);
    assert_eq!(a.ppt.focus, PptFocus::Unknown);
    assert_eq!(a.ppt.auto_attempts, 0);
}

#[test]
fn com_busy_blocks_auto_restore_and_keeps_operation_id() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::Shown;
    }
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.focus = PptFocus::Lost { window: "Office".into() };
    a.ppt.activation_in_flight = Some(55);
    let seq = a.ppt.activate_seq;
    a.maybe_auto_restore_with(Instant::now(), "Office", false);
    assert_eq!(a.ppt.activation_in_flight, Some(55), "идентификатор не перезаписан");
    assert_eq!(a.ppt.activate_seq, seq, "второй COM-запрос не отправлен");
    assert_eq!(a.ppt.auto_defer, Some("com_busy"));
    assert!(!matches!(a.ppt.focus, PptFocus::Restoring { .. }));
}

#[test]
fn auto_restore_does_not_bypass_com_busy_on_restore_reveal() {
    let mut a = test_app();
    stage8_ppt(&mut a, 7);
    if let ShowKind::Ppt(p) = &mut a.session.show.as_mut().unwrap().kind {
        p.hwnd = 123;
        p.phase = PptPhase::RestoreReveal(Instant::now());
    }
    a.ppt.activation_in_flight = Some(56);
    let seq = a.ppt.activate_seq;
    let ctx = a.ctx.clone();
    a.tick_ppt(&ctx);
    assert!(
        matches!(stage8_ppt_info(&a).phase, PptPhase::Shown),
        "при занятом COM возврат из увеличения не зависает в ожидании"
    );
    assert_eq!(a.ppt.activation_in_flight, Some(56));
    assert_eq!(a.ppt.activate_seq, seq);
}

#[test]
fn auto_restore_attempts_are_bounded() {
    let mut a = test_app();
    open_pdf(&mut a, 1005, 3);
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.focus = PptFocus::Lost { window: "Office".into() };
    a.ppt.auto_attempts = AUTO_RESTORE_MAX;
    a.maybe_auto_restore_with(Instant::now(), "Office", false);
    assert!(matches!(a.ppt.focus, PptFocus::RestoreFailed { .. }));
    assert!(a.ppt.focus_restore_deadline.is_none(), "новых попыток нет");
    assert_eq!(a.ppt.auto_attempts, AUTO_RESTORE_MAX);
}

#[test]
fn repeated_probe_during_auto_restore_does_not_duplicate_requests() {
    let mut a = test_app();
    open_pdf(&mut a, 1006, 3);
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.focus = PptFocus::Lost { window: "Office".into() };
    let now = Instant::now();
    a.maybe_auto_restore_with(now, "Office", false);
    assert_eq!(a.ppt.auto_attempts, 1);
    for _ in 0..3 {
        a.maybe_auto_restore_with(now, "Office", false);
    }
    assert_eq!(a.ppt.auto_attempts, 1, "повторные тики не шлют новые запросы");
    assert!(a.ppt.focus_restore_deadline.is_some());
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

#[test]
fn paused_or_zoomed_show_does_not_auto_restore() {
    let mut a = test_app();
    open_pdf(&mut a, 1009, 3);
    mark_controller_selected_for_fullscreen(&mut a);
    a.ppt.focus = PptFocus::Lost { window: "Office".into() };
    a.stage.auto_focus_paused = true;
    a.maybe_auto_restore_with(Instant::now(), "Office", false);
    assert_eq!(a.ppt.auto_attempts, 0);
    assert_eq!(a.ppt.auto_defer, Some("not_shown"));
    a.stage.auto_focus_paused = false;
    a.session.show.as_mut().unwrap().zoom = 2.0;
    a.maybe_auto_restore_with(Instant::now(), "Office", false);
    assert_eq!(a.ppt.auto_attempts, 0, "во время увеличения авто-восстановление выключено");
}

// Stage 5.1: маршрутизация локального показа и группы, Home/End и проверяемый
// локальный переход. Без реального PowerPoint, окна и сети.
fn stage51_group_file() -> fleet::protocol::FileMeta {
    fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() }
}

fn stage51_remote_seed() -> show_coordinator::ParticipantSeed {
    show_coordinator::ParticipantSeed {
        agent_id: "agent-a".into(),
        session_id: 7,
        show_id: 10,
        slide_sync: true,
        chairman_control: false, raster_show: false, chairman_ack: false,
    }
}

fn stage51_local_seed(show_id: u64) -> show_coordinator::ParticipantSeed {
    show_coordinator::ParticipantSeed {
        agent_id: show_coordinator::LOCAL_TARGET.into(),
        session_id: 0,
        show_id,
        slide_sync: true,
        chairman_control: false, raster_show: false, chairman_ack: false,
    }
}

fn stage51_group_shown(app: &mut App, total: u32) {
    let mut status = fleet::protocol::PresentationStatus::idle();
    status.session_id = 7;
    status.show_id = 10;
    status.phase = fleet::protocol::PresentationPhase::Shown;
    status.current_slide = Some(1);
    status.total_slides = Some(total);
    status.state_seq = 1;
    status.file = Some(stage51_group_file());
    app.show_control.on_status("agent-a", &status, Instant::now());
}

#[test]
fn stage51_independent_local_pdf_is_not_captured_by_remote_group() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    open_pdf(&mut a, 21, 5);
    a.act(Cmd::GoTo { page: 2 });
    assert_eq!(a.session.show.as_ref().unwrap().page, 2, "локальный PDF получил команду");
    assert_eq!(a.show_control.active().unwrap().target_slide, 1, "группа не перехватила GoTo");
}

#[test]
fn stage51_independent_local_video_is_not_captured_by_remote_group() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    stage8_video(&mut a, 22);
    a.act(Cmd::GoTo { page: 3 });
    assert!(a.session.show.is_some());
    assert_eq!(a.show_control.active().unwrap().target_slide, 1, "видео не управляет группой");
}

#[test]
fn stage51_independent_local_powerpoint_is_not_captured_by_remote_group() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    stage8_ppt(&mut a, 23);
    a.act(Cmd::Next);
    assert_eq!(a.show_control.active().unwrap().target_slide, 1, "локальный PPTX не управляет группой");
    a.act(Cmd::Prev);
    assert_eq!(a.show_control.active().unwrap().target_slide, 1);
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
fn stage51_local_close_does_not_close_remote_group() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed()]);
    open_pdf(&mut a, 25, 5);
    a.act(Cmd::Close);
    assert!(a.session.show.is_none());
    assert!(a.show_control.active().is_some());
    assert!(!a.show_control.active().unwrap().closing);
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
fn stage51_plain_local_mode_without_fleet_still_navigates() {
    let mut a = test_app();
    open_pdf(&mut a, 27, 5);
    a.act(Cmd::GoTo { page: 3 });
    assert_eq!(a.session.show.as_ref().unwrap().page, 3);
    a.act(Cmd::Close);
    assert!(a.session.show.is_none());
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
fn stage51_local_position_requires_com_and_does_not_trust_show_page_zero() {
    let mut a = test_app();
    stage8_ppt(&mut a, 29);
    let gen = a.session.show_gen;
    if let Some(ShowKind::Ppt(ppt)) = a.session.show.as_mut().map(|show| &mut show.kind) {
        ppt.phase = PptPhase::Shown;
    }
    a.show_control.start(1, stage51_group_file(), vec![stage51_local_seed(gen)]);
    a.show_control_tick();
    let local = &a.show_control.active().unwrap().participants[show_coordinator::LOCAL_TARGET];
    assert_eq!(local.current_position, None, "Show.page=0 не считается слайдом 1");
    a.ppt.pos = Some((gen, 1, 10));
    a.show_control_tick();
    let local = &a.show_control.active().unwrap().participants[show_coordinator::LOCAL_TARGET];
    assert_eq!(local.current_position.and_then(crate::material::ShowPosition::index), Some(1));
    assert_eq!(local.phase, fleet::protocol::PresentationPhase::Shown);
}

#[test]
fn stage898_local_coordinator_receives_click_only_for_current_slide() {
    let mut a = test_app();
    stage8_ppt(&mut a, 35);
    let gen = a.session.show_gen;
    if let Some(ShowKind::Ppt(ppt)) = a.session.show.as_mut().map(|show| &mut show.kind) {
        ppt.phase = PptPhase::Shown;
    }
    a.show_control.start(1, stage51_group_file(), vec![stage51_local_seed(gen)]);
    a.ppt.pos = Some((gen, 1, 2));
    a.ppt.click = Some(PptClickState {
        gen,
        slide: 1,
        index: Some(0),
        count: Some(0)
    });
    a.show_control_tick();
    let local = &a.show_control.active().unwrap().participants[show_coordinator::LOCAL_TARGET];
    assert_eq!(local.current_click, Some(0));
    assert_eq!(local.current_click_count, Some(0));

    // Слайд сменился, а событие Click нового слайда ещё не пришло: старый
    // шаг не должен попасть в координатор как шаг слайда 2.
    a.ppt.pos = Some((gen, 2, 2));
    a.show_control_tick();
    let local = &a.show_control.active().unwrap().participants[show_coordinator::LOCAL_TARGET];
    assert_eq!(local.current_click, None);
    assert_eq!(local.current_click_count, None);
}

#[test]
fn stage51_local_goto_uses_checked_operation_and_waits_for_actual_position() {
    let mut a = test_app();
    stage8_ppt(&mut a, 30);
    let gen = a.session.show_gen;
    if let Some(ShowKind::Ppt(ppt)) = a.session.show.as_mut().map(|show| &mut show.kind) {
        ppt.phase = PptPhase::Shown;
    }
    a.show_control.start(1, stage51_group_file(), vec![stage51_local_seed(gen)]);
    a.ppt.pos = Some((gen, 1, 10));
    a.show_control_tick();
    a.act(Cmd::GoTo { page: 1 });
    assert_eq!(a.show_control.active().unwrap().target_slide, 2);
    let local = &a.show_control.active().unwrap().participants[show_coordinator::LOCAL_TARGET];
    let operation = local.pending.as_ref().expect("локальная цель сохранена").operation_id;
    // В тестовом Host COM-поколение не открыто, поэтому проверяемый запрос
    // завершается ошибкой, а не обычным неподтверждённым goto.
    assert!(local.pending.as_ref().unwrap().error.is_some());
    a.ppt.goto_in_flight = Some((gen, operation));
    stage8_out(&mut a, Out::Ppt {
        gen,
        ev: ppt::PptEvent::GotoCompleted { request_id: operation, result: Ok(()) },
    });
    assert!(a.ppt.goto_in_flight.is_none(), "GotoCompleted освобождает только свой запрос");
    assert!(a.show_control.active().unwrap().participants[show_coordinator::LOCAL_TARGET]
        .pending.as_ref().is_some_and(|pending| pending.operation_id == operation),
        "успех COM ещё не подтверждает фактическую позицию");
    a.ppt.pos = Some((gen, 2, 10));
    a.show_control_tick();
    let local = &a.show_control.active().unwrap().participants[show_coordinator::LOCAL_TARGET];
    assert!(local.pending.is_none());
    assert_eq!(local.current_position.and_then(crate::material::ShowPosition::index), Some(2));
}

#[test]
fn stage511_local_close_keeps_retired_a_until_closed_and_does_not_touch_b() {
    let mut a = test_app();
    stage8_ppt(&mut a, 31);
    let gen_a = a.session.show_gen;
    if let Some(ShowKind::Ppt(ppt)) = a.session.show.as_mut().map(|show| &mut show.kind) {
        ppt.phase = PptPhase::Shown;
    }
    a.show_control.start(1, stage51_group_file(), vec![
        stage51_remote_seed(),
        stage51_local_seed(gen_a),
    ]);
    // COM Open был поставлен, но Closed ещё не подтверждён.
    a.ppt.opened_gens.insert(gen_a);
    a.ppt.pos = Some((gen_a, 1, 10));
    a.show_control_tick();
    a.close_show();
    assert!(a.show_control.active().is_some(), "удалённая группа продолжает показ");
    assert!(a.show_control.has_retired_local(gen_a), "A ждёт подтверждённого Closed");
    assert!(a.session.show.is_none());

    open_pdf(&mut a, 32, 5);
    let gen_b = a.session.show_gen;
    assert_ne!(gen_a, gen_b);
    a.show_control_tick();
    assert!(a.show_control.has_retired_local(gen_a), "позиция B не снимает учёт A");
    assert_eq!(a.session.show.as_ref().map(|show| show.gen), Some(gen_b));

    stage8_out(&mut a, Out::Ppt { gen: gen_a, ev: ppt::PptEvent::Closed });
    assert!(!a.show_control.has_retired_local(gen_a), "поздний Closed A снимает только A");
    assert_eq!(a.session.show.as_ref().map(|show| show.gen), Some(gen_b), "B не закрыт");
}

#[test]
fn stage511_local_close_retry_target_is_the_unconfirmed_generation() {
    let mut a = test_app();
    a.show_control.start(1, stage51_group_file(), vec![stage51_remote_seed(), stage51_local_seed(77)]);
    a.ppt.opened_gens.insert(77);
    a.show_control.local_replaced();
    assert!(a.show_control.has_retired_local(77));
    assert_eq!(a.show_control.local_close_target(), Some(77));
    a.show_control.confirm_local_closed(77);
    assert!(!a.show_control.has_retired_local(77));
    assert_eq!(a.show_control.local_close_target(), None);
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

use crate::*;

#[cfg(test)]
impl App {
    /// Управляемая тестовая мутация read-only registry snapshot. В production
    /// registry принадлежит application runtime и через этот путь недоступен.
    pub(crate) fn test_registry_mut(&mut self) -> &mut fleet::AgentRegistry {
        std::sync::Arc::make_mut(&mut self.fleet.registry)
    }
}

/// Тестовый App: без окна, PowerPoint, сети и — с 3.1 — с выключенной ВКС.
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
    let player = crate::engines::audio::player::Player::new(cfg.audio_list, cfg.audio_repeat, cfg.audio_volume, |_| {});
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
    let vinteo_config_path = {
        static NEXT_CONFIG: AtomicU64 = AtomicU64::new(1);
        std::env::temp_dir().join(format!(
            "presentator-test-vinteo-{}-{}.json",
            std::process::id(),
            NEXT_CONFIG.fetch_add(1, Ordering::SeqCst)
        ))
    };
    let application = application::runtime::ApplicationHandle::start(
        fleet::AppMode::Controller,
        None,
        Arc::new(|| {}),
        application::runtime::ApplicationDependencies::new(
            Arc::new(presentator_platform_windows::SystemClock),
            Arc::new(crate::engines::audio::player::PlayerAudioPortFactory),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Arc::new(presentator_platform_windows::WindowsConfigFileLockProvider),
            vinteo_config_path,
        ),
    );
    // Тесты не должны зависеть от пользовательского vinteo_settings.json.
    let _ = application.submit(application::commands::AppCommand::Vinteo(
        application::vinteo::VinteoCommand::Test(Box::new(|service| {
            service.test_set_config(crate::vinteo::config::VinteoConfig::default());
        })),
    ));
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
            applied_audio_removal: 0,
            selected: None,
            seek: None,
        },
        ui: Ui {
            scene_revision: 0,
            scene_message: String::new(),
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
            selected: None,
            help_open: false,
            media_hover: None,
            goto_buf: String::new(),
            goto_at: None,
            goto_field: String::new(),
        },
        vinteo: vinteo::VinteoState::default(),
        mode: fleet::AppMode::Controller,
        switch_to: None,
        fleet: fleet::FleetState::default(),
        show: application::show::ShowSnapshot::default(),
        ppt_closing_reported: false,
        pending_effect_results: std::collections::VecDeque::new(),
        pending_show_start: None,
        pending_local_operator_click: None,
        material_snapshot: Default::default(),
        event_snapshot: Default::default(),
        material_prep_workers: std::collections::HashMap::new(),
        material_hash_requests: std::collections::HashMap::new(),
        pending_material_hashes: std::collections::VecDeque::new(),
        pending_material_commands: std::collections::VecDeque::new(),
        application,
        pending_fleet_attach: None,
        pending_fleet_sync_start: None,
        operator: ui_operator::OperatorState::default(),
        operator_runtime: crate::ui::controller::runtime::OperatorRuntime::default(),
        shutdown_begun: false,
        preview,
        material_identity: crate::materials::thumbnails::MaterialIdentityBook::default(),
        thumbnail_store: None,
        thumb_prep: crate::materials::material_prep::ThumbnailPrep::default(),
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
        preview_cache_reported: None,
        preview_slide_reported: None,
        raster_prepare_generation_reported: 0,
        offline_export_generation: 0,
        pending_offline_export: None,
        preview_lab_auto: false,
        preview_hash_seq: 0,
        preview_cache_error: None,
        preview_temp: None,
        video_thumbs: video_thumb::VideoThumbnailer::default(),
        video_thumb_texture: None,
        video_thumb_error: None,
        local_video_closing: Vec::new(),
    }
}

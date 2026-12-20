//! Компактное приложение Agent: подключение, кэш и удалённый показ материалов.
//! Не содержит полный Controller, локальный аудиоплеер и Vinteo.

pub(crate) mod native_stage;
pub(crate) mod pse;
pub(crate) mod runtime;
pub(crate) mod show;
pub(crate) mod stage;
pub(crate) mod supervisor;

use crate::*;
use fleet::protocol::HEARTBEAT_SECS;
use fleet::{AgentEvent, AgentLinkState, FleetState};

pub(crate) struct AgentApp {
    fleet: FleetState,
    settings_open: bool,
    dark: bool,
    main_hwnd: isize,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    /// `--auto-connect`: подключиться один раз после старта лабораторного стенда.
    auto_connect_pending: bool,
    /// 7.6.5: импорт .fleet запросил подключение; ждём подтверждённого
    /// завершения прежнего worker, не блокируя GUI.
    connect_after_stop: bool,
    /// Кнопки имитации сбоев только при явном `--lab`.
    lab_mode: bool,
    /// Лабораторная авто-остановка сети: проверка статуса Offline в Controller.
    lab_disconnect_at: Option<Instant>,
    /// Разобранный файл подключения до явного подтверждения импорта.
    import_candidate: Option<fleet::enrollment::EnrollmentFile>,
    import_warning: String,
    manual_mode: bool,
    manual_fleet_text: String,
    /// Запрос перехода в Controller; обрабатывается общей оболочкой процесса.
    pub(crate) switch_to: Option<fleet::AppMode>,
    /// Локальный кэш полученных материалов (этап 3). `None` — каталог кэша
    /// недоступен или имеет недопустимый тип; передачи отклоняются.
    cache: Option<fleet::transfer::SharedCache>,
    transfer: Option<(String, u64, u64)>,
    cache_count: usize,
    cache_bytes: u64,
    cache_error: String,
    cache_clear_confirm: bool,
    /// Очистка ждёт остановки Agent/запуска worker.
    cache_clear_requested: bool,
    /// После очистки нужно восстановить соединение.
    cache_clear_reconnect: bool,
    cache_clear_rx: Option<std::sync::mpsc::Receiver<CacheClearOutcome>>,
    cache_clear_done: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// 6.9: независимый application-owned импорт офлайн-пакета/материалов.
    cache_import: crate::application::offline::OfflineImportService,
    cache_import_error: String,
    cache_import_details: bool,
    show: agent_show::AgentShow,
    pse: std::sync::Arc<pse::PseBridge>,
    show_done: Option<std::sync::mpsc::Receiver<()>>,
    show_return: Option<fleet::protocol::ShowReturnState>,
    return_requested: Option<(u64, u64, u64, Instant)>,
}

pub(crate) struct AgentShutdown {
    pub flags: Vec<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub show_done: Option<std::sync::mpsc::Receiver<()>>,
}

impl AgentApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::new_with_ctx(&cc.egui_ctx, crate::storage::profile::auto_connect(), main_hwnd(cc))
    }

    /// Создать Agent внутри работающего процесса. При смене режима
    /// `auto_connect` выключен: стартовые CLI-действия не повторяются.
    pub(crate) fn new_with_ctx(ctx: &egui::Context, auto_connect: bool, main_hwnd: isize) -> Self {
        let dark = load_main_config().dark;
        apply_titlebar(main_hwnd, dark);
        theme::configure(ctx, dark);
        let context = ctx.clone();
        Self::new_runtime(
            auto_connect,
            main_hwnd,
            std::sync::Arc::new(move || context.request_repaint()),
        )
    }

    pub(crate) fn new_runtime(
        auto_connect: bool,
        main_hwnd: isize,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::new_runtime_with_pse(auto_connect, main_hwnd, wake, pse::PseBridge::new_unique())
    }

    pub(crate) fn new_runtime_with_pse(
        auto_connect: bool,
        main_hwnd: isize,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
        pse: std::sync::Arc<pse::PseBridge>,
    ) -> Self {
        let dark = load_main_config().dark;
        let path = fleet::settings_path();
        let mut cfg = fleet::config::load_for_profile(&path, false, crate::storage::profile::is_active());
        if cfg.ensure_agent_id() {
            let _ = fleet::config::save_section(&path, &cfg, fleet::config::FleetSection::Agent, &presentator_platform_windows::WindowsFileLockProvider);
        }
        if crate::storage::profile::is_lab() {
            if let Ok(mode) = std::env::var("PRESENTATOR_LAB_AGENT_DISPLAY_MODE") {
                cfg.agent.pptx_display_mode = match mode.to_ascii_lowercase().as_str() {
                    "pse" => presentator_core::material::DisplayMode::Pse,
                    "raster" => presentator_core::material::DisplayMode::Raster,
                    _ => presentator_core::material::DisplayMode::Native,
                };
                presentator_diagnostics::jlog!(
                    "[Agent] PPTX_LAB_PREFERENCE mode={:?}",
                    cfg.agent.pptx_display_mode
                );
            }
        }
        let (cache, cache_error, cache_count, cache_bytes) = match fleet::transfer::Cache::open_with_limits(
            &crate::storage::profile::data_dir().join("cache"),
            lab_cache_limit(),
            fleet::transfer::MAX_FILE_BYTES,
            std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety),
        ) {
            Ok(c) => {
                let (count, bytes) = c.stats();
                (Some(std::sync::Arc::new(std::sync::Mutex::new(c))), String::new(), count, bytes)
            }
            Err(e) => (None, format!("Локальный кэш недоступен: {e}"), 0, 0),
        };
        let mut app = Self {
            fleet: FleetState::new(cfg, Some(path)),
            settings_open: false,
            dark,
            main_hwnd,
            wake,
            auto_connect_pending: auto_connect,
            connect_after_stop: false,
            lab_mode: crate::storage::profile::is_lab(),
            lab_disconnect_at: if crate::storage::profile::is_lab() {
                crate::storage::profile::cli().lab_disconnect_after.map(|s| Instant::now() + Duration::from_secs(s))
            } else {
                None
            },
            import_candidate: None,
            import_warning: String::new(),
            manual_mode: false,
            manual_fleet_text: String::new(),
            switch_to: None,
            cache: cache.clone(),
            transfer: None,
            cache_count,
            cache_bytes,
            cache_error,
            cache_clear_confirm: false,
            cache_clear_requested: false,
            cache_clear_reconnect: false,
            cache_clear_rx: None,
            cache_clear_done: None,
            cache_import: crate::application::offline::OfflineImportService::default(),
            cache_import_error: String::new(),
            cache_import_details: false,
            show: agent_show::AgentShow::new_with_pse(main_hwnd, cache.clone(), pse.clone()),
            pse,
            show_done: None,
            show_return: None,
            return_requested: None,
        };
        presentator_visual_lab::report_agent_id(&app.fleet.agent.cfg.agent_id);
        if presentator_visual_lab::is_active() {
            app.show.open_visual_lab_background();
        }
        app
    }

    pub(crate) fn request_mode_switch(&mut self, target: fleet::AppMode) {
        if target != fleet::AppMode::Agent {
            self.switch_to = Some(target);
            self.fleet.agent.status = "Переключение режима…".into();
        }
    }

    pub(crate) fn mode_switch_needs_confirmation(&self) -> bool {
        self.fleet.agent.handle.is_some() || self.show.is_active()
    }

    pub(crate) fn shutdown_agent(&mut self) {
        self.disconnect();
        self.auto_connect_pending = false;
        self.connect_after_stop = false;
        self.cache_clear_reconnect = false;
        self.cache_clear_requested = false;
        self.return_requested = None;
        self.lab_disconnect_at = None;
        if self.cache_import.is_running() {
            self.cache_import.request_stop("Agent завершает работу");
        }
        if self.show_done.is_none() {
            self.show_done = self.show.stop_async();
        }
    }

    /// Начать остановку Agent и вернуть флаги фактического завершения потоков.
    pub(crate) fn begin_shutdown_agent(&mut self) -> AgentShutdown {
        self.shutdown_agent();
        let mut flags: Vec<_> = self.fleet.agent.closing.drain(..).map(|h| h.done_flag()).collect();
        if let Some(done) = &self.cache_clear_done {
            if !done.load(std::sync::atomic::Ordering::SeqCst) {
                flags.push(done.clone());
            }
        }
        if let Some(done) = self.cache_import.done_flag() {
            if !done.load(std::sync::atomic::Ordering::SeqCst) {
                flags.push(done);
            }
        }
        AgentShutdown { flags, show_done: self.show_done.take() }
    }

    pub(crate) fn poll(&mut self) {
        if self.auto_connect_pending {
            self.auto_connect_pending = false;
            self.connect();
        }
        if self.lab_disconnect_at.is_some_and(|at| Instant::now() >= at) {
            self.lab_disconnect_at = None;
            jlog!("[FleetAgent] FLEET_AGENT_MANUAL_DISCONNECT reason=lab_timer");
            self.disconnect();
        }
        self.fleet.agent.closing.retain(|h| !h.finished());
        if import_connect_ready(
            self.connect_after_stop,
            self.fleet.agent.handle.is_some(),
            self.fleet.agent.closing.is_empty()
        ) {
            self.connect_after_stop = false;
            jlog!("[FleetAgent] IMPORT_CONNECT_READY previous worker finished");
            self.connect();
        }
        let commands = self.fleet.agent.handle.as_ref().map(|h| {
            fleet::agent::current_presentation_commands(
                h.drain_presentation_commands(),
                h.current_session(),
                h.current_session_epoch(),
            )
        }).unwrap_or_default();
        if let Some(agent) = self.fleet.agent.handle.as_ref() {
            let priority = fleet::agent::current_presentation_commands(
                agent.drain_force_reset_commands(),
                agent.current_session(),
                agent.current_session_epoch(),
            );
            for (session_id, epoch, command) in priority {
                self.show.handle(session_id, epoch, command, agent);
            }
            for (session_id, epoch, command) in commands {
                self.show.handle(session_id, epoch, command, agent);
            }
            if let Some((operation_id, scene)) = agent.take_scene_command() {
                let session_id = agent.current_session();
                match self.show.apply_scene(operation_id, scene.clone()) {
                    Ok(agent_show::SceneApply::Accepted) => {
                        // Принято, но прежний материал может ещё закрываться.
                        // applied будет отправлен только после фактического
                        // освобождения runtime и готовности сцены.
                        let _ = agent.publish_scene_status(
                            session_id,
                            operation_id,
                            true,
                            false,
                            self.show.scene_state().unwrap_or(scene),
                            None,
                        );
                    }
                    Ok(agent_show::SceneApply::IgnoredStale) => {
                        // Устаревшая команда не закрывает новый материал и не
                        // выдаётся за подтверждение актуальной сцены.
                        jlog!(
                            "[AgentShow] SCENE_COMMAND_IGNORED operation={operation_id} session={session_id}"
                        );
                    }
                    Err(error) => {
                        let _ = agent.publish_scene_status(
                            session_id,
                            operation_id,
                            false,
                            false,
                            self.show.scene_state().unwrap_or(scene),
                            Some(error),
                        );
                    }
                }
            }
            if let Some((_revision, scene)) = self.show.take_scene_closed_notice() {
                // Совместимое уведомление: accepted=false, applied=false без
                // ошибки означает локальное закрытие фона. Старый Controller
                // проигнорирует его как отсутствие подтверждения.
                let _ = agent.publish_scene_status(
                    agent.current_session(),
                    0,
                    false,
                    false,
                    scene,
                    None,
                );
            }
        }
        let mut n = 0;
        while n < 64 {
            let ev = self.fleet.agent.rx.as_ref().and_then(|r| r.try_recv().ok());
            let Some(ev) = ev else { break };
            n += 1;
            match ev {
                AgentEvent::State { state, note } => {
                    self.fleet.agent.state = state;
                    self.fleet.agent.note = note;
                    if state == AgentLinkState::Connected {
                        self.fleet.agent.last_activity = Some(Instant::now());
                        // После reconnect сообщаем фактическую сцену, чтобы
                        // Controller не отправлял лишнюю команду при совпадении.
                        if let (Some(agent), Some(scene)) = (
                            self.fleet.agent.handle.as_ref(),
                            self.show.scene_state(),
                        ) {
                            if self.show.scene_ready_for_ack() {
                                let _ = agent.publish_scene_status(
                                    agent.current_session(),
                                    scene.revision,
                                    true,
                                    true,
                                    scene,
                                    None,
                                );
                            }
                        }
                    }
                }
                AgentEvent::HeartbeatAck => {
                    self.fleet.agent.last_activity = Some(Instant::now());
                }
                AgentEvent::Activity => {
                    self.fleet.agent.last_activity = Some(Instant::now());
                }
                AgentEvent::Identify { name } => {
                    self.fleet.agent.identify_name = if name.trim().is_empty() { "Агент".into() } else { name };
                    self.fleet.agent.identify_until = Some(Instant::now() + Duration::from_secs(4));
                }
                AgentEvent::EnrollmentTrusted { controller_id } => {
                    self.fleet.agent.cfg.trusted = true;
                    let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                    self.fleet.agent.status = format!(
                        "Индивидуальное доверие подтверждено (Controller {})",
                        controller_id.chars().take(8).collect::<String>()
                    );
                    jlog!("[FleetAgent] Индивидуальное доверие подтверждено; приглашение сохранено");
                }
                AgentEvent::TrustChanged { trusted } => {
                    self.fleet.agent.cfg.trusted = trusted;
                    let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                }
                AgentEvent::SecretRotated { secret_blob } => {
                    self.fleet.agent.cfg.agent_secret_blob = Some(secret_blob);
                    self.fleet.agent.cfg.trusted = false;
                    let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                    self.fleet.agent.status = "Создан новый индивидуальный секрет для повторной регистрации".into();
                }
                AgentEvent::RemoteStop { reason } => {
                    if reason == fleet::protocol::DisconnectReason::DeviceRemoved {
                        // Новый секрет уже сохранён сетевым клиентом до события.
                        self.fleet.agent.cfg.trusted = false;
                        let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                    }
                    self.show.close_local();
                    self.fleet.agent.status = reason.label().into();
                }
                AgentEvent::Transfer { name, sent, total } => {
                    self.transfer = Some((name, sent, total));
                    self.fleet.agent.last_activity = Some(Instant::now());
                }
                AgentEvent::TransferDone { name } => {
                    self.transfer = None;
                    self.cache_error.clear();
                    self.fleet.agent.status = format!("Получен «{name}»");
                }
                AgentEvent::TransferCancelled => self.transfer = None,
                AgentEvent::TransferFailed { reason } => {
                    self.transfer = None;
                    self.cache_error = reason.clone();
                    self.fleet.agent.status = format!("Ошибка приёма файла: {reason}");
                }
                AgentEvent::CacheStats { count, bytes } => {
                    self.cache_count = count;
                    self.cache_bytes = bytes;
                }
            }
        }
        if self.fleet.agent.identify_until.is_some_and(|t| Instant::now() >= t) {
            self.fleet.agent.identify_until = None;
        }
        if let Some((s, finished)) = self.fleet.agent.handle.as_ref().map(|h| (h.snapshot(), h.finished())) {
            self.fleet.agent.state = s.state;
            self.fleet.agent.note = s.note;
            self.fleet.agent.last_activity = s.last_activity;
            self.cache_count = s.cache_count;
            self.cache_bytes = s.cache_bytes;
            self.show_return = s.show_return;
            if self.fleet.agent.cfg.trusted != s.trusted {
                self.fleet.agent.cfg.trusted = s.trusted;
                let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
            }
            if let Some((name, until)) = s.identify {
                if until > Instant::now() {
                    self.fleet.agent.identify_name = name;
                    self.fleet.agent.identify_until = Some(until);
                }
            }
            if finished {
                self.fleet.agent.handle = None;
            }
        }
        self.poll_cache_clear();
        self.poll_cache_import();
        let explicit_input = self.fleet.agent.state == AgentLinkState::Connected
            && self
                .fleet
                .agent
                .handle
                .as_ref()
                .is_some_and(|handle| handle.chairman_explicit_input_enabled());
        self.show.set_explicit_input_enabled(explicit_input);
        let chairman_update = if self.fleet.agent.state == AgentLinkState::Connected {
            self.fleet.agent
                .handle
                .as_ref()
                .and_then(|handle| handle.chairman_update())
        } else {
            None
        };
        match chairman_update {
            Some((receipt, authority)) => {
                self.show.apply_chairman_update(receipt, authority);
            }
            None => self.show.clear_chairman_authority(),
        }
        if let Some(agent) = self.fleet.agent.handle.as_ref() {
            for ack in agent.drain_interactive_acks() {
                self.show.apply_interactive_ack(ack);
            }
        }
        if let Some(handle) = self.fleet.agent.handle.as_ref() {
            let session = handle.current_session();
            if session != 0 {
                self.show.observe_command_session(session, handle.current_session_epoch());
            }
        }
        self.show.poll();
        if let Some(agent) = self.fleet.agent.handle.as_ref() {
            if let Some((operation_id, scene)) = self.show.take_scene_ack() {
                let _ = agent.publish_scene_status(
                    agent.current_session(),
                    operation_id,
                    true,
                    true,
                    scene,
                    None,
                );
            }
        }
        if let Some(control) = self.show.take_chairman_video_action() {
            let _ = self.send_chairman_video(control);
        }
        if self.show.take_dirty() {
            if let Some(agent) = self.fleet.agent.handle.as_ref() {
                agent.publish_presentation(self.show.status().clone());
            }
        }
        if let Some((ack, input_mode)) = self.show.take_chairman_ack_with_mode() {
            if let Some(agent) = self.fleet.agent.handle.as_ref() {
                let enabled = agent.chairman_ack_enabled();
                let result = agent.send_chairman_authority_ack_with_mode(ack, input_mode);
                jlog!("[FleetAgent] CHAIRMAN_ACK_SEND enabled={enabled} input={input_mode:?} result={result:?}");
            }
        }
        if let Some(command) = self.show.take_pse_media_command() {
            if let Some(agent) = self.fleet.agent.handle.as_ref() {
                if let Err(error) = agent.send_chairman_media_command(command) {
                    jlog!("[FleetAgent] PSE_MEDIA_DEFERRED reason={error}");
                }
            }
        }
        while let Some(intent) = self.show.next_interactive_intent() {
            let Some(agent) = self.fleet.agent.handle.as_ref() else { break };
            let intent_id = intent.intent_id;
            match agent.send_interactive_intent(intent) {
                Ok(()) => self.show.confirm_interactive_intent_sent(intent_id),
                Err(error) => {
                    jlog!(
                        "[FleetAgent] INTERACTIVE_INTENT_DEFERRED intent={intent_id} reason={error}"
                    );
                    break;
                }
            }
        }
        if let Some(event) = self.show.chairman_navigation() {
            if let Some(agent) = self.fleet.agent.handle.as_ref() {
                match agent.send_chairman_navigation(event.clone()) {
                    Ok(()) => self.show.confirm_chairman_navigation(event.sequence),
                    Err(error) => {
                        jlog!("[FleetAgent] CHAIRMAN_NAVIGATION_DEFERRED reason={error}");
                    }
                }
            }
        }
        let released = self.show.take_released();
        if let Some(agent) = self.fleet.agent.handle.as_ref() {
            let mut deferred = Vec::new();
            for status in released {
                if let Err(status) = agent.publish_presentation_release(status) {
                    deferred.push(status);
                }
            }
            if !deferred.is_empty() {
                self.show.restore_released(deferred);
            }
        } else if !released.is_empty() {
            // Нет соединения: подтверждения сохраняются до следующего Agent.
            self.show.restore_released(released);
        }
        if let Some((session_id, show_id, intent_seq, requested_at)) = self.return_requested {
            let current = self.show_return.as_ref().is_some_and(|state| {
                self.fleet.agent.handle.as_ref().map(|handle| handle.current_session()) == Some(session_id)
                    && state.show_id == show_id
                    && state.intent_seq == intent_seq
            });
            if !current
                || self.show_return.as_ref().is_some_and(|state| state.phase != fleet::protocol::ShowReturnPhase::Ready)
                || requested_at.elapsed() >= Duration::from_secs(5)
            {
                self.return_requested = None;
            }
        }
    }

    /// Очистка кэша выполняется только после остановки Agent (файловые
    /// дескрипторы закрыты) и в отдельном worker-потоке, без mutex в GUI.
    fn import_cache_files(&mut self) {
        if self.cache_import.is_running() {
            return;
        }
        let mut exts: Vec<&str> = vec![fleet::offline::PACK_EXTENSION];
        exts.extend(crate::core::material::POWERPOINT_EXTS);
        exts.extend(crate::core::material::IMAGE_EXTS);
        exts.extend(crate::core::material::VIDEO_EXTS);
        exts.push("pdf");
        let Some(files) = rfd::FileDialog::new()
            .add_filter("Пакеты и материалы Presentator", &exts)
            .pick_files()
        else {
            return;
        };
        if files.is_empty() {
            return;
        }
        let Some(cache) = self.cache.clone() else {
            self.cache_import_error = "локальный кэш недоступен".into();
            return;
        };
        if !self.cache_import.start(cache, files) {
            self.cache_import_error = "импорт уже выполняется".into();
            return;
        }
        self.cache_import_error.clear();
        self.cache_import_details = false;
        jlog!("[FleetAgent] OFFLINE_IMPORT_STARTED");
    }

    fn agent_quick_import(&mut self, ui: &mut egui::Ui) {
        let snapshot = self.cache_import.snapshot();
        let can = self.cache.is_some() && !snapshot.running;
        let progress_text = snapshot.progress.as_ref().map(|progress| {
            format!(
                "Импорт: {} · {} / {} · {}",
                progress.phase.label(),
                progress.done,
                progress.total,
                size_text(progress.bytes)
            )
        });
        let summary_text = snapshot.summary.as_ref().map(|summary| {
            format!(
                "Импорт: добавлено {}, уже было {}, не импортировано {}",
                summary.added, summary.already, summary.failed
            )
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(can, cbutton("Добавить в кэш", BLUE))
                .on_hover_text("Импорт .presentatorpack или материалов без остановки показа")
                .clicked()
            {
                self.import_cache_files();
            }
            if let Some(text) = progress_text {
                ui.label(RichText::new(text).size(10.5).color(ui_muted()));
            } else if let Some(text) = summary_text {
                ui.label(RichText::new(text).size(10.5).color(ui_muted()));
            }
        });
    }

    fn poll_cache_import(&mut self) {
        self.cache_import.poll();
        let _changed = self.cache_import.take_dirty();
        let snapshot = self.cache_import.snapshot();
        if let Some(error) = snapshot.error.as_ref().filter(|error| !error.is_empty()) {
            if self.cache_import_error != *error {
                self.cache_import_error = error.clone();
            }
        }
        if let Some(summary) = snapshot.summary.as_ref().filter(|_| !snapshot.running) {
            if let Some(cache) = &self.cache {
                let (count, bytes) = cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .stats();
                self.cache_count = count;
                self.cache_bytes = bytes;
            }
            jlog!(
                "[FleetAgent] OFFLINE_IMPORT_FINISHED added={} already={} failed={} raster={} cancelled={}",
                summary.added,
                summary.already,
                summary.failed,
                summary.raster_added,
                summary.cancelled
            );
        }
    }

    fn poll_cache_clear(&mut self) {
        if let Some(rx) = self.cache_clear_rx.take() {
            match rx.try_recv() {
                Ok(outcome) => {
                    self.cache_clear_done = None;
                    self.cache_count = outcome.stats.0;
                    self.cache_bytes = outcome.stats.1;
                    let reconnect = self.cache_clear_reconnect;
                    self.cache_clear_reconnect = false;
                    match outcome.result {
                        Ok(()) => {
                            self.cache_error.clear();
                            self.fleet.agent.status = "Локальный кэш очищен".into();
                        }
                        Err(e) => {
                            self.cache_error = e.clone();
                            self.fleet.agent.status = format!("Очистка кэша завершилась с ошибкой: {e}");
                        }
                    }
                    if reconnect {
                        self.connect();
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.fleet.agent.status = "Очистка кэша…".into();
                    self.cache_clear_rx = Some(rx);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if let Some(done) = self.cache_clear_done.take() {
                        done.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    self.cache_clear_reconnect = false;
                    self.cache_error = "worker очистки кэша завершился без результата".into();
                }
            }
        }
        if self.cache_clear_requested
            && self.cache_clear_rx.is_none()
            && self.fleet.agent.handle.is_none()
            && self.fleet.agent.closing.is_empty()
        {
            self.cache_clear_requested = false;
            self.start_cache_clear();
        }
    }

    fn start_cache_clear(&mut self) {
        if self.show.is_active() {
            self.cache_clear_reconnect = false;
            self.cache_error = "Очистка запрещена, пока PowerPoint использует материал".into();
            return;
        }
        let Some(cache) = self.cache.clone() else {
            self.cache_clear_reconnect = false;
            self.cache_error = "локальный кэш недоступен".into();
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel::<CacheClearOutcome>();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done_worker = done.clone();
        self.cache_clear_rx = Some(rx);
        self.cache_clear_done = Some(done);
        self.fleet.agent.status = "Очистка кэша…".into();
        let spawned = std::thread::Builder::new()
            .name("agent-cache-clear".into())
            .spawn(move || {
                let (result, stats) = {
                    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
                    let result = c.clear();
                    let stats = c.stats();
                    (result, stats)
                };
                let _ = tx.send(CacheClearOutcome { result, stats });
                done_worker.store(true, std::sync::atomic::Ordering::SeqCst);
            });
        if let Err(e) = spawned {
            self.cache_clear_rx = None;
            self.cache_clear_done = None;
            self.cache_clear_reconnect = false;
            self.cache_error = format!("worker очистки кэша не запущен: {e}");
        }
    }

    fn ensure_agent_secret(&mut self) -> Option<String> {
        // Сетевой клиент — авторитетный владелец индивидуального секрета:
        // сначала подхватываем значение с диска, чтобы не сгенерировать
        // секрет поверх уже сохранённого сетью.
        self.refresh_agent_secret_from_disk();
        if let Some(secret) = self.fleet.agent.cfg.agent_secret(&presentator_platform_windows::DpapiSecretProtector) {
            return Some(secret);
        }
        let secret = fleet::auth::generate_secret();
        let blob = match presentator_platform_windows::protect(&secret) {
            Ok(blob) => blob,
            Err(e) => {
                self.fleet.agent.status = format!("секрет не сохранён: {e}");
                return None;
            }
        };
        // Секрет обязан быть на диске до отправки EnrollmentRequest. Обычное
        // сохранение Agent-раздела намеренно не трогает секрет и доверие.
        let Some(path) = self.fleet.agent.cfg.source_path.clone() else {
            self.fleet.agent.status = "секрет не сохранён: профиль не найден".into();
            return None;
        };
        if let Err(e) = fleet::config::persist_agent_secret(
            &path,
            &blob,
            false,
            &self.fleet.agent.cfg.controller_id,
            &presentator_platform_windows::WindowsFileLockProvider,
        ) {
            self.fleet.agent.status = format!("секрет не сохранён: {e}");
            return None;
        }
        self.fleet.agent.cfg.agent_secret_blob = Some(blob);
        self.fleet.agent.cfg.secret_blob = None;
        self.fleet.agent.cfg.trusted = false;
        Some(secret)
    }

    fn refresh_agent_secret_from_disk(&mut self) {
        let Some(path) = self.fleet.agent.cfg.source_path.as_deref() else { return };
        let disk = fleet::config::load_from(path);
        if disk.agent.agent_secret_blob.is_some() {
            // Сетевой клиент мог сохранить новый секрет раньше, чем GUI
            // получил событие. Не теряем его при следующем Connect.
            self.fleet.agent.cfg.agent_secret_blob = disk.agent.agent_secret_blob;
            self.fleet.agent.cfg.trusted = disk.agent.trusted;
        }
    }

    pub(crate) fn connect(&mut self) {
        self.fleet.agent.closing.retain(|h| !h.finished());
        if self.fleet.agent.handle.is_some() || !self.fleet.agent.closing.is_empty() {
            return;
        }
        self.refresh_agent_secret_from_disk();
        if !self.fleet.agent.cfg.has_pinned_controller() {
            self.fleet.agent.status =
                "Controller не настроен: импортируйте файл подключения .fleet (нужны адрес, сертификат и fingerprint)"
                    .into();
            return;
        }
        let secret = match self.ensure_agent_secret() {
            Some(s) => s,
            None => return,
        };
        if self.fleet.agent.cfg.name.trim().is_empty() {
            self.fleet.agent.cfg.name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Агент".into());
        }
        let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
        let (tx, rx) = std::sync::mpsc::sync_channel(fleet::agent::AGENT_EVENT_QUEUE);
        let wake = self.wake.clone();
        let handle = fleet::agent::start_with_cache(
            self.fleet.agent.cfg.clone(),
            secret,
            tx,
            wake,
            self.cache.clone(),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            crate::platform::windows::agent::platform_info(),
        );
        handle.set_emergency_reset_handler(self.show.emergency_handler());
        self.fleet.agent.handle = Some(handle);
        self.fleet.agent.rx = Some(rx);
        self.fleet.agent.state = AgentLinkState::Connecting;
        self.fleet.agent.note = "подключение…".into();
        self.fleet.agent.status.clear();
        self.fleet.agent.last_activity = Some(Instant::now());
        jlog!("[FleetAgent] Оператор запросил подключение");
    }

    fn set_import_candidate(&mut self, file: fleet::enrollment::EnrollmentFile, source: &str) {
        self.import_warning.clear();
        if !self.fleet.agent.cfg.controller_id.is_empty() && self.fleet.agent.cfg.controller_id != file.controller.id {
            self.import_warning =
                "Файл принадлежит другому Controller. Импорт заменит текущее доверие и потребует новой регистрации."
                    .into();
        }
        if file.enrollment.expires_at.is_some_and(|e| e <= fleet::enrollment::now_unix())
            && self.import_warning.is_empty()
        {
            self.import_warning =
                "По локальным часам срок приглашения уже истёк. Controller выполнит окончательную проверку и, вероятно, отклонит регистрацию."
                    .into();
        }
        if let Some(der) = {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(file.controller.certificate_der_base64.as_bytes())
                .ok()
        } {
            if let Some(days) = fleet::tls::certificate_days_left(&der) {
                if days < 30 {
                    self.import_warning =
                        format!("{} Сертификат Controller истекает через {days} дн.", self.import_warning);
                }
            }
        }
        self.import_candidate = Some(file);
        self.fleet.agent.status = format!("Файл подключения прочитан: {source}");
        jlog!("[FleetAgent] Файл подключения прочитан (без содержимого токена)");
    }

    fn import_connection_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Presentator Fleet", &["fleet"])
            .set_title("Файл подключения Presentator")
            .pick_file()
        else {
            return;
        };
        match fleet::enrollment::read(&path) {
            Ok(file) => self.set_import_candidate(file, &path.display().to_string()),
            Err(e) => {
                self.import_candidate = None;
                self.fleet.agent.status = format!("Файл подключения отклонён: {e}");
                jlog!("[FleetAgent] Ошибка импорта файла подключения: {e}");
            }
        }
    }

    fn import_connection_text(&mut self) {
        let bytes = self.manual_fleet_text.as_bytes().to_vec();
        match fleet::enrollment::parse(&bytes) {
            Ok(file) => self.set_import_candidate(file, "вставленный текст"),
            Err(e) => {
                self.import_candidate = None;
                self.fleet.agent.status = format!("Вставленный файл отклонён: {e}");
            }
        }
    }

    fn apply_import(&mut self) -> bool {
        let Some(file) = self.import_candidate.clone() else { return false };
        self.connect_after_stop = false;
        jlog!("[FleetAgent] IMPORT_STAGE validate controller={} address={}", file.controller.id, file.controller.address);
        if self.fleet.agent.handle.is_some() {
            self.disconnect_connection(true);
        }
        let previous = self.fleet.agent.cfg.clone();
        if let Err(e) = fleet::enrollment::apply_to_agent_settings(
            &mut self.fleet.agent.cfg,
            &file,
            &presentator_platform_windows::DpapiSecretProtector,
        ) {
            self.fleet.agent.status = format!("настройки не применены: {e}");
            return false;
        }
        jlog!("[FleetAgent] IMPORT_STAGE settings applied");
        if let Err(e) = self.fleet.save_agent_with_secrets() {
            self.fleet.agent.cfg = previous;
            self.fleet.agent.status = format!("настройки не сохранены: {e}");
            return false;
        }
        jlog!("[FleetAgent] IMPORT_STAGE settings saved");
        self.import_candidate = None;
        self.import_warning.clear();
        self.connect_after_stop = true;
        let previous_worker = self.fleet.agent.handle.is_some() || !self.fleet.agent.closing.is_empty();
        self.fleet.agent.status = if previous_worker {
            format!(
                "Импортировано: {} ({}). Ожидание завершения прежнего подключения…",
                file.controller.name, file.controller.address
            )
        } else {
            format!(
                "Импортировано: {} ({}). Политика подтверждения определяется Controller.",
                file.controller.name, file.controller.address
            )
        };
        jlog!("[FleetAgent] IMPORT_STAGE connect requested pending=true");
        jlog!("[FleetAgent] Конфигурация Controller импортирована (токен не записан в журнал)");
        true
    }

    fn send_chairman_video(
        &mut self,
        control: fleet::protocol::ChairmanVideoControl
    ) -> Result<(), String> {
        let Some(agent) = self.fleet.agent.handle.as_ref() else {
            self.fleet.agent.status = "Нет связи с Controller".into();
            return Err("Нет связи с Controller".into());
        };
        match self.show.chairman_video_command(control) {
            Ok(command) => {
                if let Err(error) = agent.send_chairman_video_command(command) {
                    self.fleet.agent.status = error.clone();
                    Err(error)
                } else {
                    Ok(())
                }
            }
            Err(error) => {
                self.fleet.agent.status = error.clone();
                Err(error)
            }
        }
    }

    fn send_chairman_media(
        &mut self,
        shape_id: i32,
        control: fleet::protocol::MediaControl
    ) -> Result<(), String> {
        let Some(agent) = self.fleet.agent.handle.as_ref() else {
            self.fleet.agent.status = "Нет связи с Controller".into();
            return Err("Нет связи с Controller".into());
        };
        match self.show.chairman_media_command(shape_id, control) {
            Ok(command) => {
                if let Err(error) = agent.send_chairman_media_command(command) {
                    self.fleet.agent.status = error.clone();
                    Err(error)
                } else {
                    Ok(())
                }
            }
            Err(error) => {
                self.fleet.agent.status = error.clone();
                Err(error)
            }
        }
    }

    fn chairman_media_panel(&mut self, ui: &mut egui::Ui) {
        if !self.show.chairman_media_ready() {
            return;
        }
        let media = self.show.status().media.clone().unwrap_or_default();
        if media.is_empty() {
            return;
        }
        let selected_id = egui::Id::new("chairman-media-selected");
        let mut selected = ui
            .data_mut(|data| data.get_temp::<i32>(selected_id))
            .unwrap_or(media[0].shape_id);
        if !media.iter().any(|item| item.shape_id == selected) {
            selected = media[0].shape_id;
        }
        let mut action = None;
        ui_card().show(ui, |ui| {
            ui.label(
                RichText::new("Председатель · встроенное медиа")
                    .size(14.0)
                    .strong()
                    .color(ui_accent()),
            );
            ui.label(
                RichText::new(
                    "Управляется только выбранный объект текущего слайда. Звук и параметры автора не изменяются."
                )
                .size(10.5)
                .color(ui_muted()),
            );
            egui::ComboBox::from_id_salt("chairman-media-object")
                .selected_text(
                    media
                        .iter()
                        .find(|item| item.shape_id == selected)
                        .map(|item| format!("{} · Shape {}", item.name, item.shape_id))
                        .unwrap_or_else(|| "Медиаобъект".into())
                )
                .show_ui(ui, |ui| {
                    for item in &media {
                        ui.selectable_value(
                            &mut selected,
                            item.shape_id,
                            format!(
                                "{} · {} · Shape {}",
                                item.name,
                                if item.video { "видео" } else { "аудио" },
                                item.shape_id
                            )
                        );
                    }
                });
            ui.data_mut(|data| data.insert_temp(selected_id, selected));
            if media.len() > 1 {
                ui.label(
                    RichText::new(format!("Объектов на слайде: {}", media.len()))
                        .size(9.5)
                        .color(ui_muted()),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if ui.add(cbutton("Запустить", GREEN)).clicked() {
                    action = Some(fleet::protocol::MediaControl::Play);
                }
                if ui.add(cbutton("Пауза", BLUE)).clicked() {
                    action = Some(fleet::protocol::MediaControl::Pause);
                }
                if ui.add(cbutton("Продолжить", BLUE)).clicked() {
                    action = Some(fleet::protocol::MediaControl::Resume);
                }
                if ui.add(cbutton("Остановить", GRAY)).clicked() {
                    action = Some(fleet::protocol::MediaControl::Stop);
                }
                if ui.add(cbutton("С начала", GRAY)).clicked() {
                    action = Some(fleet::protocol::MediaControl::Restart);
                }
            });
        });
        if let Some(control) = action {
            let _ = self.send_chairman_media(selected, control);
        }
    }

    fn chairman_video_panel(&mut self, ui: &mut egui::Ui) {
        if !self.show.chairman_video_ready() {
            return;
        }
        let state = self
            .show
            .status()
            .video
            .as_ref()
            .map(|video| video.state);
        let can_start = matches!(
            state,
            Some(
                fleet::protocol::VideoPhase::Ready
                    | fleet::protocol::VideoPhase::Stopped
                    | fleet::protocol::VideoPhase::Ended
            )
        );
        let can_pause = state == Some(fleet::protocol::VideoPhase::Playing);
        let can_resume = state == Some(fleet::protocol::VideoPhase::Paused);
        let can_stop = matches!(
            state,
            Some(
                fleet::protocol::VideoPhase::Ready
                    | fleet::protocol::VideoPhase::Playing
                    | fleet::protocol::VideoPhase::Paused
                    | fleet::protocol::VideoPhase::Ended
            )
        );
        let can_restart = matches!(
            state,
            Some(
                fleet::protocol::VideoPhase::Ready
                    | fleet::protocol::VideoPhase::Playing
                    | fleet::protocol::VideoPhase::Paused
                    | fleet::protocol::VideoPhase::Stopped
                    | fleet::protocol::VideoPhase::Ended
            )
        );
        let mut action = None;
        ui_card().show(ui, |ui| {
            ui.label(
                RichText::new("Председатель видео")
                    .size(14.0)
                    .strong()
                    .color(ui_accent()),
            );
            ui.label(
                RichText::new("Запуск, пауза, продолжение, стоп и повтор с начала. В окне показа: Space — запуск/пауза/продолжение, S — стоп, R — с начала. Звук, материал, состав группы и завершение остаются у оператора.")
                    .size(10.5)
                    .color(ui_muted()),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(can_start, cbutton("Запустить", GREEN)).clicked() {
                    action = Some(fleet::protocol::ChairmanVideoControl::Start);
                }
                if ui.add_enabled(can_pause, cbutton("Пауза", BLUE)).clicked() {
                    action = Some(fleet::protocol::ChairmanVideoControl::Pause);
                }
                if ui.add_enabled(can_resume, cbutton("Продолжить", BLUE)).clicked() {
                    action = Some(fleet::protocol::ChairmanVideoControl::Resume);
                }
                if ui.add_enabled(can_stop, cbutton("Стоп", GRAY)).clicked() {
                    action = Some(fleet::protocol::ChairmanVideoControl::Stop);
                }
                if ui.add_enabled(can_restart, cbutton("С начала", GRAY)).clicked() {
                    action = Some(fleet::protocol::ChairmanVideoControl::Restart);
                }
            });
            let space_action = state.and_then(agent_show::video_space_action);
            if let Some(control) = space_action {
                let focused = ui.ctx().input(|input| {
                    input.viewport().focused.unwrap_or(true)
                });
                if focused
                    && !ui.ctx().wants_keyboard_input()
                    && ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Space)
                    })
                {
                    action = Some(control);
                }
            }
        });
        if let Some(control) = action {
            let _ = self.send_chairman_video(control);
        }
    }

    fn show_return_panel(&mut self, ui: &mut egui::Ui) {
        if self.show.is_active() {
            return;
        }
        let Some(state) = self.show_return.clone() else { return };
        let session_id = self.fleet.agent.handle.as_ref().map(|handle| handle.current_session()).unwrap_or(0);
        let connected = self.fleet.agent.state == AgentLinkState::Connected && session_id != 0;
        let kind = material::MaterialKind::from_name(&state.file.name);
        let position = if kind == Some(material::MaterialKind::Image) {
            "одиночное изображение".to_string()
        } else {
            format!(
                "{} {} / {}",
                if kind == Some(material::MaterialKind::Pdf) { "страница" } else { "слайд" },
                state.position.map(|position| position.to_string()).unwrap_or_else(|| "?".into()),
                state.total.map(|total| total.to_string()).unwrap_or_else(|| "?".into())
            )
        };
        let requested = self.return_requested.is_some_and(|(session, show, intent, _)| {
            session == session_id && show == state.show_id && intent == state.intent_seq
        });
        let can_request = connected
            && matches!(state.phase, fleet::protocol::ShowReturnPhase::Ready | fleet::protocol::ShowReturnPhase::Failed)
            && !requested;
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(&state.file.name).size(20.0).strong().color(ui_ink()));
            ui.label(RichText::new(format!("Текущая позиция оператора: {position}")).size(14.0).color(ui_muted()));
            ui.add_space(12.0);
            if can_request && ui.add(
                egui::Button::new(RichText::new("Вернуться в презентацию").size(20.0).strong().color(Color32::WHITE))
                    .fill(ui_accent()).min_size(egui::vec2(ui.available_width().min(780.0), 64.0)),
            ).clicked() {
                if let Some(handle) = &self.fleet.agent.handle {
                    match handle.request_show_return(state.show_id, state.intent_seq) {
                        Ok(()) => {
                            self.return_requested = Some((session_id, state.show_id, state.intent_seq, Instant::now()));
                            self.fleet.agent.status = "Запрос возврата отправлен Controller".into();
                        }
                        Err(error) => self.fleet.agent.status = format!("Возврат недоступен: {error}"),
                    }
                }
            }
            let note = if !connected {
                "Возвращение недоступно: нет связи с Controller".to_string()
            } else if requested {
                "Запрос отправлен; ожидание Controller…".to_string()
            } else {
                match state.phase {
                    fleet::protocol::ShowReturnPhase::Ready => "Участие в мероприятии сохранено".to_string(),
                    fleet::protocol::ShowReturnPhase::WaitingMaterial => "Ожидание материала от Controller…".to_string(),
                    fleet::protocol::ShowReturnPhase::Restoring => "Восстановление показа…".to_string(),
                    fleet::protocol::ShowReturnPhase::Failed => "Ошибка восстановления; можно повторить запрос".to_string()
                }
            };
            ui.label(RichText::new(note).size(12.5).color(if connected { ui_muted() } else { INSERT }));
            if let Some(error) = state.error {
                ui.label(RichText::new(error).size(12.0).color(RED));
            }
        });
        ui.add_space(12.0);
    }

    fn disconnect(&mut self) {
        self.connect_after_stop = false;
        self.disconnect_connection(false);
    }

    fn disconnect_connection(&mut self, keep_show: bool) {
        jlog!("[FleetAgent] DISCONNECT_STAGE requested keep_show={keep_show}");
        if !keep_show {
            self.show.close_local();
        }
        if let Some(h) = self.fleet.agent.handle.take() {
            h.stop();
            self.fleet.agent.closing.push(h);
            jlog!("[FleetAgent] DISCONNECT_STAGE worker stop requested");
        }
        self.fleet.agent.rx = None;
        self.fleet.agent.state = AgentLinkState::Disconnected;
        self.fleet.agent.note = "отключено".into();
        self.fleet.agent.identify_until = None;
        jlog!("[FleetAgent] Оператор отключился");
        jlog!("[FleetAgent] AGENT_MANUAL_DISCONNECT requested");
    }
}

struct CacheClearOutcome {
    result: Result<(), String>,
    stats: (usize, u64),
}

/// Лабораторный лимит кэша для контролируемой проверки нехватки места.
/// В обычном профиле переменная окружения игнорируется.
fn lab_cache_limit() -> u64 {
    if !crate::storage::profile::is_lab() {
        return fleet::transfer::MAX_CACHE_BYTES;
    }
    std::env::var("PRESENTATOR_LAB_CACHE_LIMIT_BYTES")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(fleet::transfer::MAX_CACHE_BYTES)
}

fn import_connect_ready(pending: bool, handle_present: bool, closing_empty: bool) -> bool {
    pending && !handle_present && closing_empty
}

fn size_text(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} ГиБ", b / GIB)
    } else if b >= MIB {
        format!("{:.1} МиБ", b / MIB)
    } else if b >= KIB {
        format!("{:.0} КиБ", b / KIB)
    } else {
        format!("{bytes} Б")
    }
}

impl eframe::App for AgentApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        ctx.request_repaint_after(if self.show.is_active() || self.fleet.agent.handle.is_some() {
            Duration::from_millis(40)
        } else {
            Duration::from_millis(200)
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Presentator Agent");
                ui.small(env!("CARGO_PKG_VERSION"));
                if ui.button(if self.settings_open { "К мероприятию" } else { "Настройки" }).clicked() {
                    self.settings_open = !self.settings_open;
                }
                if self.settings_open && ui.checkbox(&mut self.dark, "Тёмная тема").changed() {
                    theme::configure(ctx, self.dark);
                    apply_titlebar(self.main_hwnd, self.dark);
                    let mut cfg = load_main_config();
                    cfg.dark = self.dark;
                    if let Err(error) = write_main_preference(&cfg) {
                        self.fleet.agent.status = format!("Не удалось сохранить тему: {error}");
                    }
                }
                if self.settings_open && !self.lab_mode && btn(ui, "Перейти в Controller", GRAY).clicked() {
                    self.request_mode_switch(fleet::AppMode::Controller);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt(("agent_page", self.settings_open)).show(ui, |ui| {
                ui.heading(self.fleet.agent.cfg.name.as_str());
                let color = match self.fleet.agent.state {
                    AgentLinkState::Connected => GREEN,
                    AgentLinkState::AwaitingApproval => BLUE,
                    AgentLinkState::StoppedByServer | AgentLinkState::Removed => INSERT,
                    AgentLinkState::Error | AgentLinkState::Incompatible => RED,
                    _ => GRAY,
                };
                let state_label = match self.fleet.agent.state {
                    AgentLinkState::Disconnected => "не подключено",
                    AgentLinkState::Connecting => "подключение…",
                    AgentLinkState::Connected => "подключено",
                    AgentLinkState::AwaitingApproval => "ожидается разрешение оператора",
                    AgentLinkState::StoppedByServer => "отключено управляющим сервером",
                    AgentLinkState::Removed => "устройство удалено",
                    AgentLinkState::Error => "ошибка",
                    AgentLinkState::Incompatible => "несовместимая версия",
                };
                ui_card().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        indicator(ui, color, state_label);
                        if let Some(seen) = self.fleet.agent.last_activity {
                            ui.label(RichText::new(format!("· активность {} с назад", seen.elapsed().as_secs())).size(11.5).color(ui_muted()));
                        }
                    });
                    if !self.fleet.agent.note.is_empty() {
                        ui.label(RichText::new(&self.fleet.agent.note).size(12.0).color(ui_muted()));
                    }
                    ui.add_space(6.0);
                    if !self.settings_open {
                        if let Some((name, received, size)) = &self.transfer {
                            ui.label(format!("Приём: {name} · {} / {}", size_text(*received), size_text(*size)));
                        }
                        return;
                    }
                    if let Some(file) = self.import_candidate.clone() {
                        ui.separator();
                        ui.label(RichText::new("Импорт файла подключения").strong().size(13.0));
                        ui.label(
                            RichText::new(format!(
                                "{} · {}:{} · WSS",
                                file.controller.name, file.controller.address, file.controller.port
                            ))
                            .size(12.0),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Fingerprint: {}\nСертификат: {}\nПриглашение: {} · срок: {} · до {} устройств",
                                file.controller.certificate_sha256,
                                if file.controller.certificate_not_after.contains("9999") {
                                    "бессрочный".to_string()
                                } else {
                                    fleet::tls::format_not_after(&file.controller.certificate_not_after)
                                },
                                file.enrollment.name,
                                file.enrollment
                                    .expires_at
                                    .map(|e| format!("до {}", e))
                                    .unwrap_or_else(|| "бессрочное".into()),
                                file.enrollment.max_registrations
                            ))
                            .size(10.5)
                            .color(ui_muted()),
                        );
                        if !self.import_warning.is_empty() {
                            ui.label(RichText::new(&self.import_warning).size(11.5).color(INSERT));
                        }
                        ui.horizontal(|ui| {
                            if ui.add(cbutton("Импортировать", BLUE)).clicked() && self.apply_import() {
                                // Подключение выполнится из poll после подтверждённого
                                // завершения прежнего worker.
                            }
                            if btn(ui, "Отмена", GRAY).clicked() {
                                self.import_candidate = None;
                                self.import_warning.clear();
                                self.connect_after_stop = false;
                            }
                        });
                        ui.separator();
                    }
                    ui.add_enabled_ui(self.fleet.agent.handle.is_none(), |ui| {
                        egui::Grid::new("agent_cfg").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                            ui.label("Имя устройства:");
                            ui.add(egui::TextEdit::singleline(&mut self.fleet.agent.cfg.name).desired_width(260.0));
                            ui.end_row();
                            if self.manual_mode {
                                ui.label("Адрес Controller:");
                                ui.add(egui::TextEdit::singleline(&mut self.fleet.agent.cfg.server).hint_text("192.0.2.100").desired_width(260.0));
                                ui.end_row();
                                ui.label("Порт:");
                                ui.add(egui::DragValue::new(&mut self.fleet.agent.cfg.port).range(1..=65535));
                                ui.end_row();
                            }
                        });
                        if self.manual_mode {
                            ui.label(
                                RichText::new("Ручной режим: вставьте содержимое проверенного .fleet либо импортируйте файл. Параметры сертификата и токена вводятся только через формат подключения.")
                                    .size(10.5)
                                    .color(ui_muted()),
                            );
                            ui.add(
                                egui::TextEdit::multiline(&mut self.manual_fleet_text)
                                    .desired_rows(4)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("{ \"format\": \"presentator-fleet-enrollment\", ... }"),
                            );
                            if ui.add(cbutton("Проверить вставленный файл", BLUE)).clicked() {
                                self.import_connection_text();
                            }
                        }
                        if self.fleet.agent.cfg.has_pinned_controller() {
                            ui.label(
                                RichText::new(format!(
                                    "Controller: {} · {}:{} · WSS",
                                    if self.fleet.agent.cfg.controller_name.is_empty() {
                                        "Controller"
                                    } else {
                                        &self.fleet.agent.cfg.controller_name
                                    },
                                    self.fleet.agent.cfg.server,
                                    self.fleet.agent.cfg.port
                                ))
                                .size(11.0)
                                .color(ui_muted()),
                            );
                            if let Some(der) = self.fleet.agent.cfg.certificate_der() {
                                if let Some(days) = fleet::tls::certificate_days_left(&der) {
                                    if days < 30 {
                                        ui.label(
                                            RichText::new(format!("Внимание: сертификат Controller истекает через {days} дн."))
                                                .size(11.0)
                                                .color(INSERT),
                                        );
                                    }
                                }
                            }
                        } else {
                            ui.label(
                                RichText::new("Импортируйте файл подключения .fleet: адрес, сертификат и приглашение будут настроены автоматически.")
                                    .size(11.0)
                                    .color(INSERT),
                            );
                        }
                        ui.checkbox(&mut self.fleet.agent.cfg.auto_reconnect, "Автоматически восстанавливать соединение");
                    });
                    ui.horizontal_wrapped(|ui| {
                        if self.fleet.agent.handle.is_some() && btn(ui, "Отключиться", RED).clicked() {
                            self.disconnect();
                        }
                        if ui.add(cbutton("Импортировать файл подключения", BLUE)).clicked() {
                            self.import_connection_file();
                        }
                        if self.fleet.agent.handle.is_none() {
                            if ui.add(cbutton("Настроить вручную", GRAY)).clicked() {
                                self.manual_mode = !self.manual_mode;
                            }
                            if ui.add_enabled(
                                self.fleet.agent.cfg.has_pinned_controller()
                                    && !self.cache_clear_requested
                                    && self.cache_clear_rx.is_none(),
                                cbutton("Подключиться", GREEN),
                            ).clicked() {
                                self.connect();
                            }
                        }
                        if self.fleet.agent.handle.is_none() && btn(ui, "Сохранить настройки", GRAY).clicked() {
                            let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                            self.fleet.agent.status = "настройки сохранены".into();
                        }
                    });
                    if !self.fleet.agent.status.is_empty() {
                        ui.label(RichText::new(&self.fleet.agent.status).size(12.0).color(ui_ink()));
                    }
                    egui::CollapsingHeader::new("Диагностика")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.label(RichText::new(format!("AgentId: {}", self.fleet.agent.cfg.agent_id)).monospace().size(10.0).color(ui_muted()));
                            ui.label(
                                RichText::new(format!(
                                    "Доверие: {} · приглашение сохранено: {}",
                                    if self.fleet.agent.cfg.trusted { "подтверждено" } else { "не подтверждено" },
                                    if self.fleet.agent.cfg.enrollment_token_blob.is_some() { "да" } else { "нет" }
                                ))
                                .size(10.5)
                                .color(ui_muted()),
                            );
                            if self.fleet.agent.cfg.has_pinned_controller() {
                                ui.label(RichText::new(format!("Fingerprint: {}", self.fleet.agent.cfg.certificate_sha256)).monospace().size(10.0).color(ui_muted()));
                                ui.label(RichText::new(format!("Сертификат notAfter: {}", self.fleet.agent.cfg.certificate_not_after)).size(10.0).color(ui_muted()));
                            }
                        });
                    if self.lab_mode {
                        ui.add_space(4.0);
                        ui.separator();
                        ui.label(RichText::new("Лабораторные проверки связи").strong().size(12.5));
                        ui.horizontal_wrapped(|ui| {
                            let has_link = self.fleet.agent.handle.is_some();
                            let drop = ui.add_enabled(has_link, cbutton("Разорвать соединение", RED));
                            let drop = if has_link { drop } else { drop.on_disabled_hover_text("агент не подключён") };
                            if drop.clicked() {
                                if let Some(h) = &self.fleet.agent.handle {
                                    h.simulate_drop();
                                    self.fleet.agent.status = "соединение разорвано; начнётся автоматическое переподключение".into();
                                }
                            }
                            let retry = ui.add_enabled(has_link, cbutton("Восстановить соединение", GREEN));
                            if retry.clicked() {
                                if let Some(h) = &self.fleet.agent.handle {
                                    h.retry_now();
                                    self.fleet.agent.status = "повтор подключения запрошен".into();
                                }
                            }
                            let skip = ui.add_enabled(has_link, cbutton("Пропустить следующую команду", GRAY));
                            let skip = if has_link { skip } else { skip.on_disabled_hover_text("агент не подключён") };
                            if skip.clicked() {
                                if let Some(h) = &self.fleet.agent.handle {
                                    h.skip_next_command();
                                    self.fleet.agent.status = "следующая команда будет намеренно проигнорирована (проверка тайм-аута)".into();
                                }
                            }
                        });
                        ui.label(
                            RichText::new("Разрыв затрагивает только этот процесс: адаптер и другие агенты не меняются. Ручная кнопка «Отключиться» по-прежнему прекращает попытки.")
                                .size(10.5)
                                .color(ui_muted()),
                        );
                    }
                    ui.label(RichText::new(format!("AgentId: {}", self.fleet.agent.cfg.agent_id)).size(10.5).color(ui_muted()));
                    ui.label(RichText::new(format!("Heartbeat {HEARTBEAT_SECS} с")).size(11.0).color(ui_muted()));
                });
                ui.add_space(8.0);
                if !self.settings_open {
                    let presentation = self.show.status().clone();
                    let kind = presentation.file.as_ref().and_then(|file| material::MaterialKind::from_name(&file.name));
                    let pdf = kind == Some(material::MaterialKind::Pdf);
                    let image = kind == Some(material::MaterialKind::Image);
                    let video = kind == Some(material::MaterialKind::Video);
                    ui_card().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let title = if image { "Изображение на этом устройстве" } else if video { "Видео на этом устройстве" } else if pdf { "PDF на этом устройстве" } else { "Текущее мероприятие" };
                            ui.label(RichText::new(title).size(14.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(self.show.is_active(), cbutton("Закрыть показ", GRAY)).clicked() {
                                    self.show.close_local();
                                }
                            });
                        });
                        ui.label(RichText::new(presentation.phase.label()).size(12.0).color(ui_ink()));
                        if video {
                            if let Some(status) = &presentation.video {
                                let position = status
                                    .position
                                    .zip(status.duration)
                                    .map_or_else(
                                        || status.state.label().to_string(),
                                        |(position, duration)| {
                                            format!(
                                                "{}: {:02}:{:02} / {:02}:{:02}",
                                                status.state.label(),
                                                position.max(0.0) as u64 / 60,
                                                position.max(0.0) as u64 % 60,
                                                duration.max(0.0) as u64 / 60,
                                                duration.max(0.0) as u64 % 60
                                            )
                                        }
                                    );
                                ui.label(RichText::new(position).size(11.0).color(ui_muted()));
                            }
                        } else if presentation.phase == fleet::protocol::PresentationPhase::Shown {
                            let position = if image {
                                "Изображение показано".to_string()
                            } else {
                                format!(
                                    "{}: {} / {}",
                                    if pdf { "Страница" } else { "Слайд" },
                                    presentation.current_slide.map(|slide| slide.to_string()).unwrap_or_else(|| "?".into()),
                                    presentation.total_slides.map(|total| total.to_string()).unwrap_or_else(|| "?".into())
                                )
                            };
                            ui.label(
                                RichText::new(position)
                                .size(11.0)
                                .color(ui_muted()),
                            );
                        }
                        if let Some(file) = presentation.file {
                            ui.label(RichText::new(file.name).size(12.0).color(ui_muted()));
                        }
                        match presentation.focus {
                            fleet::protocol::PresentationFocus::Confirmed => {
                                ui.label(RichText::new("Клавиатурный фокус подтверждён").size(11.0).color(GREEN));
                            }
                            fleet::protocol::PresentationFocus::Unconfirmed => {
                                ui.label(RichText::new("Показ виден; клавиатурный фокус не подтверждён").size(11.0).color(INSERT));
                            }
                            _ => {}
                        }
                        if let Some(error) = presentation.error {
                            ui.label(RichText::new(error).size(11.5).color(RED));
                        }
                    });
                    self.chairman_video_panel(ui);
                    self.chairman_media_panel(ui);
                    self.show_return_panel(ui);
                    self.agent_quick_import(ui);
                } else {
                    ui.add_space(8.0);
                    ui_card().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Локальный кэш материалов").size(14.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let can_import = self.cache.is_some()
                                    && !self.cache_import.is_running()
                                    && !self.cache_clear_requested
                                    && self.cache_clear_rx.is_none();
                                if ui
                                    .add_enabled(can_import, cbutton("Добавить в кэш", BLUE))
                                    .on_disabled_hover_text(if self.cache_import.is_running() {
                                        "идёт импорт материалов"
                                    } else if self.cache.is_none() {
                                        "локальный кэш недоступен"
                                    } else if self.cache_clear_requested || self.cache_clear_rx.is_some() {
                                        "идёт очистка кэша"
                                    } else {
                                        "импортировать .presentatorpack или отдельные материалы с флешки"
                                    })
                                    .clicked()
                                {
                                    self.import_cache_files();
                                }
                                let can_clear = self.cache.is_some()
                                    && !self.show.is_active()
                                    && !self.cache_clear_requested
                                    && self.cache_clear_rx.is_none();
                                let tip = if self.cache.is_none() {
                                    "локальный кэш недоступен"
                                } else if self.show.is_active() {
                                    "сначала закройте презентацию и дождитесь освобождения файла PowerPoint"
                                } else if self.cache_clear_requested || self.cache_clear_rx.is_some() {
                                    "идёт очистка кэша"
                                } else {
                                    "остановить Agent, отменить передачу и очистить управляемый кэш"
                                };
                                if ui
                                    .add_enabled(can_clear, cbutton("Очистить кэш…", GRAY))
                                    .on_disabled_hover_text(tip)
                                    .clicked()
                                {
                                    self.cache_clear_confirm = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new(if self.cache.is_some() {
                                format!(
                                    "Файлов: {} · занято {} · лимит {}",
                                    self.cache_count,
                                    size_text(self.cache_bytes),
                                    size_text(lab_cache_limit())
                                )
                            } else {
                                "Локальный кэш недоступен; приём материалов отключён".to_string()
                            })
                            .size(12.0)
                            .color(ui_muted()),
                        );
                        let import_snapshot = self.cache_import.snapshot();
                        if let Some(progress) = &import_snapshot.progress {
                            ui.add_space(4.0);
                            let total = progress.total.max(1);
                            let frac = (progress.done as f32 / total as f32).clamp(0.0, 1.0);
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .desired_width(f32::INFINITY)
                                    .text(format!(
                                        "Импорт: {} · {} / {} · {}",
                                        progress.phase.label(),
                                        progress.done,
                                        progress.total,
                                        size_text(progress.bytes)
                                    )),
                            );
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&progress.message)
                                        .size(10.5)
                                        .color(ui_muted()),
                                );
                                if ui.add(cbutton("Отменить импорт", GRAY)).clicked() {
                                    self.cache_import.cancel("импорт отменён оператором");
                                }
                            });
                        }
                        if let Some(summary) = &import_snapshot.summary {
                            let text = format!(
                                "Импорт: добавлено {}, уже было {}, не импортировано {}{}{}",
                                summary.added,
                                summary.already,
                                summary.failed,
                                if summary.raster_added > 0 {
                                    format!(", Raster-слайдов {}", summary.raster_added)
                                } else {
                                    String::new()
                                },
                                if summary.cancelled { ", отменено" } else { "" }
                            );
                            ui.label(RichText::new(text).size(11.5).color(ui_ink()));
                            if !summary.errors.is_empty() {
                                if ui
                                    .add(cbutton(
                                        if self.cache_import_details {
                                            "Скрыть подробности"
                                        } else {
                                            "Подробности"
                                        },
                                        GRAY,
                                    ))
                                    .clicked()
                                {
                                    self.cache_import_details = !self.cache_import_details;
                                }
                                if self.cache_import_details {
                                    egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                                        for error in &summary.errors {
                                            ui.label(
                                                RichText::new(error)
                                                    .size(10.0)
                                                    .color(RED),
                                            );
                                        }
                                    });
                                }
                            }
                        }
                        if !self.cache_import_error.is_empty() {
                            ui.label(RichText::new(&self.cache_import_error).size(11.0).color(RED));
                        }
                        if let Some((name, sent, total)) = &self.transfer {
                            let frac = if *total == 0 { 0.0 } else { (*sent as f32 / *total as f32).clamp(0.0, 1.0) };
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("Приём: {name}")).size(12.0).color(ui_ink()));
                            ui.add(
                                egui::ProgressBar::new(frac)
                                    .desired_width(f32::INFINITY)
                                    .text(format!("{}% · {} из {}", (frac * 100.0).round() as u32, size_text(*sent), size_text(*total))),
                            );
                            ctx.request_repaint_after(Duration::from_millis(150));
                        }
                        if self.cache_clear_requested {
                            ui.label(
                                RichText::new("Остановка Agent перед очисткой кэша…")
                                    .size(11.5)
                                    .color(INSERT),
                            );
                        }
                        if !self.cache_error.is_empty() {
                            ui.label(RichText::new(&self.cache_error).size(11.5).color(RED));
                        }
                        if self.cache_clear_confirm {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Остановить Agent, отменить текущую передачу и удалить все полученные материалы из управляемого кэша? Исходные файлы Controller не затрагиваются.")
                                    .size(11.5)
                                    .color(INSERT),
                            );
                            ui.horizontal(|ui| {
                                if btn(ui, "Удалить кэш", RED).clicked() {
                                    self.cache_clear_confirm = false;
                                    if self.cache.is_none() {
                                        self.cache_error = "локальный кэш недоступен".into();
                                    } else {
                                        self.cache_clear_requested = true;
                                        self.transfer = None;
                                        self.cache_clear_reconnect = self.fleet.agent.handle.is_some();
                                        if self.cache_clear_reconnect {
                                            // Останавливаем сессию: новые передачи запрещены,
                                            // активная отменяется, дескрипторы закрываются до очистки.
                                            self.disconnect();
                                        }
                                    }
                                }
                                if btn(ui, "Отмена", GRAY).clicked() {
                                    self.cache_clear_confirm = false;
                                }
                            });
                        }
                        ui.label(
                            RichText::new("PowerPoint запускается на этом устройстве по команде Controller; слайды можно листать локальными стрелками.")
                                .size(10.5)
                                .color(ui_muted()),
                        );
                    });
                }
                if let Some(until) = self.fleet.agent.identify_until {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!("Идентификация устройства: {}", self.fleet.agent.identify_name))
                                .size(30.0)
                                .strong()
                                .color(BLUE),
                        );
                        ui.label(RichText::new(format!("скроется через {} с", until.saturating_duration_since(Instant::now()).as_secs() + 1)).size(12.0).color(ui_muted()));
                    });
                    ctx.request_repaint_after(Duration::from_millis(250));
                }
            });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.shutdown_agent();
        jlog!("Выход из Presentator Agent");
    }
}

#[cfg(test)]
mod tests {
    use super::import_connect_ready;

    #[test]
    fn import_connect_gate_waits_for_old_worker_and_does_not_duplicate() {
        assert!(!import_connect_ready(false, false, true));
        assert!(!import_connect_ready(true, true, true));
        assert!(!import_connect_ready(true, false, false), "старый worker ещё closing");
        assert!(import_connect_ready(true, false, true));
    }
}

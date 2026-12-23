use super::*;

    fn cache_show(label: &str) -> (AgentShow, fleet::transfer::SharedCache, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "presentator_15_3_1_{label}_{}",
            crate::network::net::unique_prefix()
        ));
        let cache = Arc::new(std::sync::Mutex::new(
            fleet::transfer::Cache::open(
                &root,
                Arc::new(presentator_platform_windows::WindowsFileSafety),
            )
            .unwrap(),
        ));
        (AgentShow::new(0, Some(cache.clone())), cache, root)
    }

    fn pinned_open(show: &mut AgentShow, operation_id: u64, show_id: u64, file: FileMeta) {
        let kind = MaterialKind::from_name(&file.name).unwrap();
        assert!(show.pin_file(&file));
        let (_resolve_tx, resolve_rx) = channel();
        show.begin_open(operation_id, show_id, kind, file, resolve_rx, true);
    }

    fn pin_count(cache: &fleet::transfer::SharedCache, file: &FileMeta) -> usize {
        cache.lock().unwrap().pin_count(&file.sha256)
    }

    #[test]
    fn one_hundred_rejected_repeated_starts_release_only_their_own_pin() {
        let (mut show, cache, root) = cache_show("repeat");
        let material = file("a.png", 'a');
        pinned_open(&mut show, 1, 10, material.clone());
        assert_eq!(pin_count(&cache, &material), 1);
        for operation_id in 2..=101 {
            assert!(show.pin_file(&material));
            let (_resolve_tx, resolve_rx) = channel();
            show.begin_open_with_generation(
                1,
                operation_id,
                10,
                MaterialKind::Image,
                DisplayMode::Native,
                material.clone(),
                resolve_rx,
                true,
            );
            assert_eq!(pin_count(&cache, &material), 1, "operation={operation_id}");
        }
        assert_eq!(pin_count(&cache, &material), 1);
        assert_eq!(show.current.as_ref().unwrap().com_gen, 1);
        show.finish_current();
        assert_eq!(pin_count(&cache, &material), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn conflicting_and_saturated_starts_release_new_pins() {
        let (mut conflicts, conflict_cache, conflict_root) = cache_show("conflicts");
        let active = file("a.png", 'a');
        let rejected = file("b.png", 'b');
        pinned_open(&mut conflicts, 1, 10, active.clone());
        for _ in 0..100 {
            pinned_open(&mut conflicts, 1, 20, rejected.clone());
        }
        assert_eq!(pin_count(&conflict_cache, &active), 1);
        assert_eq!(pin_count(&conflict_cache, &rejected), 0);
        assert_eq!(conflicts.current.as_ref().unwrap().show_id, 10);
        let _ = std::fs::remove_dir_all(conflict_root);

        let (mut saturated, saturated_cache, saturated_root) = cache_show("saturated");
        saturated.players = PlayerSupervisorHandle::spawn(presentator_engine_api::PlayerSlotPolicy {
            max_retired: 1,
            allow_concurrent: true,
        });
        let a = file("a.pptx", 'a');
        let b = file("b.pptx", 'b');
        let c = file("c.pptx", 'c');
        pinned_open(&mut saturated, 1, 10, a.clone());
        saturated.current.as_mut().unwrap().open_started = true;
        let identity = saturated.players.current().unwrap().identity().clone();
        saturated.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        pinned_open(&mut saturated, 2, 20, b.clone());
        saturated.current.as_mut().unwrap().open_started = true;
        let identity = saturated.players.current().unwrap().identity().clone();
        saturated.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        pinned_open(&mut saturated, 3, 30, c.clone());
        assert_eq!(saturated.current.as_ref().unwrap().show_id, 20);
        assert_eq!(saturated.players.retired_len(), 1);
        assert!(saturated.queued_open.is_none());
        assert_eq!(pin_count(&saturated_cache, &c), 0);
        let _ = std::fs::remove_dir_all(saturated_root);
    }

    #[test]
    fn same_sha_current_and_queued_has_independent_pin_ownership() {
        let (mut show, cache, root) = cache_show("same_sha_queue");
        let material = file("a.pptx", 'a');
        pinned_open(&mut show, 1, 10, material.clone());
        show.current.as_mut().unwrap().open_started = true;
        let identity = show.players.current().unwrap().identity().clone();
        show.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        show.close(2, 10);
        pinned_open(&mut show, 3, 20, material.clone());
        assert!(show.queued_open.is_some());
        assert_eq!(pin_count(&cache, &material), 2);
        show.close(4, 20);
        assert_eq!(pin_count(&cache, &material), 1);
        assert!(show.players.queued().is_none());
        show.finish_current();
        assert_eq!(pin_count(&cache, &material), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn queued_replacement_cancellation_reset_and_failed_open_release_pins() {
        let (mut show, cache, root) = cache_show("queue_replacement");
        let a = file("a.pptx", 'a');
        let b = file("b.pptx", 'b');
        let c = file("c.pptx", 'c');
        pinned_open(&mut show, 1, 10, a.clone());
        show.current.as_mut().unwrap().open_started = true;
        let identity = show.players.current().unwrap().identity().clone();
        show.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        show.close(2, 10);
        pinned_open(&mut show, 3, 20, b.clone());
        pinned_open(&mut show, 4, 30, c.clone());
        assert_eq!(pin_count(&cache, &b), 0);
        assert_eq!(pin_count(&cache, &c), 1);
        assert!(show.take_released().iter().any(|status| {
            status.operation_id == 3 && status.show_id == 20
        }));
        show.close(5, 30);
        assert_eq!(pin_count(&cache, &c), 0);
        show.finish_current();
        assert_eq!(pin_count(&cache, &a), 0);

        let failed = file("failed.png", 'd');
        assert!(show.pin_file(&failed));
        let (resolve_tx, resolve_rx) = channel();
        resolve_tx.send(Err("resolve failed".into())).unwrap();
        show.begin_open(6, 40, MaterialKind::Image, failed.clone(), resolve_rx, true);
        show.poll_resolve();
        assert_eq!(pin_count(&cache, &failed), 0);
        assert!(show.players.current().is_none());

        let resetting = file("reset.png", 'e');
        pinned_open(&mut show, 7, 50, resetting.clone());
        show.force_reset(8, 50);
        assert_eq!(pin_count(&cache, &resetting), 0);
        assert!(show.players.current().is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn raster_constructor_failure_releases_new_pin() {
        let (events, _rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        agent.stop();
        let (mut show, cache, root) = cache_show("raster_failed");
        let material = file("deck.pptx", 'a');
        assert!(show.pin_file(&material));
        let spec = RasterOpenSpec {
            profile: "unsupported".into(),
            export_version: RASTER_EXPORT_VERSION,
            initial_slide: 1,
            total: Some(1),
            resolver: agent.raster_resolver(),
        };
        show.begin_raster_open_with_generation(
            1,
            1,
            10,
            material.clone(),
            spec,
            dummy_resolve(),
            true,
        );
        assert_eq!(pin_count(&cache, &material), 0);
        assert!(show.current.is_none() && show.players.current().is_none());
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        assert!(show.stage_visible && show.stage.evidence().background_visible);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn raster_initial_wait_timeout_is_terminal_and_releases_worker() {
        let (events, _rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        let (mut show, cache, root) = cache_show("raster_wait_timeout");
        let material = file("deck.pptx", 'a');
        assert!(show.pin_file(&material));
        show.begin_raster_open_with_generation(
            1,
            1,
            10,
            material.clone(),
            RasterOpenSpec {
                profile: crate::fleet::raster::RASTER_PROFILE_1920X1080.into(),
                export_version: RASTER_EXPORT_VERSION,
                initial_slide: 1,
                total: Some(3),
                resolver: agent.raster_resolver(),
            },
            dummy_resolve(),
            true,
        );
        show.raster_wait_deadline = Instant::now() - Duration::from_millis(1);
        show.tick_raster();
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        let release = show.finishing.as_mut().and_then(|current| current.raster_release.take());
        release
            .expect("ожидание Raster должно запустить подтверждаемое закрытие")
            .recv_timeout(Duration::from_secs(2))
            .expect("Raster worker не завершился");
        let (released_tx, released_rx) = channel();
        released_tx.send(()).unwrap();
        show.finishing.as_mut().unwrap().raster_release = Some(released_rx);
        show.poll_raster_release();
        assert!(show.finishing.is_none());
        assert!(show.current.is_none() && show.raster.is_none());
        assert!(show.players.current().is_none());
        assert_eq!(show.players.retired_len(), 0);
        assert_eq!(pin_count(&cache, &material), 0);
        assert!(show.status.error.as_deref().unwrap_or("").contains("слайд 1"));
        agent.stop();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn inconsistent_queued_context_is_failed_and_unpinned_without_promotion() {
        let (mut show, cache, root) = cache_show("queued_mismatch");
        let a = file("a.pptx", 'a');
        let b = file("b.pptx", 'b');
        pinned_open(&mut show, 1, 10, a);
        show.current.as_mut().unwrap().open_started = true;
        let identity = show.players.current().unwrap().identity().clone();
        show.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        show.close(2, 10);
        pinned_open(&mut show, 3, 20, b.clone());
        show.queued_open.as_mut().unwrap().identity.generation = EngineGeneration(999);
        show.finish_current();
        show.promote_queued();
        assert!(show.current.is_none());
        assert!(show.queued_open.is_none() && show.players.queued().is_none());
        assert_eq!(pin_count(&cache, &b), 0);
        assert!(show.take_released().iter().any(|status| {
            status.operation_id == 3
                && status.show_id == 20
                && status.phase == PresentationPhase::Failed
        }));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn repeated_queued_start_updates_matching_operation_in_both_contexts() {
        let (mut show, cache, root) = cache_show("queued_repeat");
        let a = file("a.pptx", 'a');
        let b = file("b.pptx", 'b');
        pinned_open(&mut show, 1, 10, a);
        show.current.as_mut().unwrap().open_started = true;
        let identity = show.players.current().unwrap().identity().clone();
        show.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        show.close(2, 10);
        pinned_open(&mut show, 3, 20, b.clone());
        show.ack_existing(4, 20, b.clone(), DisplayMode::Native);
        assert!(show.queued_context_consistent());
        assert_eq!(show.players.queued().unwrap().operation_id, 4);
        assert_eq!(show.queued_open.as_ref().unwrap().operation_id, 4);
        assert_eq!(pin_count(&cache, &b), 1);
        show.close(5, 20);
        assert_eq!(pin_count(&cache, &b), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn production_identity_distinguishes_group_engine_and_reconnect() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        let material = file("same.pptx", 'a');
        let a = show.player_identity_parts(
            1,
            10,
            1,
            MaterialKind::PowerPoint,
            DisplayMode::Native,
            &material,
        );
        let mut new_group = show.player_identity_parts(
            2,
            10,
            2,
            MaterialKind::PowerPoint,
            DisplayMode::Native,
            &material,
        );
        new_group.scope.group_id = 99;
        assert_eq!(show.players.start(a.clone()).decision, PlayerStartDecision::Start);
        show.apply_player_event(a, PlayerEventKind::ResourceCreated { surface: None });
        assert_eq!(show.players.start(new_group.clone()).decision, PlayerStartDecision::Start);
        assert_eq!(show.players.current().unwrap().identity().scope.group_id, 99);
        assert_eq!(show.players.retired_len(), 1);

        let mut modes = empty_show();
        test_open(&mut modes, 1, 10, material.clone());
        modes.current.as_mut().unwrap().open_started = true;
        let identity = modes.players.current().unwrap().identity().clone();
        modes.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        modes.begin_open_mode(
            2,
            10,
            MaterialKind::PowerPoint,
            DisplayMode::Pse,
            material.clone(),
            dummy_resolve(),
            false,
        );
        assert_eq!(modes.current.as_ref().unwrap().display_mode, DisplayMode::Pse);
        assert_eq!(modes.players.current().unwrap().identity().engine, EngineKind::OoxmlPowerPoint);

        let mut reconnect = empty_show();
        reconnect.observe_command_session(7, 11);
        test_open(&mut reconnect, 1, 10, material.clone());
        reconnect.current.as_mut().unwrap().open_started = true;
        let identity = reconnect.players.current().unwrap().identity().clone();
        reconnect.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        reconnect.observe_command_session(8, 12);
        test_open(&mut reconnect, 2, 20, material);
        assert_eq!(reconnect.current.as_ref().unwrap().show_id, 10);
        assert!(reconnect.finishing.is_none());
        assert!(reconnect.take_released().iter().any(|status| {
            status.operation_id == 2 && status.phase == PresentationPhase::Failed
        }));
    }

    #[test]
    fn production_identity_same_sha_new_show_conflicts_until_closing() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        test_open(&mut show, 1, 10, file("same.pptx", 'a'));
        show.current.as_mut().unwrap().open_started = true;
        let identity = show.players.current().unwrap().identity().clone();
        show.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        test_open(&mut show, 2, 20, file("same.pptx", 'a'));
        assert_eq!(show.current.as_ref().unwrap().show_id, 10);
        assert!(show.finishing.is_none());
        assert!(show.take_released().iter().any(|status| {
            status.operation_id == 2 && status.phase == PresentationPhase::Failed
        }));
        show.close(3, 10);
        test_open(&mut show, 4, 20, file("same.pptx", 'a'));
        assert!(show.queued_open.is_some());
        show.observe_command_session(8, 12);
        show.finish_current();
        show.promote_queued();
        assert_eq!(show.current.as_ref().unwrap().show_id, 20);
    }

    #[test]
    fn failed_launch_keeps_only_already_shown_background() {
        assert!(keep_background_after_failure(false, false, true));
        assert!(!keep_background_after_failure(false, false, false), "сцену не выдумываем");
        assert!(keep_background_after_failure(true, false, false));
        assert!(keep_background_after_failure(false, true, false));
    }

    #[test]
    fn background_requires_two_escape_and_normal_interval() {
        let mut show = empty_show();
        show.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 7,
        });
        show.scene_revision = 7;
        show.stage_visible = true;
        show.esc();
        assert!(show.stage_visible, "одно нажатие не закрывает фон");
        show.esc();
        assert!(!show.stage_visible, "второе нажатие закрывает фон");
        assert!(show.scene.is_none());
        assert!(!show.keep_stage_after_close);
        assert!(show.scene_closed_notice.is_some(), "нужно уведомить Controller");
        assert!(show.esc_at.is_none());

        let mut late = empty_show();
        late.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 8,
        });
        late.stage_visible = true;
        late.esc();
        late.esc_at = Some(Instant::now() - DOUBLE_ESC - Duration::from_millis(1));
        late.esc();
        assert!(late.stage_visible, "позднее второе нажатие начинает новый отсчёт");
    }

    #[test]
    fn saturated_escape_queue_coalesces_without_replaying_relative_action() {
        let mut show = empty_show();
        show.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 7,
        });
        show.scene_revision = 7;
        show.stage_visible = true;
        show.esc_fallback
            .store(true, std::sync::atomic::Ordering::SeqCst);
        show.poll_event_delivery();
        assert!(show.stage_visible);
        let first = show.esc_at;
        assert!(first.is_some(), "сигнал переполнения обрабатывается один раз");
        show.poll_event_delivery();
        assert_eq!(show.esc_at, first, "coalesced Esc не повторяется на следующем poll");
        assert!(show.scene.is_some());
    }

    #[test]
    fn active_material_escape_keeps_existing_close_path() {
        let mut show = empty_show();
        let mut active = current(1, 10, file("a.pdf", 'a'));
        active.open_started = true;
        show.current = Some(active);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.stage_visible = true;
        show.esc();
        show.esc();
        assert!(show.scene_closed_notice.is_none(), "это не фон без материала");
        assert!(
            show.current.as_ref().is_none_or(|current| current.closing),
            "активный материал проходит прежний close_local"
        );
    }

    #[test]
    fn new_scene_or_material_resets_background_escape_sequence() {
        let mut show = empty_show();
        show.stage_visible = true;
        show.scene = Some(SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 12,
        });
        show.scene_revision = 12;
        show.esc();
        assert!(show.esc_at.is_some());
        show.apply_scene(
            13,
            SceneState {
                kind: SceneKind::Background,
                timer: None,
                revision: 13,
            },
        )
        .unwrap();
        assert!(show.esc_at.is_none(), "новая сцена сбрасывает ожидание");
    }

    #[test]
    fn scene_timer_without_parameters_is_rejected_without_changing_scene() {
        let mut show = empty_show();
        let result = show.apply_scene(1, SceneState {
            kind: SceneKind::Timer,
            timer: None,
            revision: 1,
        });
        assert!(result.is_err());
        assert!(show.scene_state().is_none());
        assert!(!show.stage_visible);
    }

    #[test]
    fn scene_ack_waits_for_material_release_and_stage_survives_close() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pdf", 'a')));
        let scene = SceneState {
            kind: SceneKind::Background,
            timer: None,
            revision: 21,
        };
        show.apply_scene(2, scene).unwrap();
        assert!(show.pending_scene_ack.is_some());
        assert!(
            show.take_scene_ack().is_none(),
            "applied нельзя подтверждать, пока материал ещё освобождается"
        );
        show.stage_visible = false;
        show.clear_material_keep_stage();
        assert!(show.stage_visible, "Close оставляет сцену/фон, а не рабочий стол");
    }

    #[test]
    fn stale_or_repeated_scene_revision_does_not_close_new_material() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pdf", 'a')));
        show.scene_revision = 10;
        let stale = show
            .apply_scene(
                2,
                SceneState {
                    kind: SceneKind::Background,
                    timer: None,
                    revision: 9,
                },
            )
            .unwrap();
        assert_eq!(stale, SceneApply::IgnoredStale);
        assert!(
            show.current.as_ref().is_some_and(|current| !current.closing),
            "устаревшая сцена не закрывает новый материал"
        );
        assert!(show.scene_state().is_none());

        // Уже применённая ревизия идемпотентна и не сбрасывает таймер.
        show.current = None;
        let timer = crate::fleet::protocol::SceneTimer {
            countdown: true,
            total: 300,
            elapsed_ms: 7_000,
            running: true,
            revision: 11,
        };
        show.apply_scene(
            3,
            SceneState {
                kind: SceneKind::Timer,
                timer: Some(timer.clone()),
                revision: 11,
            },
        )
        .unwrap();
        let received = show.scene_received;
        let repeated = show
            .apply_scene(
                4,
                SceneState {
                    kind: SceneKind::Timer,
                    timer: Some(timer),
                    revision: 11,
                },
            )
            .unwrap();
        assert_eq!(repeated, SceneApply::IgnoredStale);
        assert_eq!(show.scene_received, received, "повтор не сбрасывает отсчёт");
    }

    #[test]
    fn scene_command_closes_current_material_before_showing_scene() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pdf", 'a')));
        show.apply_scene(2, SceneState { kind: SceneKind::Background, timer: None, revision: 2 })
            .unwrap();
        assert!(show.scene_state().is_some());
        assert!(
            show.current.is_none()
                || show.current.as_ref().is_some_and(|current| current.closing)
        );
        assert!(show.stage_visible);
    }

    #[test]
    fn clock_and_timer_reload_agent_configured_background() {
        let mut show = empty_show();
        let _ = show.stage.ensure_covered();
        show.apply_scene(
            1,
            SceneState {
                kind: SceneKind::Clock,
                timer: None,
                revision: 1,
            },
        )
        .unwrap();
        assert!(!show.stage.background_attempted(), "часы заново запрашивают фон Agent");
        let _ = show.stage.ensure_covered();
        let timer = crate::fleet::protocol::SceneTimer {
            countdown: true,
            total: 300,
            elapsed_ms: 0,
            running: false,
            revision: 2,
        };
        show.apply_scene(
            2,
            SceneState {
                kind: SceneKind::Timer,
                timer: Some(timer),
                revision: 2,
            },
        )
        .unwrap();
        assert!(!show.stage.background_attempted(), "таймер использует тот же фон Agent");
        assert!(show.stage_visible);
    }

    #[test]
    fn scene_background_timer_and_clock_are_independent_of_material() {
        let mut show = empty_show();
        assert!(show.scene_state().is_none());
        show.apply_scene(1, SceneState { kind: SceneKind::Background, timer: None, revision: 1 })
            .unwrap();
        assert!(show.stage_visible);
        assert_eq!(show.scene_state().unwrap().kind, SceneKind::Background);
        let timer = crate::fleet::protocol::SceneTimer {
            countdown: true,
            total: 300,
            elapsed_ms: 0,
            running: false,
            revision: 2,
        };
        show.apply_scene(2, SceneState {
            kind: SceneKind::Timer,
            timer: Some(timer.clone()),
            revision: 2,
        }).unwrap();
        assert_eq!(show.scene_state().unwrap().timer, Some(timer));
        show.apply_scene(3, SceneState { kind: SceneKind::Clock, timer: None, revision: 3 })
            .unwrap();
        assert_eq!(show.scene_state().unwrap().kind, SceneKind::Clock);
        assert!(show.current.is_none());
    }

    #[test]
    fn accepted_open_is_not_shown_and_repeat_does_not_start_another_open() {
        let a = current(1, 10, file("a.pptx", 'a'));
        assert_eq!(open_decision(None, None, None, 1, &file("a.pptx", 'a'), false), OpenDecision::Start);
        assert_eq!(open_decision(Some(&a), None, None, 1, &file("a.pptx", 'a'), false), OpenDecision::Existing);
        assert_eq!(open_decision(Some(&a), None, None, 2, &file("a.pptx", 'a'), false), OpenDecision::Existing);
        let status = PresentationStatus::idle();
        assert_eq!(status.phase, PresentationPhase::Idle);
        assert_ne!(PresentationPhase::Preparing, PresentationPhase::Shown);
    }

    #[test]
    fn replacement_requires_matching_identity_including_extension() {
        let a = current(1, 10, file("a.pptx", 'a'));
        assert_eq!(open_decision(Some(&a), None, None, 2, &file("b.pptx", 'b'), false), OpenDecision::Start);
        assert_eq!(open_decision(Some(&a), None, None, 2, &file("a.ppsx", 'a'), false), OpenDecision::Start);
    }

    #[test]
    fn reused_operation_id_with_another_material_is_not_an_idempotent_repeat() {
        let a = current(1, 10, file("a.pptx", 'a'));
        assert_eq!(open_decision(Some(&a), None, None, 1, &file("b.pptx", 'b'), false), OpenDecision::Conflict);
        let mut show = empty_show();
        show.current = Some(a);
        show.reject_new(1, 99, file("b.pptx", 'b'), "conflict".into());
        assert!(show.current.is_some(), "конфликт не должен вытеснять уже показанный материал");
    }

    #[test]
    fn native_action_command_is_direct_and_deduplicated() {
        let (events_tx, _events_rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events_tx,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        agent.stop();
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("deck.pptx", 'a')));
        show.current.as_mut().unwrap().phase = PptPhase::Shown;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.host.test_set_current_generation(10);
        show.host.test_allow_native_action();

        show.native_action(
            1,
            5,
            10,
            crate::fleet::protocol::NativeAction::Next,
            &agent,
        );
        assert_eq!(show.status.operation_id, 0, "dispatch не является NativeActionCompleted");
        assert_eq!(
            show.current
                .as_ref()
                .map(|current| current.native_action_last_operation),
            Some(5)
        );
        assert!(!show.native_action_inflight.is_empty());

        // Повтор operation_id не создаёт вторую команду.
        let request = show.native_action_inflight.clone();
        show.native_action(
            1,
            5,
            10,
            crate::fleet::protocol::NativeAction::Next,
            &agent,
        );
        assert_eq!(show.native_action_inflight, request);
        show.native_action_completed(
            10,
            request[0].request_id,
            ppt::NavAction::Next,
            true,
            Ok(()),
        );
        assert_eq!(show.status.operation_id, 5);

        show.native_action(
            1,
            6,
            10,
            crate::fleet::protocol::NativeAction::Previous,
            &agent,
        );
        assert_eq!(show.status.operation_id, 5, "второй dispatch не подменяет terminal первой операции");
        let second_request = show.native_action_inflight.back().unwrap().request_id;
        show.native_action_completed(
            10,
            second_request,
            ppt::NavAction::Previous,
            true,
            Ok(()),
        );
        assert_eq!(show.status.operation_id, 6);
        assert_eq!(
            show.current
                .as_ref()
                .map(|current| current.native_action_last_operation),
            Some(6)
        );
    }

    #[test]
    fn early_mute_and_start_are_independent_intents() {
        let (events_tx, _events_rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events_tx,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        agent.stop();
        let mut show = empty_show();
        let mut current = current(1, 10, file("clip.mp4", 'a'));
        current.open_started = true;
        show.current = Some(current);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.video_control(
            1,
            5,
            10,
            crate::fleet::protocol::VideoControl::SetMuted(true),
            &agent,
        );
        show.video_control(
            1,
            6,
            10,
            crate::fleet::protocol::VideoControl::Start,
            &agent,
        );
        assert!(show.pending_video_mute.is_some(), "Mute сохранён отдельно");
        assert!(show.pending_video_command.is_some(), "Start сохранён отдельно");

        let (runtime, events, commands) = agent_video::test_runtime(10, &"a".repeat(64), false);
        show.video = Some(runtime);
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        show.poll_video();
        assert_eq!(commands.lock().unwrap().clone(), vec!["mute", "start"]);
        assert!(show.pending_video_mute.is_none());
        assert!(show.pending_video_command.is_none());
        assert_eq!(
            show.status.video.as_ref().map(|video| video.operation_id),
            Some(6)
        );
        assert_eq!(
            show.status.video.as_ref().map(|video| video.muted_desired),
            Some(true)
        );
    }

    #[test]
    fn close_during_preparing_finishes_without_com_and_repeat_is_safe() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.close(2, 10);
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.operation_id, 2);
        show.close(3, 10);
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.operation_id, 3);
    }

    #[test]
    fn window_changed_updates_only_matching_runtime_hwnd() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.hwnd = 401;
        presentation.phase = PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.ppt_event(
            10,
            ppt::PptEvent::WindowChanged {
                old: 401,
                hwnd: 402,
            },
        );
        assert_eq!(show.current.as_ref().unwrap().hwnd, 402);
        show.ppt_event(
            11,
            ppt::PptEvent::WindowChanged {
                old: 402,
                hwnd: 403,
            },
        );
        assert_eq!(
            show.current.as_ref().unwrap().hwnd,
            402,
            "чужое поколение не меняет HWND текущего runtime"
        );
    }

    #[test]
    fn close_during_start_waits_for_actual_closed_event() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.open_started = true;
        presentation.phase = PptPhase::PreparingPowerPoint;
        show.current = Some(presentation);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Starting;
        show.close(2, 10);
        assert_eq!(show.status.phase, PresentationPhase::Closing);
        assert!(show.current.is_some());
        show.close(3, 10);
        assert_eq!(show.status.phase, PresentationPhase::Closing);
        assert_eq!(show.status.operation_id, 3, "повторный Close подтверждает новую операцию");
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.operation_id, 3);
    }

    #[test]
    fn stale_generation_cannot_change_or_fail_replacement() {
        let mut show = empty_show();
        let mut presentation = current(2, 20, file("b.pptx", 'b'));
        presentation.phase = PptPhase::PreparingPowerPoint;
        show.current = Some(presentation);
        show.status.operation_id = 2;
        show.status.show_id = 20;
        show.status.phase = PresentationPhase::Starting;
        show.ppt_event(10, ppt::PptEvent::Ready(3, 123));
        show.ppt_event(10, ppt::PptEvent::Error("old failure".into()));
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(20));
        assert_eq!(show.current.as_ref().map(|c| c.hwnd), Some(0));
        assert_eq!(show.status.phase, PresentationPhase::Starting);
    }

    #[test]
    fn launch_longer_than_diagnostic_timeout_is_still_running() {
        let now = Instant::now();
        let input = LaunchInput {
            now,
            opened: now - Duration::from_secs(7),
            background_ready: true,
            minimize_needed: false,
            main_minimized: true,
            slideshow_ready: false,
            focus_ok: false,
            background_hold_ok: true,
        };
        assert_eq!(launch_step(PptPhase::PreparingPowerPoint, input), LaunchStep::Wait(250));
    }

    #[test]
    fn unfinished_com_activation_is_not_retried_or_misreported_as_focused() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.phase = PptPhase::Revealing(Instant::now());
        show.current = Some(presentation);
        show.activation_in_flight = Some(77);
        show.status.phase = PresentationPhase::Shown;
        show.request_activation(10);
        assert_eq!(show.status.focus, PresentationFocus::Unconfirmed);
        assert_eq!(show.current.as_ref().map(|c| c.phase), Some(PptPhase::Shown));
        show.ppt_event(10, ppt::PptEvent::ActivateCompleted { request_id: 77, result: Ok(()) });
        assert_eq!(show.activation_in_flight, None);
        assert_eq!(show.current.as_ref().map(|c| c.phase), Some(PptPhase::Shown));
    }

    #[test]
    fn close_failure_keeps_resources_and_does_not_start_queued_replacement() {
        let mut show = empty_show();
        let mut a = current(1, 10, file("a.pptx", 'a'));
        a.open_started = true;
        show.current = Some(a);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.close(2, 10);
        test_queue(&mut show, 3, 11, file("b.pptx", 'b'));
        assert!(show.queued_open.is_some());

        show.ppt_event(10, ppt::PptEvent::CloseFailed("PowerPoint занят".into()));
        assert!(show.current.is_some(), "при ошибке закрытия показ не освобождён");
        assert!(show.finishing.is_none());
        assert!(show.queued_open.is_some(), "B не должен стартовать до подтверждённого закрытия A");
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        assert!(show.is_active(), "незавершённое закрытие блокирует очистку кэша");

        show.close(4, 10);
        assert!(show.current.as_ref().is_some_and(|c| c.close_posted));
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.current.is_none());
        assert!(show.status.phase == PresentationPhase::Idle);
        // Отложенный B начинает подготовку только после подтверждения.
        show.promote_queued();
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(11));
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
    }

    #[test]
    fn closing_a_blocks_open_until_closed_and_repeat_open_is_idempotent() {
        let mut show = empty_show();
        let mut a = current(5, 10, file("a.pptx", 'a'));
        a.open_started = true;
        a.closing = true;
        show.current = Some(a);
        show.status.operation_id = 5;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Closing;

        // Повторный Open той же операции — идемпотентен.
        let decision = open_decision(
            show.current.as_ref(),
            show.finishing.as_ref(),
            show.queued_open.as_ref(),
            5,
            &file("a.pptx", 'a'),
            false,
        );
        assert_eq!(decision, OpenDecision::Existing);

        // Новая операция того же материала ждёт закрытия.
        test_queue(&mut show, 6, 11, file("a.pptx", 'a'));
        assert!(show.queued_open.is_some());
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.current.is_none());
        show.promote_queued();
        assert_eq!(show.current.as_ref().map(|c| c.show_id), Some(11), "Open A после Closing перезапускает A");
    }

    #[test]
    fn s01_stage_is_visible_before_first_player_and_reused_on_repeat() {
        let (mut show, _cache, root) = cache_show("s01_stage_first");
        let material = file("a.png", 'a');
        assert!(!show.stage.evidence().created);
        pinned_open(&mut show, 1, 10, material.clone());
        let at_start = show.players.start_stage_evidence();
        assert!(at_start.created && at_start.positioned);
        assert!(at_start.background_painted && at_start.background_visible);
        let window_id = at_start.window_id;

        assert!(show.pin_file(&material));
        let (_resolve_tx, resolve_rx) = channel();
        show.begin_open_with_generation(
            1,
            1,
            10,
            MaterialKind::Image,
            DisplayMode::Native,
            material,
            resolve_rx,
            true,
        );
        assert_eq!(show.players.current().unwrap().identity().generation, EngineGeneration(1));
        assert_eq!(show.players.retired_len(), 0);
        assert_eq!(show.stage.evidence().window_id, window_id);
        show.finish_current();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn s04_s08_every_engine_open_failure_preserves_safe_stage() {
        let cases = [
            (MaterialKind::Image, DisplayMode::Native, "image.png"),
            (MaterialKind::Pdf, DisplayMode::Native, "document.pdf"),
            (MaterialKind::PowerPoint, DisplayMode::Pse, "deck.pptx"),
            (MaterialKind::PowerPoint, DisplayMode::Native, "native.pptx"),
            (MaterialKind::Video, DisplayMode::Native, "video.mp4"),
        ];
        for (kind, display_mode, name) in cases {
            let (mut show, cache, root) = cache_show("engine_stage_failure");
            let material = file(name, 'a');
            assert!(show.pin_file(&material));
            let (_resolve_tx, resolve_rx) = channel();
            show.begin_open_with_generation(
                1,
                1,
                10,
                kind,
                display_mode,
                material.clone(),
                resolve_rx,
                true,
            );
            let window_id = show.stage.evidence().window_id;
            show.fail_current(format!("injected {kind:?} open failure"));
            assert!(show.current.is_none(), "{kind:?}");
            assert!(show.players.current().is_none(), "{kind:?}");
            assert_eq!(show.status.phase, PresentationPhase::Failed, "{kind:?}");
            assert!(show.stage_visible, "{kind:?}");
            assert!(show.stage.evidence().background_visible, "{kind:?}");
            assert_eq!(show.stage.evidence().window_id, window_id, "{kind:?}");
            assert_eq!(pin_count(&cache, &material), 0, "{kind:?}");
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[test]
    fn s27_shutdown_waits_stopped_worker_and_coalesces_repeated_request() {
        let mut show = empty_show();
        let (release_tx, release_rx) = channel();
        let mut retiring = current(1, 10, file("a.pdf", 'a'));
        retiring.open_started = true;
        retiring.pdf_release = Some(release_rx);
        show.finishing = Some(retiring);
        show.test_hold_finishing = true;
        let done = show.stop_async().unwrap();
        let duplicate = show.stop_async().unwrap();
        assert!(duplicate.recv_timeout(Duration::from_millis(50)).is_err());
        assert!(done.try_recv().is_err(), "worker ещё не подтвердил release");
        release_tx.send(()).unwrap();
        done.recv_timeout(Duration::from_secs(2)).expect("late worker release and Supervisor ACK");
    }

    #[test]
    fn shutdown_ack_includes_supervisor_and_stage_host() {
        let mut show = empty_show();
        let done = show.stop_async().expect("shutdown coordinator");
        done.recv_timeout(Duration::from_secs(2)).expect("Supervisor/StageHost ACK");
        assert!(!show.stage.evidence().created);
        let (resolve_tx, resolve_rx) = channel();
        drop(resolve_tx);
        show.begin_open(5, 50, MaterialKind::Pdf, file("a.pdf", 'a'), resolve_rx, false);
        assert!(show.current.is_none());
        assert!(show.players.current().is_none());
    }

    #[test]
    fn video_release_pending_blocks_compatible_static_replacement() {
        let mut show = empty_show();
        let mut video = current(1, 10, file("old.mp4", 'a'));
        video.kind = MaterialKind::Video;
        video.open_started = true;
        show.finishing = Some(video);
        let mut image = current(2, 20, file("new.png", 'b'));
        image.kind = MaterialKind::Image;
        show.current = Some(image);
        assert!(show.current_retirement_conflicts());
        assert!(!show.video_surface_visible(), "HWND=0 не является видимым Video evidence");
        show.finishing = None;
        assert!(!show.current_retirement_conflicts());
    }

    #[test]
    fn compatible_player_starts_while_previous_close_is_unconfirmed() {
        let (mut show, cache, root) = cache_show("compatible_overlap");
        let a = file("a.pdf", 'a');
        let b = file("b.png", 'b');
        pinned_open(&mut show, 1, 10, a.clone());
        show.current.as_mut().unwrap().open_started = true;
        let identity = show.players.current().unwrap().identity().clone();
        show.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        let (release_tx, release_rx) = channel();
        {
            let current = show.current.as_mut().unwrap();
            current.closing = true;
            current.close_posted = true;
            current.close_operation = 90;
            current.pdf_release = Some(release_rx);
        }
        let close_identity = show.player_identity(show.current.as_ref().unwrap(), 90);
        show.players.close(&close_identity);
        show.test_hold_finishing = true;

        pinned_open(&mut show, 2, 20, b.clone());
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(20));
        assert_eq!(show.finishing.as_ref().map(|finishing| finishing.show_id), Some(10));
        assert!(!show.current_retirement_conflicts());
        assert_eq!(show.players.retired_len(), 1);
        assert_eq!(pin_count(&cache, &a), 1);
        assert_eq!(pin_count(&cache, &b), 1);
        show.status.show_id = 20;

        release_tx.send(()).unwrap();
        show.poll_pdf_release();
        assert!(show.finishing.is_none());
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(20));
        assert_eq!(show.status.show_id, 20);
        assert_eq!(show.players.retired_len(), 0);
        assert_eq!(pin_count(&cache, &a), 0);
        assert_eq!(pin_count(&cache, &b), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn supervisor_deadline_cancels_only_expired_queued_open() {
        let (mut show, cache, root) = cache_show("queued_deadline");
        let a = file("a.pptx", 'a');
        let b = file("b.pptx", 'b');
        pinned_open(&mut show, 1, 10, a.clone());
        show.current.as_mut().unwrap().open_started = true;
        let identity = show.players.current().unwrap().identity().clone();
        show.apply_player_event(identity, PlayerEventKind::ResourceCreated { surface: None });
        {
            let current = show.current.as_mut().unwrap();
            current.closing = true;
            current.close_posted = true;
            current.close_operation = 90;
        }
        let close_identity = show.player_identity(show.current.as_ref().unwrap(), 90);
        show.players.close(&close_identity);
        pinned_open(&mut show, 2, 20, b.clone());
        assert!(show.queued_open.is_some());
        assert_eq!(pin_count(&cache, &b), 1);

        show.players.expire_lifecycle_for_test();
        show.poll_expired_queued();
        assert!(show.queued_open.is_none());
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(10));
        assert_eq!(pin_count(&cache, &a), 1);
        assert_eq!(pin_count(&cache, &b), 0);
        let released = show.take_released();
        assert!(released.iter().any(|status| {
            status.operation_id == 2 && status.show_id == 20 && status.phase == PresentationPhase::Failed
        }));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn explicit_open_during_close_is_new_queued_intent_not_duplicate() {
        let mut show = empty_show();
        let mut a = current(5, 10, file("a.pptx", 'a'));
        a.open_started = true;
        a.closing = true;
        show.current = Some(a);
        show.status.operation_id = 5;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Closing;

        test_open(&mut show, 6, 11, file("a.pptx", 'a'));
        assert!(show.queued_open.is_some());
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(10));
        show.ppt_event(10, ppt::PptEvent::Closed);
        show.promote_queued();
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(11));
    }

    #[test]
    fn controller_restart_with_new_ids_replaces_old_material_safely() {
        let mut show = empty_show();
        let mut a = current(5, 10, file("a.pptx", 'a'));
        a.open_started = true;
        show.current = Some(a);
        show.status.operation_id = 5;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.com_seq = 10;
        // Новый Controller после перезапуска использует практически уникальные
        // идентификаторы; A и B — разные материалы.
        let new_operation = 1_795_979_000_000_001u64;
        let new_show = new_operation + 1;
        test_open(&mut show, new_operation, new_show, file("b.pptx", 'b'));
        assert_eq!(show.finishing.as_ref().map(|p| p.show_id), Some(10));
        assert_eq!(show.current.as_ref().map(|p| p.show_id), Some(new_show));
        assert!(show.current.as_ref().is_some_and(|p| p.com_gen > 10));
        show.ppt_event(10, ppt::PptEvent::Closed);
        assert!(show.finishing.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
    }

    #[test]
    fn local_com_generation_is_monotonic_when_network_show_id_restarts() {
        let mut show = empty_show();
        test_open(&mut show, 1, 10, file("a.pptx", 'a'));
        let first = show.current.as_ref().unwrap().com_gen;
        show.close(2, 10);
        test_open(&mut show, 3, 10, file("b.pptx", 'b'));
        let second = show.current.as_ref().unwrap().com_gen;
        assert_eq!(show.current.as_ref().unwrap().show_id, 10);
        assert_ne!(first, second, "локальное поколение COM не должно повторяться");
        assert!(second > first);
    }

    #[test]
    fn idle_after_close_keeps_monotonic_state_sequence() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.status.phase = PresentationPhase::Shown;
        show.status.show_id = 10;
        show.status.state_seq = 7;
        show.finish_current();
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert!(show.take_dirty());
        assert_eq!(
            show.status.state_seq, 8,
            "Idle не должен откатывать версию состояния"
        );
    }

    #[test]
    fn old_sequence_does_not_overwrite_newer_agent_command() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(2);
        show.status.click_index = Some(1);
        show.status.click_count = Some(4);
        let old = GotoRequest {
            operation_id: 44,
            show_id: 10,
            slide: 2,
            click: Some(4),
            absolute: false,
        };
        let newer = GotoRequest {
            operation_id: 45,
            show_id: 10,
            slide: 2,
            click: Some(0),
            absolute: false,
        };
        show.goto_in_flight = Some(GotoFlight {
            request_id: 44,
            request: old,
            com_gen: 10,
            started_click: Some(0),
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.desired_goto = Some(newer);
        show.status.operation_id = 45;
        show.goto_completed(10, 44, Ok(()));
        assert_eq!(
            show.desired_goto,
            Some(newer),
            "старое продолжение не перезаписывает новую команду"
        );
        assert_eq!(show.status.operation_id, 45);
    }

    #[test]
    fn absolute_transition_cancels_pending_sequence() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(5);
        show.status.click_index = Some(0);
        show.status.click_count = Some(4);
        let sequential = |operation_id, click| GotoRequest {
            operation_id,
            show_id: 10,
            slide: 5,
            click: Some(click),
            absolute: false,
        };
        assert_eq!(show.accept_goto_request(sequential(1, 1)), GotoAccept::Accepted);
        assert_eq!(show.accept_goto_request(sequential(2, 2)), GotoAccept::Accepted);
        assert_eq!(show.goto_sequence.len(), 1);
        let absolute = GotoRequest {
            operation_id: 3,
            show_id: 10,
            slide: 8,
            click: Some(1),
            absolute: true,
        };
        assert_eq!(show.accept_goto_request(absolute), GotoAccept::Accepted);
        assert_eq!(show.desired_goto, Some(absolute));
        assert_eq!(
            show.goto_sequence.len(),
            0,
            "явный переход отменяет незавершённую последовательность"
        );
    }

    #[test]
    fn sequence_queue_overflow_is_reported_and_not_converted_to_absolute() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(5);
        show.status.click_index = Some(0);
        show.status.click_count = Some(4);
        let first = GotoRequest { operation_id: 1, show_id: 10, slide: 5, click: Some(1), absolute: false };
        assert_eq!(show.accept_goto_request(first), GotoAccept::Accepted);
        for n in 0..MAX_GOTO_SEQUENCE {
            let request = GotoRequest {
                operation_id: 10 + n as u64,
                show_id: 10,
                slide: 5,
                click: Some(1 + (n as i32 % 3)),
                absolute: false,
            };
            assert_eq!(show.accept_goto_request(request), GotoAccept::Accepted);
        }
        let overflow = GotoRequest { operation_id: 999, show_id: 10, slide: 6, click: Some(0), absolute: false };
        assert_eq!(show.accept_goto_request(overflow), GotoAccept::Overflow);
        assert_eq!(show.goto_sequence.len(), MAX_GOTO_SEQUENCE);
        assert_eq!(show.desired_goto, Some(first));
        assert!(show
            .status
            .error
            .as_deref()
            .is_some_and(|error| error.contains("переполнена")));
        assert!(
            show.goto_sequence.queue.iter().all(|request| !request.absolute),
            "переполнение не создаёт абсолютный переход"
        );
    }

    #[test]
    fn slow_and_fast_native_agents_keep_independent_sequences() {
        let commands = five_rapid_next_commands();
        let mut fast = RecordingStepBackend::new(5, 0, 4);
        let mut slow = RecordingStepBackend::new(5, 0, 4);
        let mut fast_show = empty_show();
        let mut slow_show = empty_show();
        for show in [&mut fast_show, &mut slow_show] {
            let mut presentation = current(10, 10, file("a.pptx", 'a'));
            presentation.phase = crate::PptPhase::Shown;
            show.current = Some(presentation);
            show.status.show_id = 10;
            show.status.phase = PresentationPhase::Shown;
            show.status.current_slide = Some(5);
            show.status.click_index = Some(0);
            show.status.click_count = Some(4);
        }
        for show in [&mut fast_show, &mut slow_show] {
            for command in &commands {
                show.accept_goto_request(GotoRequest {
                    operation_id: command.operation_id,
                    show_id: command.show_id,
                    slide: command.position.index().unwrap(),
                    click: command.click_index,
                    absolute: command.absolute_click,
                });
            }
        }
        // Быстрый Agent выполняет всю очередь; медленный остаётся на первом
        // шаге, но не откатывает и не блокирует уже выполненный быстрый.
        for _ in 0..5 {
            let request = fast_show.desired_goto.take().unwrap();
            fast.apply(request).unwrap();
            fast_show.status.current_slide = Some(fast.slide as u32);
            fast_show.status.click_index = fast.click;
            fast_show.status.click_count = fast.count;
            fast_show.goto_in_flight = None;
            fast_show.pump_sequence();
        }
        slow.apply(slow_show.desired_goto.take().unwrap()).unwrap();
        assert_eq!(fast.slide, 6);
        assert_eq!(fast.click, Some(0));
        assert_eq!(slow.slide, 5);
        assert_eq!(slow.click, Some(1));
        assert_eq!(fast_show.goto_sequence.len(), 0);
        assert_eq!(slow_show.goto_sequence.len(), 4);
    }

    #[test]
    fn media_status_does_not_turn_unknown_into_zero() {
        let known = ppt::Media {
            id: 4,
            name: "clip".into(),
            video: true,
            state: 0,
            state_known: true,
            pos: 3,
            pos_known: true,
            dur: 10,
            dur_known: true,
            muted: Some(true),
            rect: [0.0, 0.0, 1.0, 1.0]
        };
        let unknown = ppt::Media {
            id: 5,
            name: "sound".into(),
            video: false,
            state: 3,
            state_known: false,
            pos: 0,
            pos_known: false,
            dur: 0,
            dur_known: false,
            muted: None,
            rect: [0.0, 0.0, 0.0, 0.0]
        };
        let mapped = AgentShow::media_protocol_list(&[known, unknown]);
        assert_eq!(mapped[0].state, Some(crate::fleet::protocol::MediaPlaybackState::Playing));
        assert_eq!(mapped[0].position, Some(3));
        assert_eq!(mapped[0].duration, Some(10));
        assert_eq!(mapped[0].muted, Some(true));
        assert_eq!(mapped[1].state, None);
        assert_eq!(mapped[1].position, None);
        assert_eq!(mapped[1].duration, None);
        assert_eq!(mapped[1].muted, None);
    }

    #[test]
    fn transition_while_starting_is_deferred_and_close_clears_it() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.desired_goto = Some(GotoRequest { operation_id: 7, show_id: 10, slide: 4, click: None, absolute: false });
        show.poll_goto();
        assert!(show.desired_goto.is_some(), "Preparing не вызывает COM");
        show.close(2, 10);
        assert_eq!(show.desired_goto, None);
        assert_eq!(show.goto_in_flight, None);
    }

    #[test]
    fn release_of_a_while_b_is_current_is_delivered_separately() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("b.pptx", 'b')));
        show.finishing = Some(current(1, 10, file("a.pptx", 'a')));
        show.release_finishing();
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].show_id, 10);
        assert_eq!(released[0].operation_id, 1);
        assert_eq!(released[0].phase, PresentationPhase::Idle);
        assert!(released[0].file.as_ref().is_some_and(|file| file.name == "a.pptx"));
        assert_eq!(show.current.as_ref().unwrap().show_id, 20, "B остаётся текущей");
        assert!(show.take_released().is_empty(), "событие забирается один раз");
    }

    #[test]
    fn cancelled_queued_b_is_confirmed_while_a_is_still_current() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        let identity = show.player_identity_parts(
            2,
            20,
            2,
            MaterialKind::PowerPoint,
            DisplayMode::Native,
            &file("b.pptx", 'b'),
        );
        show.queued_open = Some(QueuedOpen {
            identity,
            com_gen: 2,
            operation_id: 2,
            show_id: 20,
            kind: MaterialKind::PowerPoint,
            display_mode: DisplayMode::Native,
            file: file("b.pptx", 'b'),
            resolve: dummy_resolve(),
            pinned: false,
            raster: None,
        });
        show.close(300, 20);
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].show_id, 20);
        assert_eq!(released[0].operation_id, 300);
        assert_eq!(released[0].phase, PresentationPhase::Idle);
        assert!(show.queued_open.is_none());
        assert_eq!(show.current.as_ref().unwrap().show_id, 10, "A не закрыта отменой B");
    }

    #[test]
    fn rejected_open_b_gets_failed_status_without_replacing_current_a() {
        let mut show = empty_show();
        show.current = Some(current(1, 10, file("a.pptx", 'a')));
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.reject_new(500, 20, file("b.pptx", 'b'), "open rejected".into());
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].show_id, 20);
        assert_eq!(released[0].phase, PresentationPhase::Failed);
        assert!(released[0].error.as_deref().is_some_and(|error| error.contains("rejected")));
        assert_eq!(show.status.show_id, 10, "фактическое состояние A не подменено");
        assert_eq!(show.current.as_ref().unwrap().show_id, 10);
    }

    #[test]
    fn close_of_absent_old_show_confirms_absence_without_closing_current_b() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("b.pptx", 'b')));
        show.status.operation_id = 2;
        show.status.show_id = 20;
        show.status.phase = PresentationPhase::Shown;
        show.close(901, 10);
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].show_id, 10);
        assert_eq!(released[0].operation_id, 901);
        assert_eq!(released[0].phase, PresentationPhase::Idle);
        assert!(released[0].file.is_none(), "Idle без FileMeta допустим для известного show_id");
        assert_eq!(show.current.as_ref().unwrap().show_id, 20, "B не закрыта");
        assert_eq!(show.status.show_id, 20, "текущий статус B не перезаписан");
        assert_eq!(show.status.phase, PresentationPhase::Shown);
    }

    #[test]
    fn repeated_close_after_finished_show_returns_idle_without_resources() {
        let mut show = empty_show();
        show.close(700, 10);
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        assert_eq!(show.status.show_id, 10);
        assert_eq!(show.status.operation_id, 700);
        assert!(show.take_released().is_empty());
        assert!(show.current.is_none() && show.finishing.is_none());
    }

    #[test]
    fn common_open_dispatches_supported_formats_once_and_rejects_unimplemented_formats() {
        let (events, _rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        agent.stop();
        let mut show = empty_show();
        show.open(1, 10, file("deck.pptx", 'a'), &agent);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::PowerPoint);
        let generation = show.com_seq;
        show.open(2, 10, file("deck.pptx", 'a'), &agent);
        assert_eq!(show.com_seq, generation, "повторный Open не создаёт runtime");
        assert_eq!(show.status.phase, PresentationPhase::Preparing, "отправка не является Shown");
        show.open(3, 11, file("document.pdf", 'b'), &agent);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::Pdf);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
        let generation = show.com_seq;
        show.open(4, 11, file("document.pdf", 'b'), &agent);
        assert_eq!(show.com_seq, generation, "повторный PDF Open не создаёт второй runtime");

        show.open(5, 12, file("image.png", 'c'), &agent);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::Image);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
        let generation = show.com_seq;
        show.open(6, 12, file("image.png", 'c'), &agent);
        assert_eq!(show.com_seq, generation, "повторный Image Open не создаёт второй runtime");

        show.open(7, 13, file("clip.mp4", 'd'), &agent);
        assert_eq!(show.current.as_ref().unwrap().kind, MaterialKind::Video);
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
        let generation = show.com_seq;
        show.open(8, 13, file("clip.mp4", 'd'), &agent);
        assert_eq!(show.com_seq, generation, "повторный Video Open не создаёт второй runtime");

        let mut rejected = empty_show();
        for name in ["sound.mp3", "unknown.exe"] {
            rejected.open(3, 20, file(name, 'b'), &agent);
            assert_eq!(rejected.status.phase, PresentationPhase::Failed, "{name}");
            assert!(rejected.status.error.is_some(), "{name}");
            assert!(rejected.current.is_none() && rejected.finishing.is_none() && rejected.queued_open.is_none());
            assert_eq!(rejected.com_seq, 0, "{name}: runtime не создан");
        }
    }


    #[test]
    fn same_material_with_new_show_id_cannot_rebind_live_player() {
        let mut current = current(1, 10, file("a.pptx", 'a'));
        current.display_mode = DisplayMode::Pse;
        let material = file("a.pptx", 'a');
        assert_eq!(
            open_decision_mode(
                Some(&current),
                None,
                None,
                2,
                20,
                DisplayMode::Pse,
                &material,
                false,
            ),
            OpenDecision::Conflict
        );
        let mut show = empty_show();
        show.current = Some(current);
        let generation = show.current.as_ref().unwrap().com_gen;
        show.ack_existing(2, 10, material, DisplayMode::Pse);
        assert_eq!(show.current.as_ref().unwrap().show_id, 10);
        assert_eq!(show.current.as_ref().unwrap().com_gen, generation);
        assert_eq!(show.current.as_ref().unwrap().operation_id, 2);
    }

    #[test]
    fn finishing_pse_timeout_does_not_fail_current_image() {
        let mut show = empty_show();
        let mut old = current(1, 10, file("a.pptx", 'a'));
        old.display_mode = DisplayMode::Pse;
        old.close_requested_at = Some(Instant::now() - Duration::from_secs(11));
        show.finishing = Some(old);
        show.current = Some(current(2, 20, file("photo.jpg", 'b')));
        show.status.show_id = 20;
        show.status.phase = PresentationPhase::Shown;
        show.status.error = None;
        show.poll_pse();
        assert_eq!(show.status.show_id, 20);
        assert_eq!(show.status.phase, PresentationPhase::Shown);
        assert!(show.status.error.is_none());
        assert!(show.finishing.as_ref().unwrap().failure.is_some());
    }

    #[test]
    fn finishing_pse_enqueue_failure_does_not_mutate_current_image() {
        let mut show = empty_show();
        let mut old = current(1, 10, file("a.pptx", 'a'));
        old.display_mode = DisplayMode::Pse;
        old.open_started = true;
        old.close_operation = 7;
        show.finishing = Some(old);
        show.current = Some(current(2, 20, file("photo.jpg", 'b')));
        show.status.operation_id = 2;
        show.status.show_id = 20;
        show.status.file = Some(file("photo.jpg", 'b'));
        show.status.phase = PresentationPhase::Shown;
        show.status.display_mode = DisplayMode::Raster;
        show.status.current_slide = Some(1);
        let before = show.status.clone();
        show.close_finishing();
        assert_eq!(show.status.operation_id, before.operation_id);
        assert_eq!(show.status.show_id, before.show_id);
        assert_eq!(show.status.file, before.file);
        assert_eq!(show.status.phase, before.phase);
        assert_eq!(show.status.error, before.error);
        assert_eq!(show.status.display_mode, before.display_mode);
        assert_eq!(show.status.current_slide, before.current_slide);
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(20));
        assert!(show.finishing.as_ref().unwrap().failure.is_some());
        assert!(show.finishing.as_ref().unwrap().open_started);
    }

    #[test]
    fn repeated_pse_close_preserves_first_deadline_and_retries_enqueue() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.display_mode = DisplayMode::Pse;
        presentation.open_started = true;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.begin_close(2, 10);
        let deadline = show.current.as_ref().unwrap().close_requested_at;
        assert!(deadline.is_some());
        assert!(!show.current.as_ref().unwrap().close_posted);
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        show.begin_close(3, 10);
        assert_eq!(show.current.as_ref().unwrap().close_requested_at, deadline);
        assert_eq!(show.current.as_ref().unwrap().close_operation, 3);
        assert!(!show.current.as_ref().unwrap().close_posted);
        assert!(show.current.is_some());
    }

    #[test]
    fn force_reset_absent_show_does_not_touch_current_material() {
        let mut show = empty_show();
        show.current = Some(current(2, 20, file("photo.jpg", 'b')));
        show.status.show_id = 20;
        show.status.phase = PresentationPhase::Shown;
        show.force_reset(90, 10);
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].operation_id, 90);
        assert_eq!(released[0].show_id, 10);
        assert_eq!(released[0].phase, PresentationPhase::Failed);
        assert!(released[0].error.as_deref().is_some_and(|error| error.contains("фон")));
        assert_eq!(show.current.as_ref().unwrap().show_id, 20);
        assert_eq!(show.status.phase, PresentationPhase::Shown);
    }

    #[test]
    fn reset_overflow_never_reports_idle_for_busy_native() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.open_started = true;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        for operation in 100..117 {
            show.force_reset(operation, 10);
        }
        let released = show.take_released();
        assert!(released.iter().all(|status| status.phase != PresentationPhase::Idle));
        assert!(show.current.is_some() || show.finishing.is_some());
        assert!(show.force_resets.len() <= 16);
    }

    #[test]
    fn one_hundred_repeated_resets_share_original_deadline_and_waiter() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.open_started = true;
        show.current = Some(presentation);
        show.force_reset(100, 10);
        let deadline = show.force_resets[0].deadline;
        for _ in 0..100 {
            show.force_reset(100, 10);
        }
        assert_eq!(show.force_resets.len(), 1);
        assert_eq!(show.force_resets[0].deadline, deadline);
        assert!(show.take_released().is_empty());
    }

    #[test]
    fn reset_without_closed_or_visibility_evidence_is_not_confirmed() {
        let mut show = empty_show();
        show.observe_command_session(3, 1);
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.display_mode = DisplayMode::Pse;
        presentation.open_started = true;
        show.current = Some(presentation);
        show.force_reset(100, 10);
        assert!(show.current.is_some());
        assert!(show.take_released().is_empty());
        show.force_resets[0].deadline = Instant::now() - Duration::from_millis(1);
        show.complete_force_resets();
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].phase, PresentationPhase::Failed);
        assert_eq!(released[0].session_id, 3);
        assert!(show.current.is_some(), "Failed не освобождает PSE resource");

        let mut painted = empty_show();
        painted.observe_command_session(3, 1);
        painted.stage_visible = true;
        let mut native = native_stage::NativeStage::new();
        native.test_mark_painted_without_window();
        assert!(native.is_painted());
        assert!(!native.has_visibility_evidence());
        painted.force_resets.push(ForceResetWait {
            session_id: 3,
            session_epoch: 1,
            show_id: 10,
            generation: Some(4),
            operation_ids: vec![100, 101],
            deadline: Instant::now() - Duration::from_millis(1),
        });
        painted.complete_force_resets();
        let released = painted.take_released();
        assert_eq!(released.len(), 2);
        assert!(released.iter().all(|status| {
            status.phase == PresentationPhase::Failed && status.session_id == 3
        }));
    }

    #[test]
    fn full_reset_scope_queue_rejects_without_evicting_busy_resources() {
        let mut show = empty_show();
        show.observe_command_session(3, 1);
        show.force_resets = (0..MAX_FORCE_RESET_SCOPES)
            .map(|index| ForceResetWait {
                session_id: 3,
                session_epoch: 1,
                show_id: 1_000 + index as u64,
                generation: Some(index as u64 + 1),
                operation_ids: vec![index as u64 + 1],
                deadline: Instant::now() + Duration::from_secs(5),
            })
            .collect();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.open_started = true;
        show.current = Some(presentation);
        show.force_reset(999, 10);
        let released = show.take_released();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].phase, PresentationPhase::Failed);
        assert_eq!(released[0].operation_id, 999);
        assert_eq!(show.force_resets.len(), MAX_FORCE_RESET_SCOPES);
        assert!(show.current.as_ref().is_some_and(|current| !current.closing));
    }

    #[test]
    fn pre_reset_open_is_ignored_by_operation_boundary() {
        assert!(operation_precedes_force_reset(99, 100));
        assert!(!operation_precedes_force_reset(100, 100));
        assert!(!operation_precedes_force_reset(101, 100));
        assert!(!operation_precedes_force_reset(0, 100), "Close operation=0 сохраняет identity через show_id");
    }


    fn delayed_pse_show() -> (
        AgentShow,
        std::sync::mpsc::Sender<()>,
        std::sync::mpsc::Receiver<()>,
    ) {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let release_rx = std::sync::Arc::new(std::sync::Mutex::new(release_rx));
        let analyzer = std::sync::Arc::new(move |_: &std::path::Path, _: &str| {
            let _ = entered_tx.send(());
            let release = release_rx.lock().unwrap_or_else(|error| error.into_inner());
            let _ = release.recv();
            Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()))
        });
        let bridge = crate::ui::agent::pse::PseBridge::new_with_analyzer(77, analyzer);
        (
            AgentShow::new_with_pse(0, None, bridge),
            release_tx,
            entered_rx,
        )
    }

    fn start_delayed_pse(show: &mut AgentShow) {
        let mut presentation = current(1, 10, file("slow.pptx", 'a'));
        presentation.display_mode = DisplayMode::Pse;
        presentation.path = Some(PathBuf::from("slow.pptx"));
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Starting;
        show.start_pse(10);
        assert!(!show.current.as_ref().unwrap().open_started);
        assert_eq!(show.pse.diagnostics().0, 0);
    }

    #[test]
    fn reset_during_delayed_pse_analysis_is_accepted_without_waiting() {
        let (mut show, release, entered) = delayed_pse_show();
        start_delayed_pse(&mut show);
        entered.recv_timeout(Duration::from_secs(1)).unwrap();
        let started = Instant::now();
        show.force_reset(100, 10);
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_millis(250), "Reset ждал PSE analysis: {elapsed:?}");
        assert!(show.current.is_none());
        assert_eq!(show.pse.diagnostics().0, 0);
        release.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        show.poll_pse();
        assert!(show.current.is_none());
        eprintln!("F2 PASS reset_elapsed_us={}", elapsed.as_micros());
    }

    #[test]
    fn image_can_start_during_delayed_pse_analysis_and_late_result_is_stale() {
        let (mut show, release, entered) = delayed_pse_show();
        start_delayed_pse(&mut show);
        entered.recv_timeout(Duration::from_secs(1)).unwrap();
        show.force_reset(100, 10);
        test_open(&mut show, 2, 20, file("photo.jpg", 'b'));
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(20));
        assert_eq!(show.current.as_ref().map(|current| current.kind), Some(MaterialKind::Image));
        release.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        show.poll_pse();
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(20));
        assert_eq!(show.status.show_id, 20);
        assert_ne!(show.status.phase, PresentationPhase::Failed);
        assert_eq!(show.pse.diagnostics().0, 0);
        eprintln!("F3 PASS current=image show=20 stale_pse_lease=0");
    }


    #[test]
    fn continuous_release_producer_has_bounded_pending_memory() {
        let mut releases = Vec::new();
        for operation_id in 1..=10_000u64 {
            let mut status = PresentationStatus::idle();
            status.operation_id = operation_id;
            status.show_id = 20;
            push_bounded_release(&mut releases, status);
            assert!(releases.len() <= MAX_RELEASE_BACKLOG);
        }
        assert!(releases.iter().any(|status| status.operation_id == 10_000));
        assert!(releases.iter().any(|status| {
            status.phase == PresentationPhase::Failed
                && !status.confirmed
                && status.error.as_deref().is_some_and(|error| error.starts_with("release backlog unconfirmed"))
        }));
        eprintln!("F12 PASS release_backlog={} capacity={}", releases.len(), MAX_RELEASE_BACKLOG);
    }


    fn saturate_ppt_observations(show: &AgentShow, gen: u64) {
        for seq in 0..AGENT_SHOW_EVENT_QUEUE {
            show.host.test_emit(
                gen,
                ppt::PptEvent::Telemetry {
                    seq: seq as u64,
                    slide: 1,
                    total: 3,
                    click_index: Some(0),
                    click_count: Some(2),
                },
            );
        }
    }

    #[test]
    fn saturated_observations_preserve_closed_and_allow_image_then_pptx() {
        let mut show = empty_show();
        let mut native = current(1, 10, file("a.pptx", 'a'));
        native.open_started = true;
        native.com_gen = 10;
        show.current = Some(native);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Closing;
        saturate_ppt_observations(&show, 10);
        show.host.test_emit(10, ppt::PptEvent::Closed);
        show.poll_event_delivery();
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);

        test_open(&mut show, 2, 20, file("photo.jpg", 'b'));
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(20));
        show.close(3, 20);
        assert!(show.current.is_none());
        test_open(&mut show, 4, 30, file("next.pptx", 'c'));
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(30));
        assert_eq!(show.status.phase, PresentationPhase::Preparing);
    }

    #[test]
    fn saturated_observations_preserve_close_failed_and_later_release() {
        let mut show = empty_show();
        let mut native = current(1, 10, file("a.pptx", 'a'));
        native.open_started = true;
        native.closing = true;
        native.com_gen = 10;
        show.current = Some(native);
        show.status.operation_id = 2;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Closing;
        saturate_ppt_observations(&show, 10);
        show.host.test_emit(10, ppt::PptEvent::CloseFailed("busy".into()));
        show.poll_event_delivery();
        assert!(show.current.is_some());
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        assert!(show.status.error.as_deref().is_some_and(|error| error.contains("busy")));

        show.host.test_emit(10, ppt::PptEvent::Closed);
        show.poll_event_delivery();
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
        test_open(&mut show, 3, 20, file("next.pptx", 'b'));
        assert_eq!(show.current.as_ref().map(|current| current.show_id), Some(20));
    }

    #[test]
    fn saturated_observations_preserve_operation_completions() {
        let mut show = empty_show();
        let mut native = current(1, 10, file("a.pptx", 'a'));
        native.com_gen = 10;
        native.phase = PptPhase::Shown;
        show.current = Some(native);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.status.total_slides = Some(3);
        show.goto_in_flight = Some(GotoFlight {
            request: GotoRequest {
                operation_id: 501,
                show_id: 10,
                slide: 2,
                click: None,
                absolute: false,
            },
            request_id: 51,
            com_gen: 10,
            started_click: Some(0),
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.native_action_inflight.push_back(AgentNativeActionFlight {
            request_id: 52,
            operation_id: 502,
            show_id: 10,
            deadline: Instant::now() + NATIVE_ACTION_CONFIRM_TIMEOUT,
            trigger: None,
        });
        saturate_ppt_observations(&show, 10);
        show.host.test_emit(10, ppt::PptEvent::GotoCompleted {
            request_id: 51,
            result: Err("injected goto failure".into()),
        });
        show.host.test_emit(10, ppt::PptEvent::NativeActionCompleted {
            request_id: 52,
            action: ppt::NavAction::Next,
            executed: false,
            result: Err("injected native failure".into()),
        });
        show.poll_event_delivery();
        assert!(show.goto_in_flight.is_none());
        assert!(show.native_action_inflight.is_empty());
        assert_eq!(show.status.operation_id, 502);
        assert!(show.status.error.as_deref().is_some_and(|error| error.contains("injected native failure")));
    }

    #[test]
    fn saturated_observations_do_not_apply_stale_closed_to_new_generation() {
        let mut show = empty_show();
        let mut native = current(2, 20, file("new.pptx", 'b'));
        native.com_gen = 20;
        native.phase = PptPhase::Shown;
        show.current = Some(native);
        show.status.show_id = 20;
        show.status.phase = PresentationPhase::Shown;
        saturate_ppt_observations(&show, 10);
        show.host.test_emit(10, ppt::PptEvent::Closed);
        show.poll_event_delivery();
        assert_eq!(show.current.as_ref().map(|current| current.com_gen), Some(20));
        assert_eq!(show.status.phase, PresentationPhase::Shown);
        assert_eq!(show.status.show_id, 20);
    }

    #[test]
    fn completion_queue_overflow_fails_pending_operation_without_replay() {
        let mut show = empty_show();
        let mut native = current(1, 10, file("a.pptx", 'a'));
        native.com_gen = 10;
        native.phase = PptPhase::Shown;
        show.current = Some(native);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.goto_in_flight = Some(GotoFlight {
            request: GotoRequest {
                operation_id: 501,
                show_id: 10,
                slide: 2,
                click: None,
                absolute: false,
            },
            request_id: 51,
            com_gen: 10,
            started_click: Some(0),
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        for request_id in 1..=AGENT_SHOW_COMPLETION_QUEUE as u64 {
            show.host.test_emit(10, ppt::PptEvent::ActivateCompleted {
                request_id,
                result: Ok(()),
            });
        }
        show.host.test_emit(10, ppt::PptEvent::GotoCompleted {
            request_id: 51,
            result: Ok(()),
        });
        show.poll_event_delivery();
        assert!(show.goto_in_flight.is_none());
        assert_eq!(show.status.operation_id, 501);
        assert!(show.status.error.as_deref().is_some_and(|error| error.contains("completions")));
        assert_eq!(show.current.as_ref().map(|current| current.com_gen), Some(10));
    }

    #[test]
    fn terminal_mailbox_overflow_is_unconfirmed_not_false_idle() {
        let mut show = empty_show();
        let mut native = current(1, 10, file("a.pptx", 'a'));
        native.open_started = true;
        native.com_gen = 10;
        show.current = Some(native);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Closing;
        for stale in 1..=AGENT_SHOW_TERMINAL_GENERATIONS as u64 {
            show.host.test_emit(stale, ppt::PptEvent::CloseFailed("stale".into()));
        }
        show.host.test_emit(10, ppt::PptEvent::Closed);
        show.poll_event_delivery();
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        assert!(show.current.is_some() || show.finishing.is_some());
        assert!(show.status.error.as_deref().is_some_and(|error| error.contains("reserved mailbox")));
    }


    #[test]
    fn queued_position_is_applied_before_matching_goto_completion() {
        let mut show = empty_show();
        let mut native = current(1, 10, file("a.pptx", 'a'));
        native.com_gen = 10;
        native.phase = PptPhase::Shown;
        show.current = Some(native);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.status.total_slides = Some(3);
        show.goto_in_flight = Some(GotoFlight {
            request: GotoRequest {
                operation_id: 501,
                show_id: 10,
                slide: 2,
                click: None,
                absolute: true,
            },
            request_id: 51,
            com_gen: 10,
            started_click: Some(0),
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.host.test_emit(10, ppt::PptEvent::Pos(2, 3));
        show.host.test_emit(10, ppt::PptEvent::GotoCompleted {
            request_id: 51,
            result: Ok(()),
        });
        show.poll_event_delivery();
        assert_eq!(show.status.current_slide, Some(2));
        assert_eq!(show.status.operation_id, 501);
        assert_eq!(show.status.error, None);
        assert!(show.goto_in_flight.is_none());
    }

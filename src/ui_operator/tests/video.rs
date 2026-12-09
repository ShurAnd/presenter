use super::*;

    #[test]
    fn video_group_view_uses_video_pult_and_rejects_slide_navigation() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.kind, Some(crate::material::MaterialKind::Video));
        assert_eq!(group.target, 0);
        assert_eq!(group.total, None);
        let counts = group.video.unwrap();
        assert_eq!((counts.total, counts.online, counts.ready), (2, 2, 2));
        assert!(video_can_start(&group));
        assert!(!video_can_pause(&group));
        assert!(!video_can_resume(&group));
        assert!(video_can_stop(&group));
        assert!(video_can_restart(&group));
        assert!(!group.kind.unwrap().supports_navigation());
        assert!(
            app.show_service
                .go_to(1, Instant::now(), &mut || 1)
                .is_err(),
            "видео не получает GoToSlide"
        );
    }

    #[test]
    fn video_group_does_not_change_existing_slide_operator_model() {
        let mut app = app();
        let video_handles = start_video_group(&mut app, &["agent-a"]);
        for (agent, show) in &video_handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        assert!(app.operator_group_view().unwrap().video.is_some());
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.kind, Some(crate::material::MaterialKind::PowerPoint));
        assert!(group.video.is_none());
        assert_eq!(group.target, 1);
        assert!(group.total.is_some());
        assert!(group.kind.unwrap().supports_navigation());
    }

    #[test]
    fn video_partial_readiness_and_mixed_playback_control_availability() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        let (a, a_show) = &handles[0];
        let (b, b_show) = &handles[1];
        send_video_status(&mut app, a, *a_show, 1, VideoPhase::Ready, Some(false));
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().ready, 1);
        assert_eq!(group.video.unwrap().preparing, 1);
        assert!(video_can_start(&group), "готовый участник доступен при частичной готовности");
        send_video_status(&mut app, b, *b_show, 1, VideoPhase::Preparing, None);
        send_video_status(&mut app, a, *a_show, 2, VideoPhase::Playing, Some(false));
        let group = app.operator_group_view().unwrap();
        assert!(video_can_pause(&group));
        assert!(!video_can_start(&group), "подготовка второго участника не маскируется");
        send_video_status(&mut app, b, *b_show, 2, VideoPhase::Paused, Some(false));
        let group = app.operator_group_view().unwrap();
        assert!(video_can_pause(&group));
        assert!(video_can_resume(&group));
        assert!(!group.closing);
    }

    #[test]
    fn video_mute_is_per_device_and_blocks_start_until_confirmed() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        let mut next = {
            let mut id = 9000;
            move || { id += 1; id }
        };
        app.show_service.transitional_mut().video_set_muted_all(true, &mut next).unwrap();
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().desired_muted, 2);
        assert!(!video_can_start(&group), "Start ждёт подтверждения mute");
        let (a, a_show) = &handles[0];
        let (b, b_show) = &handles[1];
        send_video_status(&mut app, a, *a_show, 2, VideoPhase::Ready, Some(true));
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().confirmed_muted, 1);
        assert!(
            video_can_start(&group),
            "подтверждённый mute ready-участника не блокирует запуск; второй ещё ждёт"
        );
        send_video_status(&mut app, b, *b_show, 2, VideoPhase::Ready, Some(true));
        let group = app.operator_group_view().unwrap();
        assert!(video_can_start(&group));
        app.show_service.transitional_mut().video_set_muted_agent("agent-b", false, &mut next).unwrap();
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().desired_muted, 1, "индивидуальный unmute не меняет agent-a");
        send_video_status(&mut app, b, *b_show, 3, VideoPhase::Ready, Some(false));
        app.show_service.on_offline("agent-b", 1);
        app.show_service.transitional_mut().video_set_muted_agent("agent-b", true, &mut next).unwrap();
        let group = app.operator_group_view().unwrap();
        let b_view = group.participants.iter().find(|p| p.agent_id == "agent-b").unwrap();
        assert!(!b_view.online);
        assert!(b_view.video_desired_muted, "offline сохраняет последнее желаемое mute");
        assert_eq!(group.video.unwrap().total, 2);
    }

    #[test]
    fn video_group_mute_and_unmute_are_absolute() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        let mut id = 9500;
        let mut next = || { id += 1; id };
        app.show_service.transitional_mut().video_set_muted_all(true, &mut next).unwrap();
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 2, VideoPhase::Ready, Some(true));
        }
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().desired_muted, 2);
        assert_eq!(group.video.unwrap().confirmed_muted, 2);
        app.show_service.transitional_mut().video_set_muted_all(false, &mut next).unwrap();
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 3, VideoPhase::Ready, Some(false));
        }
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().desired_muted, 0);
        assert_eq!(group.video.unwrap().confirmed_muted, 0);
        assert!(video_can_start(&group));
    }

    #[test]
    fn video_mute_error_is_visible_and_blocks_safe_start() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a"]);
        let (agent, show) = &handles[0];
        send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        let mut id = 9600;
        let mut next = || { id += 1; id };
        app.show_service.transitional_mut().video_set_muted_all(true, &mut next).unwrap();
        send_video_status_custom(
            &mut app,
            agent,
            *show,
            2,
            VideoPhase::Ready,
            None,
            Some("engine mute failed"),
            None,
        );
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().errors, 1);
        assert!(!video_can_start(&group));
        let participant = &group.participants[0];
        assert_eq!(
            participant.video.as_ref().unwrap().mute_error.as_deref(),
            Some("engine mute failed")
        );
    }

    #[test]
    fn standalone_video_routes_locally_without_fleet() {
        assert_eq!(video_route(false, true, true), VideoRoute::LocalOperator);
        assert_eq!(video_route(false, true, false), VideoRoute::Fleet);
        assert_eq!(video_route(true, true, true), VideoRoute::Fleet);
        assert_eq!(video_route(true, false, false), VideoRoute::Fleet);
    }

    #[test]
    fn video_seek_is_available_in_supported_phases_and_clamped() {
        for phase in [
            VideoPhase::Ready,
            VideoPhase::Playing,
            VideoPhase::Paused,
            VideoPhase::Stopped,
            VideoPhase::Ended,
        ] {
            assert!(video_seek_phase_allowed(phase), "{phase:?}");
        }
        for phase in [
            VideoPhase::Preparing,
            VideoPhase::Closing,
            VideoPhase::Closed,
            VideoPhase::Failed,
        ] {
            assert!(!video_seek_phase_allowed(phase), "{phase:?}");
        }
        assert_eq!(video_seek_target(30.0, 60.0, 100.0), Some(90.0));
        assert_eq!(video_seek_target(5.0, -10.0, 100.0), Some(0.0));
        assert_eq!(video_seek_target(95.0, 10.0, 100.0), Some(100.0));
        assert_eq!(video_seek_target(f64::NAN, 1.0, 100.0), None);
        assert_eq!(video_seek_target(1.0, 1.0, 0.0), None);
        assert!(video_seek_reaches_end(80.0, 80.0));
        assert!(video_seek_reaches_end(100.0, 80.0));
        assert!(!video_seek_reaches_end(79.9, 80.0));
        assert!(!video_seek_reaches_end(0.0, 80.0));
        assert!(!video_seek_reaches_end(80.0, f64::NAN));
        assert!(video_seek_confirmed(
            90.0,
            20.0,
            91.0,
            Duration::from_millis(100),
            200.0
        ));
        assert!(!video_seek_confirmed(
            90.0,
            20.0,
            70.0,
            Duration::from_millis(100),
            200.0
        ));
        assert!(!video_seek_confirmed(
            90.0,
            20.0,
            20.0,
            Duration::from_millis(100),
            200.0
        ));
        assert!(
            !video_seek_confirmed(
                90.0,
                20.0,
                95.0,
                Duration::from_secs(4),
                200.0
            ),
            "допуск не расширяется со временем: естественное воспроизведение не подтверждает Seek"
        );
        assert!(video_seek_confirmed(
            90.0,
            20.0,
            90.8,
            Duration::from_secs(4),
            200.0
        ));
    }

    #[test]
    fn video_space_maps_ready_playing_paused_and_edges() {
        assert_eq!(video_space_control(VideoPhase::Preparing), Some(VideoControl::Start));
        assert_eq!(video_space_control(VideoPhase::Ready), Some(VideoControl::Start));
        assert_eq!(video_space_control(VideoPhase::Playing), Some(VideoControl::Pause));
        assert_eq!(video_space_control(VideoPhase::Paused), Some(VideoControl::Resume));
        assert_eq!(video_space_control(VideoPhase::Stopped), Some(VideoControl::Start));
        assert_eq!(video_space_control(VideoPhase::Ended), Some(VideoControl::Start));
        for phase in [VideoPhase::Closing, VideoPhase::Closed, VideoPhase::Failed] {
            assert_eq!(video_space_control(phase), None, "{phase:?}");
        }
    }

    #[test]
    fn group_video_seek_routes_absolute_position_only_with_capability() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Playing, Some(false));
        }
        let group = app.operator_group_view().unwrap();
        assert!(!video_can_seek(&group), "без capability Seek запрещён");
        for (agent, _) in &handles {
            app.show_service.update_video_seek_capability(agent, true);
        }
        let group = app.operator_group_view().unwrap();
        assert!(video_can_seek(&group));
        assert_eq!(video_seek_reference(&group), Some((2.0, 10.0)));
        let mut id = 4000;
        let mut next = || {
            id += 1;
            id
        };
        let plan = app
            .show_service
            .transitional_mut().video_control_all(VideoControl::Seek(7.5), &mut next)
            .expect("Seek формирует единую цель");
        assert_eq!(plan.video.len(), 2);
        assert!(plan
            .video
            .iter()
            .all(|command| command.control == VideoControl::Seek(7.5)));
        for (agent, _) in &handles {
            assert!(
                app.show_service
                    .active()
                    .and_then(|active| active.participants.get(agent))
                    .map(|participant| participant.video.last_operation)
                    .is_some_and(|operation| operation > 0),
                "Seek отправлен {agent}"
            );
        }
        app.operator.video_seek_pending = Some(VideoSeekPending {
            target: 7.5,
            from: 2.0,
            sha256: SHA.into(),
            since: Instant::now(),
        });
        let (agent, show) = handles.first().unwrap();
        let operation = app
            .show_service
            .active()
            .and_then(|active| active.participants.get(agent.as_str()))
            .map_or(0, |participant| participant.video.last_operation);
        send_video_seek_status(&mut app, agent, *show, 2, operation, 7.4);
        app.operator_video_seek_pending_tick(Instant::now());
        assert!(
            app.operator.video_seek_pending.is_some(),
            "позиция одного Agent не подтверждает групповой Seek"
        );
        app.operator_video_seek_pending_tick(
            Instant::now() + VIDEO_SEEK_CONFIRM_TIMEOUT + Duration::from_millis(1),
        );
        assert!(
            app.operator.video_seek_pending.is_none(),
            "timeout завершает неподтверждённое ожидание"
        );
        assert!(app.ui.status.contains("не подтверждена"));
    }

    #[test]
    fn operator_video_seek_without_fleet_server_reports_concrete_failure() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Playing, Some(false));
            app.show_service.update_video_seek_capability(agent, true);
        }
        assert!(!app.operator_video_seek_absolute(7.5, None));
        assert!(app.operator.video_seek_pending.is_none());
        assert!(
            app.ui.status.contains("не отправлена") || app.ui.status.contains("Fleet"),
            "диагностика должна называть причину: {}",
            app.ui.status
        );
    }

    #[test]
    fn video_seek_to_end_uses_stop_route_and_cancels_pending_seek() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a"]);
        let (agent, show) = &handles[0];
        send_video_status(&mut app, agent, *show, 1, VideoPhase::Playing, Some(false));
        app.show_service.update_video_seek_capability(agent, true);
        app.operator.video_seek_pending = Some(VideoSeekPending {
            target: 9.0,
            from: 2.0,
            sha256: SHA.into(),
            since: Instant::now(),
        });
        assert!(app.operator_video_seek_absolute(10.0, None));
        assert!(app.operator.video_seek_pending.is_none());
        assert!(
            app.show_service.video_seek_state().is_none(),
            "Stop отменяет ожидание прежнего Seek"
        );
    }

    #[test]
    fn presentation_arrows_route_group_video_to_seek_not_slide_navigation() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a"]);
        let (agent, show) = &handles[0];
        send_video_status(&mut app, agent, *show, 1, VideoPhase::Playing, Some(false));
        app.show_service.update_video_seek_capability(agent, true);
        app.presentation_next();
        assert!(
            app.ui.status.contains("Видео") || app.ui.status.contains("Fleet"),
            "стрелка должна идти в видеоперемотку, а не в слайдовую навигацию: {}",
            app.ui.status
        );
        assert!(
            !app.ui.status.contains("не поддерживает навигацию по слайдам"),
            "слайдовая ошибка для видео не создаётся: {}",
            app.ui.status
        );
    }

    #[test]
    fn video_hotkey_space_consumes_one_group_action() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        }
        let group = app.operator_group_view().unwrap();
        let last_ops = |app: &App| {
            app.show_service
                .active()
                .map(|active| {
                    active
                        .participants
                        .values()
                        .map(|p| p.video.last_operation)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        let before = last_ops(&app);
        let ctx = egui::Context::default();
        let mut raw = egui::RawInput::default();
        raw.events.push(key_event(egui::Key::Space, false));
        let mut after_first = Vec::new();
        let _ = ctx.run(raw, |ctx| {
            app.operator_handle_video_keys(ctx, &group);
            after_first = last_ops(&app);
            app.operator_handle_video_keys(ctx, &group);
        });
        let after_second = last_ops(&app);
        assert_ne!(before, after_first, "пробел запускает групповую команду");
        assert_eq!(after_first, after_second, "повторная обработка того же пробела запрещена");
    }

    #[test]
    fn video_stop_does_not_finish_group_and_close_uses_existing_contract() {
        let mut app = app();
        let handles = start_video_group(&mut app, &["agent-a"]);
        let (agent, show) = &handles[0];
        send_video_status(&mut app, agent, *show, 1, VideoPhase::Ready, Some(false));
        app.fleet_video_control(VideoControl::Stop, None).unwrap();
        assert!(app.show_service.active().is_some(), "Stop не завершает мероприятие");
        assert!(!app.show_service.active().unwrap().closing);
        assert!(app.fleet_close_presentations());
        assert!(app.show_service.active().unwrap().closing);
    }

    #[test]
    fn file_ready_is_not_displayed_as_video_ready() {
        use crate::fleet::sync::{FileStatus, MaterialAgentStatus, MaterialStatus, Snapshot};
        let mut app = app();
        app.session.items.push(Item {
            id: 77,
            name: "clip.mp4".into(),
            kind: "ВИДЕО".into(),
            src: std::path::PathBuf::from("clip.mp4"),
            pdf: None,
            pages: 1,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.show_service.set_target_selected("agent-a", true);
        let mut record = fleet::registry::AgentRecord::new("agent-a", "Agent A");
        record.state = AgentConnectionState::Online;
        record.capabilities.remote_show = true;
        record.capabilities.video = true;
        record.capabilities.video_show = true;
        record.capabilities.file_transfer = true;
        app.test_registry_mut().upsert(record);
        let mut snapshot = Snapshot::default();
        let mut agents = HashMap::new();
        agents.insert("agent-a".into(), MaterialAgentStatus { ready: true, ..Default::default() });
        snapshot.materials.insert(
            "i:77".into(),
            MaterialStatus { file: Some(video_meta()), agents },
        );
        snapshot.files.insert(
            "i:77".into(),
            FileStatus { ready: 1, total: 1, ..FileStatus::default() },
        );
        let readiness = app
            .operator_material_readiness_with_snapshot(77, Some(&snapshot))
            .unwrap();
        assert_eq!(readiness.kind, Some(crate::material::MaterialKind::Video));
        assert_eq!(readiness.ready, 1);
        let handles = start_video_group(&mut app, &["agent-a"]);
        let _ = handles;
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.video.unwrap().ready, 0, "FileReady не является VideoReady");
        assert_eq!(
            video_agent_readiness(false, None, true, true, None, false).0,
            "Agent не поддерживает удалённое видео",
            "несовместимый Agent отображается явно"
        );
        assert_eq!(
            video_agent_readiness(true, None, true, true, None, false).0,
            "файл передан; проигрыватель будет подготовлен при запуске"
        );
        assert_eq!(
            video_phase_label(VideoPhase::Ready),
            "Готово к запуску"
        );
        for (state, label) in [
            (VideoPhase::Preparing, "Подготовка"),
            (VideoPhase::Playing, "Воспроизведение"),
            (VideoPhase::Paused, "Пауза"),
            (VideoPhase::Stopped, "Остановлено"),
            (VideoPhase::Ended, "Видео завершено"),
            (VideoPhase::Closing, "Закрытие"),
            (VideoPhase::Closed, "Закрыто"),
            (VideoPhase::Failed, "Ошибка"),
        ] {
            assert_eq!(video_phase_label(state), label);
        }
    }

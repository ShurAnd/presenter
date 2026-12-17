use super::*;

    #[test]
    fn operator_geometry_restores_monitor_and_falls_back_when_missing() {
        let monitors = [
            [0.0, 0.0, 1920.0, 1040.0],
            [-1920.0, -200.0, 1920.0, 1080.0],
        ];
        let (pos, size) = operator_window_geometry(Some([-1800.0, -100.0, 1400.0, 800.0]), &monitors);
        assert_eq!(pos, egui::pos2(-1800.0, -100.0));
        assert_eq!(size, egui::vec2(1400.0, 800.0));
        let (fallback, size) = operator_window_geometry(
            Some([5000.0, 5000.0, 1200.0, 700.0]),
            &monitors,
        );
        assert!(fallback.x >= 0.0 && fallback.x < 1920.0);
        assert!(fallback.y >= 0.0 && fallback.y < 1040.0);
        assert!(size.x <= 1920.0 && size.y <= 1040.0);
    }

    #[test]
    fn operator_geometry_clamps_offscreen_size_and_invalid_values() {
        let monitors = [[0.0, 0.0, 1280.0, 720.0]];
        let (pos, size) = operator_window_geometry(Some([-5000.0, -5000.0, 5000.0, 4000.0]), &monitors);
        assert!(pos.x >= 0.0 && pos.y >= 0.0);
        assert!(size.x <= 1280.0 && size.y <= 720.0);
        let (fallback, _) = operator_window_geometry(Some([f32::NAN, 0.0, 800.0, 600.0]), &monitors);
        assert!(fallback.x >= 0.0 && fallback.y >= 0.0);
        let (default, default_size) = operator_window_geometry(None, &monitors);
        assert!(default_size.x <= 1280.0 && default_size.y <= 720.0);
        assert!(default.x >= 0.0 && default.y >= 0.0);
    }

    #[test]
    fn operator_media_view_clears_on_slide_change() {
        use crate::fleet::protocol::{MediaObjectStatus, MediaPlaybackState};
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        let media = vec![
            MediaObjectStatus {
                shape_id: 5,
                name: "VideoA".into(),
                video: true,
                state: Some(MediaPlaybackState::Playing),
                position: Some(2),
                duration: Some(10),
                muted: None,
                rect: [0.0, 0.0, 0.2, 0.2]
            },
            MediaObjectStatus {
                shape_id: 6,
                name: "AudioB".into(),
                video: false,
                state: Some(MediaPlaybackState::NotStarted),
                position: Some(0),
                duration: Some(10),
                muted: None,
                rect: [0.2, 0.0, 0.4, 0.2]
            }
        ];
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = handles[0].1;
        status.phase = PresentationPhase::Shown;
        status.current_slide = Some(1);
        status.total_slides = Some(3);
        status.state_seq = 1;
        status.file = Some(meta(SHA));
        status.media = Some(media);
        app.show.transitional_mut().on_status("agent-a", &status, Instant::now());
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.media.as_ref().unwrap().len(), 2);
        assert_eq!(
            group.participants[0].media.as_ref().unwrap()[0].shape_id,
            5
        );

        status.current_slide = Some(2);
        status.state_seq = 2;
        status.media = None;
        app.show.transitional_mut().on_status("agent-a", &status, Instant::now());
        assert!(app.operator_group_view().unwrap().media.is_none());
    }

    #[test]
    fn operator_view_shows_step_only_for_native_animation() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        app.show
            .update_slide_animation_capability("agent-a", true);
        send_status_click(&mut app, "agent-a", handles[0].1, 1, 2, 0, 3, Instant::now());
        let mut id = 9100;
        app.show
            .next(Instant::now(), &mut || {
                id += 1;
                id
            })
            .unwrap();
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.target, 2);
        assert_eq!(group.target_click, Some(1));
        assert_eq!(group.click_count, Some(3));
        let participant = &group.participants[0];
        assert_eq!(participant.click_index, Some(0));
        assert_eq!(participant.click_count, Some(3));
    }

    #[test]
    fn navigation_goes_through_show_coordinator() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());

        app.show_next();
        assert_eq!(app.show.active().unwrap().target_slide, 2);
        app.show_prev();
        assert_eq!(app.show.active().unwrap().target_slide, 1);
        app.show_go_to(7);
        assert_eq!(app.show.active().unwrap().target_slide, 7);
        app.show_go_to_last();
        assert_eq!(app.show.active().unwrap().target_slide, 10);
        app.show_next();
        assert_eq!(
            app.show.active().unwrap().target_slide,
            10,
            "за последним слайдом цель не меняется"
        );
        app.show_go_to(0);
        assert_eq!(
            app.show.active().unwrap().target_slide,
            10,
            "нулевой номер отклоняется"
        );
    }

    #[test]
    fn embedded_workspace_does_not_duplicate_main_hotkeys() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        let ctx = app.ctx.clone();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1366.0, 768.0),
            )),
            events: vec![key_event(egui::Key::ArrowRight, false)],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let view = app.view();
            app.keys(ctx, &view);
            egui::CentralPanel::default().show(ctx, |ui| app.operator_workspace(ui, &view));
        });
        assert_eq!(
            app.show.active().unwrap().target_slide,
            2,
            "одно нажатие во встроенном операторе создаёт только один групповой переход"
        );
    }

    #[test]
    fn operator_key_nav_does_not_handle_left_right() {
        let right = [key_event(egui::Key::ArrowRight, false)];
        assert_eq!(
            operator_key_nav(&right, false, false, 1, Some(5)),
            None,
            "Left/Right обрабатываются общим presentation_arrows"
        );
        let ctrl_left = [egui::Event::Key {
            key: egui::Key::ArrowLeft,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers { ctrl: true, ..Default::default() }
        }];
        assert_eq!(
            operator_key_nav(&ctrl_left, false, false, 3, Some(5)),
            None,
            "Ctrl+стрелка не должна перелистывать слайд"
        );
    }

    #[test]
    fn hotkeys_home_end_and_bounds() {
        let left = [key_event(egui::Key::ArrowLeft, false)];
        let home = [key_event(egui::Key::Home, false)];
        let end = [key_event(egui::Key::End, false)];
        let right = [key_event(egui::Key::ArrowRight, false)];
        let repeated = [key_event(egui::Key::ArrowRight, true)];

        assert_eq!(
            operator_key_nav(&left, false, false, 1, Some(5)),
            None,
            "первый слайд — граница"
        );
        assert_eq!(
            operator_key_nav(&home, false, false, 3, Some(5)),
            Some(OperatorNav::First)
        );
        assert_eq!(
            operator_key_nav(&end, false, false, 3, Some(5)),
            Some(OperatorNav::Last)
        );
        assert_eq!(
            operator_key_nav(&end, false, false, 5, Some(5)),
            None,
            "последний слайд — граница"
        );
        assert_eq!(
            operator_key_nav(&right, false, false, 5, Some(5)),
            None,
            "вперёд за последним слайдом запрещено"
        );
        assert_eq!(
            operator_key_nav(&end, false, false, 5, None),
            None,
            "End без общего числа слайдов не выдумывает номер"
        );
        assert_eq!(
            operator_key_nav(&repeated, false, false, 1, Some(5)),
            None,
            "автоповтор не создаёт второе действие"
        );
    }

    #[test]
    fn hotkeys_are_suppressed_while_typing() {
        let right = [key_event(egui::Key::ArrowRight, false)];
        assert_eq!(operator_key_nav(&right, true, false, 1, Some(5)), None);
        assert_eq!(
            operator_key_nav(&right, false, true, 1, Some(5)),
            None,
            "закрывающаяся группа не принимает навигацию"
        );
    }

    #[test]
    fn timer_starts_on_first_shown_and_resets_for_new_group() {
        let t0 = Instant::now();
        let mut show = show_coordinator::ShowCoordinator::default();
        let seeds = vec![ParticipantSeed {
            agent_id: "agent-a".into(),
            session_id: 1,
            show_id: 11,
            slide_sync: true,
            chairman_control: false, raster_show: false, chairman_ack: false,
        }];
        let _ = show.start(1, meta(SHA), seeds);
        let mut timer = OperatorTimer::default();
        timer.tick(&crate::application::show::ShowSnapshot::from_coordinator(&show), t0);
        assert!(!timer.running(), "до подтверждения Shown таймер ждёт");

        let status = PresentationStatus {
            session_id: 1,
            operation_id: 0,
            show_id: 11,
            phase: PresentationPhase::Shown,
            file: Some(meta(SHA)),
            error: None,
            focus: PresentationFocus::NotApplicable,
            confirmed: true,
            current_slide: Some(1),
            total_slides: Some(10),
            click_index: None,
            click_count: None,
            media: None,
            state_seq: 1,
            display_mode: material::DisplayMode::Native,
            video: None,
            trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
        };
        show.on_status("agent-a", &status, t0);
        timer.tick(&crate::application::show::ShowSnapshot::from_coordinator(&show), t0 + Duration::from_secs(5));
        assert_eq!(timer.elapsed(t0 + Duration::from_secs(5)), Some(Duration::from_secs(5)));

        let seeds = vec![ParticipantSeed {
            agent_id: "agent-b".into(),
            session_id: 2,
            show_id: 22,
            slide_sync: true,
            chairman_control: false, raster_show: false, chairman_ack: false,
        }];
        let _ = show.start(2, meta(SHA), seeds);
        timer.tick(&crate::application::show::ShowSnapshot::from_coordinator(&show), t0 + Duration::from_secs(20));
        assert!(!timer.running(), "новая группа начинает отсчёт заново");
        assert_eq!(timer.elapsed(t0 + Duration::from_secs(20)), None);
    }

    #[test]
    fn offline_and_out_of_sync_participants_are_explicit() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a", "agent-b"]);
        shown(&mut app, &handles, 3, 10, Instant::now());

        let view = app.operator_group_view().unwrap();
        assert_eq!(view.target, 1);
        assert!(view
            .participants
            .iter()
            .all(|participant| participant.sync == SlideSyncState::OutOfSync));
        assert_eq!(view.synced, Some((0, 2)));

        app.show.revoke_sessions();
        let view = app.operator_group_view().unwrap();
        assert!(view
            .participants
            .iter()
            .all(|participant| participant.sync == SlideSyncState::Offline));
        assert_eq!(sync_color(SlideSyncState::Offline), GRAY);
        assert_eq!(sync_color(SlideSyncState::Unknown), GRAY);
        assert_ne!(
            sync_color(SlideSyncState::OutOfSync),
            GRAY,
            "рассинхронизация не должна сливаться с offline"
        );
    }

    #[test]
    fn focus_warning_does_not_break_slide_synchronization() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        let status = PresentationStatus {
            session_id: 1,
            operation_id: 0,
            show_id: handles[0].1,
            phase: PresentationPhase::Shown,
            file: Some(meta(SHA)),
            error: Some("Показ виден, но клавиатурный фокус не подтверждён".into()),
            focus: PresentationFocus::Unconfirmed,
            confirmed: true,
            current_slide: Some(1),
            total_slides: Some(10),
            click_index: None,
            click_count: None,
            media: None,
            state_seq: 1,
            display_mode: material::DisplayMode::Native,
            video: None,
            trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
        };
        app.show
            .transitional_mut().on_status("agent-a", &status, Instant::now());
        let view = app.operator_group_view().unwrap();
        let participant = &view.participants[0];
        assert_eq!(participant.sync, SlideSyncState::Synchronized);
        assert_eq!(participant.focus, PresentationFocus::Unconfirmed);
        assert_eq!(view.synced, Some((1, 1)));
        let lamps = participant_lamps(participant, Some(&view));
        assert!(lamps.iter().any(|(lamp, color, _)| *lamp == dashboard::Lamp::Focus && *color == warn_text_color()));
        assert!(lamps.iter().any(|(lamp, color, _)| *lamp == dashboard::Lamp::Sync && *color == ok_text_color()));
    }

    #[test]
    fn manual_sync_uses_existing_group_operation() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 3, 10, Instant::now());
        let agent = app
            .show
            .active()
            .unwrap()
            .participants
            .get("agent-a")
            .unwrap();
        assert_eq!(agent.current_position.and_then(crate::core::material::ShowPosition::index), Some(3));
        assert!(agent.pending.is_none());

        app.show_synchronize();
        let agent = app
            .show
            .active()
            .unwrap()
            .participants
            .get("agent-a")
            .unwrap();
        assert!(
            agent.pending.is_some(),
            "ручная синхронизация ставит существующий групповой переход"
        );
        assert_eq!(app.show.active().unwrap().target_slide, 1);
    }

    #[test]
    fn open_error_of_one_participant_is_shown() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        app.show.transitional_mut().on_open_error(
            "agent-a",
            1,
            handles[0].1,
            "PowerPoint недоступен".into(),
        );
        let view = app.operator_group_view().unwrap();
        let participant = &view.participants[0];
        assert_eq!(participant.phase, PresentationPhase::Failed);
        assert_eq!(participant.error.as_deref(), Some("PowerPoint недоступен"));
    }

    #[test]
    fn invalid_goto_is_rejected_without_changing_target() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 3, Instant::now());
        let group = app.operator_group_view().unwrap();
        app.operator.goto_buf = "99".into();
        app.operator_goto_from_buffer(&group);
        assert_eq!(app.show.active().unwrap().target_slide, 1);
        assert!(app.operator.goto_error.is_some());

        app.operator.goto_buf = "2".into();
        app.operator_goto_from_buffer(&group);
        assert_eq!(app.show.active().unwrap().target_slide, 2);
        assert!(app.operator.goto_error.is_none());
    }

    #[test]
    fn technical_sync_message_is_not_a_visible_error() {
        assert!(!status_is_critical("Синхронизация запрошена: 2 Agent"));
        assert!(!status_is_critical(""));
        assert!(status_is_critical("PowerPoint недоступен"));
        assert!(status_is_critical("Не удалось закрыть показ"));
    }

    #[test]
    fn unimplemented_audio_is_listed_but_never_ready_or_started() {
        let mut app = app();
        for (index, (name, kind)) in [
            ("sound.mp3", "АУДИО"),
        ]
        .into_iter()
        .enumerate()
        {
            let id = 500 + index as u64;
            app.session.items.push(Item {
                id,
                name: name.into(),
                kind: kind.into(),
                src: std::path::PathBuf::from(name),
                pdf: None,
                pages: 5,
                status: Status::Ready,
                slides: None,
                repeat: false,
                linked: Vec::new(),
            });
            app.ui.selected = Some(id);
            app.operator_tick(Instant::now());
            assert_eq!(app.ui.selected, Some(id));
            let readiness = app.operator_material_readiness(id).unwrap();
            assert_eq!(readiness.ready, 0);
            assert_eq!(readiness.total, 0, "локальный показ не доказывает удалённый runtime");
            app.fleet_start_presentation(id);
            assert!(app.show.active().is_none());
            assert!(app.ui.status.contains("пока не реализован"));
        }
    }

    #[test]
    fn pptx_analysis_warning_neither_switches_mode_nor_blocks_presentation_open() {
        let dir = crate::materials::pptx_analysis::fixtures::scratch("operator-analysis");
        let path = dir.join("animated.pptx");
        crate::materials::pptx_analysis::fixtures::write_pptx(
            &path,
            &[crate::materials::pptx_analysis::fixtures::TestSlide::new("ppt/slides/slide1.xml")],
        );
        let mut app = app();
        app.show
            .set_next_display_mode(show_coordinator::LOCAL_TARGET, material::DisplayMode::Raster);
        app.session.items.push(Item {
            id: 505,
            name: "animated.pptx".into(),
            kind: "PPTX".into(),
            src: path.clone(),
            pdf: None,
            pages: 1,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let analysis = crate::materials::pptx_analysis::PptxAnalysis {
            slide_count: 1,
            animation_slides: std::collections::BTreeSet::from([1]),
            ..crate::materials::pptx_analysis::PptxAnalysis::default()
        };
        app.pptx_analysis.set_ready(505, path, "a", analysis);
        let readiness = app.operator_material_readiness(505).unwrap();
        assert_eq!(
            (readiness.ready, readiness.total),
            (0, 0),
            "Controller больше не учитывается как демонстрационное устройство"
        );
        app.apply(Cmd::Open { id: 505 });
        assert_eq!(app.session.show.as_ref().map(|show| show.id), Some(505));
        assert_eq!(
            app.show.next_display_mode(show_coordinator::LOCAL_TARGET),
            material::DisplayMode::Raster,
            "предупреждение не переключает Raster в Native"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_is_ready_without_powerpoint_and_has_no_position_navigation() {
        let mut app = app();
        app.session.items.push(Item {
            id: 510,
            name: "photo.png".into(),
            kind: KIND_IMAGE.into(),
            src: std::path::PathBuf::from("photo.png"),
            pdf: None,
            pages: 1,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let readiness = app.operator_material_readiness(510).unwrap();
        assert_eq!(readiness.kind, Some(crate::core::material::MaterialKind::Image));
        assert_eq!(readiness.ready, 0);
        assert_eq!(readiness.total, 0);
        let mut next = 1;
        let plan = app.show.transitional_mut().start(
            600,
            crate::fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "photo.png".into() },
            vec![show_coordinator::ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 600,
                slide_sync: true,
            chairman_control: false, raster_show: false, chairman_ack: false,
            }],
        );
        assert!(plan.close.is_empty());
        assert!(app.show.next(Instant::now(), &mut || { next += 1; next }).is_err());
        assert_eq!(app.show.active().unwrap().target_slide, crate::core::material::ShowPosition::Single);
    }

    #[test]
    fn presentation_next_uses_native_action_without_precomputing_click_target() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a", "agent-b"]);
        for (agent, show) in &handles {
            send_status(
                &mut app,
                agent,
                *show,
                1,
                PresentationPhase::Shown,
                Some(1),
                Some(10),
                Instant::now(),
            );
            app.show.update_native_action_capability(agent, true);
        }
        let before = app.show.active().unwrap().target_slide;
        app.presentation_next();
        assert_eq!(
            app.show.active().unwrap().target_slide,
            before,
            "прямое действие не меняет цель до фактической телеметрии"
        );
        assert!(
            app.ui.status.contains("Native") || app.ui.status.contains("Fleet"),
            "ошибка отправки относится к прямому действию: {}",
            app.ui.status
        );
    }

    #[test]
    fn controller_shutdown_with_operator_open_is_idempotent() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        app.operator.open = true;
        let mut barrier = app.begin_shutdown_controller();
        assert!(app.shutdown_begun);
        assert!(app.operator.open, "закрытие Controller не трогает окно оператора");
        let mut again = app.begin_shutdown_controller();
        assert_eq!(again.poll(), ShutdownStatus::Completed);
        let deadline = Instant::now() + Duration::from_secs(2);
        while barrier.poll() != ShutdownStatus::Completed && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(barrier.poll(), ShutdownStatus::Completed);
    }

    #[test]
    fn dynamic_visibility_label_does_not_change_its_reserved_slot() {
        let ctx = egui::Context::default();
        let mut rects = Vec::new();
        for label in ["Скрыть", "Показать", "Открыть у оператора", "Восстановить"] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let mut rect = egui::Rect::NOTHING;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        rect = fixed_control(ui, label, GRAY, 132.0, true).rect;
                    });
                });
            });
            rects.push(rect);
        }
        assert!(rects.windows(2).all(|pair| pair[0] == pair[1]));
    }

    #[test]
    fn technical_navigation_message_is_not_shown_in_status_bar() {
        let mut app = app();
        app.ui.status =
            "окно оператора: ошибка · deck.pptx · операторский переход 5/Some(-2) не приблизился к цели; повтор подавлен"
                .into();
        assert!(app.compact_status_text().is_none());
        app.ui.status = "Синхронизация выполнена".into();
        assert_eq!(app.compact_status_text().as_deref(), Some("Синхронизация выполнена"));
    }

    #[test]
    fn standalone_pdf_screen_and_keyboard_arrows_share_navigation_route() {
        let mut app = app();
        app.cfg.operator_show_material = true;
        let id = app.session.next_id;
        app.session.next_id += 1;
        let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/3.0/pdf_10_slides.pdf");
        app.session.items.push(Item {
            id,
            name: "standalone.pdf".into(),
            kind: "PDF".into(),
            src: src.clone(),
            pdf: None,
            pages: 10,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let sha = crate::fleet::transfer::sha256_file_cancellable(
            &src,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        let size = std::fs::metadata(&src).unwrap().len();
        app.material_identity.seed(id, &src, &sha, size);
        app.fleet_start_presentation(id);
        assert!(app.operator_runtime.standalone);
        assert_eq!(app.operator_runtime.pdf.as_ref().map(|pdf| pdf.page), Some(1));
        app.presentation_next();
        assert_eq!(
            app.operator_runtime.pdf.as_ref().map(|pdf| pdf.page),
            Some(2),
            "экранная стрелка использует самостоятельный runtime"
        );
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut handled = false;
        let _ = ctx.run(input, |ctx| {
            handled = app.handle_presentation_arrows(ctx);
        });
        assert!(handled, "Left/Right маршрутизируются в самостоятельный показ");
        assert_eq!(
            app.operator_runtime.pdf.as_ref().map(|pdf| pdf.page),
            Some(3),
            "клавиатурная стрелка использует тот же маршрут"
        );
        app.operator_runtime_close_material("test");
        app.operator_runtime_tick(Instant::now());
    }

    #[test]
    fn navigation_counter_width_is_fixed_for_9_99_and_100() {
        let ctx = egui::Context::default();
        let mut arrow_rects = Vec::new();
        for (target, total) in [(9, 9), (99, 100), (100, 99)] {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            };
            let mut left = egui::Rect::NOTHING;
            let mut right = egui::Rect::NOTHING;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        left = fixed_control(ui, "◀", GRAY, 34.0, true).rect;
                        fixed_control_slot(ui, CONTROLLER_COUNTER_WIDTH, |ui| {
                            ui.label(format!("{target} / {total}"));
                        });
                        right = fixed_control(ui, "▶", GRAY, 34.0, true).rect;
                    });
                });
            });
            arrow_rects.push((left, right));
        }
        assert!(arrow_rects
            .windows(2)
            .all(|pair| pair[0] == pair[1]));
    }

    #[test]
    fn standalone_powerpoint_navigation_is_allowed_while_total_is_unknown() {
        assert!(operator_navigation_allowed(
            None,
            false,
            0,
            Some(crate::core::material::MaterialKind::PowerPoint)
        ));
        assert!(operator_navigation_allowed(
            None,
            false,
            0,
            Some(crate::core::material::MaterialKind::Pdf)
        ));
        assert!(!operator_navigation_allowed(
            None,
            false,
            0,
            Some(crate::core::material::MaterialKind::Video)
        ));
        assert!(operator_navigation_allowed(
            Some(crate::core::material::MaterialKind::Pdf),
            false,
            0,
            None
        ));
    }

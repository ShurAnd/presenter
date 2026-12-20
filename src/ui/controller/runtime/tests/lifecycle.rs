use super::*;

    #[test]
    fn operator_config_defaults_to_disabled_and_muted_audio() {
        let cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(!cfg.operator_show_material);
        assert!(cfg.operator_local_muted);
        assert!(!cfg.operator_auto_open);
        let old: Config = serde_json::from_str(r#"{"operator_auto_open":true}"#).unwrap();
        assert!(!old.operator_show_material, "старое окно оператора не включает материал");
        let ignored: Config =
            serde_json::from_str(r#"{"operator_show_material":true,"operator_local_muted":false}"#)
                .unwrap();
        assert!(
            !ignored.operator_show_material,
            "опция операторского материала не восстанавливается при новом запуске"
        );
        assert!(!ignored.operator_local_muted, "независимый звук сохраняется");
        let mut session = Config::default();
        session.operator_show_material = true;
        let json = serde_json::to_string(&session).unwrap();
        assert!(!json.contains("operator_show_material"));
    }

    #[test]
    fn operator_runtime_new_keeps_independent_audio_flag() {
        assert!(OperatorRuntime::new(true).local_muted);
        assert!(!OperatorRuntime::new(false).local_muted);
    }

    #[test]
    fn operator_button_distinguishes_hidden_closed_and_visible() {
        let mut runtime = OperatorRuntime::default();
        runtime.state = OperatorRuntimeState::Visible;
        assert_eq!(runtime.button_label(), "Скрыть");
        runtime.state = OperatorRuntimeState::Hidden;
        assert_eq!(runtime.button_label(), "Показать");
        runtime.state = OperatorRuntimeState::Idle;
        runtime.closed_by_user = true;
        assert_eq!(runtime.button_label(), "Открыть у оператора");
        runtime.state = OperatorRuntimeState::Failed;
        assert_eq!(runtime.button_label(), "Восстановить");
    }

    #[test]
    fn operator_runtime_ignores_stale_generations() {
        let mut runtime = OperatorRuntime::default();
        runtime.ppt = Some(ppt_flow(5, 0, Some(4)));
        runtime.ppt.as_mut().unwrap().gen = 100;
        assert!(runtime.owns_ppt(100));
        assert!(!runtime.owns_ppt(99));
        runtime.video = Some(OperatorVideo {
            gen: 200,
            player: video::mock_for_tests(),
            hwnd: None,
            phase: VideoPhase::Preparing,
            position: None,
            duration: None,
            desired_after_ready: None,
            pending_control: None,
            pending_effects: std::collections::VecDeque::new(),
            muted_desired: true,
            muted_confirmed: None,
        });
        assert!(runtime.owns_video(200));
        assert!(!runtime.owns_video(199));
        assert!(
            !runtime.owns_ppt(200) && !runtime.owns_video(100),
            "поколения разных форматов не смешиваются"
        );
    }

    #[test]
    fn ppt_com_busy_tracks_runtime_ownership_not_standalone_position() {
        let mut runtime = OperatorRuntime::default();
        assert!(!runtime.ppt_com_busy());
        let file = FileMeta {
            sha256: "a".repeat(64),
            size: 1,
            name: "deck.pptx".into(),
        };
        runtime.material = Some(OperatorMaterial {
            group_id: 7,
            standalone: false,
            kind: MaterialKind::PowerPoint,
            file: file.clone(),
            path: PathBuf::from("C:\\deck.pptx"),
            total_hint: Some(10),
        });
        runtime.standalone = false;
        assert!(runtime.ppt_com_busy(), "групповой PPTX владеет COM");
        runtime.material = None;
        runtime.pending_open = Some(PendingOpen {
            material: OperatorMaterial {
                group_id: 7,
                standalone: false,
                kind: MaterialKind::PowerPoint,
                file,
                path: PathBuf::from("C:\\deck.pptx"),
                total_hint: Some(10),
            },
            visible: true,
            foreground: false,
            generation: None,
            requested_at: Instant::now(),
        });
        assert!(runtime.ppt_com_busy(), "Preparing PPTX защищает COM");
        runtime.pending_open = None;
        runtime.closing = Some(OperatorClosing {
            generation: 1,
            group_id: 7,
            material_sha256: "a".repeat(64),
            kind: MaterialKind::PowerPoint,
            started: Instant::now(),
            deadline: Instant::now(),
            done: None,
            wait_ppt: true,
            reason: "close".into(),
            path: Some(PathBuf::from("C:\\deck.pptx")),
            doc_name: "deck.pptx".into(),
            pdf: None,
            video: None,
            confirmed: false,
        });
        assert!(runtime.ppt_com_busy(), "незавершённое закрытие защищает COM");
        runtime.closing.as_mut().unwrap().confirmed = true;
        assert!(!runtime.ppt_com_busy());
    }

    #[test]
    fn operator_is_never_a_fleet_participant_or_local_target() {
        use crate::application::show_coordinator::{ParticipantSeed, ShowCoordinator};
        let mut coordinator = ShowCoordinator::default();
        coordinator.start(
            1,
            crate::fleet::protocol::FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "deck.pptx".into(),
            },
            vec![ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 10,
                slide_sync: true,
                chairman_control: false,
                raster_show: true,
                chairman_ack: false,
            }],
        );
        let active = coordinator.active().unwrap();
        assert_eq!(active.participants.len(), 1);
        assert!(active.participants.contains_key("agent-a"));
        assert!(
            active
                .participants
                .keys()
                .all(|agent_id| agent_id != "controller-operator"
                    && agent_id != crate::application::show_coordinator::LOCAL_TARGET),
            "операторский runtime не является демонстрационным участником"
        );
    }

    #[test]
    fn ppt_partial_progress_does_not_count_as_no_progress() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.desired = Some(PptTarget { slide: 5, click: Some(3) });
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 7,
            target: PptTarget { slide: 5, click: Some(3) },
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: false,
        });
        ppt.click = Some(2);
        ppt.animation_slide = Some(5);
        let outcome = operator_ppt_completed(&mut ppt, 7, &Ok(()), now);
        assert!(!outcome.suppressed);
        assert_eq!(ppt.no_progress, 0);
        assert!(ppt.retry_at.is_none());
        assert_eq!(ppt.desired, Some(PptTarget { slide: 5, click: Some(3) }));
    }

    #[test]
    fn stale_ppt_completion_is_ignored() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 10,
            target: PptTarget { slide: 5, click: Some(1) },
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: false,
        });
        let outcome = operator_ppt_completed(&mut ppt, 99, &Ok(()), now);
        assert!(!outcome.suppressed && !outcome.recovered);
        assert!(ppt.in_flight.is_some(), "старое подтверждение не завершает новую операцию");
        assert_eq!(ppt.no_progress, 0);
    }

    #[test]
    fn stable_local_intent_is_processed_without_new_telemetry() {
        use crate::application::show_coordinator::ParticipantSeed;
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        let path = std::env::temp_dir().join(format!(
            "presentator_stable_intent_{}.pptx",
            crate::network::net::unique_prefix()
        ));
        std::fs::write(&path, b"stub").unwrap();
        let material_id = seed_application_material(&mut app, Item {
            id: 0,
            name: "deck.pptx".into(),
            kind: "PPTX".into(),
            src: path.clone(),
            pdf: None,
            pages: 10,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let file = app.application.snapshot().materials.get(material_id).and_then(|material| material.file_meta()).unwrap();
        let started = app.application.submit(crate::application::commands::AppCommand::Show(
            crate::application::commands::ShowCommand::Start {
                group_id: 7,
                material_id,
                seeds: vec![ParticipantSeed {
                    agent_id: "agent-a".into(),
                    session_id: 1,
                    show_id: 10,
                    slide_sync: true,
                    chairman_control: false,
                    raster_show: false,
                    chairman_ack: false,
                }],
                modes: Default::default(),
                recovery_hint: None,
            },
        ));
        assert!(matches!(
            started,
            crate::application::commands::CommandReply::ShowAccepted { .. }
                | crate::application::commands::CommandReply::Accepted { .. }
        ), "stable Start: {started:?}");
        app.application_pump();
        let now = Instant::now();
        let mut flow = ppt_flow(2, 0, Some(2));
        flow.gen = 50;
        flow.ready = true;
        flow.last_observed = Some((2, Some(0)));
        flow.observed_since = now - OPERATOR_LOCAL_INTENT_STABLE - Duration::from_millis(50);
        flow.suppress_until = now - Duration::from_millis(1);
        flow.intent_sent_for = None;
        app.operator_runtime.material = Some(OperatorMaterial {
            group_id: 7,
            standalone: false,
            kind: MaterialKind::PowerPoint,
            file,
            path: path.clone(),
            total_hint: Some(10),
        });
        app.operator_runtime.ppt = Some(flow);
        app.ppt.host.test_set_current_generation(50);
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.visibility_confirmed = Some(true);
        app.operator_runtime.error = None;
        app.operator_runtime.catch_up = false;
        app.operator_runtime_tick(now);
        assert_eq!(
            app.show
                .active()
                .and_then(|active| active.target_slide.index()),
            Some(2),
            "истечение стабильности без нового Pos распространяет намерение"
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn stable_operator_action_becomes_intent_only_after_catch_up() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.slide = Some(6);
        ppt.click = Some(0);
        ppt.animation_slide = Some(6);
        ppt.last_observed = Some((6, Some(0)));
        ppt.observed_since = now - OPERATOR_LOCAL_INTENT_STABLE;
        ppt.suppress_until = now - Duration::from_millis(1);
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((5, Some(2))),
                false,
                true,
                true,
                false,
                now,
            ),
            Some((6, 0))
        );
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((5, Some(2))),
                false,
                false,
                true,
                false,
                now,
            ),
            None,
            "чужой материал/поколение блокирует намерение"
        );
    }

    #[test]
    fn ppt_close_confirmation_releases_only_matching_generation() {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        app.operator_runtime.closing = Some(closing_ppt(100));
        assert!(app.operator_runtime_on_ppt_event(100, &ppt::PptEvent::Closed));
        assert!(app.operator_runtime.closing.is_none());
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Idle);

        app.operator_runtime.closing = Some(closing_ppt(200));
        assert!(!app.operator_runtime_on_ppt_event(100, &ppt::PptEvent::Closed));
        assert_eq!(
            app.operator_runtime
                .closing
                .as_ref()
                .map(|closing| closing.generation),
            Some(200),
            "старое CloseCompleted не закрывает новое поколение"
        );
    }

    #[test]
    fn fast_a_b_c_d_opens_only_latest_material_after_release() {
        use crate::application::show_coordinator::ParticipantSeed;
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        let dir = std::env::temp_dir().join(format!(
            "presentator_fix65_{}_{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png = [
            0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let mut items = Vec::new();
        for (index, name) in ["a.png", "b.png", "c.png", "d.png"].iter().enumerate() {
            let path = dir.join(name);
            std::fs::write(&path, png).unwrap();
            let item = Item {
                id: 600 + index as u64,
                name: (*name).into(),
                kind: KIND_IMAGE.into(),
                src: path,
                pdf: None,
                pages: 1,
                status: Status::Ready,
                slides: None,
                repeat: false,
                linked: Vec::new(),
            };
            items.push(item);
        }
        for item in items {
            seed_application_material(&mut app, item);
        }
        for index in 0..4 {
            let item = &app.session.items[index];
            let file = FileMeta {
                sha256: format!("{:064x}", index + 1),
                size: png.len() as u64,
                name: item.name.clone(),
            };
            app.recovery_set_material_hint(None, Some(item.id));
            if index > 0 {
                let closed = app.application.submit(crate::application::commands::AppCommand::Show(
                    crate::application::commands::ShowCommand::Close { saved: None },
                ));
                assert!(matches!(
                    closed,
                    crate::application::commands::CommandReply::ShowAccepted { .. }
                        | crate::application::commands::CommandReply::Accepted { .. }
                ), "Close перед {}: {closed:?}", file.name);
                app.application_pump();
            }
            let agent_id = format!("agent-{index}");
            let started = app.application.submit(crate::application::commands::AppCommand::Show(
                crate::application::commands::ShowCommand::Start {
                    group_id: (index + 1) as u64,
                    material_id: app.session.items[index].id,
                    seeds: vec![ParticipantSeed {
                        agent_id: agent_id.clone(),
                        session_id: 1,
                        show_id: (index + 1) as u64,
                        slide_sync: true,
                        chairman_control: false,
                        raster_show: true,
                        chairman_ack: false,
                    }],
                    modes: std::collections::BTreeMap::from([(
                        agent_id,
                        crate::core::material::DisplayMode::Raster,
                    )]),
                    recovery_hint: None,
                },
            ));
            assert!(matches!(
                started,
                crate::application::commands::CommandReply::ShowAccepted { .. }
                    | crate::application::commands::CommandReply::Accepted { .. }
            ), "Start {}: {started:?}", file.name);
            app.application_pump();
            app.operator_runtime_open_current(false);
        }
        // Пока A ещё Closing, B и C не должны открыться; ожидает только D.
        assert_eq!(
            app.operator_runtime
                .pending_open
                .as_ref()
                .map(|pending| pending.material.file.name.as_str()),
            Some("d.png")
        );
        assert!(app.operator_runtime.closing.is_some());
        app.operator_runtime_tick(Instant::now());
        assert!(app.operator_runtime.closing.is_none());
        assert_eq!(
            app.operator_runtime
                .material
                .as_ref()
                .map(|material| material.file.name.as_str()),
            Some("d.png"),
            "промежуточные B/C не открываются"
        );
    }

    #[test]
    fn no_agents_without_option_is_rejected_with_clear_status() {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = false;
        let item = image_item(&mut app, 902);
        app.fleet_start_presentation(item);
        assert!(app.operator_runtime.material.is_none());
        assert!(app.show.active().is_none());
        assert!(
            app.ui.status.contains("Запускать материал у оператора"),
            "{}",
            app.ui.status
        );
    }

    #[test]
    fn no_agents_with_option_starts_only_standalone_runtime() {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        let item = image_item(&mut app, 903);
        app.fleet_start_presentation(item);
        app.application_pump();
        assert!(app.show.active().is_none());
        assert!(app.operator_runtime.standalone);
        assert_eq!(
            app.operator_runtime.material.as_ref().map(|material| material.kind),
            Some(MaterialKind::Image)
        );
        assert_eq!(
            app.show.retired().count(),
            0,
            "у самостоятельного показа нет retired-записей группы"
        );
    }

    #[test]
    fn operator_sequence_is_bounded_and_overflow_is_diagnosable() {
        let mut ppt = ppt_flow(1, 0, Some(100));
        operator_ppt_set_target(&mut ppt, (2, Some(0)), Instant::now());
        assert!(ppt.queued.len() <= OPERATOR_MAX_SEQUENCE);
        assert!(
            ppt.desired.is_some() || ppt.queued.len() == OPERATOR_MAX_SEQUENCE,
            "конечная цель не теряется молча"
        );
    }

    #[test]
    fn xml_steps_survive_partial_com_zero() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(partial_com(5, 3, 1))
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert!(app.operator_runtime.animation_metadata_known);
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&5)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            None,
            "частичный COM-результат не выдаётся за подтверждённый ноль"
        );
    }

    #[test]
    fn complete_com_steps_refine_xml_steps() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(complete_com(5, 3))
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(3));
        assert!(app.operator_runtime.animation_metadata_known);
    }

    #[test]
    fn complete_com_zero_refines_xml_steps() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(complete_com(5, 0))
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(0));
        assert!(app.operator_runtime.animation_settled);
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&5)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            Some(0)
        );
    }

    #[test]
    fn incomplete_com_does_not_overwrite_complete_cache() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_com.insert(5, complete_com(5, 3));
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(partial_com(5, 2, 1))
        ));
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&5)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            Some(3),
            "полный результат сохраняется"
        );
    }

    #[test]
    fn complete_com_replaces_incomplete_result() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_com.insert(5, partial_com(5, 3, 1));
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(complete_com(5, 4))
        ));
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&5)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            Some(4)
        );
    }

    #[test]
    fn partial_com_without_xml_keeps_metadata_unknown() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_slide = None;
        app.refresh_animation_metadata_for_test(5);
        assert!(!app.operator_runtime.animation_metadata_known);
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(1));
        assert!(inject_com(
            &mut app,
            1,
            5,
            Ok(partial_com(5, 3, 1))
        ));
        assert!(!app.operator_runtime.animation_metadata_known);
        assert_eq!(
            app.operator_runtime.animation_expected_steps,
            Some(1),
            "неполный COM не превращается в подтверждённый ноль"
        );
    }

    #[test]
    fn com_error_keeps_xml_metadata() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Err("COM unavailable".into())
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert!(app.operator_runtime.animation_com.is_empty());
    }

    #[test]
    fn com_error_without_xml_keeps_unknown_state() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_slide = None;
        app.refresh_animation_metadata_for_test(5);
        assert!(inject_com(
            &mut app,
            1,
            5,
            Err("COM unavailable".into())
        ));
        assert!(!app.operator_runtime.animation_metadata_known);
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(1));
        assert!(app.operator_runtime.animation_com.is_empty());
    }

    #[test]
    fn metadata_for_other_slide_does_not_change_current_expectation() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        set_animation_steps(&mut app, 5, 2, 10);
        assert!(inject_com(
            &mut app,
            1,
            6,
            Ok(complete_com(6, 9))
        ));
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert_eq!(
            app.operator_runtime
                .animation_com
                .get(&6)
                .and_then(|metadata| metadata.estimated_navigation_steps()),
            Some(9)
        );
    }

    #[test]
    fn conflicting_zero_is_not_settled_by_elapsed_time() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.animation_slide = None;
        set_animation_steps(&mut app, 5, 2, 10);
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert!(!app.operator_runtime.animation_settled);
        // Новая телеметрия и истёкшие 150/900 мс сами по себе не подтверждают
        // наличие/отсутствие шагов.
        app.operator_runtime.last_telemetry_seq = 2;
        app.operator_runtime.animation_entry_seq = 0;
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime_refresh_animation_metadata(Some(5), Instant::now());
        assert!(
            !app.operator_runtime.animation_settled,
            "истечение времени не означает достоверность"
        );
        app.operator_runtime.ppt.as_mut().unwrap().click_count = Some(2);
        app.operator_runtime_refresh_animation_metadata(Some(5), Instant::now());
        assert!(
            app.operator_runtime.animation_settled,
            "фактический ClickCount > 0 подтверждает шаги"
        );
    }

    #[test]
    fn cached_com_steps_take_priority_over_xml_on_reentry() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.animation_slide = None;
        set_animation_steps(&mut app, 5, 1, 10);
        app.operator_runtime.animation_com.insert(
            5,
            complete_com(5, 3),
        );
        app.operator_runtime.animation_slide = None;
        app.operator_runtime.animation_expected_steps = None;
        app.refresh_animation_metadata_for_test(5);
        assert_eq!(
            app.operator_runtime.animation_expected_steps,
            Some(3),
            "повторный вход использует уточнённую COM-карту, а не XML-оценку"
        );
    }

    #[test]
    fn queue_target_keeps_repeat_while_another_move_is_in_flight() {
        let now = Instant::now();
        let mut ppt = ppt_flow(1, 1, Some(2));
        ppt.gen = 40;
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 1,
            target: PptTarget { slide: 1, click: Some(2) },
            started_position: (Some(1), Some(1)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: false,
        });
        assert!(operator_ppt_queue_target(&mut ppt, (1, Some(1)), now));
        assert_eq!(
            ppt.desired,
            Some(PptTarget { slide: 1, click: Some(1) }),
            "совпадение с текущей позицией не отменяет возврат после in-flight"
        );
        assert!(pump_call(&mut ppt, now).is_none(), "второй COM-вызов не отправлен");
        finish_pump_call(&mut ppt, now, Some(2));
        assert_eq!(pump_call(&mut ppt, now), Some((1, Some(1))));
    }

    #[test]
    fn timed_out_in_flight_is_not_cleared_by_new_intent_and_late_error_is_isolated() {
        let now = Instant::now();
        let mut ppt = ppt_flow(1, 0, Some(2));
        ppt.gen = 40;
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 9,
            target: PptTarget { slide: 1, click: Some(1) },
            started_position: (Some(1), Some(0)),
            started_at: now,
            deadline: now,
            timed_out: true,
        });
        assert!(operator_ppt_queue_target(&mut ppt, (1, Some(2)), now));
        assert!(pump_call(&mut ppt, now).is_none(), "timeout не завершает COM-вызов");
        assert_eq!(ppt.in_flight.as_ref().map(|flight| flight.request_id), Some(9));
        let outcome = operator_ppt_completed(&mut ppt, 9, &Err("late".into()), now);
        assert!(!outcome.suppressed, "поздняя ошибка не подавляет новую цель");
        assert_eq!(ppt.desired, Some(PptTarget { slide: 1, click: Some(2) }));
        assert_eq!(pump_call(&mut ppt, now), Some((1, Some(2))));
    }

    #[test]
    fn standalone_material_change_preserves_hidden_policy() {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        let first_path = std::env::temp_dir().join(format!(
            "presentator_hidden_initial_{}.pptx",
            crate::network::net::unique_prefix()
        ));
        std::fs::write(&first_path, b"initial").unwrap();
        let first_id = seed_application_material(&mut app, Item {
            id: 0,
            name: "standalone.pptx".into(),
            kind: "PPTX".into(),
            src: first_path.clone(),
            pdf: None,
            pages: 2,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        assert!(app.operator_runtime_open_standalone(first_id));
        app.application_pump();
        assert!(app.operator_runtime.material.is_some());
        app.operator_runtime.visible = false;
        app.operator_runtime.visibility_policy_hidden = true;
        app.operator_runtime.state = OperatorRuntimeState::Hidden;
        let path = std::env::temp_dir().join(format!(
            "presentator_hidden_change_{}.pptx",
            crate::network::net::unique_prefix()
        ));
        std::fs::write(&path, b"stub").unwrap();
        let id = seed_application_material(&mut app, Item {
            id: 0,
            name: "next.pptx".into(),
            kind: "PPTX".into(),
            src: path.clone(),
            pdf: None,
            pages: 3,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        assert!(app.operator_runtime_open_standalone(id));
        app.application_pump();
        let playback = app.application.snapshot().show.playback_lifecycle.clone();
        assert!(playback.pending_open, "смена материала ждёт освобождения прежнего runtime");
        assert!(playback.closing);
        assert!(app.operator_runtime_on_ppt_event(playback.generation.0, &ppt::PptEvent::Closed));
        let released = app.application.submit(crate::application::commands::AppCommand::Show(
            crate::application::commands::ShowCommand::LocalEngine(
                crate::application::playback::LocalEngineObservation {
                    group_id: playback.group_id,
                    material_sha256: playback.material_sha256.clone(),
                    generation: playback.generation,
                    kind: crate::application::playback::EngineKind::NativePowerPoint,
                    phase: crate::application::playback::PlaybackPhase::Idle,
                    position: None,
                    video: None,
                    authority_epoch: 0,
                },
            ),
        ));
        assert!(matches!(released, crate::application::commands::CommandReply::Accepted { .. }));
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.operator_runtime.material.as_ref().is_none_or(|material| material.file.name != "next.pptx")
            && Instant::now() < deadline
        {
            app.operator_runtime_tick(Instant::now());
            app.application_pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            app.operator_runtime.material.as_ref().map(|material| material.file.name.as_str()),
            Some("next.pptx")
        );
        assert!(!app.operator_runtime.visible, "Hidden сохраняется при смене материала");
        assert!(app.operator_runtime.visibility_policy_hidden, "скрытый материал не забирает фокус");
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(first_path);
    }

    #[test]
    fn explicit_restore_keeps_unconfirmed_worker_under_control() {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        let (tx, rx) = channel::<()>();
        app.operator_runtime.closing = Some(OperatorClosing {
            generation: 30,
            group_id: 0,
            material_sha256: String::new(),
            kind: MaterialKind::Pdf,
            started: Instant::now(),
            deadline: Instant::now() + OPERATOR_RELEASE_TIMEOUT,
            done: Some(rx),
            wait_ppt: false,
            reason: "test".into(),
            path: None,
            doc_name: String::new(),
            pdf: None,
            video: None,
            confirmed: false,
        });
        app.operator_runtime.state = OperatorRuntimeState::Failed;
        app.operator_runtime_restore_lost();
        assert!(app.operator_runtime.is_closing(), "closing не потерян");
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Closing);
        assert!(
            app.operator_runtime
                .notice
                .as_deref()
                .is_some_and(|notice| notice.contains("не подтверждено")),
            "причина восстановления видна"
        );
        tx.send(()).unwrap();
        app.operator_runtime_tick(Instant::now());
        assert!(!app.operator_runtime.is_closing(), "позднее подтверждение принято");
    }

    #[test]
    fn release_poll_distinguishes_confirmation_timeout_and_worker_loss() {
        let now = Instant::now();
        assert_eq!(
            operator_release_poll(None, false, now + Duration::from_secs(1), now),
            ReleasePoll::Confirmed,
            "изображение не имеет отдельного worker"
        );
        assert_eq!(
            operator_release_poll(None, true, now + Duration::from_secs(1), now),
            ReleasePoll::Pending
        );
        assert!(matches!(
            operator_release_poll(None, true, now, now + Duration::from_secs(1)),
            ReleasePoll::Failed(_)
        ));
        let (tx, rx) = channel::<()>();
        tx.send(()).unwrap();
        assert_eq!(
            operator_release_poll(Some(&rx), false, now, now),
            ReleasePoll::Confirmed
        );
        let (tx, rx) = channel::<()>();
        drop(tx);
        assert!(matches!(
            operator_release_poll(Some(&rx), false, now + Duration::from_secs(1), now),
            ReleasePoll::Failed(_)
        ));
    }

    fn group_material(group_id: u64, sha: &str) -> OperatorMaterial {
        OperatorMaterial {
            group_id,
            standalone: false,
            kind: MaterialKind::PowerPoint,
            file: FileMeta {
                sha256: sha.to_string(),
                size: 1,
                name: format!("group-{group_id}.pptx"),
            },
            path: PathBuf::from(format!("C:\\group-{group_id}.pptx")),
            total_hint: Some(1),
        }
    }

    #[test]
    fn close_group_a_keeps_pending_open_of_group_b() {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        app.operator_runtime.material = Some(group_material(1, &"a".repeat(64)));
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.pending_open = Some(PendingOpen {
            material: group_material(2, &"b".repeat(64)),
            visible: true,
            foreground: false,
            generation: None,
            requested_at: Instant::now(),
        });

        app.operator_runtime_close_for_group(1, &"a".repeat(64));

        assert!(
            app.operator_runtime
                .closing
                .as_ref()
                .is_some_and(|closing| closing.group_id == 1),
            "Close A обязан начать освобождение A"
        );
        assert!(
            app.operator_runtime
                .pending_open
                .as_ref()
                .is_some_and(|pending| pending.material.group_id == 2),
            "ожидающее открытие B не отменяется Close A"
        );
        let generation = app.operator_runtime.closing.as_ref().map(|c| c.generation);
        app.operator_runtime_close_for_group(1, &"a".repeat(64));
        assert_eq!(
            app.operator_runtime.closing.as_ref().map(|c| c.generation),
            generation,
            "повторный Close A идемпотентен"
        );
        assert!(
            app.operator_runtime
                .pending_open
                .as_ref()
                .is_some_and(|pending| pending.material.group_id == 2),
            "повторный Close A не трогает pending B"
        );

        app.operator_runtime_close_for_group(2, &"b".repeat(64));
        assert!(
            app.operator_runtime.pending_open.is_none(),
            "Close B удаляет именно ожидание B"
        );
        assert!(
            app.operator_runtime
                .closing
                .as_ref()
                .is_some_and(|closing| closing.group_id == 1),
            "освобождение retired A не отброшено"
        );
    }

    #[test]
    fn video_control_identity_uses_actual_local_engine() {
        let mut app = crate::test_support::test_app();
        app.operator_runtime.material = Some(OperatorMaterial {
            group_id: 2,
            standalone: false,
            kind: MaterialKind::Video,
            file: FileMeta {
                sha256: "b".repeat(64),
                size: 1,
                name: "b.mp4".into(),
            },
            path: PathBuf::from("C:\\b.mp4"),
            total_hint: Some(1),
        });
        app.operator_runtime.video = Some(OperatorVideo {
            gen: 10,
            player: video::mock_for_tests(),
            hwnd: None,
            phase: VideoPhase::Preparing,
            position: None,
            duration: None,
            desired_after_ready: None,
            pending_control: None,
            pending_effects: std::collections::VecDeque::new(),
            muted_desired: true,
            muted_confirmed: None,
        });
        assert!(app.operator_runtime_video_matches(2, &"b".repeat(64)));
        assert!(!app.operator_runtime_video_matches(1, &"b".repeat(64)));
        assert!(!app.operator_runtime_video_matches(2, &"a".repeat(64)));
    }

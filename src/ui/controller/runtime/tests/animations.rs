use super::*;

    #[test]
    fn animation_prefetch_window_uses_xml_map_and_current_slide() {
        let mut app = standalone_ppt_app(10, 0, Some(0), 20);
        let mut analysis = crate::materials::pptx_analysis::PptxAnalysis {
            slide_count: 20,
            ..Default::default()
        };
        for slide in 1..=20u32 {
            let mut info = crate::materials::pptx_analysis::SlideAnimationInfo {
                slide,
                estimated_steps: Some(0),
                confidence: crate::materials::pptx_analysis::AnimationConfidence::NoSequentialAnimations,
                ..Default::default()
            };
            if slide == 10 {
                info.estimated_steps = Some(4);
                info.confidence = crate::materials::pptx_analysis::AnimationConfidence::Estimated;
            }
            analysis.slide_animations.insert(slide, info);
        }
        app.pptx_analysis.set_ready(
            1,
            PathBuf::from("C:\\standalone.pptx"),
            &"a".repeat(64),
            analysis,
        );
        app.operator_runtime_refresh_animation_metadata(Some(10), Instant::now());
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(4));
        assert!(
            app.operator_runtime.animation_prefetched.is_empty(),
            "переиспользование XML-карты не выдаётся за COM-уточнение"
        );
        assert_eq!(
            animation_prefetch_order(10, 20, &std::collections::BTreeSet::new()),
            vec![10, 9, 11, 8, 12, 7, 13]
        );
        let requested: std::collections::BTreeSet<u32> = (7..=13).collect();
        assert!(
            animation_prefetch_order(10, 20, &requested).is_empty(),
            "повторно весь диапазон не запрашивается"
        );
        assert_eq!(
            animation_prefetch_order(11, 20, &requested),
            vec![14],
            "при сдвиге окна запрашивается только новый слайд"
        );
        assert_eq!(
            animation_prefetch_order(1, 20, &std::collections::BTreeSet::new()),
            vec![1, 2, 3, 4],
            "граница первого слайда"
        );
        assert_eq!(
            animation_prefetch_order(20, 20, &std::collections::BTreeSet::new()),
            vec![20, 19, 18, 17],
            "граница последнего слайда"
        );
        assert!(!app.operator_runtime.animation_settled);
    }

    #[test]
    fn operator_ppt_cross_slide_target_keeps_known_animation_steps() {
        let mut ppt = ppt_flow(5, 0, Some(4));
        operator_ppt_set_target(&mut ppt, (6, Some(0)), Instant::now());
        assert_eq!(ppt.desired, Some(PptTarget { slide: 5, click: Some(1) }));
        let queued: Vec<(u32, Option<i32>)> = ppt
            .queued
            .iter()
            .map(|target| (target.slide, target.click))
            .collect();
        assert_eq!(
            queued,
            vec![
                (5, Some(2)),
                (5, Some(3)),
                (5, Some(4)),
                (6, Some(0)),
            ],
            "локальный операторский PowerPoint не перескакивает шаги знакомого слайда"
        );
    }

    #[test]
    fn operator_ppt_unknown_count_does_not_invent_animation_steps() {
        let mut ppt = ppt_flow(5, 0, None);
        operator_ppt_set_target(&mut ppt, (6, Some(0)), Instant::now());
        assert_eq!(ppt.desired, None, "неизвестный ClickCount не перескакивает слайд");
        assert!(ppt.queued.is_empty(), "неизвестный ClickCount не превращается в шаги");
        assert_eq!(
            ppt.pending_unknown,
            Some(PptTarget { slide: 6, click: Some(0) }),
            "цель сохраняется до подтверждения ClickCount"
        );
    }

    #[test]
    fn previous_slide_after_all_animations_is_reached_at_click_count() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 3, Some(3));
        let target = PptTarget { slide: 5, click: Some(-2) };
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 70,
            target,
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: false,
        });
        let outcome = operator_ppt_completed(&mut ppt, 70, &Ok(()), now);
        assert!(!outcome.suppressed);
        assert!(ppt.suppressed.is_none());
        assert_eq!(ppt.no_progress, 0);
        assert!(operator_ppt_matches(&ppt, target));
    }

    #[test]
    fn pos_slide_change_invalidates_animation_binding_and_late_click_is_ignored() {
        let mut app = crate::test_support::test_app();
        let mut flow = ppt_flow(1, 0, Some(4));
        flow.gen = 10;
        app.operator_runtime.ppt = Some(flow);
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        assert!(app.operator_runtime_on_ppt_event(10, &ppt::PptEvent::Pos(2, 6)));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(2));
        assert_eq!(ppt.click, None, "Click старого слайда не переносится");
        assert_eq!(ppt.click_count, None);
        assert_eq!(ppt.animation_slide, None);
        assert!(app.operator_runtime_on_ppt_event(
            10,
            &ppt::PptEvent::Click {
                slide: 1,
                click_index: Some(3),
                click_count: Some(3),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(2), "запоздавший Click не откатывает слайд");
        assert_eq!(ppt.click, None);
        assert!(app.operator_runtime_on_ppt_event(
            10,
            &ppt::PptEvent::Click {
                slide: 2,
                click_index: Some(0),
                click_count: Some(2),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.click, Some(0));
        assert_eq!(ppt.click_count, Some(2));
        assert_eq!(ppt.animation_slide, Some(2));
    }

    #[test]
    fn click_before_pos_binds_click_to_the_new_slide() {
        let mut app = crate::test_support::test_app();
        let mut flow = ppt_flow(1, 0, Some(0));
        flow.gen = 11;
        app.operator_runtime.ppt = Some(flow);
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        assert!(app.operator_runtime_on_ppt_event(
            11,
            &ppt::PptEvent::Click {
                slide: 2,
                click_index: Some(0),
                click_count: Some(3),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(2));
        assert_eq!(ppt.animation_slide, Some(2));
        assert!(app.operator_runtime_on_ppt_event(11, &ppt::PptEvent::Pos(2, 3)));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.click, Some(0));
        assert_eq!(ppt.click_count, Some(3));
    }

    #[test]
    fn five_fast_next_keep_all_animation_steps_and_reach_next_slide() {
        let mut app = standalone_ppt_app(1, 0, Some(4), 10);
        for _ in 0..5 {
            assert!(app.operator_runtime_standalone_nav(1));
        }
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        let mut targets = Vec::new();
        if let Some(target) = ppt.desired {
            targets.push((target.slide, target.click));
        }
        targets.extend(ppt.queued.iter().map(|target| (target.slide, target.click)));
        assert_eq!(
            targets,
            vec![
                (1, Some(1)),
                (1, Some(2)),
                (1, Some(3)),
                (1, Some(4)),
                (2, Some(0)),
            ],
            "быстрые Next не теряют принятые шаги"
        );
    }

    #[test]
    fn animation_zero_is_rechecked_before_crossing_slide() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 4, 10);
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(
            app.operator_runtime.ppt.as_ref().unwrap().desired.is_none(),
            "временный ноль не отправляет переход на следующий слайд"
        );
        assert_eq!(app.operator_runtime.animation_wait_slide, Some(5));
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click_count = Some(4);
            ppt.animation_slide = Some(5);
        }
        app.operator_runtime.animation_settled = true;
        for _ in 0..4 {
            assert!(app.operator_runtime_standalone_nav(1));
        }
        let calls = drain_backend_calls(&mut app, Instant::now());
        assert_eq!(
            calls,
            vec![
                (5, Some(1)),
                (5, Some(2)),
                (5, Some(3)),
                (5, Some(4)),
                (6, Some(0))
            ],
            "после подтверждения шагов очередь продолжается без пропуска"
        );
    }

    #[test]
    fn animation_metadata_routed_through_operator_event_schedules_next_window_slide() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_com_seq = 1;
        app.operator_runtime.animation_com_inflight = Some((1, 5));
        app.operator_runtime.animation_com_requested.insert(5);
        let event = ppt::PptEvent::AnimationMetadata {
            request_id: 1,
            slide: 5,
            result: Ok(ppt::PptAnimationMetadata {
                slide: 5,
                main_sequence_count: Some(4),
                on_page_click: Some(4),
                effects_read: 4,
                effects_total: 4,
                classification_complete: true,
                ..Default::default()
            }),
        };
        assert!(
            app.operator_runtime_on_ppt_event(40, &event),
            "событие должно пройти через общий маршрут операторского runtime"
        );
        assert!(
            app.operator_runtime.animation_com_inflight.is_some()
                || app
                    .operator_runtime
                    .animation_com_requested
                    .iter()
                    .any(|slide| *slide == 4 || *slide == 6),
            "после первого результата должен быть запланирован следующий слайд"
        );
        assert_eq!(
            app.operator_runtime.animation_com.get(&5).map(|m| m.on_page_click),
            Some(Some(4))
        );
    }

    #[test]
    fn persistent_animation_conflict_is_bounded() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 4, 10);
        assert!(app.operator_runtime_standalone_nav(1));
        let now = Instant::now() + Duration::from_millis(1000);
        app.operator_runtime_process_standalone_pending(now);
        let calls = drain_backend_calls(&mut app, now);
        assert!(
            calls.is_empty(),
            "неразрешённый конфликт не должен переходить на следующий слайд"
        );
        assert_eq!(
            app.operator_runtime.ppt.as_ref().and_then(|ppt| ppt.slide),
            Some(5),
            "фактический текущий слайд сохраняется"
        );
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        assert!(
            !app.operator_runtime.animation_settled,
            "timeout не является доказательством завершения анимаций"
        );
        assert!(
            app.operator_runtime.standalone_pending.is_empty(),
            "автоматическое повторение прекращается"
        );
        assert_eq!(
            app.operator_runtime.nav_problem,
            Some("Шаг анимации не подтверждён")
        );
    }

    #[test]
    fn stale_animation_metadata_does_not_change_current_session() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.generation = 40;
        app.operator_runtime.animation_com_inflight = Some((7, 5));
        let stale = ppt::PptAnimationMetadata {
            slide: 5,
            on_page_click: Some(9),
            ..Default::default()
        };
        assert!(!app.operator_runtime_on_animation_metadata(41, 7, 5, Ok(stale)));
        assert_eq!(app.operator_runtime.animation_com_inflight, Some((7, 5)));
        assert!(app.operator_runtime.animation_com.is_empty());
    }

    #[test]
    fn animation_wait_uses_sequential_fallback_without_busy_loop() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.animation_slide = None;
        set_animation_steps(&mut app, 5, 2, 10);
        assert_eq!(app.operator_runtime.animation_expected_steps, Some(2));
        assert!(!app.operator_runtime.animation_settled);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let before = Instant::now();
        app.operator_runtime_process_standalone_pending(before);
        assert!(
            before.elapsed() < Duration::from_millis(100),
            "обработка ожидания не должна зацикливаться"
        );
        let fallback = app
            .operator_runtime
            .animation_fallback
            .expect("резервный Next отправлен и ждёт подтверждения");
        assert_eq!(
            app.operator_runtime.standalone_pending.len(),
            1,
            "постановка в канал ещё не потребляет нажатие"
        );
        assert_eq!(app.operator_runtime.animation_wait_slide, None);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = Some(1);
            ppt.click_count = Some(2);
            ppt.animation_slide = Some(5);
        }
        app.operator_runtime.last_telemetry_seq += 1;
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(
            app.operator_runtime.standalone_pending.len(),
            0,
            "фактическое завершение COM потребляет одно нажатие"
        );
        assert_eq!(app.operator_runtime.nav_problem, None);
    }

    #[test]
    fn unknown_animation_metadata_falls_back_to_sequential_next_not_goto() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.animation_slide = None;
        app.operator_runtime.animation_metadata_known = false;
        app.operator_runtime.animation_expected_steps = Some(1);
        app.operator_runtime.animation_settled = false;
        assert!(app.operator_runtime_standalone_nav(1));
        app.operator_runtime.animation_slide = Some(5);
        assert!(
            app.operator_runtime.ppt.as_ref().unwrap().desired.is_none(),
            "неизвестные метаданные не превращаются в GotoSlide"
        );
        assert_eq!(app.operator_runtime.animation_wait_slide, Some(5));
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        app.operator_runtime_process_standalone_pending(
            Instant::now() + Duration::from_millis(1000),
        );
        assert!(
            app.operator_runtime.ppt.as_ref().unwrap().desired.is_none(),
            "безопасный резерв использует последовательный Next"
        );
        let fallback = app
            .operator_runtime
            .animation_fallback
            .expect("неизвестные метаданные дают один безопасный Next");
        assert_eq!(app.operator_runtime.standalone_pending.len(), 1);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = Some(1);
            ppt.animation_slide = Some(5);
        }
        app.operator_runtime.last_telemetry_seq += 1;
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert!(app.operator_runtime.standalone_pending.is_empty());
    }

    #[test]
    fn last_slide_animation_step_is_not_blocked_by_temporary_zero() {
        let mut app = standalone_ppt_app(10, 0, Some(0), 10);
        set_animation_steps(&mut app, 10, 2, 10);
        assert!(app.operator_runtime_standalone_nav(1));
        assert_eq!(app.operator_runtime.animation_wait_slide, Some(10));
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now + Duration::from_millis(1000));
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert_eq!(fallback.slide, 10);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = Some(1);
            ppt.click_count = Some(2);
            ppt.animation_slide = Some(10);
        }
        app.operator_runtime.last_telemetry_seq += 1;
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.standalone_pending.len(), 0);
        assert_eq!(app.operator_runtime.nav_problem, None);
        // Второй шаг идёт через обычную абсолютную цель, а после последнего
        // шага Next не отправляется и показ не закрывается.
        assert!(app.operator_runtime_standalone_nav(1));
        let calls = drain_backend_calls(&mut app, now);
        assert_eq!(calls, vec![(10, Some(2))]);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = Some(2);
            ppt.click_count = Some(2);
        }
        assert!(
            !app.operator_runtime_standalone_nav(1),
            "после завершённых анимаций последнего слайда показ не закрывается"
        );
    }

    #[test]
    fn new_telemetry_sequence_alone_is_not_animation_progress() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now);
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        app.operator_runtime.last_telemetry_seq += 1;
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click = fallback.click_before;
            ppt.click_count = fallback.click_count_before;
            ppt.slide = Some(fallback.slide);
        }
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        assert_eq!(
            app.operator_runtime.nav_problem,
            Some("Шаг анимации не подтверждён")
        );
    }

    #[test]
    fn eight_next_cross_two_animation_slides_without_losing_steps() {
        let mut app = standalone_ppt_app(5, 0, Some(4), 10);
        for _ in 0..8 {
            assert!(app.operator_runtime_standalone_nav(1));
        }
        let mut calls = Vec::new();
        let now = Instant::now();
        loop {
            app.operator_runtime_process_standalone_pending(now);
            let Some(call) = app
                .operator_runtime
                .ppt
                .as_mut()
                .and_then(|ppt| pump_call(ppt, now))
            else {
                break;
            };
            calls.push(call);
            let count = match call.0 {
                6 => Some(2),
                7 => Some(0),
                _ => Some(4),
            };
            finish_pump_call(app.operator_runtime.ppt.as_mut().unwrap(), now, count);
        }
        assert_eq!(
            calls,
            vec![
                (5, Some(1)),
                (5, Some(2)),
                (5, Some(3)),
                (5, Some(4)),
                (6, Some(0)),
                (6, Some(1)),
                (6, Some(2)),
                (7, Some(0)),
            ],
            "восемь Next проходят два анимационных слайда по одному шагу"
        );
    }

    #[test]
    fn unknown_click_count_keeps_all_pending_intents_in_order() {
        let mut app = standalone_ppt_app(1, 0, None, 10);
        for _ in 0..3 {
            assert!(app.operator_runtime_standalone_nav(1));
        }
        assert_eq!(app.operator_runtime.standalone_pending.len(), 3);
        assert!(app.operator_runtime.ppt.as_ref().unwrap().desired.is_none());
        // ClickCount приходит позже: все три нажатия выполняются от одного
        // фактического состояния, без угадывания и без потери.
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click_count = Some(2);
            ppt.animation_slide = Some(1);
        }
        app.operator_runtime_process_standalone_pending(Instant::now());
        let calls = drain_backend_calls(&mut app, Instant::now());
        assert_eq!(
            calls,
            vec![(1, Some(1)), (1, Some(2)), (2, Some(0))],
            "неизвестный ClickCount не превращается в ноль и не теряет нажатия"
        );
    }

    #[test]
    fn unknown_click_count_waits_and_does_not_jump_to_next_slide() {
        let mut app = standalone_ppt_app(1, 0, None, 10);
        assert!(app.operator_runtime_standalone_nav(1));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert!(ppt.desired.is_none() && ppt.queued.is_empty());
        assert_eq!(ppt.slide, Some(1));
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.click_count = Some(0);
            ppt.animation_slide = Some(1);
        }
        // Проверяем именно подтверждение ClickCount: метаданные шагов уже
        // известны и не должны удерживать переход.
        app.operator_runtime.animation_sha = Some("a".repeat(64));
        app.operator_runtime.animation_slide = Some(1);
        app.operator_runtime.animation_metadata_known = true;
        app.operator_runtime.animation_expected_steps = Some(0);
        app.operator_runtime.animation_settled = true;
        app.operator_runtime_tick(Instant::now());
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert!(ppt.desired.is_some());
        let target = ppt.desired.unwrap();
        assert_eq!(target.slide, 2, "после подтверждения ClickCount");
        assert_eq!(target.click, Some(0));
    }

    #[test]
    fn telemetry_order_allows_10_to_3_and_rejects_late_click_10() {
        let mut app = standalone_ppt_app(10, 0, Some(0), 10);
        app.operator_runtime.ppt.as_mut().unwrap().animation_slide = Some(10);
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 100,
                slide: 10,
                total: 10,
                click_index: Some(0),
                click_count: Some(0),
            }
        ));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 200,
                slide: 3,
                total: 10,
                click_index: Some(0),
                click_count: Some(0),
            }
        ));
        assert_eq!(app.operator_runtime.ppt.as_ref().unwrap().slide, Some(3));
        // Поздний снимок слайда 10 имеет старый seq, хотя номер слайда
        // больше текущего.
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 150,
                slide: 10,
                total: 10,
                click_index: Some(2),
                click_count: Some(2),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(3));
        assert_eq!(ppt.click, Some(0));

        // Обратный законный переход 3 → 10 принимается по seq, а старый
        // снимок слайда 3 после него уже не меняет состояние.
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 300,
                slide: 10,
                total: 10,
                click_index: Some(1),
                click_count: Some(2),
            }
        ));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 250,
                slide: 3,
                total: 10,
                click_index: Some(2),
                click_count: Some(2),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(10));
        assert_eq!(ppt.click, Some(1));
        assert_eq!(ppt.click_count, Some(2));
        // Дублированный seq не применяется повторно.
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 300,
                slide: 1,
                total: 10,
                click_index: Some(0),
                click_count: Some(0),
            }
        ));
        assert_eq!(app.operator_runtime.ppt.as_ref().unwrap().slide, Some(10));
        // При наличии снимков отдельные Pos/Click не меняют состояние.
        assert!(app.operator_runtime_on_ppt_event(40, &ppt::PptEvent::Pos(4, 10)));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Click {
                slide: 4,
                click_index: Some(0),
                click_count: Some(0),
            }
        ));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert_eq!(ppt.slide, Some(10));
        assert_eq!(ppt.click, Some(1));
    }

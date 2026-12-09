use super::*;

    #[test]
    fn navigation_suppression_keeps_window_usable_and_shows_short_problem() {
        let mut app = standalone_ppt_app(1, 0, Some(4), 10);
        app.operator_runtime_apply_ppt_outcome(PptPumpOutcome {
            suppressed: true,
            error: Some("COM technical detail".into()),
            notice: Some("internal notice Some(-2)".into()),
            recovered: false,
            started: false,
        });
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Visible);
        assert_eq!(
            app.operator_runtime.user_problem(),
            Some("Переход не выполнен")
        );
        assert_eq!(
            app.operator_runtime.error.as_deref(),
            Some("COM technical detail"),
            "подробности остаются для журнала/диагностики"
        );
    }

    #[test]
    fn pending_unknown_and_catch_up_block_false_navigation_intent() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        ppt.slide = Some(4);
        ppt.click = Some(0);
        ppt.animation_slide = Some(4);
        ppt.pending_unknown = Some(PptTarget { slide: 6, click: Some(0) });
        ppt.last_observed = Some((4, Some(0)));
        ppt.observed_since = now - OPERATOR_LOCAL_INTENT_STABLE;
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((6, None)),
                false,
                true,
                true,
                false,
                now,
            ),
            None,
            "pending_unknown запрещает самостоятельное намерение"
        );
        ppt.pending_unknown = None;
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((6, None)),
                true,
                true,
                true,
                false,
                now,
            ),
            None,
            "догон групповой цели запрещает самостоятельное намерение"
        );
        ppt.suppressed = Some(PptSuppression {
            target: PptTarget { slide: 6, click: None },
            reason: "no progress".into(),
            since: now,
        });
        assert_eq!(
            operator_ppt_intent_candidate(
                &ppt,
                Some((6, None)),
                false,
                true,
                true,
                false,
                now,
            ),
            None,
            "подавленная цель не становится намерением"
        );
    }

    #[test]
    fn closing_runtime_drops_pending_navigation_before_com_closed() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        app.operator_runtime.standalone_pending.push_back(1);
        app.operator_runtime.standalone_wait_since = Some(Instant::now());
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_fallback = Some(OperatorNextFallback {
            request_id: 9,
            slide: 5,
            click_before: Some(0),
            click_count_before: Some(0),
            telemetry_seq_before: 0,
            started_at: Instant::now(),
        });
        app.operator_runtime_begin_close("test", Instant::now());
        assert!(app.operator_runtime.standalone_pending.is_empty());
        assert!(app.operator_runtime.standalone_wait_since.is_none());
        assert!(app.operator_runtime.animation_wait_slide.is_none());
        assert!(app.operator_runtime.animation_fallback.is_none());
    }

    #[test]
    fn next_channel_acceptance_is_not_completion() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        app.operator_runtime_process_standalone_pending(Instant::now());
        assert_eq!(
            app.operator_runtime.standalone_pending.len(),
            1,
            "успешная отправка в канал не потребляет нажатие"
        );
        assert!(
            app.operator_runtime.animation_fallback.is_some(),
            "ожидается фактический NextCompleted"
        );
    }

    #[test]
    fn next_completed_error_never_consumes_or_retries() {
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
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Err("COM failure".into()),
            }
        ));
        assert!(app.operator_runtime.animation_fallback.is_none());
        assert!(app.operator_runtime.standalone_pending.is_empty());
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        assert_eq!(app.operator_runtime.nav_problem, Some("Переход не выполнен"));
        app.operator_runtime_process_standalone_pending(now + Duration::from_secs(1));
        assert!(
            app.operator_runtime.animation_fallback.is_none(),
            "ошибка не порождает автоматический повтор"
        );
    }

    #[test]
    fn next_completed_without_progress_holds_instead_of_repeating() {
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
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert!(app.operator_runtime.standalone_pending.is_empty());
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        assert_eq!(
            app.operator_runtime.nav_problem,
            Some("Шаг анимации не подтверждён")
        );
        app.operator_runtime_process_standalone_pending(now + Duration::from_secs(1));
        assert!(
            app.operator_runtime.animation_fallback.is_none(),
            "без наблюдаемого прогресса следующий Next автоматически не отправляется"
        );
    }

    #[test]
    fn stale_next_completed_does_not_change_current_request() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        app.operator_runtime_process_standalone_pending(Instant::now());
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id + 1,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(
            app.operator_runtime.animation_fallback.map(|f| f.request_id),
            Some(fallback.request_id),
            "запоздавший ответ другого запроса не снимает ожидание"
        );
        assert_eq!(app.operator_runtime.standalone_pending.len(), 1);
    }

    #[test]
    fn next_fallback_timeout_does_not_resend() {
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
        assert!(app.operator_runtime.animation_fallback.is_some());
        app.operator_runtime_process_standalone_pending(
            now + OPERATOR_PPT_REQUEST_TIMEOUT + Duration::from_millis(1),
        );
        assert!(app.operator_runtime.animation_fallback.is_none());
        assert!(app.operator_runtime.standalone_pending.is_empty());
        assert_eq!(
            app.operator_runtime.nav_problem,
            Some("Результат шага не подтверждён")
        );
        app.operator_runtime_process_standalone_pending(
            now + OPERATOR_PPT_REQUEST_TIMEOUT + Duration::from_secs(1),
        );
        assert!(
            app.operator_runtime.animation_fallback.is_none(),
            "timeout не повторяет потенциально выполненный Next"
        );
    }

    #[test]
    fn blocked_next_is_not_reported_as_progress_or_error() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.operator_runtime.standalone_pending.push_back(1);
        app.operator_runtime.standalone_pending.push_back(-1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        let now = Instant::now();
        app.operator_runtime_process_standalone_pending(now);
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: false,
                result: Ok(()),
            }
        ));
        assert!(app.operator_runtime.animation_fallback.is_none());
        assert_eq!(
            app.operator_runtime.standalone_pending.iter().copied().collect::<Vec<_>>(),
            vec![-1],
            "заблокированный Next снимает только Next, Previous сохраняется"
        );
        assert_eq!(app.operator_runtime.nav_problem, None);
        assert_eq!(app.operator_runtime.animation_conflict_logged, None);
        // Штатная блокировка не мешает предыдущему шагу.
        app.operator_runtime_process_standalone_pending(now);
        let calls = drain_backend_calls(&mut app, now);
        assert_eq!(calls, vec![(4, Some(-2))]);
    }

    #[test]
    fn blocked_next_drops_only_leading_next_before_previous() {
        for (input, expected, removed) in [
            (vec![1, 1, -1, 1], vec![-1, 1], 2),
            (vec![1, -1, 1], vec![-1, 1], 1),
            (vec![1, -1, -1, 1], vec![-1, -1, 1], 1),
            (vec![-1, 1], vec![-1, 1], 0),
            (vec![1, 1, 1], Vec::<i32>::new(), 3),
            (Vec::<i32>::new(), Vec::<i32>::new(), 0),
        ] {
            let mut app = standalone_ppt_app(5, 0, Some(0), 10);
            for direction in input {
                app.operator_runtime.standalone_pending.push_back(direction);
            }
            let actual_removed = app.drop_pending_next_boundary();
            assert_eq!(actual_removed, removed);
            assert_eq!(
                app.operator_runtime
                    .standalone_pending
                    .iter()
                    .copied()
                    .collect::<Vec<_>>(),
                expected,
                "порядок Next после Previous сохраняется"
            );
        }
    }

    #[test]
    fn delayed_telemetry_after_next_completion_reopens_control() {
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
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.animation_conflict_logged, Some(5));
        let seq = app.operator_runtime.last_telemetry_seq + 1;
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq,
                slide: 5,
                total: 10,
                click_index: Some(1),
                click_count: Some(2),
            }
        ));
        assert_eq!(app.operator_runtime.animation_conflict_logged, None);
        assert!(app.operator_runtime.animation_settled);
        assert!(
            app.operator_runtime_standalone_nav(1),
            "после запоздавшей телеметрии управление продолжается"
        );
    }

    #[test]
    fn next_completed_from_previous_generation_is_ignored() {
        let mut app = standalone_ppt_app(5, 0, Some(0), 10);
        set_animation_steps(&mut app, 5, 2, 10);
        app.operator_runtime.animation_wait_slide = Some(5);
        app.operator_runtime.animation_settle_at =
            Some(Instant::now() - Duration::from_millis(1000));
        app.operator_runtime.standalone_pending.push_back(1);
        app.ppt.host.test_set_current_generation(40);
        app.ppt.host.test_allow_next_checked();
        app.operator_runtime_process_standalone_pending(Instant::now());
        let fallback = app.operator_runtime.animation_fallback.unwrap();
        app.operator_runtime.ppt.as_mut().unwrap().gen = 41;
        assert!(!app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::NextCompleted {
                request_id: fallback.request_id,
                executed: true,
                result: Ok(()),
            }
        ));
        assert!(
            app.operator_runtime.animation_fallback.is_some(),
            "ответ старой сессии не меняет новое поколение"
        );
        app.operator_runtime_begin_close("test", Instant::now());
        assert!(app.operator_runtime.animation_fallback.is_none());
    }

    #[test]
    fn five_six_seven_fast_next_keep_every_intent() {
        for presses in [5usize, 6, 7] {
            let mut app = standalone_ppt_app(5, 0, Some(4), 10);
            for _ in 0..presses {
                assert!(
                    app.operator_runtime_standalone_nav(1),
                    "{presses} быстрых Next: нажатие принято"
                );
            }
            let calls = drain_backend_calls(&mut app, Instant::now());
            let expected = match presses {
                5 => vec![
                    (5, Some(1)),
                    (5, Some(2)),
                    (5, Some(3)),
                    (5, Some(4)),
                    (6, Some(0)),
                ],
                6 => vec![
                    (5, Some(1)),
                    (5, Some(2)),
                    (5, Some(3)),
                    (5, Some(4)),
                    (6, Some(0)),
                    (7, Some(0)),
                ],
                _ => vec![
                    (5, Some(1)),
                    (5, Some(2)),
                    (5, Some(3)),
                    (5, Some(4)),
                    (6, Some(0)),
                    (7, Some(0)),
                    (8, Some(0)),
                ],
            };
            assert_eq!(calls, expected, "{presses} быстрых Next доставлены по порядку");
        }
    }

    #[test]
    fn next_previous_next_and_repeated_positions_reach_backend_in_order() {
        let mut app = standalone_ppt_app(1, 0, Some(2), 10);
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(app.operator_runtime_standalone_nav(-1));
        assert!(app.operator_runtime_standalone_nav(1));
        let calls = drain_backend_calls(&mut app, Instant::now());
        assert_eq!(
            calls,
            vec![(1, Some(1)), (1, Some(0)), (1, Some(1))],
            "повторное посещение позиции не является дубликатом"
        );

        let mut app = standalone_ppt_app(1, 1, Some(2), 10);
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(app.operator_runtime_standalone_nav(-1));
        let calls = drain_backend_calls(&mut app, Instant::now());
        assert_eq!(
            calls,
            vec![(1, Some(2)), (2, Some(0)), (1, Some(-2))],
            "Next/Next/Previous сохраняет направление и конечную цель"
        );
    }

    #[test]
    fn visibility_error_keeps_runtime_and_hidden_navigation_does_not_show_window() {
        let mut app = standalone_ppt_app(1, 0, Some(4), 10);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.desired = Some(PptTarget { slide: 1, click: Some(1) });
            ppt.queued.push_back(PptTarget { slide: 1, click: Some(2) });
        }
        app.operator_runtime.visible = false;
        app.operator_runtime.visibility_policy_hidden = true;
        app.operator_runtime.state = OperatorRuntimeState::Hidden;
        app.operator_runtime.visibility_pending = Some((7, false));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::VisibilityConfirmed {
                request_id: 7,
                generation: 40,
                visible: false,
                result: Err("временная ошибка COM".into()),
            }
        ));
        let runtime = &app.operator_runtime;
        assert_eq!(runtime.state, OperatorRuntimeState::Hidden, "runtime не потерян");
        assert_eq!(runtime.ppt.as_ref().unwrap().hwnd, 0x1234);
        assert_eq!(
            runtime.ppt.as_ref().unwrap().desired,
            Some(PptTarget { slide: 1, click: Some(1) }),
            "очередь сохранена"
        );
        assert_eq!(
            runtime.ppt.as_ref().unwrap().queued.len(),
            1,
            "принятая последовательность сохранена"
        );
        assert!(runtime.visibility_retry_at.is_some(), "назначена повторная сверка");
        assert!(runtime.user_problem().is_none(), "нет текста о недоступном окне");

        // Навигация в Hidden не меняет политику видимости. В тестовой среде
        // нет настоящего HWND, поэтому дальше проверяется только политика.
        app.operator_runtime.ppt.as_mut().unwrap().hwnd = 0;
        assert!(app.operator_runtime_standalone_nav(1));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::Telemetry {
                seq: 1,
                slide: 1,
                total: 10,
                click_index: Some(3),
                click_count: Some(4),
            }
        ));
        assert!(!app.operator_runtime.visible);
        assert!(app.operator_runtime.visibility_policy_hidden);
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Hidden);

        app.operator_runtime.state = OperatorRuntimeState::Failed;
        app.operator_runtime.error = Some("окно потеряно".into());
        assert!(
            app.operator_runtime.user_problem().is_none(),
            "Failed не выводит длинное сообщение в рабочую строку"
        );
    }

    #[test]
    fn explicit_next_after_suppression_starts_new_operation() {
        let mut app = standalone_ppt_app(1, 0, Some(4), 10);
        {
            let ppt = app.operator_runtime.ppt.as_mut().unwrap();
            ppt.suppressed = Some(PptSuppression {
                target: PptTarget { slide: 1, click: Some(1) },
                reason: "no progress".into(),
                since: Instant::now(),
            });
            ppt.corrections = OPERATOR_PPT_MAX_CORRECTIONS;
        }
        app.operator_runtime.state = OperatorRuntimeState::Failed;
        assert!(app.operator_runtime_standalone_nav(1));
        let ppt = app.operator_runtime.ppt.as_ref().unwrap();
        assert!(ppt.suppressed.is_none());
        assert_eq!(ppt.corrections, 0);
        assert_eq!(
            ppt.desired,
            Some(PptTarget { slide: 1, click: Some(1) })
        );
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Visible);
    }

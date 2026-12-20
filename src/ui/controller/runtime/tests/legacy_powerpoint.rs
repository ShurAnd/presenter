use super::*;

    #[test]
    fn physical_arrow_edge_ignores_hold_and_detects_new_press() {
        assert_eq!(
            physical_arrow_edge(false, true, (false, false)).0,
            Some(ppt::NavAction::Next)
        );
        assert_eq!(
            physical_arrow_edge(false, true, (false, true)).0,
            None,
            "удержание и автоповтор не создают новую команду"
        );
        assert_eq!(
            physical_arrow_edge(true, false, (false, false)).0,
            Some(ppt::NavAction::Previous)
        );
        assert_eq!(
            physical_arrow_edge(false, true, (false, false)).1,
            (false, true)
        );
    }

    #[test]
    fn visibility_button_uses_confirmed_state_and_backoff_is_bounded() {
        let mut runtime = OperatorRuntime::default();
        runtime.ppt = Some(ppt_flow(1, 0, Some(2)));
        assert_eq!(visibility_backoff(1), Duration::from_millis(400));
        assert_eq!(visibility_backoff(2), Duration::from_millis(800));
        assert_eq!(visibility_backoff(8), OPERATOR_VISIBILITY_MAX_BACKOFF);
        runtime.visibility_confirmed = Some(true);
        assert_eq!(runtime.button_label(), "Скрыть");
        runtime.visibility_confirmed = Some(false);
        assert_eq!(runtime.button_label(), "Показать");
        runtime.visibility_confirmed = None;
        runtime.visibility_target = Some(false);
        assert_eq!(
            runtime.button_label(),
            "Скрыть",
            "ошибка Hide не превращает кнопку в Показать"
        );
        runtime.visibility_pending = Some((3, false));
        assert_eq!(runtime.button_label(), "Скрыть…");
        runtime.visibility_pending = Some((4, true));
        assert_eq!(runtime.button_label(), "Показать…");
    }

    #[test]
    fn failed_automatic_show_does_not_offer_show_for_visible_window() {
        let mut app = standalone_ppt_app(1, 0, Some(2), 10);
        app.operator_runtime.visible = true;
        app.operator_runtime.visibility_target = Some(true);
        app.operator_runtime.visibility_request_origin_user = false;
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.visibility_pending = Some((1, true));
        assert!(app.operator_runtime_on_ppt_event(
            40,
            &ppt::PptEvent::VisibilityConfirmed {
                request_id: 1,
                generation: 40,
                visible: true,
                result: Err("HWND не подтверждён".into()),
            }
        ));
        assert_eq!(app.operator_runtime.visibility_target, None);
        assert_eq!(
            app.operator_runtime.button_label(),
            "Скрыть",
            "неподтверждённый автоматический Show не выдаётся за фактический"
        );
    }

    #[test]
    fn repeated_visibility_failures_exhaust_without_fake_button_state() {
        let mut app = standalone_ppt_app(1, 0, Some(2), 10);
        app.operator_runtime.visible = false;
        app.operator_runtime.visibility_policy_hidden = true;
        app.operator_runtime.visibility_target = Some(false);
        app.operator_runtime.visibility_request_origin_user = true;
        app.operator_runtime.state = OperatorRuntimeState::Hidden;
        for request in 1..=OPERATOR_VISIBILITY_MAX_FAILURES {
            app.operator_runtime.visibility_pending = Some((u64::from(request), false));
            assert!(app.operator_runtime_on_ppt_event(
                40,
                &ppt::PptEvent::VisibilityConfirmed {
                    request_id: u64::from(request),
                    generation: 40,
                    visible: false,
                    result: Err("HWND не подтверждён".into()),
                }
            ));
        }
        assert!(app.operator_runtime.visibility_exhausted);
        assert_eq!(
            app.operator_runtime.button_label(),
            "Скрыть",
            "подпись не подтверждает несостоявшееся скрытие"
        );
        assert_ne!(app.operator_runtime.state, OperatorRuntimeState::Failed);
        assert!(app.operator_runtime.ppt.is_some(), "runtime сохранён");
        assert!(
            app.operator_runtime.visibility_retry_at.is_some(),
            "отложенная сверка не теряется"
        );
    }

    #[test]
    fn operator_ppt_absolute_target_replaces_pending_steps() {
        let mut ppt = ppt_flow(5, 0, Some(4));
        operator_ppt_set_target(&mut ppt, (6, Some(0)), Instant::now());
        assert!(ppt.desired.is_some());
        assert_eq!(ppt.queued.len(), 4);
        operator_ppt_set_target(&mut ppt, (8, None), Instant::now());
        assert_eq!(ppt.desired, Some(PptTarget { slide: 8, click: None }));
        assert!(
            ppt.queued.is_empty(),
            "явная новая цель не проигрывает старую последовательность"
        );
    }

    #[test]
    fn ppt_success_without_position_change_is_bounded_and_suppressed() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        for attempt in 1..=OPERATOR_PPT_MAX_NO_PROGRESS {
            let target = PptTarget { slide: 5, click: Some(attempt as i32) };
            ppt.desired = Some(target);
            ppt.in_flight = Some(OperatorPptFlight {
                request_id: attempt as u64,
                target,
                started_position: (Some(5), Some(0)),
                started_at: now,
                deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
                timed_out: false,
            });
            let outcome = operator_ppt_completed(
                &mut ppt,
                attempt as u64,
                &Ok(()),
                now + Duration::from_millis(attempt as u64 * 10),
            );
            if attempt < OPERATOR_PPT_MAX_NO_PROGRESS {
                assert!(!outcome.suppressed);
                assert_eq!(ppt.no_progress, attempt);
                assert!(ppt.retry_at.is_some());
            } else {
                assert!(outcome.suppressed);
                assert!(outcome.error.is_some());
                assert!(ppt.suppressed.is_some());
                assert!(ppt.desired.is_none());
                assert!(ppt.queued.is_empty());
                assert!(ppt.retry_at.is_none());
            }
        }
        assert_eq!(ppt.slide, Some(5), "позиция не была придумана");
        assert_eq!(ppt.click, Some(0));
    }

    #[test]
    fn ppt_reaching_target_clears_suppression_and_recovers() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        let target = PptTarget { slide: 5, click: Some(1) };
        ppt.suppressed = Some(PptSuppression {
            target,
            reason: "timeout".into(),
            since: now,
        });
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 9,
            target,
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
            timed_out: true,
        });
        ppt.click = Some(1);
        ppt.animation_slide = Some(5);
        let outcome = operator_ppt_completed(&mut ppt, 9, &Ok(()), now);
        assert!(outcome.recovered);
        assert!(ppt.suppressed.is_none());
        assert_eq!(ppt.no_progress, 0);
    }

    #[test]
    fn ppt_timeout_suppresses_unreachable_target_and_keeps_explicit_recovery() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        let target = PptTarget { slide: 5, click: Some(1) };
        ppt.in_flight = Some(OperatorPptFlight {
            request_id: 11,
            target,
            started_position: (Some(5), Some(0)),
            started_at: now,
            deadline: now + Duration::from_millis(1),
            timed_out: false,
        });
        assert_eq!(
            operator_ppt_take_timeout(&mut ppt, now + Duration::from_secs(5)),
            Some((target, 5000))
        );
        assert!(ppt.suppressed.is_some());
        assert!(ppt.desired.is_none());
        assert!(operator_ppt_take_timeout(&mut ppt, now + Duration::from_secs(6)).is_none());
        // Позднее завершение без прогресса не запускает новую серию.
        let outcome = operator_ppt_completed(
            &mut ppt,
            11,
            &Ok(()),
            now + Duration::from_secs(7),
        );
        assert!(!outcome.suppressed);
        assert!(ppt.suppressed.is_some());
    }

    #[test]
    fn repeated_pos_does_not_reset_suppressed_failed_state() {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        let mut flow = ppt_flow(5, 0, Some(4));
        flow.gen = 300;
        flow.suppressed = Some(PptSuppression {
            target: PptTarget { slide: 5, click: Some(1) },
            reason: "no progress".into(),
            since: Instant::now(),
        });
        app.operator_runtime.ppt = Some(flow);
        app.operator_runtime.state = OperatorRuntimeState::Failed;
        assert!(app.operator_runtime_on_ppt_event(300, &ppt::PptEvent::Pos(5, 10)));
        assert_eq!(
            app.operator_runtime.state,
            OperatorRuntimeState::Failed,
            "одинаковый Pos не снимает защиту от недостижимой цели"
        );
    }

    #[test]
    fn standalone_show_opens_without_fleet_group_and_closes_cleanly() {
        let mut app = crate::test_support::test_app();
        app.cfg.operator_show_material = true;
        let item = image_item(&mut app, 901);
        assert!(app.show.active().is_none());
        assert!(app.operator_runtime_open_standalone(item));
        app.application_pump();
        assert!(app.show.active().is_none(), "фиктивная группа не создана");
        assert!(app.operator_runtime.standalone);
        let material = app.operator_runtime.material.as_ref().unwrap();
        assert_eq!(material.group_id, 0);
        assert!(material.standalone);
        assert_eq!(material.kind, MaterialKind::Image);
        let position = app.operator_runtime_local_position().unwrap();
        assert_eq!((position.slide, position.total), (1, Some(1)));
        assert!(!app.operator_runtime_standalone_nav(1), "у изображения нет страниц");
        app.operator_runtime_toggle_visibility();
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Hidden);
        app.operator_runtime_toggle_visibility();
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Visible);
        app.operator_runtime_close_material("test_close");
        assert!(app.operator_runtime.is_closing());
        app.operator_runtime_tick(Instant::now());
        assert!(!app.operator_runtime.is_closing());
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Idle);
    }

    #[test]
    fn oscillating_position_does_not_reset_total_correction_budget() {
        let now = Instant::now();
        let mut ppt = ppt_flow(5, 0, Some(4));
        let target = PptTarget { slide: 5, click: Some(4) };
        let mut request = 100u64;
        for step in 0..40 {
            let click = if step % 2 == 0 { 1 } else { 2 };
            ppt.click = Some(click);
            ppt.animation_slide = Some(5);
            request += 1;
            ppt.in_flight = Some(OperatorPptFlight {
                request_id: request,
                target,
                started_position: (Some(5), Some(0)),
                started_at: now,
                deadline: now + OPERATOR_PPT_REQUEST_TIMEOUT,
                timed_out: false,
            });
            let outcome = operator_ppt_completed(&mut ppt, request, &Ok(()), now);
            if outcome.suppressed {
                break;
            }
        }
        assert!(ppt.suppressed.is_some(), "циклические коррекции ограничены");
        assert!(
            ppt.corrections > 0,
            "колебание 1-2-1 не считается прогрессом"
        );
        assert!(ppt.correction_started.is_some());
    }

    #[test]
    fn stale_visibility_confirmation_does_not_change_new_request() {
        let mut app = crate::test_support::test_app();
        let mut flow = ppt_flow(1, 0, None);
        flow.gen = 20;
        flow.hwnd = 0x1234;
        app.operator_runtime.ppt = Some(flow);
        app.operator_runtime.state = OperatorRuntimeState::Visible;
        app.operator_runtime.visibility_pending = Some((5, false));
        assert!(app.operator_runtime_on_ppt_event(
            20,
            &ppt::PptEvent::VisibilityConfirmed {
                request_id: 4,
                generation: 20,
                visible: false,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Visible);
        assert_eq!(app.operator_runtime.visibility_pending, Some((5, false)));
        assert!(app.operator_runtime_on_ppt_event(
            20,
            &ppt::PptEvent::VisibilityConfirmed {
                request_id: 5,
                generation: 20,
                visible: false,
                result: Ok(()),
            }
        ));
        assert_eq!(app.operator_runtime.state, OperatorRuntimeState::Hidden);
        assert_eq!(app.operator_runtime.visibility_confirmed, Some(false));
    }

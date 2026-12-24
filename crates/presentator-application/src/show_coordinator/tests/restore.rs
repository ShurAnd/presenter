use super::*;

    #[test]
    fn second_pse_to_native_transition_opens_native_and_restores_latest_target() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Pse)]),
        );
        c.on_status("a", &second_pse_status(10, 2, 0, 1), now);
        let mut id = 400;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().expect("close second_pse");
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert_eq!(plan.transition_open.len(), 1);
        let open = &plan.transition_open[0];
        assert_eq!(open.display_mode, DisplayMode::Native);
        assert_eq!(open.slide, None, "Native открывается без PSE-позиции");
        let new_show = open.show_id;
        let mut shown = status(new_show, 1, open.operation_id, 3);
        shown.session_id = 1;
        let _plan = c.on_status_reconciled("a", &shown, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Navigating);
        let plan = c.sync_transition_targets(now, &mut next);
        assert_eq!(plan.commands.len(), 1, "после Native Open отправляется цель 2");
        let goto = &plan.commands[0];
        assert_eq!(goto.position, ShowPosition::Indexed(2));
        let mut confirmed = status(new_show, 2, goto.operation_id, 4);
        confirmed.session_id = 1;
        c.on_status_reconciled("a", &confirmed, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Native));
        assert!(participant.display_transition.is_none());
        assert_eq!(participant.state(2), SlideSyncState::Synchronized);
    }

    #[test]
    fn stale_idle_cannot_forget_retired_show_and_new_idle_releases_it() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 5), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        let mut idle = status(10, 2, 400, 4);
        idle.phase = PresentationPhase::Idle;
        idle.current_slide = None;
        idle.total_slides = None;
        c.on_status("a", &idle, now);
        assert_eq!(c.retired().count(), 1, "запоздалый статус не доказывает закрытие");
        idle.state_seq = 6;
        c.on_status("a", &idle, now);
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn rejected_open_b_keeps_retired_a_and_close_retries_after_partial_failure() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 30), seed("b", 40)]);
        let mut failed = status(30, 1, 500, 2);
        failed.file = Some(other_file());
        failed.phase = PresentationPhase::Failed;
        failed.current_slide = None;
        failed.total_slides = None;
        failed.error = Some("B rejected".into());
        c.on_status("a", &failed, now);
        assert_eq!(c.active().unwrap().participants["a"].phase, PresentationPhase::Failed);
        assert_eq!(c.retired().count(), 2, "фактические A и B сохранены");
        // Отказ B не освобождает прежний Shown A.
        assert!(c.retired().any(|old| old.participant.show_id == 10 && old.participant.current_position == position(3)));
        let close = c.close_active();
        assert!(close.close.iter().any(|command| command.show_id == 10));
        // Частичный успех: один подтвердил, второй офлайн.
        c.on_status("a", &idle_without_file(10, 600, 3), now);
        c.on_offline("b", 1);
        assert!(c.active().is_some(), "неподтверждённый показ не забыт");
        let retry = c.close_active();
        assert!(retry.close.iter().any(|command| command.show_id == 30),
            "неподтверждённая новая операция B повторяется");
        assert!(!retry.close.iter().any(|command| command.show_id == 20),
            "офлайн-участнику команда не отправляется");
        let mut b_idle = idle_without_file(20, 601, 4);
        b_idle.session_id = 1;
        c.on_status("b", &b_idle, now);
        assert!(c.active().is_some(), "B30 ещё не подтвердила завершение");
        c.on_status("a", &idle_without_file(30, 602, 5), now);
        let mut b_final = idle_without_file(40, 603, 6);
        b_final.session_id = 1;
        c.on_status("b", &b_final, now);
        assert!(c.active().is_none());
        assert_eq!(c.retired().count(), 0);
        let repeated = c.close_active();
        assert!(repeated.close.is_empty() && !repeated.close_local, "повторный Close безопасен");
    }

    #[test]
    fn excluded_agent_retired_close_works_while_active_group_is_closing() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        c.on_offline("a", 1);
        // A исключён из новой группы и остаётся offline в момент Close.
        c.start(2, other_file(), vec![seed("b", 30)]);
        c.close_active();
        assert!(c.active().unwrap().closing);
        c.authorize_session("a", 2);
        let mut id = 1160;
        let mut next = || { id += 1; id };
        let closes = c.retired_close_requests(now, &mut next);
        assert_eq!(closes.len(), 1, "закрытие активной группы не блокирует retired A");
        assert_eq!(closes[0].agent_id, "a");
        assert_eq!(closes[0].show_id, 10);
        assert_eq!(closes[0].session_id, 2);
    }

    #[test]
    fn failed_retired_close_send_has_limited_retry() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("b", 30)]);
        c.authorize_session("a", 2);
        let mut id = 1170;
        let mut next = || { id += 1; id };

        let first = c.retired_close_requests(now, &mut next);
        assert_eq!(first.len(), 1);
        c.on_retired_close_failed(&first[0], now);
        assert!(c.retired_close_requests(now, &mut next).is_empty(), "повтор ждёт задержку");

        let second = c.retired_close_requests(now + RECOVERY_RETRY_DELAY, &mut next);
        assert_eq!(second.len(), 1);
        assert_ne!(second[0].operation_id, first[0].operation_id);
        c.on_retired_close_failed(&second[0], now + RECOVERY_RETRY_DELAY);

        let third = c.retired_close_requests(now + RECOVERY_RETRY_DELAY * 2, &mut next);
        assert_eq!(third.len(), 1);
        c.on_retired_close_failed(&third[0], now + RECOVERY_RETRY_DELAY * 2);

        assert!(c.retired_close_requests(now + RECOVERY_RETRY_DELAY * 3, &mut next).is_empty(),
            "после лимита автоматический повтор прекращается");
        assert!(c.retired().next().unwrap().participant.error.as_deref()
            .is_some_and(|error| error.contains("вручную")));
    }

    #[test]
    fn return_agent_request_reopens_once_and_restores_latest_target() {
        let mut c = coordinator(true);
        let now = Instant::now();
        let mut id = 1500;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        let navigation = c.go_to(4, now, &mut next).unwrap();
        for command in navigation.commands {
            c.on_status(&command.agent_id, &status(command.show_id, 4, command.operation_id, 2), now);
        }
        c.on_status("a", &idle_without_file(10, 0, 3), now);
        let intent = c.active().unwrap().intent_seq;
        c.request_return("a", 1, 10, intent).unwrap();
        c.request_return("a", 1, 10, intent).unwrap();
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].agent_id, "a");
        assert_eq!(requests[0].file.sha256, file().sha256);
        let open = c.recover_open(&requests[0], now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert!(c.recover_open(&requests[0], now, &mut next).open.is_empty(), "повтор не создаёт второй Open");
        let operation = open.open[0].operation_id;
        let shown = status(10, 1, operation, 4);
        let goto = c.on_status_reconciled("a", &shown, now, &mut next);
        assert_eq!(goto.commands.len(), 1);
        assert_eq!(goto.commands[0].position, ShowPosition::Indexed(4));
        let done = status(10, 4, goto.commands[0].operation_id, 5);
        c.on_status_reconciled("a", &done, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(!participant.locally_closed);
        assert!(participant.recovery.is_none());
        assert!(c.return_state("a").is_none());
        assert_eq!(c.active().unwrap().participants["b"].phase, PresentationPhase::Shown);
        assert!(c.active().unwrap().participants["b"].recovery.is_none());
    }

    #[test]
    fn return_controller_restore_and_sync_only_affect_participants() {
        let mut c = coordinator(true);
        let now = Instant::now();
        let mut id = 1700;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.commands.is_empty(), "обычная синхронизация не переоткрывает закрытый показ");
        assert!(c.recovery_requests().is_empty());
        c.restore_agent("a").unwrap();
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].agent_id, "a");
        assert!(c.restore_agent("c").is_err(), "постороннее устройство не включается в мероприятие");
        c.on_status("b", &idle_without_file(20, 0, 3), now);
        c.restore_agent("b").unwrap();
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().any(|request| request.agent_id == "b"));
        assert_eq!(c.active().unwrap().participants["a"].recovery.as_ref().unwrap().open_attempts, 0,
            "восстановление b не перезапускает уже ожидающий показ a");

        let image = FileMeta { sha256: "c".repeat(64), size: 3, name: "image.png".into() };
        let mut images = ShowCoordinator::default();
        images.start(5, image.clone(), vec![seed("a", 30), seed("b", 40)]);
        for (agent, show) in [("a", 30), ("b", 40)] {
            let mut shown = status(show, 1, 0, 1);
            shown.file = Some(image.clone());
            shown.current_slide = None;
            images.on_status(agent, &shown, now);
        }
        let mut idle = idle_without_file(30, 0, 2);
        idle.file = Some(image);
        images.on_status("a", &idle, now);
        let plan = images.synchronize(now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        images.restore_agent("a").unwrap();
        let requests = images.recovery_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].agent_id, "a");
        assert_eq!(requests[0].intent_seq, images.active().unwrap().intent_seq);
    }

    #[test]
    fn loss_during_native_to_second_pse_restores_desired_second_pse() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Native);
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 2400;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        assert!(c.begin_transition_close("a", now, &mut next).unwrap().is_some());
        c.authorize_session("a", 2);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.display_transition.is_none(), "старый переход инвалидирован");
        assert_eq!(participant.display_mode, DisplayMode::Pse);
        assert!(participant.recovery.as_ref().unwrap().resume_transition);
        let mut idle = idle_without_file(10, 0, 1);
        idle.session_id = 2;
        c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(!c.active().unwrap().participants["a"].locally_closed);
        let request = c.recovery_requests().pop().expect("PSE recovery");
        assert_eq!(request.display_mode, DisplayMode::Pse);
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Pse);
    }

    #[test]
    fn loss_during_second_pse_to_native_restores_desired_native() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Pse);
        c.on_status("a", &second_pse_status(10, 2, 0, 1), now);
        let mut id = 2500;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        assert!(c.begin_transition_close("a", now, &mut next).unwrap().is_some());
        c.authorize_session("a", 2);
        assert_eq!(c.active().unwrap().participants["a"].display_mode, DisplayMode::Native);
        let mut idle = idle_without_file(10, 0, 1);
        idle.session_id = 2;
        c.on_status_reconciled("a", &idle, now, &mut next);
        let request = c.recovery_requests().pop().expect("Native recovery");
        assert_eq!(request.display_mode, DisplayMode::Native);
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Native);
    }

    #[test]
    fn restored_retired_runtime_is_closed_after_authorization() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            7_402,
            file(),
            vec![restored_seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        c.restore_active_state(ShowPosition::Indexed(3), Some(10), Some(Instant::now()), false);
        c.restore_participant("a", 10, false);
        c.restore_retired_show("b", 44, other_file());
        c.authorize_session("b", 5);
        let now = Instant::now();
        let mut id = 9500;
        let mut next = || {
            id += 1;
            id
        };
        let close = c.retired_close_requests(now, &mut next);
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].agent_id, "b");
        assert_eq!(close[0].show_id, 44);
        assert_eq!(close[0].position, ShowPosition::NotApplicable);
    }

    #[test]
    fn restored_timer_keeps_elapsed_across_reboot() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            7_403,
            file(),
            vec![restored_seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        c.restore_active_state_elapsed(
            ShowPosition::Indexed(3),
            Some(10),
            Some(Instant::now()),
            Some(Duration::from_secs(90)),
            false
        );
        let elapsed = c.started_elapsed(Instant::now()).unwrap();
        assert!(elapsed >= Duration::from_secs(90));
        assert!(elapsed < Duration::from_secs(92));
    }

    #[test]
    fn restored_mode_mismatch_uses_display_transition_without_open() {
        let (mut c, now) = restored_group();
        let mut next = || 9700;
        let plan = c.on_status_reconciled("b", &status(20, 3, 0, 1), now, &mut next);
        assert!(plan.open.is_empty());
        assert!(plan.commands.is_empty());
        let participant = &c.active().unwrap().participants["b"];
        assert!(participant.display_transition.is_some());
        assert_eq!(
            participant.display_transition.as_ref().unwrap().phase,
            DisplayTransitionPhase::Preparing
        );
    }

    #[test]
    fn saved_material_change_replaces_known_retired_runtime() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            7_404,
            other_file(),
            vec![restored_seed("a", 30)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        c.restore_active_state(ShowPosition::Indexed(2), Some(10), Some(Instant::now()), false);
        c.restore_participant("a", 30, false);
        c.restore_retired_show("a", 10, file());
        c.authorize_session("a", 1);
        let now = Instant::now();
        let mut next = || 9900;
        let plan = c.on_status_reconciled("a", &status(10, 1, 0, 1), now, &mut next);
        assert!(plan.open.is_empty(), "старый runtime сначала известен как retired");
        assert_eq!(plan.close.len(), 1);
        c.on_status_reconciled("a", &idle_without_file(10, plan.close[0].operation_id, 2), now, &mut next);
        assert!(c.recovery_requests().iter().any(|request| {
            request.agent_id == "a" && request.show_id == 30 && request.file == other_file()
        }));
        let mut new_shown = status(30, 2, 0, 2);
        new_shown.file = Some(other_file());
        let plan = c.on_status_reconciled("a", &new_shown, now, &mut next);
        assert!(plan.open.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn restored_closing_group_sends_close_without_open() {
        let (mut c, now) = restored_group();
        c.restore_active_state(
            ShowPosition::Indexed(3),
            Some(10),
            Some(Instant::now()),
            true
        );
        let mut id = 9600;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.on_status_reconciled("a", &status(10, 3, 0, 2), now, &mut next);
        assert!(plan.open.is_empty());
        assert_eq!(plan.close.len(), 1);
        assert_eq!(plan.close[0].show_id, 10);
    }

    #[test]
    fn restored_animation_waits_for_explicit_operator_step() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_slide_animation_capability("a", true);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        c.restore_active_state_elapsed_click(
            ShowPosition::Indexed(2),
            Some(10),
            None,
            None,
            false,
            Some(2),
            Some(3)
        );
        assert_eq!(c.active().unwrap().target_click, None);
        assert_eq!(c.active().unwrap().restore_click, Some(2));
        let mut id = 4400;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(2));
        assert_eq!(c.active().unwrap().restore_click, None);
        assert!(plan.commands.iter().all(|command| command.click_index == Some(2)));
        assert!(plan
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Восстановлен сохранённый шаг")));
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(3));
        assert!(plan.commands.iter().all(|command| command.click_index == Some(3)));
    }

    #[test]
    fn restore_8_8_applies_saved_click_without_full_slide_reset() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_slide_animation_capability("a", true);
        c.on_status("a", &status_click(10, 2, 1, 3, 0, 1), now);
        c.restore_active_state_elapsed_click(
            ShowPosition::Indexed(2),
            Some(10),
            None,
            None,
            false,
            Some(2),
            Some(3)
        );
        let mut id = 4600;
        let mut next = || { id += 1; id };
        let plan = c.restore_agent_at("a", now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(2));
        assert_eq!(
            plan.commands[0].click_index,
            Some(2),
            "Restore применяет шаг без сброса слайда в начало"
        );
        assert_eq!(c.active().unwrap().target_click, Some(2));
        assert_eq!(c.active().unwrap().restore_click, None);
    }

    #[test]
    fn individual_restore_does_not_touch_other_participant() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        let mut id = 8070;
        let mut next = || { id += 1; id };
        let plan = c.restore_agent_at("b", now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "здоровый b не перенавигается");
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert!(c.restore_result("a").is_none());
    }

    #[test]
    fn image_restore_single_position_reaches_terminal_success() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let image = FileMeta {
            sha256: "i".repeat(64),
            size: 42,
            name: "image.png".into(),
        };
        c.start(1, image.clone(), vec![seed("a", 10)]);
        let mut shown = status(10, 1, 1, 1);
        shown.file = Some(image);
        shown.current_slide = None;
        shown.focus = PresentationFocus::NotApplicable;
        c.on_status("a", &shown, now);
        let mut id = 8200;
        let plan = c
            .restore_agent_at("a", now, &mut || {
                id += 1;
                id
            })
            .unwrap();
        assert!(plan.commands.is_empty());
        assert_eq!(
            c.restore_result("a").unwrap().outcome,
            RestoreOutcome::AlreadyHealthy
        );
        assert!(!c.restore_running());
    }

    #[test]
    fn excluded_agent_never_receives_restore_open() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.start(2, file(), vec![seed("a", 30)]);
        c.on_status("a", &status(30, 1, 0, 1), now);
        let mut id = 8090;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.iter().all(|command| command.agent_id != "b"));
        assert!(plan.open.iter().all(|command| command.agent_id != "b"));
        assert!(c.recovery_requests().iter().all(|command| command.agent_id != "b"));
        assert!(c.restore_result("b").is_none());
    }

    #[test]
    fn material_change_invalidates_restore_operation() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 8110;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        c.start(2, other_file(), vec![seed("a", 30)]);
        assert!(c.restore_result("a").is_none());
        assert!(c.recovery_requests().is_empty());
        c.on_status("a", &status(10, 1, 0, 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
    }

    #[test]
    fn close_during_restore_cancels_operation_without_reopen() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 8120;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        c.close_active();
        assert!(c.restore_result("a").is_none());
        assert!(c.restore_all(now, &mut next).is_err());
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn manual_restore_and_auto_recovery_share_one_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8230;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);

        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let plan = c.on_status_reconciled("a", &initial, now, &mut next);
        assert!(plan.open.is_empty());
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 1, "автоматическое восстановление не дублирует Open");
        let open = c.recover_open(&requests[0], now, &mut next);
        assert_eq!(open.open.len(), 1);
        c.restore_tick(now);
        assert_eq!(
            c.recovery_requests().len(),
            0,
            "ручная операция не создаёт второй Open после отправки recovery Open"
        );
        assert_eq!(
            c.restore_result("a").map(|result| result.outcome),
            Some(RestoreOutcome::InProgress)
        );
    }

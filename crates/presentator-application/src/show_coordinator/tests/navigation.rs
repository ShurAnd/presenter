use super::*;

    #[test]
    fn raster_status_is_visible_and_uses_a_longer_transition_timeout() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Raster));
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.go_to(2, now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1);
        let pending = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert!(
            pending.deadline >= now + Duration::from_secs(20),
            "передача PNG не должна обрываться таймаутом COM-навигации"
        );
    }

    #[test]
    fn manual_sync_does_not_force_matching_raster_goto() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        let mut id = 200;
        let mut next = || { id += 1; id };
        assert!(c.go_to(1, now, &mut next).unwrap().commands.is_empty());
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.commands.is_empty(), "Raster уже на целевом слайде");
    }

    #[test]
    fn local_escape_during_transition_does_not_open_new_runtime() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 600;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let local_idle = idle_without_file(10, 999, 2);
        let plan = c.on_status_reconciled("a", &local_idle, now, &mut next);
        assert!(plan.transition_open.is_empty(), "локальный Escape не открывает новый runtime");
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.locally_closed);
        assert_eq!(participant.display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);
    }

    #[test]
    fn failed_transition_preserves_old_show_and_can_be_retried() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        c.fail_transition("a", "PNG не готов".into());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.show_id, 10, "старый runtime не закрыт");
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Native));
        assert_eq!(participant.display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);
        assert_eq!(participant.state(2), SlideSyncState::OutOfSync);
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Preparing);
    }

    #[test]
    fn native_action_sequence_keeps_every_intent() {
        use presentator_fleet::protocol::NativeAction;
        let mut c = coordinator(false);
        let now = Instant::now();
        c.update_native_action_capability("a", true);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 9800;
        let mut next = || { id += 1; id };
        let actions = [
            NativeAction::Next,
            NativeAction::Next,
            NativeAction::Previous,
            NativeAction::Next,
        ];
        let mut operations = Vec::new();
        for action in actions {
            let plan = c.native_action(action.clone(), now, &mut next).unwrap();
            assert_eq!(plan.native_actions.len(), 1);
            assert!(plan.commands.is_empty());
            assert_eq!(plan.native_actions[0].action, action);
            operations.push(plan.native_actions[0].operation_id);
            c.on_status(
                "a",
                &status(10, 1, plan.native_actions[0].operation_id, operations.len() as u64 + 1),
                now,
            );
        }
        assert_eq!(operations.len(), 4);
        assert!(operations.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn native_action_syncs_raster_only_after_slide_change() {
        use presentator_fleet::protocol::NativeAction;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            7700,
            file(),
            vec![seed("native", 20), seed("raster", 30)]
        );
        c.active
            .as_mut()
            .unwrap()
            .participants
            .get_mut("raster")
            .unwrap()
            .display_mode = DisplayMode::Raster;
        c.update_native_action_capability("native", true);
        let mut native = status(20, 1, 0, 1);
        native.click_index = Some(0);
        native.click_count = Some(3);
        let mut raster = status(30, 1, 0, 1);
        raster.display_mode = DisplayMode::Raster;
        c.on_status("native", &native, now);
        c.on_status("raster", &raster, now);
        let mut id = 9700;
        let mut next = || { id += 1; id };
        let plan = c.native_action(NativeAction::Next, now, &mut next).unwrap();
        assert_eq!(plan.native_actions.len(), 1);
        assert!(plan.commands.is_empty());
        let op = plan.native_actions[0].operation_id;
        let mut actual = status(20, 2, op, 2);
        actual.operation_id = op;
        actual.click_index = Some(0);
        actual.click_count = Some(2);
        let plan = c.on_status("native", &actual, now);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].agent_id, "raster");
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(2));
    }

    #[test]
    fn next_prev_and_absolute_navigation_use_target_not_actual_position() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1, "уже подтверждённый слайд не требует COM");
        assert_eq!(plan.commands[0].position, 2);
        assert_eq!(plan.commands[0].agent_id, "a");
        c.on_status("b", &status(20, 2, 101, 2), now);
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 2);
        assert!(plan.commands.iter().all(|command| command.position == 3));
        let plan = c.prev(now, &mut next).unwrap();
        assert!(plan.commands.iter().all(|command| command.position == 2));
        assert!(c.go_to(0, now, &mut next).is_err());
        assert!(c.go_to(11, now, &mut next).is_err());
    }

    #[test]
    fn missed_transition_is_repaired_by_absolute_next_or_manual_sync() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        let mut id = 0;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 2);
        c.on_status("a", &status(10, 2, 1, 2), now);
        assert_eq!(c.sync_summary(), Some((1, 2)));
        c.expire(now + Duration::from_secs(6));
        let plan = c.synchronize(now + Duration::from_secs(6), &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1, "команда нужна только участнику с ошибкой/тайм-аутом");
        assert_eq!(plan.commands[0].agent_id, "b");
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(2));
        for (index, command) in plan.commands.iter().enumerate() {
            c.on_status(
                &command.agent_id,
                &status(command.show_id, 2, command.operation_id, 3 + index as u64),
                now,
            );
        }
        assert_eq!(c.sync_summary(), Some((2, 2)));
        let plan = c.next(now, &mut next).unwrap();
        assert!(plan.commands.iter().all(|command| command.position == 3));
    }

    #[test]
    fn local_agent_change_does_not_drive_other_agent() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("a", &status(10, 4, 0, 2), now);
        assert_eq!(c.active().unwrap().target_slide, 1);
        assert_eq!(c.active().unwrap().participants["b"].current_position,
            position(1));
        assert_eq!(c.sync_summary(), Some((1, 2)));
    }

    #[test]
    fn rapid_navigation_keeps_latest_target_and_stale_operation_does_not_complete_it() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 0;
        let mut next = || { id += 1; id };
        for target in 2..=5 {
            c.go_to(target, now, &mut next).unwrap();
        }
        let pending = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert_eq!(pending.target_slide, 5);
        let operation = pending.operation_id;
        c.on_status("a", &status(10, 3, operation - 1, 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        c.on_status("a", &status(10, 5, operation, 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
    }

    #[test]
    fn ten_agents_navigate_independently_and_one_failure_does_not_block_others() {
        let mut c = ShowCoordinator::default();
        let seeds: Vec<ParticipantSeed> = (0..10)
            .map(|index| seed(&format!("agent-{index}"), 10 + index))
            .collect();
        c.start(1, file(), seeds);
        let now = Instant::now();
        for index in 0..10u64 {
            c.on_status(&format!("agent-{index}"), &status(10 + index, 1, 0, 1), now);
        }
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 10);
        assert!(plan.commands.iter().all(|command| command.position == 2));
        let failed = plan.commands[3].clone();
        c.on_reject(&failed.agent_id, failed.session_id, failed.operation_id, "COM busy".into());
        let repair = c.synchronize(now, &mut next).unwrap();
        assert_eq!(repair.commands.len(), 1, "команда только участнику с ошибкой");
        assert!(repair
            .commands
            .iter()
            .any(|command| command.agent_id == failed.agent_id));
        for (index, command) in plan
            .commands
            .iter()
            .enumerate()
            .filter(|(_, command)| command.agent_id != failed.agent_id)
        {
            c.on_status(
                &command.agent_id,
                &status(command.show_id, 2, command.operation_id, 20 + index as u64),
                now,
            );
        }
        c.on_status(
            &failed.agent_id,
            &status(failed.show_id, 2, repair.commands[0].operation_id, 40),
            now,
        );
        assert_eq!(c.sync_summary(), Some((10, 10)));
        assert_eq!(c.close_active().close.len(), 10);
    }

    #[test]
    fn fast_seven_eight_seven_keeps_latest_target_and_overrides_inflight() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 7, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let first = c.go_to(8, now, &mut next).unwrap();
        assert_eq!(first.commands.len(), 1);
        assert_eq!(first.commands[0].position, 8);
        let operation_eight = first.commands[0].operation_id;
        let back = c.go_to(7, now, &mut next).unwrap();
        assert_eq!(back.commands.len(), 1, "возврат к известному слайду не отбрасывается");
        assert_eq!(back.commands[0].position, 7);
        assert_ne!(back.commands[0].operation_id, operation_eight);
        let operation_seven = back.commands[0].operation_id;
        // Запоздавший результат перехода на 8 не завершает новую операцию.
        let stale = c.on_status("a", &status(10, 8, operation_eight, 2), now);
        assert!(stale.commands.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().target_slide, 7);
        assert_ne!(c.active().unwrap().participants["a"].state(7), SlideSyncState::Synchronized);
        c.on_status("a", &status(10, 7, operation_seven, 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert_eq!(c.active().unwrap().participants["a"].state(7), SlideSyncState::Synchronized);
    }

    #[test]
    fn one_two_three_two_one_never_loses_latest_target() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let mut operations = Vec::new();
        for target in [2, 3, 2, 1] {
            let plan = c.go_to(target, now, &mut next).unwrap();
            let command = plan.commands.last().expect("each change sends the latest target");
            assert_eq!(command.position, target);
            operations.push(command.operation_id);
            assert_eq!(c.active().unwrap().target_slide, target);
        }
        assert_eq!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().target_slide, 1);
        // Промежуточные подтверждения другого слайда не отменяют цель 1.
        c.on_status("a", &status(10, 2, operations[0], 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        c.on_status("a", &status(10, 1, *operations.last().unwrap(), 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert_eq!(c.active().unwrap().participants["a"].state(1), SlideSyncState::Synchronized);
    }

    #[test]
    fn manual_sync_sends_only_the_three_of_many_that_are_out_of_sync() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let seeds: Vec<ParticipantSeed> = (0..24)
            .map(|index| seed(&format!("agent-{index}"), 100 + index))
            .collect();
        c.start(1, file(), seeds);
        for index in 0..24u64 {
            c.on_status(&format!("agent-{index}"), &status(100 + index, 5, 0, 1), now);
        }
        let mut id = 10_000;
        let mut next = || { id += 1; id };
        c.go_to(5, now, &mut next).unwrap();
        for index in 0..3u64 {
            c.active
                .as_mut()
                .unwrap()
                .participants
                .get_mut(&format!("agent-{index}"))
                .unwrap()
                .current_position = position(4);
        }
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 3);
        assert!(sync.commands.iter().all(|command| command.position == ShowPosition::Indexed(5)));
        assert!(sync.media.is_empty() && sync.open.is_empty() && sync.video.is_empty());
        assert_eq!(c.sync_correction_count(), 0, "команды уже стоят в ожидании");
        assert_eq!(c.sync_summary(), Some((21, 24)));
        assert!(c.synchronize(now, &mut next).unwrap().commands.is_empty(),
            "повторное нажатие не дублирует корректные команды");
    }

    #[test]
    fn manual_sync_after_timeout_retries_unconfirmed_transition() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        let stale_operation = plan.commands[0].operation_id;
        c.expire(now + Duration::from_secs(6));
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.pending.is_some(), "тайм-аут не завершает операцию");
        assert!(participant.inflight.is_some(), "тайм-аут не освобождает COM-переход");
        let retry = c.synchronize(now + Duration::from_secs(6), &mut next).unwrap();
        assert_eq!(retry.commands.len(), 1);
        assert_ne!(retry.commands[0].operation_id, stale_operation);
        // Запоздавший успех старой операции не выдаётся за результат новой.
        c.on_status("a", &status(10, 2, stale_operation, 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        c.on_status("a", &status(10, 2, retry.commands[0].operation_id, 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn idle_without_file_releases_confirmed_show_but_not_arbitrary_idle() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        assert_eq!(c.retired().count(), 1);
        // Произвольный Idle другого show_id не освобождает прежний показ.
        c.on_status("a", &idle_without_file(99, 400, 2), now);
        assert_eq!(c.retired().count(), 1);
        // Подтверждённый Idle без FileMeta с тем же show_id — доказательство.
        c.on_status("a", &idle_without_file(10, 401, 3), now);
        assert_eq!(c.retired().count(), 0);
        c.on_status("a", &idle_without_file(20, 402, 4), now);
        assert!(c.active().is_some(), "локальный Idle не завершает мероприятие");
        assert!(c.active().unwrap().participants["a"].locally_closed);
        c.close_active();
        assert!(c.active().is_none(), "явное завершение оператором снимает уже закрытую группу");
    }

    #[test]
    fn sync_state_is_only_for_confirmed_shown_slide() {
        fn participant(phase: PresentationPhase) -> Participant {
            let mut participant = Participant::new(seed("a", 10), DisplayMode::Native);
            participant.phase = phase;
            participant.actual_display_mode = (phase != PresentationPhase::Idle)
                .then_some(DisplayMode::Native);
            participant.current_position = position(1);
            participant
        }
        let mut shown = participant(PresentationPhase::Shown);
        assert_eq!(shown.state(1), SlideSyncState::Synchronized);
        for phase in [PresentationPhase::Preparing, PresentationPhase::Starting, PresentationPhase::Closing] {
            assert_eq!(participant(phase).state(1), SlideSyncState::Pending);
        }
        for phase in [PresentationPhase::Idle, PresentationPhase::Failed] {
            assert_eq!(participant(phase).state(1), SlideSyncState::Unknown);
        }
        shown.current_position = None;
        assert_eq!(shown.state(1), SlideSyncState::Unknown);
        shown.current_position = position(1);
        shown.error = Some("клавиатурный фокус не подтверждён".into());
        shown.focus = PresentationFocus::Unconfirmed;
        assert_eq!(
            shown.state(1),
            SlideSyncState::Synchronized,
            "предупреждение о фокусе не является рассинхронизацией"
        );
        shown.pending = Some(PendingSlide {
            operation_id: 1,
            target_slide: 2,
            target_click: None,
            absolute_click: false,
            sent: true,
            accepted: false,
            deadline: Instant::now(),
            error: Some("slide sync failed".into()),
            force: false
        });
        assert_eq!(shown.state(1), SlideSyncState::OutOfSync);
        shown.error = None;
        shown.pending = Some(PendingSlide {
            operation_id: 1,
            target_slide: 1,
            target_click: None,
            absolute_click: false,
            sent: true,
            accepted: true,
            deadline: Instant::now(),
            error: Some("COM error".into()),
            force: false
        });
        assert_eq!(shown.state(1), SlideSyncState::OutOfSync);
        shown.pending = None;
        shown.online = false;
        assert_eq!(shown.state(1), SlideSyncState::Offline);
        shown.online = true;
        shown.slide_sync = false;
        assert_eq!(shown.state(1), SlideSyncState::Unsupported);
    }

    #[test]
    fn subset_of_selected_agents_receives_fanout_only() {
        let mut c = ShowCoordinator::default();
        c.select_all((0..10).map(|index| format!("agent-{index}")), true);
        c.set_target_selected("agent-3", false);
        let seeds: Vec<ParticipantSeed> = ["agent-1", "agent-7"]
            .into_iter()
            .map(|id| seed(id, 100))
            .collect();
        assert_eq!(seeds.len(), 2, "в группу попадает только выбранное подмножество");
        c.start(1, file(), seeds);
        let now = Instant::now();
        c.on_status("agent-1", &status(100, 1, 0, 1), now);
        c.on_status("agent-7", &status(100, 1, 0, 1), now);
        let mut id = 1000;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 2);
        assert!(plan.commands.iter().all(|command| command.agent_id == "agent-1" || command.agent_id == "agent-7"));
        assert_eq!(c.active().unwrap().participants.len(), 2);
    }

    #[test]
    fn image_status_is_single_without_fake_slide_and_is_synchronized() {
        let mut c = ShowCoordinator::default();
        let material = FileMeta { sha256: "c".repeat(64), size: 1, name: "photo.png".into() };
        c.start(8, material, vec![seed("a", 81)]);
        let mut shown = PresentationStatus::idle();
        shown.session_id = 1;
        shown.show_id = 81;
        shown.phase = PresentationPhase::Shown;
        shown.file = Some(FileMeta { sha256: "c".repeat(64), size: 1, name: "photo.png".into() });
        shown.current_slide = None;
        shown.total_slides = None;
        c.on_status("a", &shown, Instant::now());
        let active = c.active().unwrap();
        assert_eq!(active.target_slide, ShowPosition::Single);
        assert_eq!(active.participants["a"].current_position, Some(ShowPosition::Single));
        assert_eq!(active.participants["a"].state(ShowPosition::Single), SlideSyncState::Synchronized);
        assert!(c.next(Instant::now(), &mut || 1).is_err());
        assert!(c.go_to(1, Instant::now(), &mut || 1).is_err());
    }

    #[test]
    fn pdf_has_an_explicit_page_contract_but_no_position_is_invented_for_unknown_actual() {
        let mut c = ShowCoordinator::default();
        c.start(
            1,
            FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "document.pdf".into()
            },
            vec![seed("a", 10)]
        );
        let active = c.active().unwrap();
        assert_eq!(active.kind, Some(MaterialKind::Pdf));
        assert_eq!(active.target_slide, ShowPosition::Indexed(1));
        assert_eq!(active.participants["a"].current_position, None);
        assert_eq!(active.participants["a"].state(1), SlideSyncState::Pending);
    }

    #[test]
    fn stale_session_and_duplicate_status_do_not_repeat_commands() {
        let mut c = ShowCoordinator::default();
        c.start(1, pdf_file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &pdf_status(10, 1, 0, 1, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut id = 500;
        let mut next = || { id += 1; id };
        let stale = pdf_status(10, 4, 0, 2, 1);
        assert!(c.on_status_reconciled("a", &stale, now, &mut next).commands.is_empty());
        let fresh = pdf_status(10, 3, 0, 3, 2);
        let first = c.on_status_reconciled("a", &fresh, now, &mut next);
        assert_eq!(first.commands.len(), 1);
        assert!(c.on_status_reconciled("a", &fresh, now, &mut next).commands.is_empty());
        let stale_operation = pdf_status(10, 3, 999, 4, 2);
        assert!(c.on_status_reconciled("a", &stale_operation, now, &mut next).commands.is_empty());
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        let done = pdf_status(10, 1, first.commands[0].operation_id, 5, 2);
        c.on_status_reconciled("a", &done, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn raster_asset_recheck_is_bounded_and_reset_after_error() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2700;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let asset = c.recovery_asset_request("a").expect("asset recheck");
        assert_eq!(asset.slide, Some(3));
        assert!(c.recovery_asset_request("a").is_none(), "одна проверка на попытку");
        let request = c.recovery_requests().pop().unwrap();
        let open = c.recover_open(&request, now, &mut next);
        c.on_recovery_open_error(
            "a",
            2,
            10,
            open.open[0].operation_id,
            "PNG отсутствует".into(),
        );
        assert!(c.recovery_asset_request("a").is_some(), "следующая попытка снова проверяет PNG");
    }

    #[test]
    fn unconfirmed_and_error_statuses_do_not_complete_operations() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Native);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 2800;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        let operation = c.active().unwrap().participants["a"].pending.as_ref().unwrap().operation_id;
        let mut unconfirmed = status(10, 3, operation, 2);
        unconfirmed.confirmed = false;
        c.on_status_reconciled("a", &unconfirmed, now, &mut next);
        assert!(c.active().unwrap().participants["a"].pending.is_some(),
            "неподтверждённый Shown не завершает переход");
        let mut with_error = status(10, 3, operation, 3);
        with_error.error = Some("ошибка показа".into());
        c.on_status_reconciled("a", &with_error, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.pending.is_some(), "статус с ошибкой не успех");
        assert_eq!(participant.state_in_group(c.active().unwrap()), SlideSyncState::OutOfSync);
        let done = status(10, 3, operation, 4);
        c.on_status_reconciled("a", &done, now, &mut next);
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn unconfirmed_transition_status_does_not_open_new_runtime() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Native);
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 2900;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.confirmed = false;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.transition_open.is_empty());
        assert_eq!(
            c.active().unwrap().participants["a"].display_transition.as_ref().unwrap().phase,
            DisplayTransitionPhase::ClosingOld
        );
        let mut confirmed = idle.clone();
        confirmed.confirmed = true;
        let plan = c.on_status_reconciled("a", &confirmed, now, &mut next);
        assert_eq!(plan.transition_open.len(), 1);
        assert_eq!(plan.transition_open[0].display_mode, DisplayMode::Raster);
        let open = &plan.transition_open[0];
        let mut shown_with_error = raster_status(open.show_id, 1, open.operation_id, 3);
        shown_with_error.error = Some("кадр не подтверждён".into());
        c.on_status_reconciled("a", &shown_with_error, now, &mut next);
        let transition = c.active().unwrap().participants["a"].display_transition.as_ref().unwrap();
        assert_eq!(transition.phase, DisplayTransitionPhase::Failed,
            "Shown с ошибкой не завершает переключение");
    }

    #[test]
    fn running_native_and_raster_are_accepted_without_open() {
        let (mut c, now) = restored_group();
        let mut next = || 9000;
        let native = c.on_status_reconciled("a", &status(10, 3, 0, 1), now, &mut next);
        assert!(native.open.is_empty());
        assert!(native.commands.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        let raster = c.on_status_reconciled("b", &raster_status(20, 3, 0, 1), now, &mut next);
        assert!(raster.open.is_empty());
        assert!(raster.commands.is_empty());
        assert!(c.active().unwrap().participants["b"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((2, 2)));
    }

    #[test]
    fn running_runtime_with_changed_position_gets_absolute_goto() {
        let (mut c, now) = restored_group();
        let mut id = 9100;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.on_status_reconciled("a", &status(10, 2, 0, 1), now, &mut next);
        assert!(plan.open.is_empty());
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 3);
        assert_eq!(plan.commands[0].show_id, 10);
    }

    #[test]
    fn missing_runtime_allocates_new_show_id_and_opens() {
        let (mut c, now) = restored_group();
        let mut id = 9200;
        let mut next = || {
            id += 1;
            id
        };
        let mut idle = idle_without_file(10, 0, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.open.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.show_id, 9201, "новый runtime получает новый идентификатор");
        assert_eq!(participant.recovery.as_ref().unwrap().phase, RecoveryPhase::WaitingMaterial);
        let requests = c.recovery_requests();
        let request = requests.iter().find(|request| request.agent_id == "a").unwrap();
        assert_eq!(request.show_id, 9201);
        assert_eq!(request.file, file());
    }

    #[test]
    fn saved_local_exit_is_not_reopened() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            7_401,
            file(),
            vec![restored_seed("a", 10, DisplayMode::Native)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        c.restore_active_state(ShowPosition::Indexed(3), Some(10), Some(Instant::now()), false);
        c.restore_participant("a", 10, true);
        c.authorize_session("a", 1);
        let now = Instant::now();
        let mut idle = idle_without_file(10, 0, 2);
        idle.session_id = 1;
        let mut next = || 9300;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.open.is_empty());
        assert!(c.recovery_requests().is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.locally_closed);
        assert!(participant.recovery.is_none());
    }

    #[test]
    fn local_exit_while_controller_absent_is_not_reopened() {
        let (mut c, now) = restored_group();
        let mut idle = status(10, 0, 0, 2);
        idle.phase = PresentationPhase::Idle;
        idle.current_slide = None;
        idle.session_id = 1;
        let mut next = || 9350;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.open.is_empty());
        assert!(c.recovery_requests().is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.locally_closed);
        assert!(participant.recovery.is_none());
    }

    #[test]
    fn open_in_flight_is_not_repeated() {
        let (mut c, now) = restored_group();
        let mut preparing = status(10, 3, 0, 1);
        preparing.phase = PresentationPhase::Preparing;
        let mut next = || 9800;
        let plan = c.on_status_reconciled("a", &preparing, now, &mut next);
        assert!(plan.open.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(
            participant.recovery.as_ref().map(|recovery| recovery.phase),
            Some(RecoveryPhase::Opening)
        );
    }

    #[test]
    fn default_native_and_explicit_raster_persist_between_presentations() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Native
        );
        assert_eq!(
            c.active().unwrap().participants["b"].display_mode,
            DisplayMode::Native,
            "новые участники по умолчанию Native"
        );
        c.set_next_display_mode("b", DisplayMode::Raster);
        let seeds = vec![seed("a", 30), seed("b", 40)];
        let modes = BTreeMap::from([("b".to_string(), DisplayMode::Raster)]);
        c.start_with_modes(2, other_file(), seeds, &modes);
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Native
        );
        assert_eq!(
            c.active().unwrap().participants["b"].display_mode,
            DisplayMode::Raster,
            "явный выбор оператора сохраняется для следующей презентации"
        );
        let mut failed = status(30, 1, 0, 1);
        failed.phase = PresentationPhase::Failed;
        failed.error = Some("PowerPoint не запустился".into());
        c.on_status("a", &failed, std::time::Instant::now());
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Native,
            "ошибка Native не переключает режим автоматически"
        );
    }

    #[test]
    fn healthy_show_is_not_reopened_or_navigated() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, pdf_file(), vec![seed("a", 10)]);
        c.on_status("a", &pdf_status(10, 1, 0, 1, 1), now);
        let mut id = 8010;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        assert!(plan.open.is_empty());
        assert!(plan.close.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].show_id, 10);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
    }

    #[test]
    fn lagging_agent_gets_absolute_goto_without_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(3);
        let mut id = 8020;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(3));
        assert!(plan.open.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].show_id, 10);
    }

    #[test]
    fn missing_runtime_is_opened_once_at_current_target() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        assert!(c.active().unwrap().participants["a"].locally_closed);
        let mut id = 8040;
        let mut next = || { id += 1; id };
        let plan = c.restore_agent_at("a", now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        assert_eq!(c.recovery_requests().len(), 1);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::InProgress);
    }

    #[test]
    fn stale_response_does_not_complete_new_target_generation() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8130;
        let mut next = || { id += 1; id };
        let first = c.restore_all(now, &mut next).unwrap();
        let stale_operation = first.commands[0].operation_id;
        let latest = c.go_to(3, now, &mut next).unwrap();
        let latest_operation = latest.commands[0].operation_id;
        c.on_status("a", &status(10, 1, stale_operation, 2), now);
        c.restore_tick(now);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.pending.as_ref().unwrap().operation_id, latest_operation);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::InProgress);
        c.on_status("a", &status(10, 3, latest_operation, 3), now);
        c.restore_tick(now);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Restored);
    }

    #[test]
    fn unconfirmed_old_runtime_release_blocks_new_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        let mut id = 8140;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        assert_eq!(close.position, ShowPosition::NotApplicable);
        assert!(c.begin_transition_open("a", now, &mut next).unwrap().is_none());
        c.restore_tick(now + RESTORE_CONFIRM_TIMEOUT);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Unconfirmed);
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn windows_focus_denial_is_not_reported_as_success() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut initial = status(10, 1, 0, 1);
        initial.focus = PresentationFocus::Unconfirmed;
        initial.error = Some("Показ виден, но клавиатурный фокус не подтверждён".into());
        c.on_status("a", &initial, now);
        let mut id = 8170;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        let operation = plan.commands[0].operation_id;
        let mut response = status(10, 1, operation, 2);
        response.focus = PresentationFocus::Unconfirmed;
        c.on_status("a", &response, now);
        c.restore_tick(now);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Unconfirmed);
        assert_ne!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Restored);
        assert!(c.recovery_requests().is_empty());
    }

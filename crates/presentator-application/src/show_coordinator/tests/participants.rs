use super::*;

    #[test]
    fn old_agent_without_capability_gets_only_slide_navigation() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        // Capability не включается: Agent 6.7.1 и старее.
        c.on_status("a", &status_click(10, 2, 0, 3, 0, 1), now);
        let mut id = 6950;
        let mut next = || {
            id += 1;
            id
        };
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, None);
        assert!(step.notice.as_deref().is_some_and(|notice| notice.contains("Шаг анимации")));
        assert!(step.commands.iter().all(|command| command.click_index.is_none()));
    }

    #[test]
    fn native_status_cannot_claim_second_pse_participant_is_synchronized() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Pse);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.display_mode, DisplayMode::Pse);
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Native));
        assert_eq!(participant.state(1), SlideSyncState::OutOfSync);
        assert!(participant.error.is_some());
    }

    #[test]
    fn active_mode_change_does_not_change_next_launch_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 1, 1), now);
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Pse
        );
        assert_eq!(
            c.next_display_mode("a"),
            DisplayMode::Native,
            "временное переключение активного показа не меняет следующий запуск"
        );
    }

    #[test]
    fn start_override_does_not_persist_and_scoped_rejoin_uses_active_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.set_next_display_mode("b", DisplayMode::Native);
        c.start_with_modes(
            1,
            file(),
            vec![seed("b", 20)],
            &BTreeMap::from([("b".to_string(), DisplayMode::Pse)]),
        );
        assert_eq!(c.active().unwrap().participants["b"].display_mode, DisplayMode::Pse);
        assert_eq!(c.next_display_mode("b"), DisplayMode::Native);
        c.exclude_participant("b");
        c.on_status("b", &idle_without_file(20, 0, 1), now);
        let snapshot = crate::show::ShowSnapshot::from_coordinator(&c);
        assert_eq!(snapshot.next_display_mode("b"), DisplayMode::Native);
        let mode = snapshot.scoped_display_mode("b", DisplayMode::Native);
        assert_eq!(mode, DisplayMode::Pse);
        c.include_participant(seed("b", 21), mode, now).unwrap();
        assert_eq!(c.active().unwrap().participants["b"].display_mode, DisplayMode::Pse);
        assert_eq!(c.next_display_mode("b"), DisplayMode::Native);
    }

    #[test]
    fn mixed_start_preserves_modes_for_scoped_rejoin() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.set_next_display_mode("a", DisplayMode::Native);
        c.set_next_display_mode("b", DisplayMode::Pse);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Pse),
            ]),
        );
        assert_eq!(c.next_display_mode("a"), DisplayMode::Native);
        assert_eq!(c.next_display_mode("b"), DisplayMode::Pse);
        c.exclude_participant("b");
        c.on_status("b", &idle_without_file(20, 0, 1), now);
        assert_eq!(crate::show::ShowSnapshot::from_coordinator(&c).next_display_mode("b"), DisplayMode::Pse);
        let mode = crate::show::ShowSnapshot::from_coordinator(&c).next_display_mode("b");
        c.include_participant(seed("b", 21), mode, now).unwrap();
        assert_eq!(c.active().unwrap().participants["b"].display_mode, DisplayMode::Pse);
        c.exclude_participant("a");
        let mode = c.next_display_mode("a");
        c.include_participant(seed("a", 22), mode, now).unwrap();
        assert_eq!(c.active().unwrap().participants["a"].display_mode, DisplayMode::Native);
    }

    #[test]
    fn native_to_second_pse_transition_closes_old_then_opens_new_runtime_at_target() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 300;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        // Новая цель приходит во время подготовки и должна попасть в Open.
        c.go_to(3, now, &mut next).unwrap();
        assert!(c.active().unwrap().participants["a"].display_transition.is_some());
        let close = c.begin_transition_close("a", now, &mut next).unwrap().expect("close old");
        assert_eq!(close.show_id, 10);
        let close_operation = close.operation_id;
        let mut idle = idle_without_file(10, close_operation, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert_eq!(plan.transition_open.len(), 1);
        let open = &plan.transition_open[0];
        assert_ne!(open.show_id, 10, "новый runtime получает отдельную идентичность");
        assert_eq!(open.display_mode, DisplayMode::Pse);
        assert_eq!(open.slide, Some(3), "Open получает последнюю цель группы");
        assert_eq!(c.active().unwrap().participants["a"].display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::OpeningNew);
        let new_show = open.show_id;
        let open_operation = open.operation_id;

        // Запоздалый Shown старого runtime не подменяет новый.
        let late = status(10, 9, 0, 3);
        let late_plan = c.on_status_reconciled("a", &late, now, &mut next);
        assert!(late_plan.transition_open.is_empty() && late_plan.commands.is_empty());

        let mut shown = second_pse_status(new_show, 3, open_operation, 4);
        shown.session_id = 1;
        let shown_plan = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(shown_plan.commands.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Pse));
        assert_eq!(participant.current_position, position(3));
        assert!(participant.display_transition.is_none(), "переход завершён на актуальной цели");
        assert_eq!(participant.state(3), SlideSyncState::Synchronized);
    }

    #[test]
    fn target_changed_while_navigating_uses_latest_group_position() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 500;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        let open = plan.transition_open[0].clone();
        c.go_to(5, now, &mut next).unwrap();
        let mut shown = second_pse_status(open.show_id, 1, open.operation_id, 3);
        shown.session_id = 1;
        c.on_status_reconciled("a", &shown, now, &mut next);
        let plan = c.sync_transition_targets(now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(5));
        let mut confirmed = second_pse_status(open.show_id, 5, plan.commands[0].operation_id, 4);
        confirmed.session_id = 1;
        c.on_status_reconciled("a", &confirmed, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.display_transition.is_none());
        assert_eq!(participant.current_position, position(5));
    }

    #[test]
    fn close_or_material_change_clears_pending_display_transition() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Pse)]),
        );
        c.on_status("a", &second_pse_status(10, 1, 0, 1), now);
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        let plan = c.close_active();
        assert_eq!(plan.close.len(), 1);
        assert!(c.active().unwrap().participants["a"].display_transition.is_none());

        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        c.start(2, other_file(), vec![seed("a", 20)]);
        assert_eq!(c.active().unwrap().material, other_file());
        assert!(c.active().unwrap().participants["a"].display_transition.is_none());
    }

    #[test]
    fn retry_after_old_runtime_is_already_closed_opens_without_close() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 800;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        c.expire_transitions(now + DISPLAY_SWITCH_TIMEOUT + Duration::from_secs(1));
        let mut late_idle = idle_without_file(10, close.operation_id, 2);
        late_idle.session_id = 1;
        c.on_status_reconciled("a", &late_idle, now, &mut next);
        assert_eq!(
            c.active().unwrap().participants["a"].display_transition.as_ref().unwrap().phase,
            DisplayTransitionPhase::Failed
        );
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        let open = c
            .begin_transition_open("a", now, &mut next)
            .unwrap()
            .expect("после закрытого старого runtime сразу открывается новый");
        assert_eq!(open.display_mode, DisplayMode::Pse);
        assert_eq!(open.slide, Some(2));
    }

    #[test]
    fn rapid_mode_change_during_opening_reopens_latest_desired_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 900;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        let second_pse_open = plan.transition_open[0].clone();
        assert_eq!(second_pse_open.display_mode, DisplayMode::Pse);
        // Пока PSE открывается, оператор вернул Native.
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        let transition = c.active().unwrap().participants["a"]
            .display_transition
            .as_ref()
            .unwrap();
        assert_eq!(transition.phase, DisplayTransitionPhase::OpeningNew);
        assert_eq!(transition.open_operation, second_pse_open.operation_id);
        let mut shown = second_pse_status(second_pse_open.show_id, 1, second_pse_open.operation_id, 3);
        shown.session_id = 1;
        c.on_status_reconciled("a", &shown, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.display_mode, DisplayMode::Native);
        assert_eq!(
            participant.display_transition.as_ref().unwrap().phase,
            DisplayTransitionPhase::Preparing,
            "открывшийся PSE будет закрыт перед Native"
        );
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        assert_eq!(close.show_id, second_pse_open.show_id);
        let mut idle = idle_without_file(second_pse_open.show_id, close.operation_id, 4);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert_eq!(plan.transition_open.len(), 1);
        assert_eq!(plan.transition_open[0].display_mode, DisplayMode::Native);
    }

    #[test]
    fn agent_reporting_wrong_mode_fails_without_reopen_loop() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 1000;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Pse, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        let open = plan.transition_open[0].clone();
        assert_eq!(open.display_mode, DisplayMode::Pse);
        // Agent сообщает, что открыл Native, хотя запрашивался PSE.
        let mut wrong = status(open.show_id, 1, open.operation_id, 3);
        wrong.session_id = 1;
        let plan = c.on_status_reconciled("a", &wrong, now, &mut next);
        assert!(plan.transition_open.is_empty(), "повторный Open не запускается");
        let participant = &c.active().unwrap().participants["a"];
        let transition = participant.display_transition.as_ref().unwrap();
        assert_eq!(transition.phase, DisplayTransitionPhase::Failed);
        assert_eq!(participant.display_mode, DisplayMode::Pse);
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Native));
        assert!(transition.error.is_some());
        assert_eq!(transition.open_operation, open.operation_id);
    }

    #[test]
    fn selection_is_independent_from_active_participants_and_new_agents() {
        let mut c = coordinator(true);
        c.set_target_selected("c", true);
        assert_eq!(c.active().unwrap().participants.len(), 2);
        assert!(!c.active().unwrap().participants.contains_key("c"));
        let plan = c.start(2, file(), vec![seed("a", 30)]);
        assert_eq!(plan.close.len(), 1);
        assert_eq!(plan.close[0].agent_id, "b");
        assert!(c.retired().any(|old| old.participant.agent_id == "b"));
    }

    #[test]
    fn starting_defers_navigation_and_close_cancels_it() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 0;
        let mut next = || { id += 1; id };
        assert!(c.go_to(3, now, &mut next).unwrap().commands.is_empty());
        let plan = c.on_status("a", &status(10, 1, 0, 1), now);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 3);
        c.go_to(4, now, &mut next).unwrap();
        let close = c.close_active();
        assert_eq!(close.close.len(), 1);
        assert!(c.active().unwrap().closing);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert!(c.go_to(5, now, &mut next).is_err());
    }

    #[test]
    fn force_finish_releases_group_and_keeps_each_unclosed_show_for_cleanup() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.close_active();
        c.on_offline("b", 1);
        let plan = c.force_finish_active();
        assert!(c.active().is_none(), "мероприятие освобождено сразу");
        assert_eq!(plan.close.len(), 1, "Close отправлен только доступному Agent");
        assert_eq!(plan.close[0].agent_id, "a");
        assert_eq!(c.retired().count(), 2, "оба старых runtime сохранены");
        assert!(c.retired().any(|r| r.participant.agent_id == "a" && r.participant.show_id == 10));
        assert!(c.retired().any(|r| r.participant.agent_id == "b" && r.participant.show_id == 20));
        let again = c.force_finish_active();
        assert!(again.close.is_empty() && !again.close_local);
        assert_eq!(c.retired().count(), 2, "повтор не теряет обязательства");
        c.on_status("b", &idle_without_file(20, 0, 5), now);
        assert_eq!(c.retired().count(), 1, "Idle закрывает только свой прежний show_id");
    }

    #[test]
    fn old_close_after_force_finish_does_not_touch_new_group() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.close_active();
        c.force_finish_active();
        c.start(2, other_file(), vec![seed("a", 30), seed("b", 40)]);
        assert_eq!(c.active().unwrap().participants["a"].show_id, 30);
        c.on_status("a", &idle_without_file(10, 0, 6), now);
        assert!(c.active().is_some(), "старый Close не завершает новое мероприятие");
        assert_eq!(c.active().unwrap().participants["a"].show_id, 30);
        assert!(!c.retired().any(|r| r.participant.show_id == 10));
    }

    #[test]
    fn failed_replacement_keeps_actual_old_show_and_close_targets_both() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        let mut failed = status(20, 1, 200, 2);
        failed.file = Some(other_file());
        failed.phase = PresentationPhase::Failed;
        failed.current_slide = None;
        failed.total_slides = None;
        failed.error = Some("open B failed".into());
        c.on_status("a", &failed, now);
        assert_eq!(c.active().unwrap().participants["a"].phase, PresentationPhase::Failed);
        assert_eq!(c.retired().next().unwrap().participant.current_position,
            position(3));
        let close = c.close_active();
        let mut ids: Vec<u64> = close.close.iter().map(|command| command.show_id).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![10, 20]);
        c.on_status("a", &failed, now);
        assert_eq!(c.retired().count(), 2, "A и неподтверждённый B изолированы в retired");
    }

    #[test]
    fn close_keeps_unconfirmed_agent_in_retired_without_blocking_group() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        assert_eq!(c.close_active().close.len(), 2);
        assert!(c.active().is_some());
        c.on_offline("b", 1);
        assert!(c.close_active().close.iter().all(|command| command.agent_id == "a"));
        c.on_close_timeout("b", 1, 20, "Agent недоступен; Close не подтверждён".into());
        let mut idle = status(10, 1, 300, 2);
        idle.phase = PresentationPhase::Idle;
        idle.current_slide = None;
        idle.total_slides = None;
        c.on_status("a", &idle, now);
        assert!(c.active().is_none(), "недоступный Agent не удерживает активную группу");
        assert!(c.retired().any(|retired| {
            retired.participant.agent_id == "b"
                && retired.participant.show_id == 20
                && !retired.participant.online
        }), "неподтверждённый lease сохранён для поздней очистки");
    }

    #[test]
    fn close_timeout_moves_only_matching_show_to_unconfirmed_retired() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.close_active();
        c.on_close_timeout("a", 1, 10, "close timeout".into());
        assert!(c.active().is_some(), "второй Agent ещё подтверждает Close");
        assert!(c.retired().any(|retired| {
            retired.participant.agent_id == "a"
                && retired.participant.error.as_deref() == Some("close timeout")
        }));
        c.on_status("b", &idle_without_file(20, 0, 4), now);
        assert!(c.active().is_none());
        c.start(2, other_file(), vec![seed("a", 30), seed("b", 40)]);
        c.on_status("a", &idle_without_file(10, 0, 5), now);
        assert_eq!(c.active().unwrap().group_id, 2);
        assert_eq!(c.active().unwrap().participants["a"].show_id, 30);
    }

    #[test]
    fn mass_selection_uses_agent_ids_and_does_not_mutate_active_group() {
        let mut c = coordinator(false);
        c.select_all(["a".to_string(), "b".to_string(), "c".to_string()], true);
        assert_eq!(c.selected_targets().len(), 3);
        c.set_target_selected("b", false);
        assert!(c.selected_targets().contains("a"));
        assert!(!c.selected_targets().contains("b"));
        assert_eq!(c.active().unwrap().participants.len(), 1);
        c.set_target_selected("new-agent", true);
        assert!(!c.active().unwrap().participants.contains_key("new-agent"));
        c.select_all(["a".to_string(), "b".to_string(), "c".to_string(), "new-agent".to_string()], false);
        assert!(c.selected_targets().is_empty());
    }

    #[test]
    fn manual_sync_does_not_duplicate_matching_participant() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        assert!(
            c.go_to(1, now, &mut next).unwrap().commands.is_empty(),
            "обычный переход на совпадающую цель не дублируется"
        );
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.commands.is_empty(), "совпавшему участнику команда не нужна");
    }

    #[test]
    fn compact_group_status_is_one_line_with_counts() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        assert_eq!(c.compact_group_status().as_deref(), Some("Показ открыт: 2/2"));
        c.on_offline("b", 1);
        assert_eq!(
            c.compact_group_status().as_deref(),
            Some("Открыто: 1/2 · Недоступно: 1")
        );
        let mut returned = status(20, 1, 0, 2);
        returned.session_id = 1;
        c.on_status("b", &returned, now);
        c.active.as_mut().unwrap().participants.get_mut("b").unwrap().error = Some("bad".into());
        assert_eq!(
            c.compact_group_status().as_deref(),
            Some("Открыто: 2/2 · Ошибок: 1")
        );
        c.close_active();
        c.on_status("a", &idle_without_file(10, 0, 3), now);
        assert_eq!(c.compact_group_status().as_deref(), Some("Завершение: 1/2"));
    }

    #[test]
    fn compact_group_status_shows_preparation_without_agent_list() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        assert_eq!(c.compact_group_status().as_deref(), Some("Подготовка: 1/2"));
        let text = c.compact_group_status().unwrap();
        assert!(!text.contains("a:") && !text.contains("b:"), "нет перечисления Agent");
    }

    #[test]
    fn overlapping_a_b_close_waits_for_each_confirmation_in_any_order() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        let mut b_status = status(20, 1, 200, 2);
        b_status.file = Some(other_file());
        c.on_status("a", &b_status, now);
        let close = c.close_active();
        let mut shows: Vec<u64> = close.close.iter().map(|command| command.show_id).collect();
        shows.sort_unstable();
        assert_eq!(shows, vec![10, 20]);
        c.on_status("a", &idle_without_file(20, 301, 3), now);
        assert!(c.active().is_some(), "A ещё не подтвердил освобождение");
        assert_eq!(c.retired().count(), 1);
        c.on_status("a", &idle_without_file(10, 302, 4), now);
        assert!(c.active().is_none());
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn cancelled_queued_b_and_late_a_release_complete_group_close() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 5, 0, 1), now);
        // B была поставлена в очередь, но отменена до COM Open.
        c.start(2, other_file(), vec![seed("a", 20)]);
        let close = c.close_active();
        assert_eq!(close.close.len(), 2);
        c.on_status("a", &idle_without_file(20, 310, 2), now);
        assert_eq!(c.active().unwrap().participants["a"].phase, PresentationPhase::Idle);
        c.on_status("a", &idle_without_file(10, 311, 3), now);
        assert!(c.active().is_none());
    }

    #[test]
    fn non_indexed_material_rejects_navigation_and_close_has_no_fake_slide() {
        for name in ["image.png", "clip.mp4", "sound.mp3", "unknown.exe"] {
            let mut c = ShowCoordinator::default();
            c.start(
                1,
                FileMeta {
                    sha256: "a".repeat(64),
                    size: 1,
                    name: name.into()
                },
                vec![seed("a", 10)]
            );
            let before = c.active().unwrap().target_slide;
            let mut id = 0;
            let mut next = || {
                id += 1;
                id
            };
            assert!(c.next(Instant::now(), &mut next).is_err());
            assert!(c.prev(Instant::now(), &mut next).is_err());
            assert!(c.go_to(2, Instant::now(), &mut next).is_err());
            let synchronization = c.synchronize(Instant::now(), &mut next);
            if name == "image.png" {
                assert!(synchronization.is_ok(), "синхронизация изображения восстанавливает отсутствующий показ");
            } else {
                assert!(synchronization.is_err());
            }
            assert_eq!(c.active().unwrap().target_slide, before);
            let close = c.close_active();
            assert_eq!(close.close[0].position, ShowPosition::NotApplicable);
        }
    }

    #[test]
    fn target_change_while_waiting_material_is_applied_after_actual_shown() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut id = 1000;
        let mut next = || { id += 1; id };
        let mut old = status(10, 2, 0, 2);
        old.session_id = 2;
        let waiting = c.on_status_reconciled("a", &old, now, &mut next);
        assert!(waiting.commands.is_empty() && waiting.open.is_empty());
        assert_eq!(waiting.close.len(), 1);
        assert_eq!(
            c.active().unwrap().participants["a"].recovery.as_ref().unwrap().phase,
            RecoveryPhase::Closing
        );

        let changed = c.go_to(6, now, &mut next).unwrap();
        assert!(changed.commands.is_empty(), "GoTo старому show_id не отправляется");
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(6));
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.recovery.as_ref().unwrap().phase, RecoveryPhase::Closing);
        assert!(participant.pending.is_none());

        // Поздний Shown прежнего материала не превращает ожидание в Navigating.
        let mut late_old = status(10, 2, 0, 3);
        late_old.session_id = 2;
        let late = c.on_status_reconciled("a", &late_old, now, &mut next);
        assert!(late.commands.is_empty());
        assert_eq!(
            c.active().unwrap().participants["a"].recovery.as_ref().unwrap().phase,
            RecoveryPhase::Closing
        );
        assert!(late.close.is_empty());
        let mut released = idle_without_file(10, waiting.close[0].operation_id, 4);
        released.session_id = 2;
        c.on_status_reconciled("a", &released, now, &mut next);

        let request = c.recovery_requests().pop().expect("ожидание актуального материала");
        assert_eq!(request.intent_seq, c.active().unwrap().intent_seq);
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].show_id, 20);

        let mut shown = status(20, 1, open.open[0].operation_id, 4);
        shown.session_id = 2;
        shown.file = Some(other_file());
        let sync = c.on_status_reconciled("a", &shown, now, &mut next);
        assert_eq!(sync.commands.len(), 1, "после Shown B применяется последняя цель");
        assert_eq!(sync.commands[0].show_id, 20);
        assert_eq!(sync.commands[0].position, 6);
        assert_eq!(sync.commands[0].session_id, 2);
    }

    #[test]
    fn multiple_close_commands_for_one_agent_keep_separate_operations() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        c.close_active();
        c.authorize_session("a", 2);
        let mut id = 1300;
        let mut next = || { id += 1; id };
        let mut old = status(10, 4, 0, 2);
        old.session_id = 2;
        let close = c.on_status_reconciled("a", &old, now, &mut next);
        assert_eq!(close.close.len(), 2, "закрываются фактический A и ожидаемый B");
        let mut operations = BTreeMap::new();
        for command in &close.close {
            operations.insert(command.show_id, command.operation_id);
        }
        assert_eq!(operations.len(), 2);
        assert_ne!(operations[&10], operations[&20], "у каждого Close своя операция");
        let recovery = c.active().unwrap().participants["a"].recovery.as_ref().unwrap();
        assert_eq!(recovery.phase, RecoveryPhase::Closing);
        assert!(recovery.close_operations.contains_key(&10));
        assert!(recovery.close_operations.contains_key(&20));

        let mut idle_a = idle_without_file(10, 1401, 3);
        idle_a.session_id = 2;
        let after_a = c.on_status_reconciled("a", &idle_a, now, &mut next);
        assert!(after_a.close.iter().all(|command| command.show_id != 20),
            "освобождение A не подтверждает и не дублирует Close B");
        assert!(c.active().is_some());
        let recovery = c.active().unwrap().participants["a"].recovery.as_ref().unwrap();
        assert!(recovery.close_operations.contains_key(&10), "операция A не потеряна");
        assert!(recovery.close_operations.contains_key(&20));

        let mut idle_b = idle_without_file(20, 1402, 4);
        idle_b.session_id = 2;
        c.on_status_reconciled("a", &idle_b, now, &mut next);
        assert!(c.active().is_none());
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn manual_sync_reconciles_wrong_display_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Pse);
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 2300;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        assert_eq!(
            c.active().unwrap().participants["a"].state_in_group(c.active().unwrap()),
            SlideSyncState::OutOfSync
        );
        let plan = c.synchronize(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "перед переключением режима GoTo не отправляется");
        let transition = c.active().unwrap().participants["a"].display_transition.clone().unwrap();
        assert_eq!(transition.desired, DisplayMode::Pse);
        assert_eq!(transition.phase, DisplayTransitionPhase::Preparing);
    }

    #[test]
    fn foreign_runtime_is_conflict_without_close_or_open() {
        let (mut c, now) = restored_group();
        let mut foreign = status(30, 2, 0, 1);
        foreign.file = Some(other_file());
        let mut next = || 9400;
        let plan = c.on_status_reconciled("a", &foreign, now, &mut next);
        assert!(plan.open.is_empty());
        assert!(plan.commands.is_empty());
        assert!(plan.close.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
        assert!(participant.error.is_some());
    }

    #[test]
    fn sync_requires_actual_material_and_show_identity() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Native);
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 3100;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        assert_eq!(c.sync_summary(), Some((1, 1)));
        c.active.as_mut().unwrap().participants.get_mut("a").unwrap().actual_material = Some(other_file());
        assert_eq!(
            c.active().unwrap().participants["a"].state_in_group(c.active().unwrap()),
            SlideSyncState::OutOfSync
        );
        c.active.as_mut().unwrap().participants.get_mut("a").unwrap().actual_show_id = Some(99);
        assert_eq!(
            c.active().unwrap().participants["a"].state_in_group(c.active().unwrap()),
            SlideSyncState::OutOfSync
        );
    }

    #[test]
    fn no_active_show_does_not_start_event() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let mut id = 8000;
        let mut next = || { id += 1; id };
        assert!(c.restore_all(now, &mut next).is_err());
        assert!(c.restore_agent_at("a", now, &mut next).is_err());
        assert!(c.active.is_none());
        assert!(c.restore_operations.is_empty());
    }

    #[test]
    fn native_and_second_pse_keep_assigned_modes() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([("a".into(), DisplayMode::Native), ("b".into(), DisplayMode::Pse)]);
        c.start_with_modes(1, file(), vec![seed("a", 10), seed("b", 20)], &modes);
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &second_pse_status(20, 1, 0, 1), now);
        let mut id = 8150;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "исправные показы не перенавигаются");
        assert!(plan.open.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].display_mode, DisplayMode::Native);
        assert_eq!(c.active().unwrap().participants["b"].display_mode, DisplayMode::Pse);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn local_seed_is_rejected_without_creating_group() {
        let mut c = ShowCoordinator::default();
        c.start(
            1,
            file(),
            vec![ParticipantSeed {
                agent_id: LOCAL_TARGET.into(),
                session_id: 0,
                show_id: 30,
                slide_sync: true,
                chairman_control: false,
                chairman_ack: false,
            }],
        );
        assert!(c.active().is_none(), "Controller не создаёт демонстрационную группу");
        assert!(c.retired().next().is_none());
    }


#[test]
fn s30_excluding_one_participant_preserves_other_players() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
    c.on_status("a", &status(10, 1, 0, 1), now);
    c.on_status("b", &status(20, 1, 0, 1), now);
    let group_id = c.active().unwrap().group_id;

    let excluded = c.exclude_participant("a");
    assert_eq!(excluded.close.len(), 1);
    assert_eq!(excluded.close[0].agent_id, "a");
    assert_eq!(excluded.close[0].show_id, 10);
    assert!(!c.active().unwrap().participants.contains_key("a"));
    let participant = &c.active().unwrap().participants["b"];
    assert_eq!(participant.phase, PresentationPhase::Shown);
    assert_eq!(participant.show_id, 20);
    assert_eq!(participant.actual_show_id, Some(20));
    assert_eq!(c.active().unwrap().group_id, group_id);

    let mut id = 90_000;
    let mut next = || { id += 1; id };
    let plan = c.go_to(2, now, &mut next).unwrap();
    assert!(!plan.commands.is_empty());
    assert!(plan.commands.iter().all(|command| command.agent_id == "b"));
    assert_eq!(c.active().unwrap().participants["b"].phase, PresentationPhase::Shown);
}

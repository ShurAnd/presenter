use super::*;

    #[test]
    fn raster_recovery_opens_latest_target_in_raster_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        let mut id = 300;
        let mut next = || { id += 1; id };
        c.go_to(4, now, &mut next).unwrap();
        let active = c.active.as_mut().unwrap();
        let intent_seq = active.intent_seq;
        let participant = active.participants.get_mut("a").unwrap();
        let mut recovery = RecoveryState::new(1, intent_seq);
        recovery.phase = RecoveryPhase::WaitingMaterial;
        participant.recovery = Some(recovery);

        let request = c.recovery_requests().pop().expect("Raster waiting material");
        assert_eq!(request.display_mode, DisplayMode::Raster);
        assert_eq!(request.slide, Some(4));
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1, "Raster восстанавливается через OpenRaster");
        let command = &open.open[0];
        assert_eq!(command.display_mode, DisplayMode::Raster);
        assert_eq!(command.slide, Some(4), "используется последняя цель оператора");
        assert_eq!(command.total_slides, Some(10));
        assert!(c.active().unwrap().participants["a"].recovery.is_some());
    }

    #[test]
    fn stage7_online_excluded_agent_close_is_not_duplicated_by_recovery_tick() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        let plan = c.start(2, other_file(), vec![seed("b", 30)]);
        assert!(plan.close.iter().any(|command| command.agent_id == "a" && command.show_id == 10));
        let mut id = 1150;
        let mut next = || { id += 1; id };
        assert!(c.retired_close_requests(now, &mut next).is_empty(), "Close из start-плана уже отправлен");

        // После смены сессии прежний Close не подтверждён — команда повторяется.
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let closes = c.retired_close_requests(now, &mut next);
        assert_eq!(closes.len(), 1);
        assert_eq!(closes[0].agent_id, "a");
        assert_eq!(closes[0].session_id, 2);
    }

    #[test]
    fn stage7_return_all_local_exits_preserve_event_until_operator_close() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.on_status("b", &idle_without_file(20, 0, 2), now);
        assert!(c.active().is_some());
        assert!(c.active().unwrap().participants.values().all(|participant| participant.locally_closed));
        assert!(c.recovery_requests().is_empty(), "Escape не запускает автоматический Open");
        assert_eq!(c.return_state("a").unwrap().phase, ShowReturnPhase::Ready);
        c.close_active();
        assert!(c.active().is_none());
    }

    #[test]
    fn stage7_return_material_change_and_close_cancel_stale_requests() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 1600;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.request_return("a", 1, 10, 1).unwrap();
        let old_open = c.recovery_requests().pop().unwrap();
        c.start(2, other_file(), vec![seed("a", 20)]);
        assert!(c.request_return("a", 1, 10, 1).is_err());
        assert!(c.recover_open(&old_open, now, &mut next).open.is_empty());
        assert_eq!(c.active().unwrap().material, other_file());
        assert!(c.return_state("a").is_none());

        c.on_status("a", &idle_without_file(20, 0, 1), now);
        c.request_return("a", 1, 20, 2).unwrap();
        let waiting = c.recovery_requests().pop().unwrap();
        c.close_active();
        assert!(c.active().is_none());
        assert!(c.recover_open(&waiting, now, &mut next).open.is_empty());
        assert!(c.request_return("a", 1, 20, 2).is_err());
    }

    #[test]
    fn stage7_return_escape_during_recovery_cancels_open_cycle() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 1800;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.request_return("a", 1, 10, 1).unwrap();
        let request = c.recovery_requests().pop().unwrap();
        assert_eq!(c.recover_open(&request, now, &mut next).open.len(), 1);
        let idle = idle_without_file(10, 0, 3);
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.open.is_empty() && plan.commands.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.locally_closed);
        assert!(participant.recovery.is_none());
        assert!(c.recovery_requests().is_empty(), "локальный Escape не приводит к повторному Open");
        assert!(c.recover_open(&request, now, &mut next).open.is_empty());
    }

    #[test]
    fn stage7_return_material_change_closes_already_sent_return_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 1900;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.request_return("a", 1, 10, 1).unwrap();
        let request = c.recovery_requests().pop().unwrap();
        assert_eq!(c.recover_open(&request, now, &mut next).open.len(), 1);
        let replacement = c.start(2, other_file(), vec![seed("a", 20)]);
        assert_eq!(replacement.close.len(), 1);
        assert_eq!(replacement.close[0].show_id, 10);
        assert!(c.recover_open(&request, now, &mut next).open.is_empty());
        assert_eq!(c.active().unwrap().material, other_file());
    }

    #[test]
    fn stage7_img5_raster_return_after_escape_uses_open_raster() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2200;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.on_status("a", &idle_without_file(10, 500, 2), now);
        assert!(c.active().unwrap().participants["a"].locally_closed);
        let state = c.return_state("a").expect("return state");
        assert_eq!(state.display_mode, DisplayMode::Raster);
        assert_eq!(state.phase, ShowReturnPhase::Ready);
        c.restore_agent("a").unwrap();
        let request = c.recovery_requests().pop().expect("Raster return");
        assert_eq!(request.display_mode, DisplayMode::Raster);
        assert_eq!(request.slide, Some(2));
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Raster);
        let shown = raster_status(10, 2, open.open[0].operation_id, 3);
        c.on_status_reconciled("a", &shown, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(!participant.locally_closed);
        assert!(participant.recovery.is_none());
    }

    #[test]
    fn stage7_img5_mode_and_target_changes_during_recovery_use_latest_intent() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2600;
        let mut next = || { id += 1; id };
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        assert!(c.active().unwrap().participants["a"].display_transition.is_none(),
            "recovery владеет операцией, второй переход не создан");
        c.go_to(5, now, &mut next).unwrap();
        let request = c.recovery_requests().pop().expect("recovery latest intent");
        assert_eq!(request.display_mode, DisplayMode::Native);
        assert_eq!(request.slide, None);
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Native);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(5));
    }

    #[test]
    fn stage7_img5_unconfirmed_recovery_shown_is_ignored() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2950;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().unwrap();
        let open = c.recover_open(&request, now, &mut next);
        let mut shown = raster_status(10, 2, open.open[0].operation_id, 2);
        shown.session_id = 2;
        shown.confirmed = false;
        c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_some(),
            "неподтверждённый Shown не завершает recovery");
        shown.confirmed = true;
        shown.state_seq = 3;
        c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn stage7_img5_material_change_cancels_sent_raster_recovery_open() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 3000;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().unwrap();
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        let replacement = c.start_with_modes(
            2,
            other_file(),
            vec![seed("a", 20)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        assert!(replacement.close.iter().any(|command| {
            command.agent_id == "a" && command.show_id == 10 && command.session_id == 2
        }), "поздний Raster Open получает Close");
        assert!(c.recover_open(&request, now, &mut next).open.is_empty());
    }

    #[test]
    fn stage88_04_wrong_material_uses_existing_recovery_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        {
            let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
            participant.phase = PresentationPhase::Shown;
            participant.actual_show_id = Some(10);
            participant.actual_material = Some(other_file());
            participant.actual_display_mode = Some(DisplayMode::Native);
            participant.current_position = position(1);
        }
        let mut id = 8030;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "чужой материал не получает GoTo");
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].file, file());
        assert_eq!(requests[0].show_id, 10);
    }

    #[test]
    fn stage88_runtime_lost_during_navigation_escalates_to_existing_recovery() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8180;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.restore_tick(now);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::InProgress);
        assert_eq!(c.recovery_requests().len(), 1);
    }

use super::*;

    #[test]
    fn late_video_release_after_reconnect_does_not_block_rejoined_pse_open() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(60, video_file(), vec![seed("a", 600), seed("b", 601)]);
        c.on_status("a", &video_status(600, presentator_fleet::protocol::VideoPhase::Ready, 1), now);
        c.on_status("b", &video_status(601, presentator_fleet::protocol::VideoPhase::Ready, 1), now);
        c.revoke_sessions();
        c.authorize_session("a", 3);
        let mut resumed = video_status(600, presentator_fleet::protocol::VideoPhase::Ready, 2);
        resumed.session_id = 3;
        c.on_status("a", &resumed, now);

        let mut healthy = seed("c", 611);
        healthy.session_id = 2;
        c.start_with_modes(
            61,
            file(),
            vec![healthy],
            &BTreeMap::from([("c".into(), DisplayMode::Pse)]),
        );
        c.authorize_session("a", 3);
        c.include_participant(
            ParticipantSeed { session_id: 3, show_id: 610, ..seed("a", 610) },
            DisplayMode::Pse,
            now,
        ).unwrap();
        let mut operation = 9000;
        let mut next = || { operation += 1; operation };
        c.restore_agent_at("a", now, &mut next).unwrap();
        c.authorize_session("b", 2);
        c.include_participant(
            ParticipantSeed { session_id: 2, show_id: 612, ..seed("b", 612) },
            DisplayMode::Native,
            now,
        ).unwrap();
        c.restore_agent_at("b", now, &mut next).unwrap();
        assert_ne!(
            c.active().unwrap().intent_seq,
            c.active().unwrap().participants["a"].recovery.as_ref().unwrap().intent_seq,
            "предусловие: Restore другого Agent изменил общий intent, recovery A сохранил прежний"
        );

        let mut released = idle_without_file(600, 0, 3);
        released.session_id = 3;
        c.on_status_reconciled("a", &released, now, &mut next);
        let request = c.recovery_requests().into_iter().find(|request| request.agent_id == "a")
            .expect("PSE Open нового материала ожидает готовности");
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1, "старый Video Idle не должен блокировать новый Open");
        assert_eq!(open.open[0].show_id, 610);
        assert_eq!(open.open[0].display_mode, DisplayMode::Pse);
        assert_eq!(open.open[0].file, file());
        assert!(c.recovery_action_current(&open.open[0]));
        let mut shown = status(610, 1, open.open[0].operation_id, 4);
        shown.session_id = 3;
        shown.display_mode = DisplayMode::Pse;
        c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert!(c.active().unwrap().participants["c"].recovery.is_none());
        let repeated = c.on_status_reconciled("a", &released, now, &mut next);
        assert!(repeated.open.is_empty(), "старый Video не запускается повторно");
    }

    #[test]
    fn close_summary_separates_confirmed_closing_offline_and_failed() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20), seed("c", 30)]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("c", &status(30, 1, 0, 1), now);
        c.close_active();
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.on_offline("b", 1);
        c.active.as_mut().unwrap().participants.get_mut("c").unwrap().error = Some("stuck".into());
        let summary = c.close_summary().unwrap();
        assert_eq!(summary.total, 3);
        assert_eq!(summary.confirmed, 1);
        assert_eq!(summary.offline, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.closing, 0);
    }

    #[test]
    fn late_timeout_offline_reconnect_and_capability_are_explicit() {
        let mut c = coordinator(true);
        let now = Instant::now();
        let mut id = 0;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.next(now, &mut next).unwrap();
        c.expire(now + Duration::from_secs(6));
        assert!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().error.is_some());
        c.on_offline("a", 1);
        assert_eq!(c.active().unwrap().participants["a"].state(2), SlideSyncState::Offline);
        let mut returned = status(10, 4, 0, 4);
        returned.session_id = 2;
        let plan = c.on_status("a", &returned, now);
        assert!(plan.commands.is_empty(), "reconnect не запускает автоматический переход");
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.session_id, 2);
        assert_eq!(participant.current_position, position(4));
        assert!(participant.pending.is_none());
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 2, "оба участника с ошибкой/тайм-аутом требуют коррекции");
        assert!(sync.commands.iter().any(|command| command.agent_id == "a" && command.session_id == 2));
        let rejected_operation = c.active().unwrap().participants["b"].pending.as_ref().unwrap().operation_id;
        c.on_reject("b", 1, rejected_operation, "bad slide".into());
        assert!(c.active().unwrap().participants["b"].pending.as_ref().unwrap().error.is_some());
        c.active.as_mut().unwrap().participants.get_mut("b").unwrap().slide_sync = false;
        assert_eq!(c.active().unwrap().participants["b"].state(2), SlideSyncState::Unsupported);
    }

    #[test]
    fn reconnect_with_other_show_does_not_replace_participant() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_offline("a", 1);
        let mut other = status(99, 7, 0, 1);
        other.session_id = 2;
        other.file = Some(other_file());
        c.on_status("a", &other, now);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.session_id, 1);
        assert_eq!(participant.current_position, position(2));
        assert!(!participant.online);
    }

    #[test]
    fn manual_sync_skips_offline_and_unknown_runtime_without_fake_confirmation() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.active.as_mut().unwrap().participants.get_mut("b").unwrap().current_position = None;
        let mut id = 700;
        let mut next = || { id += 1; id };
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 1);
        assert_eq!(sync.commands[0].agent_id, "b");
        assert_eq!(c.sync_correction_count(), 0);
        assert_eq!(c.sync_summary(), Some((0, 2)), "offline и unknown не выдаются за синхронизированные");
    }

    #[test]
    fn authorized_session_filters_late_status_and_reconciles_current_reconnect() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.authorize_session("a", 2);
        let mut stale = status(10, 5, 0, 2);
        stale.session_id = 1;
        c.on_status("a", &stale, now);
        assert_eq!(c.active().unwrap().participants["a"].current_position,
            position(2),
            "статус прежней сессии не применяется");
        let mut fresh = status(10, 6, 0, 3);
        fresh.session_id = 2;
        let mut id = 700;
        let mut next = || { id += 1; id };
        let plan = c.on_status_reconciled("a", &fresh, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 1);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.session_id, 2);
        assert_eq!(participant.current_position, position(6));
        assert!(participant.pending.is_some());
    }

    #[test]
    fn offline_close_then_reconnect_accepts_idle_without_file() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        assert!(c.close_active().close.is_empty());
        c.authorize_session("a", 2);
        let mut closed = idle_without_file(10, 700, 2);
        closed.session_id = 2;
        c.on_status("a", &closed, now);
        assert!(c.active().is_none(), "единственный участник подтвердил Idle без FileMeta");
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn restarted_agent_initial_idle_preserves_desired_show_for_recovery() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let plan = c.on_status("a", &initial, now);
        assert!(plan.commands.is_empty() && plan.open.is_empty(), "Open ждёт готовности материала");
        assert!(c.active().is_some(), "начальный Idle не удаляет желаемый показ");
        assert_eq!(c.active().unwrap().participants["a"].state(1), SlideSyncState::WaitingMaterial);
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn same_show_after_reconnect_restores_target_automatically() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut resumed = status(10, 6, 0, 2);
        resumed.session_id = 2;
        let mut id = 800;
        let mut next = || { id += 1; id };
        let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].session_id, 2);
        assert_eq!(plan.commands[0].position, 1);
        let repeated = c.on_status_reconciled("a", &resumed, now, &mut next);
        assert!(repeated.commands.is_empty(), "повторный статус не дублирует GoToSlide");
        let operation = plan.commands[0].operation_id;
        resumed.current_slide = Some(1);
        resumed.operation_id = operation;
        resumed.state_seq = 3;
        c.on_status_reconciled("a", &resumed, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn reconnect_with_other_show_keeps_desired_show_and_waits_for_current_material() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut other = status(99, 2, 0, 2);
        other.session_id = 2;
        other.file = Some(other_file());
        c.on_status("a", &other, now);
        let active = c.active().unwrap();
        let participant = &active.participants["a"];
        assert_eq!(participant.session_id, 2, "сессия обновлена по авторизованному соединению");
        assert_eq!(participant.show_id, 10, "желаемый показ не заменён фактическим чужим");
        assert_eq!(participant.current_position, position(2));
        assert_eq!(participant.state(1), SlideSyncState::WaitingMaterial);
    }

    #[test]
    fn server_stop_marks_sessions_offline_and_preserves_possible_resources() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        assert_eq!(c.retired().count(), 1);
        c.revoke_sessions();
        assert!(!c.active().unwrap().participants["a"].online);
        assert!(!c.retired().next().unwrap().participant.online);
        c.authorize_session("a", 5);
        let mut returned = idle_without_file(10, 710, 2);
        returned.session_id = 5;
        c.on_status("a", &returned, now);
        assert_eq!(c.retired().count(), 0, "подтверждённое состояние принято после рестарта сервера");
    }

    #[test]
    fn agent_restart_initial_idle_releases_only_that_agents_retired_shows() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        c.on_offline("a", 1);
        c.on_offline("b", 1);
        // B исключён из новой группы; A продолжает с новым материалом.
        c.start(2, other_file(), vec![seed("a", 30)]);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let mut id = 880;
        let mut next = || { id += 1; id };
        let plan = c.on_status_reconciled("a", &initial, now, &mut next);
        assert!(plan.commands.is_empty() && plan.close.is_empty() && plan.open.is_empty());
        assert_eq!(c.retired().count(), 1, "Idle A не освобождает retired B");
        assert!(c.retired().all(|old| old.participant.agent_id == "b"));
        assert_eq!(c.active().unwrap().participants["a"].state(1), SlideSyncState::WaitingMaterial);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    }

    #[test]
    fn image_reconnect_reports_single_without_auto_open() {
        let mut c = ShowCoordinator::default();
        let material = FileMeta { sha256: "d".repeat(64), size: 1, name: "photo.png".into() };
        c.start(9, material.clone(), vec![seed("a", 91)]);
        c.authorize_session("a", 1);
        let mut shown = PresentationStatus::idle();
        shown.session_id = 1;
        shown.show_id = 91;
        shown.phase = PresentationPhase::Shown;
        shown.file = Some(material);
        c.on_status("a", &shown, Instant::now());
        assert_eq!(c.active().unwrap().participants["a"].current_position, Some(ShowPosition::Single));
        c.revoke_sessions();
        assert_eq!(c.active().unwrap().participants["a"].state(ShowPosition::Single), SlideSyncState::Offline);
        c.authorize_session("a", 2);
        shown.session_id = 2;
        c.on_status("a", &shown, Instant::now());
        assert_eq!(c.active().unwrap().participants["a"].current_position, Some(ShowPosition::Single));
        assert_eq!(c.active().unwrap().participants["a"].state(ShowPosition::Single), SlideSyncState::Synchronized);
    }

    #[test]
    fn reconnect_with_correct_position_creates_no_commands() {
        let mut c = ShowCoordinator::default();
        c.start(1, pdf_file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &pdf_status(10, 4, 0, 1, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        assert!(c.go_to(4, now, &mut next).unwrap().commands.is_empty());
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let plan = c.on_status_reconciled("a", &pdf_status(10, 4, 0, 2, 2), now, &mut next);
        assert!(plan.commands.is_empty() && plan.open.is_empty() && plan.close.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn reconnect_restores_latest_target_changed_while_offline() {
        let mut c = ShowCoordinator::default();
        c.start(1, pdf_file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &pdf_status(10, 1, 0, 1, 1), now);
        c.on_offline("a", 1);
        let mut id = 200;
        let mut next = || { id += 1; id };
        assert!(c.go_to(5, now, &mut next).unwrap().commands.is_empty());
        c.authorize_session("a", 2);
        let plan = c.on_status_reconciled("a", &pdf_status(10, 2, 0, 2, 2), now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 5);
        assert_eq!(plan.commands[0].session_id, 2);
        assert_eq!(c.active().unwrap().target_slide, 5);
    }

    #[test]
    fn material_change_while_offline_opens_only_new_material() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        let mut id = 300;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        c.authorize_session("a", 2);
        let mut old = status(10, 1, 0, 2);
        old.session_id = 2;
        let plan = c.on_status_reconciled("a", &old, now, &mut next);
        assert!(plan.open.is_empty(), "сначала дожидаемся точного материала в кэше");
        assert_eq!(plan.close.len(), 1, "известный A освобождается до Open B");
        let mut released = idle_without_file(10, plan.close[0].operation_id, 3);
        released.session_id = 2;
        c.on_status_reconciled("a", &released, now, &mut next);
        let request = c.recovery_requests().pop().expect("ожидание материала B");
        assert_eq!(request.file, other_file());
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].show_id, 20);
        assert_eq!(open.open[0].file, other_file());
        assert!(c.recovery_action_current(&open.open[0]));

        let mut released_a = idle_without_file(10, 301, 3);
        released_a.session_id = 2;
        let after_release = c.on_status_reconciled("a", &released_a, now, &mut next);
        assert!(after_release.open.is_empty(), "Idle retired A не отменяет уже отправленный Open B");
        assert_eq!(c.retired().count(), 0);
        let mut shown_b = status(20, 1, open.open[0].operation_id, 4);
        shown_b.session_id = 2;
        shown_b.file = Some(other_file());
        let sync = c.on_status_reconciled("a", &shown_b, now, &mut next);
        assert!(sync.open.is_empty());
        assert_eq!(sync.commands.len(), 1);
        assert_eq!(sync.commands[0].position, 3);
    }

    #[test]
    fn close_cancels_deferred_open_and_reconnect_close_is_not_repeated() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let mut id = 400;
        let mut next = || { id += 1; id };
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().unwrap();
        c.close_active();
        assert!(c.recovery_requests().is_empty());
        assert!(c.recover_open(&request, now, &mut next).open.is_empty(), "Close отменяет отложенный Open");

        let mut shown = status(10, 1, 0, 2);
        shown.session_id = 2;
        let close = c.on_status_reconciled("a", &shown, now, &mut next);
        assert_eq!(close.close.len(), 1);
        assert_eq!(close.close[0].show_id, 10);
        let repeated = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(repeated.close.is_empty());
        let mut idle = idle_without_file(10, close.close[0].operation_id, 3);
        idle.session_id = 2;
        c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(c.active().is_none());
    }

    #[test]
    fn close_after_offline_material_change_waits_for_both_show_ids() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        c.close_active();
        c.authorize_session("a", 2);
        let mut old = status(10, 1, 0, 2);
        old.session_id = 2;
        let mut id = 450;
        let mut next = || { id += 1; id };
        let close = c.on_status_reconciled("a", &old, now, &mut next);
        assert_eq!(close.close.len(), 2);
        assert!(close.close.iter().any(|command| command.show_id == 10));
        assert!(close.close.iter().any(|command| command.show_id == 20));
        assert!(c.on_status_reconciled("a", &old, now, &mut next).close.is_empty());

        let mut idle_a = idle_without_file(10, 451, 3);
        idle_a.session_id = 2;
        c.on_status_reconciled("a", &idle_a, now, &mut next);
        assert!(c.active().is_some(), "Idle A не подтверждает закрытие B");
        let mut idle_b = idle_without_file(20, 452, 4);
        idle_b.session_id = 2;
        c.on_status_reconciled("a", &idle_b, now, &mut next);
        assert!(c.active().is_none());
    }

    #[test]
    fn image_single_reconnect_needs_no_navigation_and_can_reopen() {
        let material = FileMeta { sha256: "d".repeat(64), size: 1, name: "photo.png".into() };
        let mut c = ShowCoordinator::default();
        c.start(1, material.clone(), vec![seed("a", 10)]);
        let now = Instant::now();
        let mut shown = PresentationStatus::idle();
        shown.session_id = 1;
        shown.show_id = 10;
        shown.phase = PresentationPhase::Shown;
        shown.file = Some(material.clone());
        shown.state_seq = 1;
        c.on_status("a", &shown, now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        shown.session_id = 2;
        shown.state_seq = 2;
        let mut id = 600;
        let mut next = || { id += 1; id };
        let correct = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(correct.commands.is_empty() && correct.open.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());

        c.on_offline("a", 2);
        c.authorize_session("a", 3);
        let mut initial = idle_without_file(0, 0, 3);
        initial.session_id = 3;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().unwrap();
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        shown.session_id = 3;
        shown.operation_id = open.open[0].operation_id;
        shown.state_seq = 4;
        let reopened = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(reopened.commands.is_empty(), "Single не получает GoToSlide");
        assert_eq!(c.active().unwrap().participants["a"].state(ShowPosition::Single), SlideSyncState::Synchronized);
    }

    #[test]
    fn excluded_offline_agent_closes_retired_show_without_reopening() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.on_status("b", &status(20, 5, 0, 1), now);
        c.on_offline("a", 1);
        // A исключён из новой группы, B продолжает с новым материалом.
        c.start(2, other_file(), vec![seed("b", 30)]);
        c.authorize_session("a", 2);
        let mut id = 1100;
        let mut next = || { id += 1; id };
        assert!(c.recovery_requests().is_empty(), "исключённому Agent не отправляется Open");
        let closes = c.retired_close_requests(now, &mut next);
        assert_eq!(closes.len(), 1);
        assert_eq!(closes[0].agent_id, "a");
        assert_eq!(closes[0].show_id, 10);
        assert_eq!(closes[0].session_id, 2);
        assert!(c.retired_close_requests(now, &mut next).is_empty(), "Close не дублируется до подтверждения");

        let active = c.active().unwrap();
        assert!(active.participants.contains_key("b"));
        assert_eq!(active.participants["b"].show_id, 30);
        assert_eq!(active.participants["b"].phase, PresentationPhase::Preparing);

        let mut released = idle_without_file(10, closes[0].operation_id, 2);
        released.session_id = 2;
        c.on_status("a", &released, now);
        assert!(c.retired().all(|old| old.participant.agent_id == "b"));
        assert!(c.active().is_some(), "активный показ B не затронут");
        assert!(c.active().unwrap().participants.contains_key("b"));
    }

    #[test]
    fn restarted_agent_opens_current_material_and_restores_latest_target() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 1200;
        let mut next = || { id += 1; id };
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        c.go_to(3, now, &mut next).unwrap();
        c.authorize_session("a", 2);

        // Перезапущенный Agent с тем же профилем и кэшем начинает с Idle 0.
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let plan = c.on_status_reconciled("a", &initial, now, &mut next);
        assert!(plan.commands.is_empty() && plan.open.is_empty());
        assert_eq!(c.retired().count(), 0, "прежний процесс Agent больше не держит показ");
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));

        let request = c.recovery_requests().pop().expect("ожидание материала в кэше");
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].show_id, 20);
        let mut shown = status(20, 1, open.open[0].operation_id, 2);
        shown.session_id = 2;
        shown.file = Some(other_file());
        let goto = c.on_status_reconciled("a", &shown, now, &mut next);
        assert_eq!(goto.commands.len(), 1);
        assert_eq!(goto.commands[0].position, 3);
        let mut done = status(20, 3, goto.commands[0].operation_id, 3);
        done.session_id = 2;
        done.file = Some(other_file());
        c.on_status_reconciled("a", &done, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn return_local_exit_survives_reconnect_without_automatic_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        let mut initial = PresentationStatus::idle();
        initial.session_id = 2;
        initial.state_seq = 1;
        c.on_status("a", &initial, now);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.online && participant.locally_closed);
        assert!(participant.recovery.is_none());
        assert!(c.recovery_requests().is_empty());
        assert!(c.request_return("a", 1, 10, 1).is_err(), "старая сессия не авторизует возврат");
    }

    #[test]
    fn second_pse_reconnect_with_running_runtime_needs_no_open() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Pse);
        c.on_status("a", &second_pse_status(10, 3, 0, 1), now);
        let mut id = 2000;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut resumed = second_pse_status(10, 3, 0, 2);
        resumed.session_id = 2;
        let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
        assert!(plan.open.is_empty(), "работающий PSE не открывается повторно");
        assert!(plan.commands.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn second_pse_restart_restores_latest_target() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Pse);
        c.on_status("a", &second_pse_status(10, 2, 0, 1), now);
        let mut id = 2100;
        let mut next = || { id += 1; id };
        c.go_to(4, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().expect("PSE waiting material");
        assert_eq!(request.display_mode, DisplayMode::Pse);
        assert_eq!(request.slide, Some(4));
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Pse);
        assert_eq!(open.open[0].slide, Some(4));
        let mut shown = second_pse_status(10, 4, open.open[0].operation_id, 2);
        shown.session_id = 2;
        c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn controller_restore_and_sync_use_second_pse_and_do_not_restart_others() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Pse),
                ("b".to_string(), DisplayMode::Pse),
            ])
        );
        c.on_status("a", &second_pse_status(10, 1, 0, 1), now);
        c.on_status("b", &second_pse_status(20, 1, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 600, 2), now);
        assert!(c.active().unwrap().participants["a"].locally_closed);
        let mut id = 2200;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        let plan = c.synchronize(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "работающий PSE B уже получил GoTo; повтор не нужен");
        assert!(c.recovery_requests().is_empty());
        c.restore_agent("a").unwrap();
        let request = c.recovery_requests().pop().expect("PSE A возвращается");
        assert_eq!(request.agent_id, "a");
        assert_eq!(request.display_mode, DisplayMode::Pse);
        assert_eq!(request.slide, Some(2));
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Pse);
    }

    #[test]
    fn reconnect_mixed_native_second_pse_old_uses_individual_capabilities() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("native", 10), seed("second_pse", 20), seed("old", 30)],
            &BTreeMap::from([("second_pse".to_string(), DisplayMode::Pse)])
        );
        c.update_slide_animation_capability("native", true);
        c.update_absolute_click_capability("native", true);
        for (id, show) in [("native", 10), ("second_pse", 20), ("old", 30)] {
            c.on_status(id, &status_click(show, 12, 0, 3, 0, 1), now);
            c.on_offline(id, 1);
            c.authorize_session(id, 2);
        }
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        let mut next = || 777;
        let mut native = status_click(10, 12, 0, 3, 0, 2);
        native.session_id = 2;
        let plan = c.on_status_reconciled("native", &native, now, &mut next);
        assert_eq!(plan.commands[0].click_index, Some(3));
        assert!(plan.commands[0].absolute_click);
        let mut second_pse = second_pse_status(20, 12, 0, 2);
        second_pse.session_id = 2;
        let plan = c.on_status_reconciled("second_pse", &second_pse, now, &mut next);
        assert_eq!(plan.commands[0].click_index, None);
        assert!(!plan.commands[0].absolute_click);
        let mut old = status_click(30, 12, 0, 3, 0, 2);
        old.session_id = 2;
        let plan = c.on_status_reconciled("old", &old, now, &mut next);
        assert_eq!(plan.commands[0].click_index, None);
        assert!(!plan.commands[0].absolute_click);
    }

    #[test]
    fn reconnect_matrix_24_native_only_corrects_needed_and_repeats_safely() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let seeds: Vec<ParticipantSeed> = (0..24)
            .map(|index| seed(&format!("agent-{index}"), 10 + index as u64))
            .collect();
        c.start(1, file(), seeds);
        for index in 0..24usize {
            let id = format!("agent-{index}");
            c.update_slide_animation_capability(&id, true);
            c.update_absolute_click_capability(&id, true);
            c.on_status(&id, &status_click(10 + index as u64, 12, 0, 3, 0, 1), now);
        }
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        let mut operation = 1000u64;
        let mut next = || { operation += 1; operation };
        let mut commands = Vec::new();
        for index in 0..24usize {
            let id = format!("agent-{index}");
            c.on_offline(&id, 1);
            c.authorize_session(&id, 2);
            let mut observed = status_click(10 + index as u64, 12, 0, 3, 0, 2);
            observed.session_id = 2;
            let plan = c.on_status_reconciled(&id, &observed, now, &mut next);
            assert!(plan.open.is_empty(), "reconnect не переоткрывает исправный показ");
            assert_eq!(plan.commands.len(), 1, "{id}");
            assert_eq!(plan.commands[0].position, ShowPosition::Indexed(15));
            assert_eq!(plan.commands[0].click_index, Some(3));
            assert!(plan.commands[0].absolute_click);
            commands.push((id, plan.commands[0].operation_id));
        }
        for (id, operation) in commands {
            let mut confirmed = status_click(10 + id[6..].parse::<u64>().unwrap(), 15, 3, 3, operation, 3);
            confirmed.session_id = 2;
            let plan = c.on_status_reconciled(&id, &confirmed, now, &mut next);
            assert!(plan.commands.is_empty());
            assert!(c.active().unwrap().participants[&id].recovery.is_none());
        }
        // Повторный короткий обрыв не повторяет уже достигнутую цель.
        c.on_offline("agent-0", 2);
        c.authorize_session("agent-0", 3);
        let mut observed = status_click(10, 15, 3, 3, 0, 4);
        observed.session_id = 3;
        let plan = c.on_status_reconciled("agent-0", &observed, now, &mut next);
        assert!(plan.commands.is_empty(), "повторный reconnect без изменений");
    }

    #[test]
    fn reconnect_corrects_slide_and_step_with_absolute_command_without_reopen() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_slide_animation_capability("a", true);
        c.update_absolute_click_capability("a", true);
        c.on_status("a", &status_click(10, 12, 0, 3, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut next = || 500;
        let mut observed = status_click(10, 12, 0, 3, 0, 2);
        observed.session_id = 2;
        let plan = c.on_status_reconciled("a", &observed, now, &mut next);
        assert!(plan.open.is_empty(), "исправную презентацию не переоткрываем");
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(15));
        assert_eq!(plan.commands[0].click_index, Some(3));
        assert!(plan.commands[0].absolute_click, "reconnect использует абсолютный шаг");
        let operation = plan.commands[0].operation_id;
        let mut confirmed_status = status_click(10, 15, 3, 3, operation, 3);
        confirmed_status.session_id = 2;
        let confirmed = c.on_status_reconciled("a", &confirmed_status, now, &mut next);
        assert!(confirmed.commands.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn reconnect_same_position_and_old_agent_produce_no_extra_step_command() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status_click(10, 15, 2, 3, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        c.active.as_mut().unwrap().target_click = Some(2);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut next = || 501;
        let mut observed = status_click(10, 15, 2, 3, 0, 2);
        observed.session_id = 2;
        let plan = c.on_status_reconciled("a", &observed, now, &mut next);
        assert!(plan.commands.is_empty(), "совпадение не требует команды");
        assert!(c.active().unwrap().participants["a"].recovery.is_none());

        // Старый Agent без шагов: сравнение только по слайду.
        let mut old = ShowCoordinator::default();
        old.start(1, file(), vec![seed("old", 10)]);
        old.on_status("old", &status_click(10, 15, 2, 3, 0, 1), now);
        old.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        old.active.as_mut().unwrap().target_click = Some(2);
        old.active.as_mut().unwrap().target_click_count = Some(3);
        old.on_offline("old", 1);
        old.authorize_session("old", 2);
        let mut next = || 502;
        let mut observed = status_click(10, 15, 0, 3, 0, 2);
        observed.session_id = 2;
        let plan = old.on_status_reconciled("old", &observed, now, &mut next);
        assert!(plan.commands.is_empty(), "старый Agent сравнивается только по слайду");
    }

    #[test]
    fn offline_agent_is_unavailable_without_queued_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_offline("a", 1);
        let mut id = 8050;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        assert!(c.recovery_requests().is_empty());
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Unavailable);
    }

    #[test]
    fn partial_group_success_does_not_hide_offline_agent() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_offline("b", 1);
        let mut id = 8060;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "здоровый Native не получает лишний GoTo");
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::Unavailable);
    }

    #[test]
    fn two_offline_agents_get_latest_target_after_reconnect() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.on_offline("b", 1);
        let mut id = 8200;
        let mut next = || { id += 1; id };
        let plan = c.go_to(5, now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "offline Agent не получает накопленный GoTo");
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(5));

        c.authorize_session("a", 2);
        c.authorize_session("b", 2);
        let mut a = status(10, 1, 0, 2);
        a.session_id = 2;
        let plan = c.on_status_reconciled("a", &a, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(5));
        assert!(plan.open.is_empty());
        let mut b = status(20, 1, 0, 2);
        b.session_id = 2;
        let plan = c.on_status_reconciled("b", &b, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(5));
        assert!(plan.open.is_empty());
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn mixed_native_second_pse_group_restores_modes_after_reconnect() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Pse)
        ]);
        c.start_with_modes(1, file(), vec![seed("a", 10), seed("b", 20)], &modes);
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &second_pse_status(20, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.on_offline("b", 1);
        let mut id = 8210;
        let mut next = || { id += 1; id };
        c.go_to(4, now, &mut next).unwrap();
        c.authorize_session("a", 2);
        c.authorize_session("b", 2);

        let mut native = status(10, 1, 0, 2);
        native.session_id = 2;
        let plan = c.on_status_reconciled("a", &native, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(4));
        assert!(plan.open.is_empty());
        let mut second_pse = second_pse_status(20, 1, 0, 2);
        second_pse.session_id = 2;
        let plan = c.on_status_reconciled("b", &second_pse, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(4));
        assert!(plan.open.is_empty());
        let active = c.active().unwrap();
        assert_eq!(active.participants["a"].display_mode, DisplayMode::Native);
        assert_eq!(active.participants["b"].display_mode, DisplayMode::Pse);
        assert_eq!(active.participants["a"].actual_display_mode, Some(DisplayMode::Native));
        assert_eq!(active.participants["b"].actual_display_mode, Some(DisplayMode::Pse));
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn offline_during_restore_is_reported_without_open_or_second_operation() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8220;
        let mut next = || { id += 1; id };
        let first = c.restore_all(now, &mut next).unwrap();
        assert_eq!(first.commands.len(), 1);
        let operation = first.commands[0].operation_id;
        c.on_offline("a", 1);
        c.restore_tick(now);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Unavailable);
        assert!(c.recovery_requests().is_empty(), "offline restore не ставит Open в очередь");

        c.authorize_session("a", 2);
        let mut shown = status(10, 1, operation, 2);
        shown.session_id = 2;
        let plan = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(plan.open.is_empty());
        let retry = c.restore_all(now, &mut next).unwrap();
        assert_eq!(retry.open.len(), 0, "ручной повтор не дублирует Open");
        assert_eq!(c.recovery_requests().len(), 0);
        let pending = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert_ne!(pending.operation_id, operation, "повтор создаёт новую операцию только для навигации");
    }

    #[test]
    fn restart_respects_latest_mute_policy() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            5000,
            video_file(),
            vec![video_chair_seed("a", 10), video_chair_seed("b", 20)]
        );
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 1, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 1, Some(false), None), now);
        let mut id = 9700;
        let mut next = || { id += 1; id };
        // Mute → Unmute → Mute: актуально последнее желаемое значение.
        c.video_set_muted_all(true, &mut next).unwrap();
        c.video_set_muted_all(false, &mut next).unwrap();
        c.video_set_muted_all(true, &mut next).unwrap();
        let blocked = c.video_control_all(VideoControl::Restart, &mut next).unwrap();
        assert!(blocked.video.is_empty(), "Restart не обходит неподтверждённый mute");
        // Устаревшее подтверждение false не считается подтверждением последнего mute.
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 2, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 2, Some(false), None), now);
        assert!(
            c.video_control_all(VideoControl::Restart, &mut next)
                .unwrap()
                .video
                .is_empty()
        );
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 3, None, Some("mute failed")), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 3, None, Some("mute failed")), now);
        assert!(
            c.video_control_all(VideoControl::Restart, &mut next)
                .unwrap()
                .video
                .is_empty(),
            "ошибка mute запрещает запуск"
        );
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 4, Some(true), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 4, Some(true), None), now);
        let allowed = c.video_control_all(VideoControl::Restart, &mut next).unwrap();
        assert_eq!(allowed.video.len(), 2, "подтверждённый mute разрешает Restart");
        c.video_set_muted_all(false, &mut next).unwrap();
        let audible = c.video_control_all(VideoControl::Restart, &mut next).unwrap();
        assert_eq!(audible.video.len(), 2, "при включённом звуке Restart разрешён");
    }

    #[test]
    fn ooxml_reconnect_restores_slide_without_inventing_native_click() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 10_100;
        let mut next = || { id += 1; id };
        c.authorize_session("a", 1);
        c.update_slide_animation_capability("a", true);
        c.update_absolute_click_capability("a", true);
        c.on_status("a", &status_click(10, 2, 0, 5, 0, 1), now);
        c.go_to(5, now, &mut next).unwrap();
        {
            let active = c.active.as_mut().unwrap();
            active.local_ooxml = true;
            active.target_click = Some(3);
            active.target_click_count = Some(5);
            active.restore_click = Some(3);
        }
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut resumed = status_click(10, 2, 0, 5, 0, 2);
        resumed.session_id = 2;
        let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(5));
        assert_eq!(plan.commands[0].click_index, None);
        assert!(!plan.commands[0].absolute_click);
        let operation = plan.commands[0].operation_id;
        let mut confirmed = status_click(10, 5, 0, 5, operation, 3);
        confirmed.session_id = 2;
        c.on_status_reconciled("a", &confirmed, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.recovery.is_none());
        assert!(participant.native_navigation.visual_phase_unknown);
        assert_eq!(
            participant.native_navigation.last_outcome.as_deref(),
            Some("slide_observed_animation_unknown")
        );

        let restore = c.restore_agent_at("a", now, &mut next).unwrap();
        assert_eq!(restore.commands.len(), 1);
        assert!(restore.open.is_empty());
        assert!(restore.native_actions.is_empty());
        assert!(restore.media.is_empty());
        assert_eq!(restore.commands[0].position, ShowPosition::Indexed(5));
        assert_eq!(restore.commands[0].click_index, None);
        assert!(!restore.commands[0].absolute_click);
        assert_eq!(c.active().unwrap().target_click, None);
        assert_eq!(c.active().unwrap().restore_click, None);

        let restore_operation = restore.commands[0].operation_id;
        let mut restored = status_click(10, 5, 0, 5, restore_operation, 4);
        restored.session_id = 2;
        let confirmation = c.on_status_reconciled("a", &restored, now, &mut next);
        assert!(confirmation.commands.is_empty() && confirmation.native_actions.is_empty());
        let repeated = c.on_status_reconciled("a", &restored, now, &mut next);
        assert!(repeated.commands.is_empty() && repeated.native_actions.is_empty());
        c.restore_tick(now + Duration::from_millis(10));
        let result = c.restore_result("a").unwrap();
        assert_eq!(result.outcome, RestoreOutcome::Unconfirmed);
        assert!(result.detail.contains("фазы анимации неизвестно"));
    }

    #[test]
    fn ooxml_restore_keeps_confirmed_animation_phase_known() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut next = || 10_200;
        c.authorize_session("a", 1);
        c.update_slide_animation_capability("a", true);
        c.update_absolute_click_capability("a", true);
        c.on_status("a", &status_click(10, 5, 1, 5, 0, 1), now);
        {
            let active = c.active.as_mut().unwrap();
            active.local_ooxml = true;
            active.target_slide = ShowPosition::Indexed(5);
            active.operator_observed = Some(PlaybackPosition {
                slide: Some(5),
                click: Some(1),
                click_count: Some(5),
            });
            active
                .participants
                .get_mut("a")
                .unwrap()
                .semantic_clicks
                .insert((5, 1), 1);
        }
        let restore = c.restore_agent_at("a", now, &mut next).unwrap();
        assert!(restore.commands.is_empty() && restore.native_actions.is_empty(), "{restore:#?}");
        assert!(!c.active().unwrap().participants["a"].native_navigation.visual_phase_unknown);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
    }

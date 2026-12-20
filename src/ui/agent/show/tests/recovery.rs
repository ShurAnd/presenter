use super::*;

    fn mark_current_opened(show: &mut AgentShow, shown: bool) {
        let identity = show.players.current().unwrap().identity().clone();
        show.current.as_mut().unwrap().open_started = true;
        show.status.phase = if shown { PresentationPhase::Shown } else { PresentationPhase::Starting };
        show.apply_player_event(identity.clone(), PlayerEventKind::CommandAccepted(PlayerOperationKind::Open));
        show.apply_player_event(identity.clone(), PlayerEventKind::ResourceCreated { surface: None });
        show.apply_player_event(identity.clone(), PlayerEventKind::Opened);
        if shown {
            show.apply_player_event(identity.clone(), PlayerEventKind::FirstFrame);
            show.apply_player_event(identity, PlayerEventKind::Shown);
        }
    }

    #[test]
    fn reconnect_after_shown_preserves_close_and_release_identity_through_a_b_c() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        test_open(&mut show, 1, 10, file("a.pptx", 'a'));
        let original = show.players.current().unwrap().identity().clone();
        mark_current_opened(&mut show, true);
        show.observe_command_session(8, 12);
        show.observe_command_session(9, 13);
        show.close(2, 10);
        assert!(show.players.current().unwrap().evidence().close_requested);
        assert_eq!(show.players.current().unwrap().identity().scope, original.scope);
        show.finish_current();
        assert!(show.current.is_none() && show.finishing.is_none());
        assert!(show.players.current().is_none());
        assert_eq!(show.players.retired_len(), 0);
        assert!(show.players.queued().is_none());

        test_open(&mut show, 3, 20, file("b.pptx", 'b'));
        mark_current_opened(&mut show, true);
        show.close(4, 20);
        show.finish_current();
        assert!(show.players.current().is_none());
        test_open(&mut show, 5, 30, file("c.pptx", 'c'));
        assert_eq!(show.players.current().unwrap().identity().show_id, 30);
        assert_eq!(show.players.retired_len(), 0);
        assert!(show.players.queued().is_none());
    }

    #[test]
    fn reconnect_during_opening_keeps_resource_addressable() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        test_open(&mut show, 1, 10, file("a.pptx", 'a'));
        mark_current_opened(&mut show, false);
        show.observe_command_session(8, 12);
        show.close(2, 10);
        assert!(show.players.current().unwrap().evidence().close_requested);
        show.finish_current();
        assert!(show.players.current().is_none());
        assert_eq!(show.players.retired_len(), 0);
    }

    #[test]
    fn reconnect_during_closing_updates_only_operation_identity() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        test_open(&mut show, 1, 10, file("a.pptx", 'a'));
        let original = show.players.current().unwrap().identity().clone();
        mark_current_opened(&mut show, true);
        show.close(2, 10);
        show.observe_command_session(8, 12);
        show.close(3, 10);
        let record = show.players.current().unwrap();
        assert_eq!(record.identity().scope, original.scope);
        assert_eq!(record.operation().id, 3);
        assert_eq!(record.operation().kind, PlayerOperationKind::Close);
        show.finish_current();
        assert!(show.players.current().is_none());
    }

    #[test]
    fn reconnect_releases_finishing_resource_without_touching_current() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        test_open(&mut show, 1, 10, file("a.pptx", 'a'));
        mark_current_opened(&mut show, true);
        test_open(&mut show, 2, 20, file("b.pptx", 'b'));
        assert!(show.finishing.is_some());
        show.observe_command_session(8, 12);
        show.release_finishing();
        assert_eq!(show.players.retired_len(), 0);
        assert_eq!(show.players.current().unwrap().identity().show_id, 20);
        assert_eq!(show.current.as_ref().unwrap().show_id, 20);
    }

    #[test]
    fn reconnect_cancels_both_sides_of_queued_open() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        test_open(&mut show, 1, 10, file("a.pptx", 'a'));
        mark_current_opened(&mut show, true);
        show.close(2, 10);
        test_queue(&mut show, 3, 20, file("b.pptx", 'b'));
        assert!(show.players.queued().is_some() && show.queued_open.is_some());
        show.observe_command_session(8, 12);
        show.close(4, 20);
        assert!(show.queued_open.is_none());
        assert!(show.players.queued().is_none());
        assert!(show.current.as_ref().is_some_and(|current| current.show_id == 10));
    }

    #[test]
    fn reconnect_force_reset_addresses_existing_physical_player() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        test_open(&mut show, 1, 10, file("a.pptx", 'a'));
        let original = show.players.current().unwrap().identity().clone();
        mark_current_opened(&mut show, true);
        show.observe_command_session(8, 12);
        show.force_reset(9, 10);
        let record = show.players.current().unwrap();
        assert_eq!(record.identity().scope, original.scope);
        assert_eq!(record.operation().kind, PlayerOperationKind::Reset);
        assert_eq!(record.operation().id, 9);
        show.finish_current();
        assert!(show.players.current().is_none());
    }

    #[test]
    fn repeated_open_after_reconnect_preserves_physical_identity() {
        let (events, _rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        agent.stop();
        let mut show = empty_show();
        let material = file("same.pptx", 'a');
        show.observe_command_session(7, 11);
        show.open_material_mode(
            MaterialKind::PowerPoint,
            1,
            10,
            material.clone(),
            DisplayMode::Native,
            &agent,
        );
        let original = show.players.current().unwrap().identity().clone();
        show.observe_command_session(8, 12);
        show.open_material_mode(
            MaterialKind::PowerPoint,
            2,
            10,
            material,
            DisplayMode::Native,
            &agent,
        );
        assert_eq!(show.players.current().unwrap().identity(), &original);
        assert_eq!(show.current.as_ref().unwrap().operation_id, 2);
        assert_eq!(show.current.as_ref().unwrap().player.as_ref(), Some(&original));
    }

    #[test]
    fn same_file_can_start_with_new_identity_after_confirmed_reset() {
        let mut show = empty_show();
        let material = file("same.pptx", 'a');
        show.observe_command_session(7, 11);
        test_open(&mut show, 1, 10, material.clone());
        mark_current_opened(&mut show, true);
        let first = show.players.current().unwrap().identity().clone();
        show.force_reset(2, 10);
        show.finish_current();
        assert!(show.players.current().is_none());
        test_open(&mut show, 3, 20, material);
        let second = show.players.current().unwrap().identity().clone();
        assert_ne!(second.generation, first.generation);
        assert_eq!(second.show_id, 20);
        assert_eq!(show.players.retired_len(), 0);
    }

    #[test]
    fn reconnect_session_clears_unconfirmed_sequence_without_replay() {
        let mut show = empty_show();
        let mut presentation = current(10, 10, file("a.pptx", 'a'));
        presentation.phase = crate::PptPhase::Shown;
        show.current = Some(presentation);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(5);
        show.status.click_index = Some(0);
        show.status.click_count = Some(4);
        show.observe_command_session(1, 1);
        let first = GotoRequest { operation_id: 1, show_id: 10, slide: 5, click: Some(1), absolute: false };
        let second = GotoRequest { operation_id: 2, show_id: 10, slide: 5, click: Some(2), absolute: false };
        assert_eq!(show.accept_goto_request(first), GotoAccept::Accepted);
        assert_eq!(show.accept_goto_request(second), GotoAccept::Accepted);
        assert!(show.desired_goto.is_some());
        assert_eq!(show.goto_sequence.len(), 1);
        show.observe_command_session(2, 2);
        assert_eq!(show.desired_goto, None);
        assert_eq!(show.goto_sequence.len(), 0, "старая очередь не повторяется после reconnect");
        assert_eq!(show.last_command_session, 2);
    }

    #[test]
    fn reset_floor_is_scoped_to_authorized_connection_epoch() {
        let mut show = empty_show();
        show.observe_command_session(7, 11);
        show.force_reset(100, 10);
        assert_eq!(show.force_reset_floor, 100);
        show.observe_command_session(7, 11);
        assert!(operation_precedes_force_reset(99, show.force_reset_floor));
        show.observe_command_session(7, 12);
        assert_eq!(show.force_reset_floor, 0, "тот же числовой ID нового handshake получает новую границу");
        assert!(!operation_precedes_force_reset(3, show.force_reset_floor));
        show.force_reset(50, 10);
        show.observe_command_session(8, 13);
        assert_eq!(show.force_reset_floor, 0);
        assert!(!operation_precedes_force_reset(2, show.force_reset_floor));
    }

    #[test]
    fn reset_removes_only_target_navigation_and_deferred_media() {
        let mut show = empty_show();
        let a1 = GotoRequest { operation_id: 1, show_id: 10, slide: 2, click: Some(1), absolute: false };
        let a2 = GotoRequest { operation_id: 2, show_id: 10, slide: 2, click: Some(2), absolute: false };
        let b = GotoRequest { operation_id: 3, show_id: 20, slide: 7, click: Some(0), absolute: false };
        assert_eq!(show.accept_goto_request(a1), GotoAccept::Accepted);
        assert_eq!(show.accept_goto_request(a2), GotoAccept::Accepted);
        assert_eq!(show.accept_goto_request(b), GotoAccept::Accepted);
        show.goto_in_flight = Some(GotoFlight {
            request: a1,
            request_id: 50,
            com_gen: 10,
            started_click: Some(0),
            deadline: Instant::now() + GOTO_CONFIRM_TIMEOUT,
        });
        show.pending_video_command = Some(PendingVideoCommand {
            operation_id: 4,
            show_id: 10,
            control: crate::fleet::protocol::VideoControl::Start,
            deadline: Instant::now() + VIDEO_COMMAND_WAIT,
        });
        show.pending_video_mute = Some(PendingVideoCommand {
            operation_id: 5,
            show_id: 20,
            control: crate::fleet::protocol::VideoControl::SetMuted(true),
            deadline: Instant::now() + VIDEO_COMMAND_WAIT,
        });
        show.reset_goto_for_show(10);
        assert_eq!(show.desired_goto, None);
        assert!(show.goto_in_flight.is_none());
        assert_eq!(show.goto_sequence.queue.iter().copied().collect::<Vec<_>>(), vec![b]);
        assert!(show.pending_video_command.is_none());
        assert_eq!(show.pending_video_mute.as_ref().map(|pending| pending.show_id), Some(20));
    }

    #[test]
    fn chairman_ack_requires_matching_native_runtime() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file);
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        show.apply_chairman_update(1, Some(ChairmanAuthorityState {
            show_id: 99,
            presentation_sha256: "b".repeat(64),
            authority_epoch: 1,
        }));
        let ack = show.take_chairman_ack().expect("отказ применения");
        assert!(!ack.applied);
        assert!(ack.error.is_some());
        assert!(show.chairman_navigation().is_none());
    }

    #[test]
    fn cleared_chairman_can_be_reapplied_after_reconnect_with_same_receipt() {
        let mut show = empty_show();
        let file = file("a.pptx", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.current_slide = Some(1);
        let state = ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256,
            authority_epoch: 5,
        };
        show.apply_chairman_update(1, Some(state.clone()));
        assert!(show.take_chairman_ack().is_some());
        show.clear_chairman_authority();
        show.apply_chairman_update(1, Some(state.clone()));
        let ack = show.take_chairman_ack().expect("повторное применение после reconnect");
        assert!(ack.applied);
        assert_eq!(ack.state, Some(state));
    }

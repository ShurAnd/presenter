use super::*;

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

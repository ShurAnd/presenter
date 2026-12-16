use super::*;

    #[test]
    fn force_finish_revokes_chairman_and_stops_navigation() {
        let (mut c, now) = chairman_group();
        c.on_status("a", &status(10, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        assert!(matches!(c.control_source(), ControlSource::Chairman(_)));
        c.close_active();
        c.force_finish_active();
        assert!(matches!(c.control_source(), ControlSource::Operator));
        assert!(c.chairman_state_for_agent("a").is_none());
        assert!(c.active().is_none());
        let mut next = || 1;
        assert!(c.next(now, &mut next).is_err());
    }

    #[test]
    fn chairman_capture_during_preparation_cancels_and_ignores_ack() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        c.capture_control().unwrap();
        assert!(c.chairman_transfer().is_none());
        assert!(c.chairman_appointment().is_none());
        assert_eq!(c.control_source(), ControlSource::Operator);
        let late = ChairmanAuthorityAck {
            state: Some(state),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("a", 1, &late, now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
    }

    #[test]
    fn chairman_candidate_offline_and_native_error_clear_appointment() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        c.on_offline("a", 1);
        assert!(c.chairman_transfer().is_none());
        assert!(c.chairman_appointment().is_none());
        assert_eq!(c.control_source(), ControlSource::Operator);

        let (mut error, now) = chairman_group();
        assert!(error.begin_chairman_transfer("a", now).unwrap());
        let mut failed = status(10, 1, 0, 2);
        failed.phase = PresentationPhase::Failed;
        failed.error = Some("Native runtime error".into());
        error.on_status("a", &failed, now);
        assert!(error.chairman_prepare_tick(now).is_err());
        assert!(error.chairman_transfer().is_none());
        assert!(error.chairman_appointment().is_none());
        assert_eq!(error.control_source(), ControlSource::Operator);
    }

    #[test]
    fn chairman_reconnect_does_not_restore_authority_or_appointment() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        c.authorize_session("a", 2);
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c.chairman_appointment().is_none());
        let mut reconnected = status(10, 1, 0, 2);
        reconnected.session_id = 2;
        c.on_status("a", &reconnected, now);
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c
            .on_chairman_navigation("a", 2, &chairman_event(epoch, 5, 6), now, &mut || 1)
            .is_err());
    }

    #[test]
    fn restored_chairman_authority_is_not_restored() {
        let (c, _) = restored_group();
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c.chairman_state_for_agent("a").is_none());
        assert!(c.chairman_state_for_agent("b").is_none());
    }

    #[test]
    fn shared_chairman_preserves_operator_navigation_and_epoch_is_monotonic() {
        let (mut c, now) = chairman_group();
        let mut id = 4200;
        let mut next = || { id += 1; id };
        let first_epoch = complete_assignment(&mut c, "a", now).unwrap();
        assert!(c.next(now, &mut next).is_ok());
        assert!(c.go_to(2, now, &mut next).is_ok());
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert_eq!(c.chairman_state_for_agent("a").unwrap().authority_epoch, first_epoch);
        assert!(c.synchronize(now, &mut next).is_ok(), "ручная синхронизация разрешена");
        c.capture_control().unwrap();
        let before = c.active().unwrap().target_slide;
        c.go_to(3, now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        force_all_ready(&mut c);
        let second_epoch = complete_assignment(&mut c, "a", now).unwrap();
        assert!(second_epoch > first_epoch, "отзыв и назначение увеличивают поколение");
        assert!(c
            .on_chairman_navigation("a", 1, &chairman_event(first_epoch, 3, 7), now, &mut next)
            .is_err());
        assert_ne!(c.active().unwrap().target_slide, ShowPosition::Indexed(7));
        assert_eq!(before, ShowPosition::Indexed(2));
    }

    #[test]
    fn chairman_revokes_on_offline_error_local_exit_material_and_close() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        c.on_offline("a", 1);
        assert_eq!(c.control_source(), ControlSource::Operator);
        c.authorize_session("a", 2);
        c.on_status("a", &status(10, 1, 0, 2), now);
        assert_eq!(c.control_source(), ControlSource::Operator, "reconnect не возвращает власть");

        let (mut error, now) = chairman_group();
        complete_assignment(&mut error, "a", now).unwrap();
        let mut failed = status(10, 1, 0, 2);
        failed.error = Some("Native runtime error".into());
        error.on_status("a", &failed, now);
        assert_eq!(error.control_source(), ControlSource::Operator);
        assert!(error.chairman_appointment().is_none());

        let (mut local, now) = chairman_group();
        complete_assignment(&mut local, "a", now).unwrap();
        local.on_status("a", &idle_without_file(10, 0, 2), now);
        local.validate_chairman();
        assert_eq!(local.control_source(), ControlSource::Operator);

        let (mut material, _) = chairman_group();
        complete_assignment(&mut material, "a", now).unwrap();
        material.start(2, other_file(), vec![chairman_seed("a", 30)]);
        assert_eq!(material.control_source(), ControlSource::Operator);

        let (mut closed, _) = chairman_group();
        complete_assignment(&mut closed, "a", now).unwrap();
        closed.close_active();
        assert_eq!(closed.control_source(), ControlSource::Operator);
    }

    #[test]
    fn chairman_revocation_is_bounded_and_not_replayed_in_a_new_session() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        c.cancel_chairman_transfer().unwrap();
        assert_eq!(c.pending_chairman_revocation(), Some(("a".into(), 1)));
        c.finish_chairman_revocation("a", 1);
        assert_eq!(c.pending_chairman_revocation(), None);

        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        c.cancel_chairman_transfer().unwrap();
        c.authorize_session("a", 2);
        assert_eq!(c.pending_chairman_revocation(), None);

        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        c.on_offline("a", 1);
        assert_eq!(c.pending_chairman_revocation(), None);
    }

    #[test]
    fn chairman_waits_for_slow_native_terminal_without_later_authority_restore() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        c.active.as_mut().unwrap().participants.get_mut("a").unwrap().inflight = Some((777, 2));
        let mut pending = status(10, 1, 777, 2);
        pending.error = Some("фактический переход PowerPoint не подтверждён; COM-вызов ещё выполняется".into());
        c.on_status("a", &pending, now);
        assert_eq!(c.validate_chairman(), None);
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));

        c.on_status("a", &status(10, 2, 777, 3), now);
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert!(c.active().unwrap().participants["a"].inflight.is_none());

        let mut failed = status(10, 2, 778, 4);
        failed.error = Some("переход PowerPoint не выполнен".into());
        c.on_status("a", &failed, now);
        assert_eq!(c.control_source(), ControlSource::Operator);
    }

    #[test]
    fn video_chairman_assigns_controls_and_revokes() {
        use presentator_fleet::protocol::{
            ChairmanVideoCommand, ChairmanVideoControl, VideoControl, VideoPhase
        };
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            5000,
            video_file(),
            vec![video_chair_seed("a", 10), video_chair_seed("b", 20)]
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        enable_video_chairman(&mut c, &["a", "b"]);
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 1, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 1, Some(false), None), now);
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        let state = c.chairman_prepare_tick(now).unwrap().expect("video authority");
        let ack = presentator_fleet::protocol::ChairmanAuthorityAck {
            state: Some(state.clone()),
            applied: true,
            slide: None,
            sequence: 0,
            error: None
        };
        c.on_chairman_authority_delivered("a", 1, &Some(state.clone()), &Ok(()), now);
        c.on_chairman_ack_reconciled("a", 1, &ack, now, &mut || 1).unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert!(c.chairman_state_for_agent("a").is_some());
        let mut id = 9800;
        let mut next = || { id += 1; id };
        let command = ChairmanVideoCommand {
            show_id: 10,
            presentation_sha256: video_file().sha256,
            authority_epoch: state.authority_epoch,
            sequence: 1,
            control: ChairmanVideoControl::Start
        };
        let plan = c.on_chairman_video_command("a", 1, &command, &mut next).unwrap();
        assert_eq!(plan.video.len(), 2);
        assert!(plan.video.iter().all(|command| command.control == VideoControl::Start));
        let duplicate = c.on_chairman_video_command("a", 1, &command, &mut next).unwrap();
        assert!(duplicate.video.is_empty(), "повтор sequence не исполняется");
        let mut stale = command.clone();
        stale.sequence = 2;
        stale.authority_epoch = stale.authority_epoch.saturating_sub(1);
        assert!(c.on_chairman_video_command("a", 1, &stale, &mut next).is_err());
        let mut ordinary = command.clone();
        ordinary.sequence = 3;
        assert!(c.on_chairman_video_command("b", 1, &ordinary, &mut next).is_err());
        let mut pause = command.clone();
        pause.sequence = 4;
        pause.control = ChairmanVideoControl::Pause;
        assert_eq!(
            c.on_chairman_video_command("a", 1, &pause, &mut next)
                .unwrap()
                .video
                .len(),
            2
        );
        c.capture_control().unwrap();
        let mut after_revoke = command.clone();
        after_revoke.sequence = 5;
        assert!(c.on_chairman_video_command("a", 1, &after_revoke, &mut next).is_err());
        assert_eq!(c.control_source(), ControlSource::Operator);
    }

    #[test]
    fn video_chairman_is_revoked_on_offline_and_not_restored_by_reconnect() {
        use presentator_fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![video_chair_seed("a", 10)]);
        c.authorize_session("a", 1);
        enable_video_chairman(&mut c, &["a"]);
        c.on_status("a", &video_chair_status(10, VideoPhase::Playing, 1, Some(false), None), now);
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        c.on_chairman_authority_delivered("a", 1, &Some(state.clone()), &Ok(()), now);
        c.on_chairman_ack_reconciled(
            "a",
            1,
            &presentator_fleet::protocol::ChairmanAuthorityAck {
                state: Some(state),
                applied: true,
                slide: None,
                sequence: 0,
                error: None
            },
            now,
            &mut || 1
        )
        .unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        c.on_offline("a", 1);
        assert_eq!(c.control_source(), ControlSource::Operator);
        c.authorize_session("a", 2);
        let mut playing = video_chair_status(10, VideoPhase::Playing, 1, Some(false), None);
        playing.session_id = 2;
        c.on_status("a", &playing, now);
        assert_eq!(
            c.control_source(),
            ControlSource::Operator,
            "reconnect не восстанавливает полномочия автоматически"
        );
        assert_eq!(
            c.video_status("a").map(|video| video.state),
            Some(VideoPhase::Playing)
        );
    }

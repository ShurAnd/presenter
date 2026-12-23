use super::*;

    #[test]
    fn media_control_targets_selected_shape_and_skips_unavailable() {
        use presentator_fleet::protocol::MediaControl;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        c.update_embedded_media_capability("a", true);
        c.update_embedded_media_capability("b", true);
        c.on_status(
            "a",
            &status_with_media(10, 1, vec![media_obj(5, true), media_obj(6, false)], 1),
            now
        );
        c.on_status(
            "b",
            &status_with_media(20, 1, vec![media_obj(5, true), media_obj(6, false)], 1),
            now
        );
        let mut id = 7100;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.media_control(1, 6, MediaControl::Restart, &mut next).unwrap();
        assert_eq!(plan.media.len(), 2);
        assert!(plan.media.iter().all(|command| command.shape_id == 6));
        assert!(plan.media.iter().all(|command| command.control == MediaControl::Restart));
        assert_eq!(plan.commands.len(), 0, "медиа не меняет слайд");
        assert!(c.media_control(1, 7, MediaControl::Play, &mut next).is_err());
        assert!(c.media_control(2, 5, MediaControl::Play, &mut next).is_err());

        // Один Agent без подтверждённого списка не блокирует второго.
        let mut no_media = status(10, 1, 0, 2);
        no_media.media = None;
        c.on_status("a", &no_media, now);
        let plan = c.media_control(1, 5, MediaControl::Play, &mut next).unwrap();
        assert_eq!(plan.media.len(), 1);
        assert_eq!(plan.media[0].agent_id, "b");

        // Старый Agent без capability не получает команду.
        c.update_embedded_media_capability("b", false);
        assert!(c.media_control_scoped(1, 5, MediaControl::Play, Some("b"), &mut next).is_err());
        assert_eq!(c.active().unwrap().participants["b"].pending_media.len(), 0);
    }

    #[test]
    fn manual_sync_does_not_restart_media_or_reopen_healthy_show() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 800;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.commands.is_empty(), "корректная команда уже в полёте");
        let command = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert_eq!(command.target_slide, 2);
        c.on_status("a", &status(10, 2, command.operation_id, 2), now);
        assert!(c.synchronize(now, &mut next).unwrap().commands.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn video_seek_requires_every_recipient_operation_and_session() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(6200, video_file(), vec![seed("a", 10), seed("b", 20)]);
        c.update_video_seek_capability("a", true);
        c.update_video_seek_capability("b", true);
        c.on_status("a", &video_status(10, VideoPhase::Playing, 1), now);
        c.on_status("b", &video_status(20, VideoPhase::Playing, 1), now);
        let mut id = 9400;
        let mut next = || { id += 1; id };
        let plan = c.video_control_all(VideoControl::Seek(5.0), &mut next).unwrap();
        let op_a = plan
            .video
            .iter()
            .find(|command| command.agent_id == "a")
            .unwrap()
            .operation_id;
        let op_b = plan
            .video
            .iter()
            .find(|command| command.agent_id == "b")
            .unwrap()
            .operation_id;
        assert_eq!(c.video_seek_view().unwrap().required, 2);

        // Позиция одного Agent и старая телеметрия без operation_id не
        // подтверждают Seek.
        c.on_status("a", &video_status_op(10, VideoPhase::Playing, 2, 0, 5.0), now);
        let state = c.video_seek_state().unwrap();
        assert_eq!(state.phase, VideoSeekPhase::Pending);
        assert_eq!(state.confirmed_count(), 0);

        c.on_status("a", &video_status_op(10, VideoPhase::Playing, 3, op_a, 5.2), now);
        let state = c.video_seek_state().unwrap();
        assert_eq!(state.phase, VideoSeekPhase::Pending);
        assert_eq!(state.confirmed_count(), 1);
        assert!(
            !state.recipients["b"].confirmed,
            "позиция одного Agent не подтверждает всю группу"
        );

        let mut wrong_session = video_status_op(20, VideoPhase::Playing, 3, op_b, 4.9);
        wrong_session.session_id = 9;
        c.on_status("b", &wrong_session, now);
        assert_eq!(
            c.video_seek_state().unwrap().phase,
            VideoSeekPhase::Failed,
            "чужая сессия не подтверждает Seek"
        );
    }

    #[test]
    fn video_seek_confirms_only_after_all_recipients_report_target() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(6300, video_file(), vec![seed("a", 10), seed("b", 20)]);
        c.update_video_seek_capability("a", true);
        c.update_video_seek_capability("b", true);
        c.on_status("a", &video_status(10, VideoPhase::Paused, 1), now);
        c.on_status("b", &video_status(20, VideoPhase::Paused, 1), now);
        let mut id = 9500;
        let mut next = || { id += 1; id };
        let plan = c.video_control_all(VideoControl::Seek(8.0), &mut next).unwrap();
        let op_a = plan
            .video
            .iter()
            .find(|command| command.agent_id == "a")
            .unwrap()
            .operation_id;
        let op_b = plan
            .video
            .iter()
            .find(|command| command.agent_id == "b")
            .unwrap()
            .operation_id;

        c.on_status("a", &video_status_op(10, VideoPhase::Paused, 2, op_a, 8.4), now);
        assert_eq!(c.video_seek_state().unwrap().phase, VideoSeekPhase::Pending);
        c.on_status("b", &video_status_op(20, VideoPhase::Paused, 2, op_b, 7.7), now);
        let state = c.video_seek_state().unwrap();
        assert_eq!(state.phase, VideoSeekPhase::Confirmed);
        assert_eq!(state.confirmed_count(), 2);

        // Фиксированный допуск: позиция 10.5 с не подтверждает цель 7.0 с.
        let plan = c.video_control_all(VideoControl::Seek(7.0), &mut next).unwrap();
        let op_a = plan
            .video
            .iter()
            .find(|command| command.agent_id == "a")
            .unwrap()
            .operation_id;
        let op_b = plan
            .video
            .iter()
            .find(|command| command.agent_id == "b")
            .unwrap()
            .operation_id;
        c.on_status("a", &video_status_op(10, VideoPhase::Paused, 3, op_a, 10.5), now);
        c.on_status("b", &video_status_op(20, VideoPhase::Paused, 3, op_b, 7.4), now);
        assert_eq!(c.video_seek_state().unwrap().phase, VideoSeekPhase::Pending);
        c.expire(Instant::now() + VIDEO_SEEK_CONFIRM_TIMEOUT + Duration::from_millis(1));
        assert_eq!(c.video_seek_state().unwrap().phase, VideoSeekPhase::Failed);
        c.video_control_all(VideoControl::Seek(9.0), &mut next)
            .expect("после timeout допустима новая перемотка");
        assert_eq!(
            c.video_seek_state().map(|seek| (seek.target, seek.phase)),
            Some((9.0, VideoSeekPhase::Pending))
        );
        c.on_offline("a", 1);
        assert_eq!(
            c.video_seek_state().unwrap().phase,
            VideoSeekPhase::Failed,
            "уход обязательного получателя не подтверждает Seek"
        );
    }

    #[test]
    fn video_seek_requires_all_online_agents_and_preserves_absolute_target() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(6000, video_file(), vec![seed("a", 10), seed("b", 20)]);
        c.on_status("a", &video_status(10, VideoPhase::Ready, 1), now);
        c.on_status("b", &video_status(20, VideoPhase::Paused, 1), now);
        let mut id = 9100;
        let mut next = || { id += 1; id };
        assert!(c.video_control_all(VideoControl::Seek(5.0), &mut next).is_err());
        c.update_video_seek_capability("a", true);
        c.update_video_seek_capability("b", true);
        let plan = c.video_control_all(VideoControl::Seek(5.0), &mut next).unwrap();
        assert_eq!(plan.video.len(), 2);
        assert!(plan
            .video
            .iter()
            .all(|command| command.control == VideoControl::Seek(5.0)));
        assert!(c.video_control_all(VideoControl::Seek(f64::NAN), &mut next).is_err());
        assert!(c.video_control_all(VideoControl::Seek(11.0), &mut next).is_err());
        c.on_offline("b", 1);
        let plan = c.video_control_all(VideoControl::Seek(5.0), &mut next).unwrap();
        assert_eq!(plan.video.len(), 1, "offline Agent не блокирует онлайн-цель");
    }

    #[test]
    fn video_seek_waits_for_all_online_agents() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        for bad_state in [
            VideoPhase::Preparing,
            VideoPhase::Closing,
            VideoPhase::Failed,
        ] {
            let mut c = ShowCoordinator::default();
            let now = Instant::now();
            c.start(6100, video_file(), vec![seed("a", 10), seed("b", 20)]);
            c.update_video_seek_capability("a", true);
            c.update_video_seek_capability("b", true);
            c.on_status("a", &video_status(10, VideoPhase::Ready, 1), now);
            c.on_status("b", &video_status(20, bad_state, 1), now);
            let mut id = 9200;
            let mut next = || { id += 1; id };
            assert!(
                c.video_control_all(VideoControl::Seek(5.0), &mut next).is_err(),
                "{bad_state:?}"
            );
            assert!(c.active().unwrap().participants.values().all(|p| p.video.last_operation == 0));
        }
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(6101, video_file(), vec![seed("a", 10), seed("b", 20)]);
        c.update_video_seek_capability("a", true);
        c.update_video_seek_capability("b", true);
        c.on_status("a", &video_status(10, VideoPhase::Ready, 1), now);
        let mut other = video_status(20, VideoPhase::Ready, 1);
        other.video.as_mut().unwrap().material_sha256 = "b".repeat(64);
        c.on_status("b", &other, now);
        let mut id = 9300;
        let mut next = || { id += 1; id };
        assert!(c.video_control_all(VideoControl::Seek(5.0), &mut next).is_err());
        c.on_status("b", &video_status(20, VideoPhase::Ready, 2), now);
        let plan = c.video_control_all(VideoControl::Seek(5.0), &mut next).unwrap();
        assert_eq!(plan.video.len(), 2);
    }

    #[test]
    fn video_group_prepares_and_controls_all_ready_participants() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        // group_id намеренно больше show_id участников: команда должна идти
        // на фактически открытый show_id Agent, а не на групповой счётчик.
        c.start(5000, video_file(), vec![seed("a", 10), seed("b", 20)]);
        assert_eq!(c.active().unwrap().kind, Some(MaterialKind::Video));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::NotApplicable);
        c.on_status("a", &video_status(10, VideoPhase::Ready, 1), now);
        c.on_status("b", &video_status(20, VideoPhase::Ready, 1), now);
        assert_eq!(c.video_ready_count(), 2);
        assert!(c.active().unwrap().started_at.is_some());
        let mut probe = || 1;
        assert!(c.go_to(2, now, &mut probe).is_err(), "GoToSlide не применяется к видео");

        let mut id = 9000;
        let mut next = || { id += 1; id };
        let plan = c.video_control_all(VideoControl::Start, &mut next).unwrap();
        assert_eq!(plan.video.len(), 2);
        assert!(plan.video.iter().all(|command| command.control == VideoControl::Start));
        assert!(plan.video.iter().all(|command| command.show_id == 10 || command.show_id == 20));

        c.on_status("a", &video_status(10, VideoPhase::Playing, 2), now);
        c.on_status("b", &video_status(20, VideoPhase::Playing, 2), now);
        assert_eq!(
            c.video_status("a").map(|status| status.state),
            Some(VideoPhase::Playing)
        );
        let pause = c.video_control_all(VideoControl::Pause, &mut next).unwrap();
        assert_eq!(pause.video.len(), 2);
        c.on_status("a", &video_status(10, VideoPhase::Paused, 3), now);
        assert_eq!(c.video_status("a").map(|status| status.state), Some(VideoPhase::Paused));
        assert_eq!(c.video_control_all(VideoControl::Stop, &mut next).unwrap().video.len(), 2);
        let mute = c.video_control_all(VideoControl::SetMuted(true), &mut next).unwrap();
        assert_eq!(mute.video.len(), 2);
        assert_eq!(c.video_desired_muted("a"), Some(true));
        let individual = c.video_control_agent("b", VideoControl::SetMuted(false), &mut next).unwrap();
        assert_eq!(individual.video.len(), 1);
        assert_eq!(individual.video[0].agent_id, "b");
        assert_eq!(c.video_desired_muted("a"), Some(true));
        assert_eq!(c.video_desired_muted("b"), Some(false));
    }

    #[test]
    fn video_partial_ready_and_reconnect_apply_only_latest_mute() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![seed("a", 10), seed("b", 20)]);
        c.on_status("a", &video_status(10, VideoPhase::Ready, 1), now);
        let mut id = 9100;
        let mut next = || { id += 1; id };
        let plan = c.video_control_all(VideoControl::Start, &mut next).unwrap();
        assert_eq!(plan.video.len(), 1, "неготовый Agent не блокирует готового");
        assert!(c.active().unwrap().participants["b"].error.is_some());
        let mute = c.video_set_muted_all(true, &mut next).unwrap();
        assert_eq!(mute.video.len(), 1);
        assert_eq!(c.video_desired_muted("b"), Some(true), "offline/неготовый сохраняет намерение");

        c.authorize_session("b", 2);
        let mut ready = video_status(20, VideoPhase::Ready, 1);
        ready.session_id = 2;
        let plan = c.on_status_reconciled("b", &ready, now, &mut next);
        assert_eq!(plan.video.len(), 1);
        assert_eq!(plan.video[0].control, VideoControl::SetMuted(true));
        assert_eq!(plan.video[0].agent_id, "b");
    }

    #[test]
    fn video_start_waits_for_confirmed_mute() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![seed("a", 10), seed("b", 20)]);
        let mut ready = video_status(10, VideoPhase::Ready, 1);
        ready.video.as_mut().unwrap().muted_confirmed = Some(false);
        c.on_status("a", &ready, now);
        let mut ready_b = video_status(20, VideoPhase::Ready, 1);
        ready_b.video.as_mut().unwrap().muted_confirmed = None;
        c.on_status("b", &ready_b, now);
        let mut id = 9200;
        let mut next = || { id += 1; id };
        c.video_set_muted_all(true, &mut next).unwrap();
        let plan = c.video_control_all(VideoControl::Start, &mut next).unwrap();
        assert!(plan.video.is_empty(), "Start не отправляется до подтверждения mute");
        assert!(c.active().unwrap().participants["a"].error.is_some());
        let mut muted = video_status(10, VideoPhase::Ready, 2);
        muted.video.as_mut().unwrap().muted_confirmed = Some(true);
        c.on_status("a", &muted, now);
        let plan = c.video_control_all(VideoControl::Start, &mut next).unwrap();
        assert_eq!(plan.video.len(), 1);
        assert_eq!(plan.video[0].agent_id, "a");
        assert_eq!(plan.video[0].control, VideoControl::Start);
    }

    #[test]
    fn video_reconnect_reopens_missing_runtime_ready_without_start() {
        use presentator_fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(5000, video_file(), vec![video_chair_seed("a", 10)]);
        c.authorize_session("a", 1);
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 1, Some(false), None), now);
        let mut id = 9900;
        let mut next = || { id += 1; id };
        // Оператор выключил звук; Agent временно потерял runtime/сессию.
        c.video_set_muted_all(true, &mut next).unwrap();
        c.authorize_session("a", 2);
        assert!(
            c.active().unwrap().participants["a"].video_recovery.is_some(),
            "reconnect должен включить VideoRecovery"
        );
        let mut idle = PresentationStatus::idle();
        idle.session_id = 2;
        idle.confirmed = true;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert_eq!(plan.open.len(), 1, "отсутствующий VideoRuntime готовится заново");
        assert!(
            plan.video.iter().all(|command| {
                !matches!(
                    command.control,
                    VideoControl::Start | VideoControl::Resume | VideoControl::Restart
                )
            }),
            "воспроизведение после reconnect автоматически не запускается"
        );
        let open = plan.open[0].clone();
        assert_eq!(open.display_mode, DisplayMode::Native);
        assert_eq!(open.slide, None);
        assert!(
            c.recovery_action_current(&open),
            "VideoRecovery Open не должен отбрасываться при отправке"
        );
        assert!(c.recovery_open_matches(
            "a",
            open.session_id,
            open.show_id,
            open.operation_id
        ));
        let mut preparing = video_chair_status(open.show_id, VideoPhase::Preparing, 1, None, None);
        preparing.session_id = 2;
        preparing.phase = PresentationPhase::Preparing;
        c.on_status_reconciled("a", &preparing, now, &mut next);
        let mut ready = video_chair_status(open.show_id, VideoPhase::Ready, 2, Some(false), None);
        ready.session_id = 2;
        let plan = c.on_status_reconciled("a", &ready, now, &mut next);
        assert!(plan.open.is_empty(), "повторный Open не создаётся");
        assert!(plan.video.iter().all(|command| command.control == VideoControl::SetMuted(true)));
        assert_eq!(c.video_status("a").map(|video| video.state), Some(VideoPhase::Ready));
        assert!(c.active().unwrap().participants["a"].video_recovery.is_none());
    }

    #[test]
    fn restore_video_keeps_states_and_prepares_missing_without_start() {
        use presentator_fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            5000,
            video_file(),
            vec![
                video_chair_seed("a", 10),
                video_chair_seed("b", 20),
                video_chair_seed("c", 30)
            ]
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.authorize_session("c", 1);
        c.on_status("a", &video_chair_status(10, VideoPhase::Playing, 1, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Paused, 1, Some(false), None), now);
        c.on_status("c", &video_chair_status(30, VideoPhase::Ended, 1, Some(false), None), now);
        let mut id = 10000;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.open.is_empty());
        assert!(plan.video.is_empty(), "Restore не запускает и не перезапускает видео");
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("c").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.video_status("a").map(|video| video.state), Some(VideoPhase::Playing));
        assert_eq!(c.video_status("b").map(|video| video.state), Some(VideoPhase::Paused));
        assert_eq!(c.video_status("c").map(|video| video.state), Some(VideoPhase::Ended));

        let mut idle = PresentationStatus::idle();
        idle.session_id = 1;
        idle.show_id = 0;
        idle.confirmed = true;
        c.on_status("c", &idle, now);
        c.validate_chairman();
        let plan = c.restore_agent_at("c", now, &mut next).unwrap();
        assert_eq!(plan.open.len(), 1, "потерянный runtime готовится заново");
        let operation = plan.open[0].clone();
        let mut ready = video_chair_status(operation.show_id, VideoPhase::Ready, 2, Some(false), None);
        ready.session_id = 1;
        c.on_status("c", &ready, now);
        c.restore_tick(now);
        assert_eq!(c.restore_result("c").unwrap().outcome, RestoreOutcome::Restored);
        assert!(c.restore_result("c").unwrap().detail.contains("ожидает"));
        assert!(c.active().unwrap().participants["c"].video_recovery.is_none());
    }

    #[test]
    fn restore_video_partial_offline_and_existing_open_are_not_duplicated() {
        use presentator_fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            5000,
            video_file(),
            vec![video_chair_seed("a", 10), video_chair_seed("b", 20)]
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.on_status("a", &video_chair_status(10, VideoPhase::Playing, 1, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Playing, 1, Some(false), None), now);
        c.on_offline("b", 1);
        let mut id = 10100;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.open.is_empty());
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::Unavailable);
        // Потерянный runtime уже готовится после reconnect: Restore All не
        // создаёт второй Open.
        c.authorize_session("b", 2);
        let mut idle = PresentationStatus::idle();
        idle.session_id = 2;
        idle.confirmed = true;
        let plan = c.on_status_reconciled("b", &idle, now, &mut next);
        assert_eq!(plan.open.len(), 1);
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.open.is_empty(), "повторный Restore All не дублирует Open");
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::InProgress);
    }

    #[test]
    fn video_close_and_stale_video_status_are_bounded() {
        use presentator_fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![seed("a", 10)]);
        c.on_status("a", &video_status(10, VideoPhase::Playing, 3), now);
        assert_eq!(c.video_status("a").map(|status| status.state), Some(VideoPhase::Playing));
        c.on_status("a", &video_status(10, VideoPhase::Ready, 2), now);
        assert_eq!(
            c.video_status("a").map(|status| status.state),
            Some(VideoPhase::Playing),
            "старый state_seq не откатывает видео назад"
        );
        let close = c.close_active();
        assert_eq!(close.close.len(), 1);
        let mut idle = PresentationStatus::idle();
        idle.session_id = 1;
        idle.show_id = 10;
        idle.operation_id = close.close[0].operation_id;
        c.on_status("a", &idle, now);
        assert!(c.active().is_none(), "видео закрывается только после Idle");
    }


#[test]
fn operator_media_dispatches_identity_once_and_preserves_chairman() {
    use presentator_fleet::protocol::MediaControl;
    let identity = presentator_core::interactive::MediaIdentity {
        presentation_sha256: file().sha256,
        slide_id: 256,
        slide_number: 1,
        shape_id: 6,
        relationship_id: "rId3".into(),
        action_id: Some(2),
    };
    let mut c = ShowCoordinator::default();
    c.start(1, file(), vec![chairman_seed("a", 10)]);
    c.authorize_session("a", 1);
    let now = Instant::now();
    let authority_epoch = complete_assignment(&mut c, "a", now).unwrap();
    c.update_embedded_media_capability("a", true);
    c.on_status("a", &status_with_media(10, 1, vec![media_obj(6, true)], 2), now);
    {
        let active = c.active.as_mut().unwrap();
        active.local_engine_phase = crate::playback::PlaybackPhase::Active;
        active.local_engine_generation = crate::playback::EngineGeneration(7);
        active.operator_observed = Some(crate::playback::PlaybackPosition {
            slide: Some(1),
            click: Some(0),
            click_count: Some(0),
        });
    }
    let mut id = 100;
    let mut next = || { id += 1; id };
    c.begin_operator_media(
        50,
        "media-activation-1".into(),
        identity.clone(),
        MediaControl::Play,
        7,
        1,
        10,
        authority_epoch,
        1,
        now,
        &mut next,
    ).unwrap();
    let position = crate::playback::NavigationPosition {
        slide: Some(1),
        step: Some(0),
        step_count: Some(0),
        animation_running: Some(false),
    };
    let outcome = crate::playback::LocalNavigationOutcome {
        effect_id: 50,
        engine_generation: 7,
        group_id: 1,
        material_sha256: file().sha256,
        authority_epoch,
        action: crate::playback::PlaybackNavAction::MediaControl(MediaControl::Play),
        observation: crate::playback::NavigationObservation {
            outcome: NavigationOutcome::MediaActionApplied,
            before: position,
            after: position,
            execution_ms: Some(1),
        },
    };
    let plan = c.complete_local_navigation(outcome.clone(), now, &mut next).unwrap();
    assert_eq!(plan.media.len(), 1);
    assert_eq!(plan.media[0].media, Some(identity));
    assert!(c.chairman.is_some());
    assert!(c.complete_local_navigation(outcome, now, &mut next).unwrap().media.is_empty());
}


#[test]
fn embedded_mute_is_capability_gated_and_scoped() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
    for agent in ["a", "b"] {
        c.update_embedded_media_capability(agent, true);
        c.on_status(agent, &status_with_media(
            if agent == "a" { 10 } else { 20 },
            1,
            vec![media_obj(6, false)],
            1,
        ), now);
    }
    c.update_embedded_media_mute_capability("a", true);
    c.update_embedded_media_mute_capability("b", false);
    let mut id = 60_000;
    let mut next = || { id += 1; id };
    let scoped = c.media_control_scoped(1, 6, MediaControl::Mute, Some("a"), &mut next).unwrap();
    assert_eq!(scoped.media.len(), 1);
    assert_eq!(scoped.media[0].agent_id, "a");
    assert_eq!(scoped.media[0].control, MediaControl::Mute);
    assert!(c.media_control_scoped(1, 6, MediaControl::Mute, Some("b"), &mut next).is_err());
    assert!(c.media_control_scoped(1, 6, MediaControl::Mute, Some("missing"), &mut next).is_err());
    let group = c.media_control(1, 6, MediaControl::Unmute, &mut next).unwrap();
    assert_eq!(group.media.len(), 1);
    assert_eq!(group.media[0].agent_id, "a");
    assert_eq!(group.media[0].control, MediaControl::Unmute);
}


#[test]
fn media_readiness_delayed_dispatches_original_intent_once() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10)]);
    c.update_embedded_media_capability("a", true);
    let mut id = 70_000;
    let mut next = || { id += 1; id };
    c.go_to(2, now, &mut next).unwrap();
    c.on_status("a", &status(10, 2, 0, 2), now);

    let plan = c
        .media_control(2, 6, MediaControl::Play, &mut next)
        .expect("не отправленное намерение ожидает media readiness");
    assert!(plan.media.is_empty());
    assert_eq!(plan.media_pending, 1);

    let plan = c.on_status_reconciled(
        "a",
        &status_with_media(10, 2, vec![media_obj(6, true)], 3),
        now,
        &mut next,
    );
    assert_eq!(plan.media.len(), 1);
    assert_eq!(plan.media[0].agent_id, "a");
    assert_eq!(plan.media[0].control, MediaControl::Play);

    let duplicate = c.on_status_reconciled(
        "a",
        &status_with_media(10, 2, vec![media_obj(6, true)], 4),
        now,
        &mut next,
    );
    assert!(duplicate.media.is_empty());
}


fn media_identity(slide: u32, shape_id: u32) -> presentator_core::interactive::MediaIdentity {
    presentator_core::interactive::MediaIdentity {
        presentation_sha256: file().sha256,
        slide_id: 255 + slide,
        slide_number: slide,
        shape_id,
        relationship_id: "rId3".into(),
        action_id: Some(2),
    }
}

fn pending_media(c: &ShowCoordinator, agent: &str) -> usize {
    c.active().unwrap().participants[agent].pending_media.len()
}

#[test]
fn media_readiness_empty_list_is_not_delayed_readiness() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10)]);
    c.update_embedded_media_capability("a", true);
    c.on_status("a", &status_with_media(10, 1, vec![], 1), now);
    let mut id = 71_000;
    let mut next = || { id += 1; id };

    assert!(c.media_control(1, 6, MediaControl::Play, &mut next).is_err());
    assert_eq!(pending_media(&c, "a"), 0);
    let plan = c.on_status_reconciled(
        "a",
        &status_with_media(10, 1, vec![media_obj(6, true)], 2),
        now,
        &mut next,
    );
    assert!(plan.media.is_empty(), "подтверждённое ранее отсутствие объекта не создаёт pending");
}

#[test]
fn media_readiness_preserves_order_and_stop_cancels_older_play() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10)]);
    c.update_embedded_media_capability("a", true);
    c.on_status("a", &status(10, 1, 0, 1), now);
    let mut id = 72_000;
    let mut next = || { id += 1; id };

    c.media_control(1, 6, MediaControl::Play, &mut next).unwrap();
    c.media_control(1, 6, MediaControl::Pause, &mut next).unwrap();
    c.media_control(1, 6, MediaControl::Resume, &mut next).unwrap();
    let plan = c.on_status_reconciled(
        "a",
        &status_with_media(10, 1, vec![media_obj(6, true)], 2),
        now,
        &mut next,
    );
    let controls: Vec<_> = plan.media.iter().map(|command| command.control).collect();
    assert_eq!(controls, [MediaControl::Play, MediaControl::Pause, MediaControl::Resume]);

    let mut delayed = status(10, 1, 0, 3);
    delayed.media = None;
    c.on_status("a", &delayed, now);
    c.media_control(1, 6, MediaControl::Play, &mut next).unwrap();
    c.media_control(1, 6, MediaControl::Pause, &mut next).unwrap();
    c.media_control(1, 6, MediaControl::Stop, &mut next).unwrap();
    assert_eq!(pending_media(&c, "a"), 1);
    let plan = c.on_status_reconciled(
        "a",
        &status_with_media(10, 1, vec![media_obj(6, true)], 4),
        now,
        &mut next,
    );
    assert_eq!(plan.media.len(), 1);
    assert_eq!(plan.media[0].control, MediaControl::Stop);
    assert!(plan.media.iter().all(|command| command.control != MediaControl::Play));
}

#[test]
fn media_readiness_after_slide_change_and_close_is_cancelled() {
    for close in [false, true] {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_embedded_media_capability("a", true);
        c.go_to(2, now, &mut || 20).unwrap();
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 73_000;
        let mut next = || { id += 1; id };
        c.media_control(2, 6, MediaControl::Play, &mut next).unwrap();
        assert_eq!(pending_media(&c, "a"), 1);

        if close {
            c.close_active();
        } else {
            c.go_to(3, now, &mut next).unwrap();
        }
        let plan = c.on_status_reconciled(
            "a",
            &status_with_media(10, if close { 2 } else { 3 }, vec![media_obj(6, true)], 2),
            now,
            &mut next,
        );
        assert!(plan.media.is_empty(), "close={close}");
        assert_eq!(pending_media(&c, "a"), 0, "close={close}");
    }
}

#[test]
fn media_readiness_after_reconnect_is_not_replayed() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10)]);
    c.authorize_session("a", 1);
    c.update_embedded_media_capability("a", true);
    c.on_status("a", &status(10, 1, 0, 1), now);
    let mut id = 74_000;
    let mut next = || { id += 1; id };
    c.media_control(1, 6, MediaControl::Play, &mut next).unwrap();

    c.on_offline("a", 1);
    c.authorize_session("a", 2);
    let mut ready = status_with_media(10, 1, vec![media_obj(6, true)], 2);
    ready.session_id = 2;
    let plan = c.on_status_reconciled("a", &ready, now, &mut next);
    assert!(plan.media.is_empty());
    assert_eq!(pending_media(&c, "a"), 0);
}

#[test]
fn media_readiness_deadline_and_transport_rejection_do_not_retry() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10)]);
    c.update_embedded_media_capability("a", true);
    c.on_status("a", &status(10, 1, 0, 1), now);
    let mut id = 75_000;
    let mut next = || { id += 1; id };
    c.media_control(1, 6, MediaControl::Play, &mut next).unwrap();
    assert!(c.pump_pending_media(now + Duration::from_secs(3)).media.is_empty());
    assert_eq!(pending_media(&c, "a"), 0);

    c.media_control(1, 6, MediaControl::Play, &mut next).unwrap();
    let plan = c.on_status_reconciled(
        "a",
        &status_with_media(10, 1, vec![media_obj(6, true)], 2),
        now,
        &mut next,
    );
    assert_eq!(plan.media.len(), 1);
    let operation = plan.media[0].operation_id;
    c.on_reject("a", 1, operation, "transport rejected".into());
    assert!(c.pump_pending_media(now).media.is_empty());
    let duplicate = c.on_status_reconciled(
        "a",
        &status_with_media(10, 1, vec![media_obj(6, true)], 3),
        now,
        &mut next,
    );
    assert!(duplicate.media.is_empty());
}

#[test]
fn media_readiness_native_pse_and_second_pse_are_independent() {
    for second_mode in [DisplayMode::Pse, DisplayMode::Pse] {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("native", 10), seed("other", 20)],
            &BTreeMap::from([
                ("native".to_string(), DisplayMode::Native),
                ("other".to_string(), second_mode),
            ]),
        );
        c.update_embedded_media_capability("native", true);
        c.update_embedded_media_capability("other", true);
        c.on_status("native", &status(10, 1, 0, 1), now);
        let mut other = status_with_media(20, 1, vec![media_obj(6, true)], 1);
        other.display_mode = second_mode;
        c.on_status("other", &other, now);
        let mut id = 76_000;
        let mut next = || { id += 1; id };

        let plan = c.media_control_inner(
            1,
            6,
            MediaControl::Play,
            None,
            Some(media_identity(1, 6)),
            now,
            &mut next,
        ).unwrap();
        if second_mode == DisplayMode::Pse {
            assert_eq!(plan.media.len(), 1);
            assert_eq!(plan.media[0].agent_id, "other");
            assert_eq!(plan.media_pending, 1);
        } else {
            assert!(plan.media.is_empty());
            assert_eq!(plan.media_pending, 1);
            assert_eq!(pending_media(&c, "other"), 0);
        }

        let plan = c.on_status_reconciled(
            "native",
            &status_with_media(10, 1, vec![media_obj(6, true)], 2),
            now,
            &mut next,
        );
        assert_eq!(plan.media.len(), 1);
        assert_eq!(plan.media[0].agent_id, "native");
        assert_eq!(pending_media(&c, "native"), 0);
        assert_eq!(pending_media(&c, "other"), 0);
    }
}

#[test]
fn media_readiness_two_agents_do_not_wait_for_each_other() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("ready", 10), seed("delayed", 20)]);
    for agent in ["ready", "delayed"] {
        c.update_embedded_media_capability(agent, true);
    }
    c.on_status("ready", &status_with_media(10, 1, vec![media_obj(6, true)], 1), now);
    c.on_status("delayed", &status(20, 1, 0, 1), now);
    let mut id = 77_000;
    let mut next = || { id += 1; id };

    let plan = c.media_control(1, 6, MediaControl::Play, &mut next).unwrap();
    assert_eq!(plan.media.len(), 1);
    assert_eq!(plan.media[0].agent_id, "ready");
    let ready_operation = plan.media[0].operation_id;
    assert_eq!(pending_media(&c, "delayed"), 1);
    let plan = c.on_status_reconciled(
        "delayed",
        &status_with_media(20, 1, vec![media_obj(6, true)], 2),
        now,
        &mut next,
    );
    assert_eq!(plan.media.len(), 1);
    assert_eq!(plan.media[0].agent_id, "delayed");
    assert_ne!(plan.media[0].operation_id, ready_operation);
    assert!(pending_media(&c, "ready") == 0 && pending_media(&c, "delayed") == 0);
}

#[test]
fn media_readiness_deadline_cancels_only_expired_independent_intent() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10)]);
    c.update_embedded_media_capability("a", true);
    c.on_status("a", &status(10, 1, 0, 1), now);
    let mut id = 78_000;
    let mut next = || { id += 1; id };

    c.media_control_inner(
        1,
        6,
        MediaControl::Play,
        None,
        Some(media_identity(1, 6)),
        now,
        &mut next,
    ).unwrap();
    let expired_operation = c.active().unwrap().participants["a"].pending_media[0].command.operation_id;
    c.media_control_inner(
        1,
        7,
        MediaControl::Play,
        None,
        Some(media_identity(1, 7)),
        now + Duration::from_millis(1500),
        &mut next,
    ).unwrap();
    let valid_operation = c.active().unwrap().participants["a"].pending_media[1].command.operation_id;

    let expired = c.pump_pending_media(now + Duration::from_millis(2100));
    assert!(expired.media.is_empty());
    assert_eq!(pending_media(&c, "a"), 1);
    assert_eq!(
        c.active().unwrap().participants["a"].pending_media[0].command.operation_id,
        valid_operation
    );
    assert_ne!(expired_operation, valid_operation);

    let plan = c.on_status_reconciled(
        "a",
        &status_with_media(10, 1, vec![media_obj(7, true)], 2),
        now + Duration::from_millis(2200),
        &mut next,
    );
    assert_eq!(plan.media.len(), 1);
    assert_eq!(plan.media[0].operation_id, valid_operation);
    assert_eq!(plan.media[0].shape_id, 7);
    assert_eq!(pending_media(&c, "a"), 0);

    let duplicate = c.on_status_reconciled(
        "a",
        &status_with_media(10, 1, vec![media_obj(7, true)], 3),
        now + Duration::from_millis(2300),
        &mut next,
    );
    assert!(duplicate.media.is_empty());
}

#[test]
fn media_readiness_of_one_object_does_not_confirm_another() {
    let mut c = ShowCoordinator::default();
    let now = Instant::now();
    c.start(1, file(), vec![seed("a", 10)]);
    c.update_embedded_media_capability("a", true);
    c.on_status("a", &status(10, 1, 0, 1), now);
    let mut id = 79_000;
    let mut next = || { id += 1; id };

    c.media_control(1, 6, MediaControl::Play, &mut next).unwrap();
    let missing_operation = c.active().unwrap().participants["a"].pending_media[0].command.operation_id;
    c.media_control(1, 7, MediaControl::Play, &mut next).unwrap();
    let ready_operation = c.active().unwrap().participants["a"].pending_media[1].command.operation_id;

    let plan = c.on_status_reconciled(
        "a",
        &status_with_media(10, 1, vec![media_obj(7, true)], 2),
        now,
        &mut next,
    );
    assert_eq!(plan.media.len(), 1);
    assert_eq!(plan.media[0].operation_id, ready_operation);
    assert_eq!(plan.media[0].shape_id, 7);
    assert!(plan.media.iter().all(|command| command.operation_id != missing_operation));
    assert_eq!(pending_media(&c, "a"), 0);
}

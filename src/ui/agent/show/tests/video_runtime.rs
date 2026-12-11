use super::*;

    #[test]
    fn video_controls_are_bound_to_show_and_bounded_operation_history() {
        let (events_tx, _events_rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events_tx,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        agent.stop();
        let mut show = empty_show();
        let mut current = current(1, 10, file("clip.mp4", 'a'));
        current.open_started = true;
        show.current = Some(current);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        let (runtime, events, commands) = agent_video::test_runtime(20, &"a".repeat(64), false);
        show.video = Some(runtime);
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        show.poll_video();

        show.video_control(1, 5, 10, crate::fleet::protocol::VideoControl::Start, &agent);
        assert_eq!(commands.lock().unwrap().clone(), vec!["start"]);
        events.send(video::VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        show.video_control(1, 5, 10, crate::fleet::protocol::VideoControl::Pause, &agent);
        assert_eq!(
            commands.lock().unwrap().clone(),
            vec!["start"],
            "повторная доставка той же operation_id не исполняется"
        );
        show.video_control(1, 4, 10, crate::fleet::protocol::VideoControl::Stop, &agent);
        assert_eq!(
            commands.lock().unwrap().clone(),
            vec!["start"],
            "старая operation_id после новой не исполняется"
        );
        show.video_control(1, 6, 10, crate::fleet::protocol::VideoControl::Pause, &agent);
        events.send(video::VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: false }).unwrap();
        show.poll_video();
        assert_eq!(commands.lock().unwrap().clone(), vec!["start", "pause"]);
        show.video_control(1, 7, 11, crate::fleet::protocol::VideoControl::Stop, &agent);
        assert_eq!(
            commands.lock().unwrap().clone(),
            vec!["start", "pause"],
            "команда другого show_id отклоняется"
        );
        show.video_control(1, 8, 10, crate::fleet::protocol::VideoControl::Seek(5.0), &agent);
        assert_eq!(
            commands.lock().unwrap().clone(),
            vec!["start", "pause", "seek"],
            "Seek проходит до видеодвижка"
        );
        assert_eq!(
            show.status.video.as_ref().map(|video| video.operation_id),
            Some(8),
            "Agent публикует operation_id применённой перемотки"
        );
        assert_eq!(
            show.status.video.as_ref().map(|video| video.seek_operation_id),
            Some(8)
        );
        show.video_control(1, 9, 10, crate::fleet::protocol::VideoControl::Pause, &agent);
        assert_eq!(
            show.status.video.as_ref().map(|video| video.operation_id),
            Some(9)
        );
        assert_eq!(
            show.status.video.as_ref().map(|video| video.seek_operation_id),
            Some(8),
            "Pause после Seek не стирает идентичность перемотки"
        );
    }

    #[test]
    fn early_video_command_waits_for_runtime_and_applies_once() {
        let (events_tx, _events_rx) = std::sync::mpsc::sync_channel(8);
        let agent = fleet::agent::start(
            fleet::AgentSettings::default(),
            String::new(),
            events_tx,
            Arc::new(|| {}),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Default::default(),
        );
        agent.stop();
        let mut show = empty_show();
        let mut current = current(1, 10, file("clip.mp4", 'a'));
        current.open_started = true;
        show.current = Some(current);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.video_control(
            1,
            7,
            10,
            crate::fleet::protocol::VideoControl::Start,
            &agent,
        );
        let pending = show.pending_video_command.as_ref().expect("ранняя команда сохранена");
        assert_eq!(pending.operation_id, 7);
        assert_eq!(show.status.video, None, "до runtime команда не выдана за применённую");

        let (runtime, events, commands) = agent_video::test_runtime(10, &"a".repeat(64), false);
        show.video = Some(runtime);
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        show.poll_video();
        assert_eq!(commands.lock().unwrap().clone(), vec!["start"]);
        assert!(show.pending_video_command.is_none());
        let video = show.status.video.as_ref().expect("статус видео");
        assert_eq!(video.operation_id, 7);
        assert_eq!(video.state, crate::fleet::protocol::VideoPhase::Ready);
        assert_eq!(video.show_id, 10);

        // Повторная доставка той же операции не запускает видео второй раз.
        events.send(video::VideoEvent::Pos { pos: 1.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        show.video_control(
            1,
            7,
            10,
            crate::fleet::protocol::VideoControl::Start,
            &agent,
        );
        assert_eq!(commands.lock().unwrap().clone(), vec!["start"]);
    }

    #[test]
    fn video_playing_position_is_published_only_after_interval() {
        let mut show = empty_show();
        let mut current = current(1, 10, file("clip.mp4", 'a'));
        current.open_started = true;
        show.current = Some(current);
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Shown;
        let (runtime, events, _commands) = agent_video::test_runtime(10, &"a".repeat(64), false);
        show.video = Some(runtime);
        events.send(video::VideoEvent::Ready(10.0)).unwrap();
        events.send(video::VideoEvent::Pos { pos: 2.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        assert_eq!(
            show.video_status().unwrap().state,
            agent_video::VideoRuntimeState::Playing
        );

        show.dirty = false;
        show.video_position_published = Some(2.0);
        show.video_position_published_at = Instant::now();
        events.send(video::VideoEvent::Pos { pos: 3.0, dur: 10.0, playing: true }).unwrap();
        show.poll_video();
        assert!(
            !show.dirty,
            "в пределах интервала позиция не публикуется повторно"
        );

        show.dirty = false;
        show.video_position_published_at =
            Instant::now() - VIDEO_POSITION_PUBLISH_INTERVAL - Duration::from_millis(5);
        show.poll_video();
        assert!(show.dirty, "по истечении интервала позиция обновляется");
        assert_eq!(show.video_position_published, Some(3.0));
    }

    #[test]
    fn new_video_waits_for_previous_runtime_release() {
        let mut show = empty_show();
        let mut old = current(1, 9, file("old.pptx", 'b'));
        old.open_started = true;
        old.closing = true;
        show.finishing = Some(old);
        let mut new = current(2, 10, file("clip.mp4", 'a'));
        new.path = Some(PathBuf::from("C:\\agent-cache\\clip.mp4"));
        show.current = Some(new);
        show.tick(&egui::Context::default());
        assert!(show.video.is_none(), "видео не стартует до освобождения прежнего runtime");
        assert!(!show.current.as_ref().unwrap().open_started);
    }

    #[test]
    fn video_space_is_absolute_and_never_toggle() {
        use crate::fleet::protocol::{ChairmanVideoControl, VideoPhase};
        assert_eq!(
            video_space_action(VideoPhase::Playing),
            Some(ChairmanVideoControl::Pause)
        );
        assert_eq!(
            video_space_action(VideoPhase::Paused),
            Some(ChairmanVideoControl::Resume)
        );
        for phase in [
            VideoPhase::Ready,
            VideoPhase::Stopped,
            VideoPhase::Ended
        ] {
            assert_eq!(
                video_space_action(phase),
                Some(ChairmanVideoControl::Start)
            );
        }
        for phase in [
            VideoPhase::Preparing,
            VideoPhase::Failed,
            VideoPhase::Closing,
            VideoPhase::Closed
        ] {
            assert_eq!(video_space_action(phase), None);
        }
    }

    #[test]
    fn chairman_video_authority_requires_current_video_and_emits_absolute_commands() {
        use crate::fleet::protocol::{ChairmanVideoControl, VideoPhase, VideoStatus};
        let mut show = empty_show();
        let file = file("clip.mp4", 'a');
        show.current = Some(current(1, 10, file.clone()));
        show.status.show_id = 10;
        show.status.file = Some(file.clone());
        show.status.phase = PresentationPhase::Shown;
        show.status.video = Some(VideoStatus {
            generation: 10,
            operation_id: 0,
            seek_operation_id: 0,
            show_id: 10,
            material_sha256: file.sha256.clone(),
            state: VideoPhase::Ready,
            duration: Some(10.0),
            position: Some(0.0),
            muted_desired: false,
            muted_confirmed: Some(false),
            mute_error: None,
            playback_error: None
        });
        let authority = ChairmanAuthorityState {
            show_id: 10,
            presentation_sha256: file.sha256.clone(),
            authority_epoch: 7
        };
        show.apply_chairman_update(1, Some(authority.clone()));
        let ack = show.take_chairman_ack().expect("video ack");
        assert!(ack.applied);
        assert_eq!(ack.slide, None, "видео не передаёт номер слайда");
        assert!(show.chairman_video_ready());
        let start = show
            .chairman_video_command(ChairmanVideoControl::Start)
            .unwrap();
        assert_eq!(start.sequence, 1);
        assert_eq!(start.show_id, 10);
        assert_eq!(start.authority_epoch, 7);
        let pause = show
            .chairman_video_command(ChairmanVideoControl::Pause)
            .unwrap();
        assert_eq!(pause.sequence, 2);
        show.apply_chairman_update(2, None);
        assert!(!show.chairman_video_ready());
        assert!(show
            .chairman_video_command(ChairmanVideoControl::Stop)
            .is_err());
        let mut wrong = authority;
        wrong.presentation_sha256 = "b".repeat(64);
        show.apply_chairman_update(3, Some(wrong));
        let ack = show.take_chairman_ack().expect("rejected ack");
        assert!(!ack.applied);
        assert!(ack.error.is_some());
    }

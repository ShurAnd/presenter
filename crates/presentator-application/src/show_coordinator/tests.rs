use super::*;
use presentator_fleet::protocol::MediaObjectStatus;

    fn file() -> FileMeta {
        FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() }
    }

    fn other_file() -> FileMeta {
        FileMeta { sha256: "b".repeat(64), size: 2, name: "other.pptx".into() }
    }

    fn position(index: u32) -> Option<ShowPosition> {
        Some(ShowPosition::Indexed(index))
    }

    fn seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed { agent_id: id.into(), session_id: 1, show_id, slide_sync: true, chairman_control: false, chairman_ack: false }
    }

    fn coordinator(two: bool) -> ShowCoordinator {
        let mut c = ShowCoordinator::default();
        let mut seeds = vec![seed("a", 10)];
        if two { seeds.push(seed("b", 20)); }
        c.start(1, file(), seeds);
        c
    }

    fn status(show_id: u64, slide: u32, operation: u64, seq: u64) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show_id;
        status.operation_id = operation;
        status.phase = PresentationPhase::Shown;
        status.current_slide = Some(slide);
        status.total_slides = Some(10);
        status.state_seq = seq;
        status.file = Some(file());
        status
    }

    fn second_pse_status(show_id: u64, slide: u32, operation: u64, seq: u64) -> PresentationStatus {
        let mut status = status(show_id, slide, operation, seq);
        status.display_mode = DisplayMode::Pse;
        status.semantic_step = Some(0);
        status.semantic_step_count = Some(0);
        status.semantic_animation_running = Some(false);
        status
    }

    fn status_click(
        show_id: u64,
        slide: u32,
        click: i32,
        count: i32,
        operation: u64,
        seq: u64
    ) -> PresentationStatus {
        let mut status = status(show_id, slide, operation, seq);
        status.click_index = Some(click);
        status.click_count = Some(count);
        status
    }

    fn media_obj(id: i32, video: bool) -> MediaObjectStatus {
        MediaObjectStatus {
            shape_id: id,
            name: format!("media-{id}"),
            video,
            state: Some(presentator_fleet::protocol::MediaPlaybackState::NotStarted),
            position: Some(0),
            duration: Some(10),
            muted: None,
            rect: [0.0, 0.0, 0.2, 0.2]
        }
    }

    fn status_with_media(
        show_id: u64,
        slide: u32,
        media: Vec<MediaObjectStatus>,
        seq: u64
    ) -> PresentationStatus {
        let mut status = status(show_id, slide, 0, seq);
        status.media = Some(media);
        status
    }

    fn enable_animation(c: &mut ShowCoordinator, ids: &[&str]) {
        for id in ids {
            c.update_slide_animation_capability(id, true);
        }
    }

    fn apply_commands(
        c: &mut ShowCoordinator,
        plan: &NavigationPlan,
        click: i32,
        count: i32,
        seq: u64,
        now: Instant
    ) {
        for command in &plan.commands {
            let show_id = if command.agent_id == "a" { 10 } else { 20 };
            c.on_status(
                &command.agent_id,
                &status_click(show_id, 2, click, count, command.operation_id, seq),
                now
            );
        }
    }

    fn idle_without_file(show_id: u64, operation_id: u64, seq: u64) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show_id;
        status.operation_id = operation_id;
        status.state_seq = seq;
        status
    }

    fn pdf_file() -> FileMeta {
        FileMeta { sha256: "a".repeat(64), size: 1, name: "document.pdf".into() }
    }

    fn pdf_status(show_id: u64, page: u32, operation: u64, seq: u64, session: u64) -> PresentationStatus {
        let mut status = status(show_id, page, operation, seq);
        status.session_id = session;
        status.file = Some(pdf_file());
        status
    }

    fn chairman_seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: id.into(),
            session_id: 1,
            show_id,
            slide_sync: true,
            chairman_control: true,
            chairman_ack: true,
        }
    }

    fn chairman_group() -> (ShowCoordinator, Instant) {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Pse),
            ])
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &second_pse_status(20, 1, 0, 1), now);
        (c, now)
    }

    fn chairman_event(epoch: u64, sequence: u64, slide: u32) -> ChairmanNavigationEvent {
        ChairmanNavigationEvent {
            show_id: 10,
            presentation_sha256: file().sha256,
            slide,
            click_index: None,
            click_count: None,
            authority_epoch: epoch,
            sequence,
            goto_operation_id: 0,
        }
    }

    fn force_ready(c: &mut ShowCoordinator, agent_id: &str, mode: DisplayMode, show_id: u64) {
        let target = c.active().unwrap().target_slide;
        let material = c.active().unwrap().material.clone();
        let participant = c
            .active
            .as_mut()
            .unwrap()
            .participants
            .get_mut(agent_id)
            .unwrap();
        participant.display_mode = mode;
        participant.actual_display_mode = Some(mode);
        participant.show_id = show_id;
        participant.actual_show_id = Some(show_id);
        participant.actual_material = Some(material);
        participant.phase = PresentationPhase::Shown;
        participant.current_position = Some(target);
        participant.display_transition = None;
        participant.recovery = None;
        participant.pending = None;
        participant.inflight = None;
        participant.locally_closed = false;
        participant.last_status_error = None;
        participant.error = None;
    }

    fn force_all_ready(c: &mut ShowCoordinator) {
        let desired: Vec<(String, DisplayMode, u64)> = c
            .active()
            .unwrap()
            .participants
            .values()
            .filter(|participant| participant.agent_id != LOCAL_TARGET)
            .map(|participant| {
                (
                    participant.agent_id.clone(),
                    participant.display_mode,
                    participant.show_id
                )
            })
            .collect();
        for (agent_id, mode, show_id) in desired {
            force_ready(c, &agent_id, mode, show_id);
        }
    }

    /// Тестовое проведение полного согласования: режимы считаются
    /// переключёнными, затем выдаётся новое поколение и приходит ack.
    fn complete_assignment(
        c: &mut ShowCoordinator,
        agent_id: &str,
        now: Instant
    ) -> Result<u64, String> {
        if let ControlSource::Chairman(current) = c.control_source() {
            if current == agent_id {
                return Ok(c.chairman_state_for_agent(agent_id).unwrap().authority_epoch);
            }
        }
        let started = c.begin_chairman_transfer(agent_id, now)?;
        if !started && c.chairman_transfer().is_none() {
            return Err("подготовка не началась".into());
        }
        force_all_ready(c);
        let existing = c.chairman_transfer().and_then(|transfer| {
            (transfer.phase == ChairmanTransferPhase::AwaitingAuthority).then(|| {
                ChairmanAuthorityState {
                    show_id: transfer.show_id,
                    presentation_sha256: transfer.material_sha256.clone(),
                    authority_epoch: transfer.authority_epoch
                }
            })
        });
        let state = match existing {
            Some(state) => state,
            None => c
                .chairman_prepare_tick(now)?
                .ok_or_else(|| "полномочия не выданы".to_string())?,
        };
        let session_id = c
            .active()
            .unwrap()
            .participants
            .get(agent_id)
            .unwrap()
            .session_id;
        c.on_chairman_authority_delivered(
            agent_id,
            session_id,
            &Some(state.clone()),
            &Ok(()),
            now
        );
        let target = c.active().unwrap().target_slide.index().unwrap();
        let ack = ChairmanAuthorityAck {
            state: Some(state.clone()),
            applied: true,
            slide: Some(target),
            sequence: 0,
            error: None
        };
        c.on_chairman_ack(agent_id, session_id, &ack, now)?;
        if c.control_source() == ControlSource::Chairman(agent_id.into()) {
            Ok(state.authority_epoch)
        } else {
            Err("председатель не активирован".into())
        }
    }

    fn restored_seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: id.into(),
            session_id: 0,
            show_id,
            slide_sync: true,
            chairman_control: false,
            chairman_ack: false
        }
    }

    fn restored_group() -> (ShowCoordinator, Instant) {
        let mut c = ShowCoordinator::default();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Pse)
        ]);
        c.start_with_modes(
            7_400,
            file(),
            vec![
                restored_seed("a", 10),
                restored_seed("b", 20)
            ],
            &modes
        );
        c.restore_active_state(
            ShowPosition::Indexed(3),
            Some(10),
            Some(Instant::now() - Duration::from_secs(30)),
            false
        );
        c.restore_participant("a", 10, false);
        c.restore_participant("b", 20, false);
        let now = Instant::now();
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.update_remote_capabilities("a", true, false, false);
        c.update_remote_capabilities("b", true, false, false);
        (c, now)
    }

    fn video_file() -> FileMeta {
        FileMeta { sha256: "e".repeat(64), size: 1024, name: "clip.mp4".into() }
    }

    fn video_status(show_id: u64, state: presentator_fleet::protocol::VideoPhase, seq: u64) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show_id;
        status.phase = PresentationPhase::Shown;
        status.file = Some(video_file());
        status.state_seq = seq;
        status.video = Some(presentator_fleet::protocol::VideoStatus {
            generation: 1,
            operation_id: 0,
            seek_operation_id: 0,
            show_id,
            material_sha256: video_file().sha256,
            state,
            duration: Some(10.0),
            position: Some(0.0),
            muted_desired: false,
            muted_confirmed: Some(false),
            mute_error: None,
            playback_error: None
        });
        status
    }

    fn video_status_op(
        show_id: u64,
        state: presentator_fleet::protocol::VideoPhase,
        seq: u64,
        operation_id: u64,
        position: f64,
    ) -> PresentationStatus {
        let mut status = video_status(show_id, state, seq);
        status.operation_id = operation_id;
        if let Some(video) = status.video.as_mut() {
            video.operation_id = operation_id;
            video.seek_operation_id = operation_id;
            video.position = Some(position);
        }
        status
    }

    fn video_chair_seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: id.into(),
            session_id: 1,
            show_id,
            slide_sync: true,
            chairman_control: true,
            chairman_ack: true
        }
    }

    fn enable_video_chairman(c: &mut ShowCoordinator, ids: &[&str]) {
        for id in ids {
            c.update_video_chairman_capability(id, true);
        }
    }

    fn video_chair_status(
        show_id: u64,
        state: presentator_fleet::protocol::VideoPhase,
        seq: u64,
        muted_confirmed: Option<bool>,
        mute_error: Option<&str>
    ) -> PresentationStatus {
        let mut status = video_status(show_id, state, seq);
        if let Some(video) = status.video.as_mut() {
            video.muted_confirmed = muted_confirmed;
            video.mute_error = mute_error.map(str::to_owned);
            video.muted_desired = muted_confirmed == Some(true);
        }
        status
    }

    mod animations;
    mod multi_agent;
        mod navigation;
    mod participants;
        mod video;
    mod reconnect;
    mod reconciliation;
    mod restore;
    mod chairman;
    mod chairman_recovery;
    mod triggers;

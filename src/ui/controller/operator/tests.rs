use super::*;
    use crate::fleet::protocol::{
        FileMeta, PresentationFocus, PresentationPhase, PresentationStatus,
    };
    use crate::application::show_coordinator::ParticipantSeed;

    const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const OTHER_SHA: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    const NAME: &str = "deck.pptx";

    fn app() -> App {
        crate::test_support::test_app()
    }

    fn meta(sha: &str) -> FileMeta {
        FileMeta {
            sha256: sha.into(),
            size: 1,
            name: NAME.into(),
        }
    }

    fn start_group(app: &mut App, agents: &[&str]) -> Vec<(String, u64)> {
        let seeds: Vec<ParticipantSeed> = agents
            .iter()
            .enumerate()
            .map(|(index, agent)| ParticipantSeed {
                agent_id: (*agent).into(),
                session_id: 1,
                show_id: 100 + index as u64,
                slide_sync: true,
            chairman_control: false, raster_show: false, chairman_ack: false,
            })
            .collect();
        let handles = seeds
            .iter()
            .map(|seed| (seed.agent_id.clone(), seed.show_id))
            .collect();
        let _ = app.show.transitional_mut().start(7, meta(SHA), seeds);
        handles
    }

    fn video_meta() -> FileMeta {
        FileMeta { sha256: SHA.into(), size: 2048, name: "clip.mp4".into() }
    }

    fn start_video_group(app: &mut App, agents: &[&str]) -> Vec<(String, u64)> {
        let seeds: Vec<ParticipantSeed> = agents
            .iter()
            .enumerate()
            .map(|(index, agent)| ParticipantSeed {
                agent_id: (*agent).into(),
                session_id: 1,
                show_id: 200 + index as u64,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            })
            .collect();
        let handles = seeds
            .iter()
            .map(|seed| (seed.agent_id.clone(), seed.show_id))
            .collect();
        let _ = app.show.transitional_mut().start(7, video_meta(), seeds);
        handles
    }

    #[allow(clippy::too_many_arguments)]
    fn send_video_status(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        state: VideoPhase,
        muted_confirmed: Option<bool>,
    ) {
        send_video_status_custom(app, agent, show, seq, state, muted_confirmed, None, None);
    }

    fn send_video_seek_status(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        operation_id: u64,
        position: f64,
    ) {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show;
        status.phase = PresentationPhase::Shown;
        status.file = Some(video_meta());
        status.state_seq = seq;
        status.operation_id = operation_id;
        status.video = Some(VideoStatus {
            generation: show,
            operation_id,
            seek_operation_id: operation_id,
            show_id: show,
            material_sha256: SHA.into(),
            state: VideoPhase::Playing,
            duration: Some(10.0),
            position: Some(position),
            muted_desired: false,
            muted_confirmed: Some(false),
            mute_error: None,
            playback_error: None,
        });
        app.show.transitional_mut().on_status(agent, &status, Instant::now());
    }

    #[allow(clippy::too_many_arguments)]
    fn send_video_status_custom(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        state: VideoPhase,
        muted_confirmed: Option<bool>,
        mute_error: Option<&str>,
        playback_error: Option<&str>,
    ) {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show;
        status.phase = match state {
            VideoPhase::Preparing => PresentationPhase::Preparing,
            VideoPhase::Ready
            | VideoPhase::Playing
            | VideoPhase::Paused
            | VideoPhase::Stopped
            | VideoPhase::Ended => PresentationPhase::Shown,
            VideoPhase::Closing => PresentationPhase::Closing,
            VideoPhase::Closed => PresentationPhase::Idle,
            VideoPhase::Failed => PresentationPhase::Failed,
        };
        status.file = (state != VideoPhase::Closed).then(video_meta);
        status.state_seq = seq;
        status.video = Some(VideoStatus {
            generation: show,
            operation_id: 0,
            seek_operation_id: 0,
            show_id: show,
            material_sha256: SHA.into(),
            state,
            duration: Some(10.0),
            position: Some(2.0),
            muted_desired: muted_confirmed == Some(true),
            muted_confirmed,
            mute_error: mute_error.map(str::to_owned),
            playback_error: playback_error.map(str::to_owned),
        });
        app.show.transitional_mut().on_status(agent, &status, Instant::now());
    }

    #[allow(clippy::too_many_arguments)]
    fn send_status(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        phase: PresentationPhase,
        slide: Option<u32>,
        total: Option<u32>,
        now: Instant,
    ) {
        let status = PresentationStatus {
            session_id: 1,
            operation_id: 0,
            show_id: show,
            phase,
            file: (phase != PresentationPhase::Idle).then(|| meta(SHA)),
            error: None,
            focus: PresentationFocus::NotApplicable,
            confirmed: true,
            current_slide: slide,
            total_slides: total,
            click_index: None,
            click_count: None,
            media: None,
            state_seq: seq,
            display_mode: material::DisplayMode::Native,
            video: None,
            trigger: None,
            semantic_step: None,
            semantic_step_count: None,
            semantic_animation_running: None,
        };
        app.show.transitional_mut().on_status(agent, &status, now);
    }

    fn send_status_click(
        app: &mut App,
        agent: &str,
        show: u64,
        seq: u64,
        slide: u32,
        click: i32,
        count: i32,
        now: Instant,
    ) {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show;
        status.phase = PresentationPhase::Shown;
        status.current_slide = Some(slide);
        status.total_slides = Some(10);
        status.click_index = Some(click);
        status.click_count = Some(count);
        status.state_seq = seq;
        status.file = Some(meta(SHA));
        app.show.transitional_mut().on_status(agent, &status, now);
    }

    fn shown(app: &mut App, handles: &[(String, u64)], slide: u32, total: u32, now: Instant) {
        for (agent, show) in handles {
            send_status(
                app,
                agent,
                *show,
                1,
                PresentationPhase::Shown,
                Some(slide),
                Some(total),
                now,
            );
        }
    }

    fn key_event(key: egui::Key, repeat: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn primary_control_rects(ctx: &egui::Context, enabled: [bool; 7]) -> Vec<egui::Rect> {
        let mut rects = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 720.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = CONTROLLER_CONTROL_GAP;
                ui.horizontal(|ui| {
                    for (index, spec) in CONTROLLER_PRIMARY_CONTROLS.iter().enumerate() {
                        rects.push(
                            fixed_control(ui, spec.label, GRAY, spec.width, enabled[index]).rect,
                        );
                    }
                });
            });
        });
        rects
    }

    mod layout;
    mod preview;
    mod routing;
    mod video;

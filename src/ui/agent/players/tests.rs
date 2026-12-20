use super::*;

fn material(kind: MaterialKind) -> FileMeta {
    let name = match kind {
        MaterialKind::PowerPoint => "deck.pptx",
        MaterialKind::Pdf => "document.pdf",
        MaterialKind::Image => "image.png",
        MaterialKind::Video => "video.mp4",
        MaterialKind::Audio => "audio.mp3",
    };
    FileMeta {
        sha256: "a".repeat(64),
        size: 1,
        name: name.into(),
    }
}

fn open_request(
    show: &AgentShow,
    kind: MaterialKind,
    display_mode: DisplayMode,
    file: &FileMeta,
) -> PlayerRequest {
    PlayerRequest {
        identity: show.player_identity_parts(100, 50, 7, kind, display_mode, file),
        command: PlayerCommand::Open(PlayerOpen {
            material: kind,
            display_mode,
            target: PlaybackPosition::from_show(kind.initial_position(), None, None),
            total_slides: None,
            suppress_auto_media: false,
        }),
        deadline: None,
    }
}

#[test]
fn production_open_preserves_identity_for_every_non_raster_agent_engine() {
    for (kind, display_mode, engine) in [
        (MaterialKind::Image, DisplayMode::Native, EngineKind::Image),
        (MaterialKind::Pdf, DisplayMode::Native, EngineKind::Pdf),
        (MaterialKind::Video, DisplayMode::Native, EngineKind::Video),
        (MaterialKind::PowerPoint, DisplayMode::Native, EngineKind::NativePowerPoint),
        (MaterialKind::PowerPoint, DisplayMode::Pse, EngineKind::OoxmlPowerPoint),
    ] {
        let file = material(kind);
        let mut show = AgentShow::new(0, None);
        let request = open_request(&show, kind, display_mode, &file);
        let (_resolve_tx, resolve_rx) = channel();
        let open = AgentOpenContext::Material {
            kind,
            display_mode,
            file: file.clone(),
            resolve: resolve_rx,
            pinned: false,
        };
        assert_eq!(
            submit(&mut show, request.clone(), Some(open), None),
            PlayerSubmission::Accepted,
            "{kind:?} × {display_mode:?}"
        );
        let current = show.current.as_ref().expect("current player");
        assert_eq!(current.player.as_ref().unwrap().engine, engine);
        assert_eq!(current.com_gen, 7);
        assert_eq!(current.show_id, 50);
        assert_eq!(current.operation_id, 100);

        let (_repeat_tx, repeat_rx) = channel();
        let repeated = AgentOpenContext::Material {
            kind,
            display_mode,
            file: file.clone(),
            resolve: repeat_rx,
            pinned: false,
        };
        assert_eq!(
            submit(&mut show, request, Some(repeated), None),
            PlayerSubmission::Accepted
        );
        assert_eq!(show.current.as_ref().unwrap().com_gen, 7);
    }
}

#[test]
fn production_unsupported_operations_are_explicit_per_adapter() {
    for (engine, command) in [
        (EngineKind::Image, PlayerCommand::Next),
        (EngineKind::Pdf, PlayerCommand::Play),
        (EngineKind::Raster, PlayerCommand::Trigger(trigger_identity())),
        (EngineKind::Video, PlayerCommand::Next),
        (EngineKind::NativePowerPoint, PlayerCommand::LastViewed { slide: 1 }),
        (
            EngineKind::OoxmlPowerPoint,
            PlayerCommand::GoToClick {
                slide: 1,
                click: 0,
                absolute: true,
            },
        ),
    ] {
        let mut show = AgentShow::new(0, None);
        let kind = match engine {
            EngineKind::Image => MaterialKind::Image,
            EngineKind::Pdf => MaterialKind::Pdf,
            EngineKind::Video => MaterialKind::Video,
            _ => MaterialKind::PowerPoint,
        };
        let file = material(kind);
        let display_mode = match engine {
            EngineKind::OoxmlPowerPoint => DisplayMode::Pse,
            EngineKind::Raster => DisplayMode::Raster,
            _ => DisplayMode::Native,
        };
        let request = PlayerRequest {
            identity: show.player_identity_parts(100, 50, 7, kind, display_mode, &file),
            command,
            deadline: None,
        };
        assert!(
            matches!(
                submit(&mut show, request, None, None),
                PlayerSubmission::Unsupported(_)
            ),
            "{engine:?}"
        );
    }
}

fn trigger_identity() -> presentator_core::interactive::TriggerIdentity {
    presentator_core::interactive::TriggerIdentity {
        presentation_sha256: "a".repeat(64),
        slide_id: 256,
        slide_number: 1,
        shape_id: 6,
        sequence_id: 1,
        group_index: 0,
    }
}

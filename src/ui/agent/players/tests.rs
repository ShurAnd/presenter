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

#[test]
fn pse_absolute_navigation_uses_bridge_instead_of_com_queue() {
    let analyzer: crate::ui::pse_preparation::Analyzer =
        std::sync::Arc::new(|_, _| Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new())));
    let bridge = crate::ui::agent::pse::PseBridge::new_with_analyzer(77, analyzer);
    let mut show = AgentShow::new_with_pse(0, None, bridge.clone());
    let file = material(MaterialKind::PowerPoint);
    let (_resolve_tx, resolve_rx) = channel();
    let open = AgentOpenContext::Material {
        kind: MaterialKind::PowerPoint,
        display_mode: DisplayMode::Pse,
        file: file.clone(),
        resolve: resolve_rx,
        pinned: false,
    };
    let request = open_request(&show, MaterialKind::PowerPoint, DisplayMode::Pse, &file);
    assert_eq!(
        submit(&mut show, request, Some(open), None),
        PlayerSubmission::Accepted
    );
    let path = PathBuf::from(format!("target/tmp/pse-adapter-navigation-{}.pptx", std::process::id()));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"PK\x03\x04test").unwrap();
    let open = crate::ui::agent::pse::PseOpen {
        operation_id: 100,
        show_id: 50,
        session_id: 0,
        generation: 7,
        file: file.clone(),
        path: path.clone(),
        target_slide: Some(1),
        target_step: Some(0),
        suppress_auto_media: false,
    };
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match bridge.open(open.clone()).unwrap() {
            crate::ui::agent::pse::PseOpenStatus::Ready => break,
            crate::ui::agent::pse::PseOpenStatus::Preparing if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(2));
            }
            crate::ui::agent::pse::PseOpenStatus::Preparing => {
                panic!("PSE preparation не завершилась до deadline");
            }
        }
    }
    let _ = std::fs::remove_file(path);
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
    let mut request = open_request(&show, MaterialKind::PowerPoint, DisplayMode::Pse, &file);
    request.identity.operation_id = 101;
    request.command = PlayerCommand::GoToSlide { slide: 2, semantic_step: None };
    assert_eq!(submit(&mut show, request, None, Some(&agent)), PlayerSubmission::Dispatched);
    agent.stop();
    assert!(show.desired_goto.is_none());
    let session = bridge.attach(presentator_api::OoxmlPlayerAttachRequest {
        api_version: 1,
        runtime_instance_id: bridge.instance_id().into(),
        engine_generation: 7.into(),
        group_id: 50.into(),
        material_id: 50.into(),
        material_sha256: file.sha256.clone(),
    }).unwrap();
    assert_eq!(session.operations.len(), 2);
    let operation = session.operations.last().unwrap();
    assert_eq!(operation.action, presentator_api::OoxmlPlayerAction::GoToSlide);
    assert_eq!(operation.target_slide, Some(2));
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

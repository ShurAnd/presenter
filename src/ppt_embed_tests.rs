//! 8.10.5: безопасные регрессии Win32 host без рабочего стола, кликов и
//! реального PowerPoint. Визуальная приёмка SetParent этим не заменяется.

use crate::ppt_host::{self, ClientRect};

#[test]
fn embed_rect_converts_dpi_clips_and_handles_negative_origin() {
    assert_eq!(
        ppt_host::physical_rect((10.0, 20.0), (300.0, 200.0), 1.25, (1280, 720)),
        ClientRect { x: 13, y: 25, w: 375, h: 250 }
    );
    assert_eq!(
        ppt_host::physical_rect((-20.0, -10.0), (100.0, 50.0), 1.0, (1280, 720)),
        ClientRect { x: 0, y: 0, w: 80, h: 40 }
    );
    assert_eq!(
        ppt_host::physical_rect((1270.0, 710.0), (100.0, 100.0), 1.0, (1280, 720)),
        ClientRect { x: 1270, y: 710, w: 10, h: 10 }
    );
}

#[test]
fn interactive_mode_is_static_by_default_and_serializable() {
    let config = crate::config::Config::default();
    assert!(config.operator_ppt_interactive);
    assert!(!config.operator_ppt_static_preview);
    let text = serde_json::to_string(&config).unwrap();
    let restored: crate::config::Config = serde_json::from_str(&text).unwrap();
    assert!(restored.operator_ppt_interactive);
    assert!(!restored.operator_ppt_static_preview);
    let mut enabled = config;
    enabled.operator_ppt_interactive = false;
    assert!(!enabled.operator_ppt_interactive);
}

#[test]
fn local_ppt_matrix_embeds_unless_selected_controller_has_fullscreen() {
    // group active, Controller selected, Fullscreen on -> fullscreen (windowed=false)
    assert!(!crate::local_ppt_windowed_policy(true, true, false));
    // group active, Controller selected, Fullscreen off -> embedded
    assert!(crate::local_ppt_windowed_policy(true, true, true));
    // group active, Controller not selected -> embedded regardless Fullscreen
    assert!(crate::local_ppt_windowed_policy(true, false, false));
    assert!(crate::local_ppt_windowed_policy(true, false, true));
    // independent local показ всегда встроенный
    assert!(crate::local_ppt_windowed_policy(false, false, true));
    assert!(crate::local_ppt_windowed_policy(false, false, false));
}

#[test]
fn invalid_hwnd_never_marks_window_as_embedded() {
    assert!(!ppt_host::is_embedded(0));
    assert!(!ppt_host::is_embedded(0x7fff_ffff));
    let rect = ClientRect { x: 0, y: 0, w: 16, h: 9 };
    assert!(ppt_host::PptEmbedder::attach(0, 0, 1, 0, rect).is_err());
}

#[test]
fn fix4_embedded_powerpoint_never_requires_background_stage() {
    for (group, selected, fullscreen) in [
        (true, false, true),
        (true, false, false),
        (true, true, true),
        (false, false, true),
        (false, false, false),
    ] {
        let windowed = crate::local_ppt_windowed_policy(group, selected, fullscreen);
        assert!(windowed, "эти комбинации должны быть встроенными");
        assert!(
            !crate::local_ppt_background_required(windowed),
            "встроенному PowerPoint фоновая сцена не нужна"
        );
    }
    // Только выбранный Controller + Fullscreen оставляет обычный показ с фоном.
    assert!(crate::local_ppt_background_required(
        crate::local_ppt_windowed_policy(true, true, false)
    ));
}

#[test]
fn fix4_embedded_close_uses_com_path_only_for_windowed_ppt_with_host() {
    assert!(crate::local_ppt_embedded_close(true, true, true));
    assert!(!crate::local_ppt_embedded_close(true, false, true));
    assert!(!crate::local_ppt_embedded_close(false, true, true));
    assert!(!crate::local_ppt_embedded_close(true, true, false));
}

#[test]
fn fix4_thumbnails_use_active_show_only_while_it_is_open() {
    assert!(crate::preview_app::preview_com_available(true, true, false));
    assert!(!crate::preview_app::preview_com_available(true, false, false));
    assert!(crate::preview_app::preview_com_available(false, false, false));
    assert!(crate::preview_app::preview_com_available(true, false, true));
}

#[test]
fn fix3_operator_runtime_is_not_counted_as_agent_participant() {
    use crate::fleet::protocol::FileMeta;
    use crate::show_coordinator::{
        ParticipantSeed, ShowCoordinator, LOCAL_TARGET,
    };
    fn meta() -> FileMeta {
        FileMeta {
            sha256: "a".repeat(64),
            size: 10,
            name: "deck.pptx".into(),
        }
    }
    fn seed(agent_id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: agent_id.into(),
            session_id: 1,
            show_id,
            slide_sync: true,
            chairman_control: false,
            raster_show: false,
            chairman_ack: false,
        }
    }
    let mut coordinator = ShowCoordinator::default();
    coordinator.start(1, meta(), vec![seed("a", 10), seed("b", 11)]);
    assert!(coordinator.note_operator_runtime(1, 77, meta()));
    let active = coordinator.active().unwrap();
    assert_eq!(active.participants.len(), 2, "два удалённых Agent");
    assert!(
        !active.participants.contains_key(LOCAL_TARGET),
        "операторский runtime не входит в participants"
    );
}

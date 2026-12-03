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
    assert!(!config.operator_ppt_interactive);
    let text = serde_json::to_string(&config).unwrap();
    let restored: crate::config::Config = serde_json::from_str(&text).unwrap();
    assert!(!restored.operator_ppt_interactive);
    let mut enabled = config;
    enabled.operator_ppt_interactive = true;
    assert!(enabled.operator_ppt_interactive);
}

#[test]
fn invalid_hwnd_never_marks_window_as_embedded() {
    assert!(!ppt_host::is_embedded(0));
    assert!(!ppt_host::is_embedded(0x7fff_ffff));
    let rect = ClientRect { x: 0, y: 0, w: 16, h: 9 };
    assert!(ppt_host::PptEmbedder::attach(0, 0, 1, 0, rect).is_err());
}

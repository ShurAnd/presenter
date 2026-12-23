#[cfg(windows)]
use crate::core::material::MaterialKind;
use crate::fleet::agent::AgentPlatformInfo;
use crate::fleet::protocol::{AgentCapabilities, Capability};
use super::{display, registry};

pub(crate) fn platform_info() -> AgentPlatformInfo {
    AgentPlatformInfo {
        capabilities: capabilities(),
        os_version: os_version(),
        primary_screen: display::list().first().map(|monitor| monitor.label(1)),
    }
}

#[cfg(windows)]
fn capabilities() -> AgentCapabilities {
    AgentCapabilities {
        powerpoint: detect_powerpoint(),
        pdf: true,
        video: true,
        image: true,
        remote_show: true,
        file_transfer: true,
        slide_sync: true,
        slide_animations: true,
        embedded_media: true,
        embedded_media_mute: true,
        show_return: true,
        raster_slides: false,
        raster_show: false,
        video_show: true,
        video_seek: true,
        chairman_control: true,
        chairman_ack: true,
        chairman_video: true,
        resume_transfer: true,
        absolute_click: true,
        native_action: true,
        scene_control: true,
        interactive_intent: true,
        chairman_explicit_input: true,
        interactive_next: true,
        interactive_previous: true,
        interactive_go_to_slide: true,
        interactive_hyperlink: false,
        interactive_trigger: false,
        native_trigger: true,
        pse: true,
        emergency_reset: true,
        remote_show_materials: vec![
            MaterialKind::PowerPoint,
            MaterialKind::Pdf,
            MaterialKind::Image,
        ],
    }
}

#[cfg(not(windows))]
fn capabilities() -> AgentCapabilities {
    AgentCapabilities {
        powerpoint: Capability::Unavailable,
        ..AgentCapabilities::default()
    }
}

#[cfg(windows)]
fn detect_powerpoint() -> Capability {
    let candidates = [
        r"C:\Program Files\Microsoft Office\root\Office16\POWERPNT.EXE",
        r"C:\Program Files (x86)\Microsoft Office\root\Office16\POWERPNT.EXE",
    ];
    if candidates.iter().any(|path| std::path::Path::new(path).is_file())
        || registry::get(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\POWERPNT.EXE",
            "",
        )
        .is_some()
    {
        return Capability::Detected;
    }
    Capability::Unknown
}

fn os_version() -> String {
    #[cfg(windows)]
    {
        let name = registry::get(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "ProductName",
        )
        .unwrap_or_default();
        let build = registry::get(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentBuildNumber",
        )
        .unwrap_or_default();
        if !name.is_empty() {
            return format!("{name} {build}").trim().to_string();
        }
    }
    std::env::consts::OS.into()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn image_capability_does_not_depend_on_powerpoint() {
        let current = capabilities();
        assert!(current.supports_remote_show(MaterialKind::Image));
        let without_powerpoint = AgentCapabilities {
            powerpoint: Capability::Unavailable,
            ..current
        };
        assert!(without_powerpoint.supports_remote_show(MaterialKind::Image));
        assert!(!without_powerpoint.supports_remote_show(MaterialKind::PowerPoint));
    }
}

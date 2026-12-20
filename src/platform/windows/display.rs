pub(crate) use presentator_platform_windows::display::*;

pub(crate) fn display_target(device: &str) -> Option<presentator_visual_lab::DisplayTarget> {
    if let Some(viewport) = presentator_visual_lab::viewport() {
        return Some(presentator_visual_lab::DisplayTarget::LabViewport(viewport));
    }
    target(device).map(|monitor| presentator_visual_lab::DisplayTarget::Monitor {
        device: monitor.device,
        rect: presentator_visual_lab::Rect {
            x: monitor.rect.0,
            y: monitor.rect.1,
            width: monitor.rect.2,
            height: monitor.rect.3,
        },
    })
}

pub(crate) fn target_rect(device: &str) -> Option<(i32, i32, i32, i32)> {
    display_target(device).map(|target| target.rect().as_xywh())
}

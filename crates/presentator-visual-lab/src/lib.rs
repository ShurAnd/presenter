pub mod geometry;
pub mod session;
pub mod window;

#[cfg(windows)]
pub mod host;

pub use geometry::{DisplayTarget, LabLayout, LabViewport, Rect};
pub use session::{
    is_active, layout, participant_id, run_dir, viewport, viewport_rect, LabManifest,
    ParticipantManifest, WindowManifest,
};
pub use window::VisibilityReport;

pub fn report_process_state(state: &str) {
    let _ = session::update_manifest(|manifest| {
        manifest.process_state = state.into();
        Ok(())
    });
}

pub fn report_frontend_ready(ready: bool) {
    let _ = session::update_manifest(|manifest| {
        manifest.frontend_ready = ready;
        if ready && manifest.process_state == "starting" {
            manifest.process_state = "running".into();
        }
        Ok(())
    });
}

pub fn report_connection(connected: bool) {
    let _ = session::update_manifest(|manifest| {
        manifest.connected = connected;
        Ok(())
    });
}

pub fn report_stage_ready(ready: bool) {
    let _ = session::update_manifest(|manifest| {
        manifest.stage_ready = ready;
        Ok(())
    });
}

pub fn report_agent_id(agent_id: &str) {
    let _ = session::update_manifest(|manifest| {
        manifest.agent_id = Some(agent_id.into());
        Ok(())
    });
}

pub fn report_error(error: Option<String>) {
    let _ = session::update_manifest(|manifest| {
        manifest.last_error = error;
        Ok(())
    });
}

pub fn report_window(kind: &str, hwnd: isize) {
    let inspected = window::inspect_window(kind, hwnd);
    let _ = session::update_manifest(|manifest| {
        manifest.windows.retain(|window| window.kind != kind);
        if let Some(window) = inspected {
            manifest.windows.push(window);
        }
        Ok(())
    });
}

pub fn clear_windows() {
    let _ = session::update_manifest(|manifest| {
        manifest.windows.clear();
        Ok(())
    });
}

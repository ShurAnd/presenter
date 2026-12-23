pub mod capture;
pub mod geometry;
pub mod report;
pub mod runner;
pub mod scenario;
pub mod session;
pub mod visual_assertions;
pub mod window;

#[cfg(windows)]
pub mod host;

pub use geometry::{DisplayTarget, LabLayout, LabViewport, Rect};
pub use session::{
    is_active, layout, participant_id, run_dir, viewport, viewport_rect, LabManifest, LabReadiness,
    LifecycleManifest, NativePlayerManifest, ParticipantManifest, PlayerStateManifest, RenderManifest,
    WindowManifest,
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

pub fn report_native_player(player: Option<(u64, u64, bool)>) {
    let _ = session::update_manifest(|manifest| {
        manifest.native_player = player.map(|(show_id, generation, closing)| {
            session::NativePlayerManifest { show_id, generation, closing }
        });
        Ok(())
    });
}

pub fn report_render(render: Option<RenderManifest>) {
    if !is_active() {
        return;
    }
    let _ = session::update_manifest(|manifest| {
        manifest.render = render;
        Ok(())
    });
}

pub fn report_player(lifecycle: LifecycleManifest, render: Option<RenderManifest>) {
    if !is_active() {
        return;
    }
    let _ = session::update_manifest(|manifest| {
        let previous = manifest.lifecycle.clone();
        let mut lifecycle = lifecycle;
        let unchanged = previous.as_ref().is_some_and(|old| {
            let mut old = old.clone();
            let mut new = lifecycle.clone();
            old.last_progress_at_ms = None;
            new.last_progress_at_ms = None;
            old == new
        });
        lifecycle.last_progress_at_ms = if unchanged {
            previous.as_ref().and_then(|old| old.last_progress_at_ms)
        } else {
            Some(session::now_ms())
        };
        if lifecycle.last_successful_phase.is_none() {
            lifecycle.last_successful_phase = previous.and_then(|old| old.last_successful_phase);
        }
        manifest.lifecycle = Some(lifecycle);
        manifest.render = render;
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
        if let Some(mut window) = inspected {
            if kind == "native" {
                window.player = manifest.native_player.clone();
            }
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

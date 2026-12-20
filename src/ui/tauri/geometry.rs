use std::sync::Arc;
use tauri::{LogicalPosition, LogicalSize, Manager, Position, Size, WebviewWindow};

const DEFAULT_WIDTH: f64 = 1366.0;
const DEFAULT_HEIGHT: f64 = 860.0;
const USABLE_WIDTH: f64 = 1100.0;
const USABLE_HEIGHT: f64 = 600.0;
const MIN_WIDTH: f64 = 640.0;
const MIN_HEIGHT: f64 = 430.0;

pub fn apply_controller_window(window: &WebviewWindow) {
    if presentator_visual_lab::is_active() {
        apply_visual_lab_window(window, "controller");
        return;
    }
    let scale = window.scale_factor().unwrap_or(1.0).max(0.01);
    let current = window.current_monitor().ok().flatten();
    let monitors = window.available_monitors().unwrap_or_default();
    let mut areas = Vec::new();
    for monitor in monitors {
        let scale = monitor.scale_factor().max(0.01);
        let area = monitor.work_area();
        areas.push([
            area.position.x as f64 / scale,
            area.position.y as f64 / scale,
            area.size.width as f64 / scale,
            area.size.height as f64 / scale,
        ]);
    }
    if areas.is_empty() {
        if let Some(monitor) = current {
            let scale = monitor.scale_factor().max(0.01);
            let area = monitor.work_area();
            areas.push([
                area.position.x as f64 / scale,
                area.position.y as f64 / scale,
                area.size.width as f64 / scale,
                area.size.height as f64 / scale,
            ]);
        }
    }
    let saved = crate::load_main_config().controller_window.map(|values| {
        [
            values[0] as f64,
            values[1] as f64,
            values[2] as f64,
            values[3] as f64,
        ]
    });
    let (position, size) = controller_window_geometry(saved, &areas);
    let _ = window.set_min_size(Some(Size::Logical(LogicalSize {
        width: MIN_WIDTH,
        height: MIN_HEIGHT,
    })));
    let _ = window.set_size(Size::Logical(LogicalSize {
        width: size[0],
        height: size[1],
    }));
    let _ = window.set_position(Position::Logical(LogicalPosition {
        x: position[0],
        y: position[1],
    }));
    presentator_diagnostics::jlog!(
        "[TauriWindow] CONTROLLER_GEOMETRY x={} y={} width={} height={} scale={scale} monitors={}",
        position[0],
        position[1],
        size[0],
        size[1],
        areas.len()
    );
}

pub fn save_controller_window(window: &WebviewWindow) {
    if presentator_visual_lab::is_active() {
        return;
    }
    if window.is_maximized().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let scale = window.scale_factor().unwrap_or(1.0).max(0.01);
    let (Ok(position), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    let geometry = [
        position.x as f64 / scale,
        position.y as f64 / scale,
        size.width as f64 / scale,
        size.height as f64 / scale,
    ];
    let mut config = crate::load_main_config();
    let saved = geometry.map(|value| value as f32);
    if config.controller_window == Some(saved) {
        return;
    }
    config.controller_window = Some(saved);
    if let Err(error) = crate::write_main_preference(&config) {
        presentator_diagnostics::jlog!("[TauriWindow] CONTROLLER_GEOMETRY_SAVE_FAILED error={error}");
    }
}

fn controller_window_geometry(saved: Option<[f64; 4]>, areas: &[[f64; 4]]) -> ([f64; 2], [f64; 2]) {
    let saved = saved.filter(|values| values.iter().all(|value| value.is_finite()));
    let fallback = [0.0, 0.0, 1280.0, 720.0];
    let current = areas.first().copied().unwrap_or(fallback);
    let area = saved
        .filter(|values| values.iter().all(|value| value.is_finite()))
        .and_then(|values| {
            let center = [values[0] + values[2] / 2.0, values[1] + values[3] / 2.0];
            areas
                .iter()
                .copied()
                .find(|area| {
                    center[0] >= area[0]
                        && center[0] <= area[0] + area[2]
                        && center[1] >= area[1]
                        && center[1] <= area[1] + area[3]
                })
        })
        .unwrap_or(current);
    let default_size = [
        DEFAULT_WIDTH.min(area[2].max(MIN_WIDTH)),
        DEFAULT_HEIGHT.min(area[3].max(MIN_HEIGHT)),
    ];
    let mut size = saved.map_or(default_size, |values| [values[2], values[3]]);
    if size[0] < USABLE_WIDTH {
        size[0] = default_size[0];
    }
    if size[1] < USABLE_HEIGHT {
        size[1] = default_size[1];
    }
    size[0] = size[0].clamp(MIN_WIDTH.min(area[2]), area[2].max(MIN_WIDTH.min(area[2])));
    size[1] = size[1].clamp(MIN_HEIGHT.min(area[3]), area[3].max(MIN_HEIGHT.min(area[3])));
    let mut position = saved.map_or(
        [
            area[0] + (area[2] - size[0]) / 2.0,
            area[1] + (area[3] - size[1]) / 2.0,
        ],
        |values| [values[0], values[1]],
    );
    position[0] = position[0].clamp(area[0], area[0] + (area[2] - size[0]).max(0.0));
    position[1] = position[1].clamp(area[1], area[1] + (area[3] - size[1]).max(0.0));
    (position, size)
}

pub fn apply_visual_lab_window(window: &WebviewWindow, role: &str) {
    let Some(viewport) = presentator_visual_lab::viewport() else { return };
    let rect = viewport.rect;
    let result = window
        .set_min_size(Some(Size::Physical(tauri::PhysicalSize::new(240, 180))))
        .and_then(|_| window.set_fullscreen(false))
        .and_then(|_| window.set_always_on_top(false))
        .and_then(|_| window.set_decorations(false))
        .and_then(|_| {
            window.set_position(Position::Physical(tauri::PhysicalPosition::new(rect.x, rect.y)))
        })
        .and_then(|_| {
            window.set_size(Size::Physical(tauri::PhysicalSize::new(
                rect.width.max(1) as u32,
                rect.height.max(1) as u32,
            )))
        })
        .and_then(|_| {
            window.set_zoom(if role == "controller" {
                presentator_visual_lab::geometry::operator_zoom(&viewport)
            } else {
                1.0
            })
        });
    if role == "controller" {
        let _ = window.unminimize();
        let _ = window.show();
    }
    if let Err(error) = result {
        presentator_diagnostics::jlog!("[VisualLab] WINDOW_GEOMETRY_FAILED role={role} error={error}");
    }
    if let Ok(hwnd) = window.hwnd() {
        let visible = role == "controller"
            || (window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false));
        let _ = presentator_visual_lab::window::place_window(hwnd.0 as isize, rect, visible);
        presentator_visual_lab::report_window("main", hwnd.0 as isize);
        if role != "controller" {
            if window.is_visible().unwrap_or(false) {
                presentator_visual_lab::report_window("pse", hwnd.0 as isize);
            } else {
                presentator_visual_lab::report_window("pse", 0);
            }
        }
    }
}

pub fn subscribe_visual_lab(app: tauri::AppHandle) {
    let callback_app = app.clone();
    let result = presentator_visual_lab::session::subscribe(Arc::new(move |_| {
        let app = callback_app.clone();
        let window_app = app.clone();
        if let Err(error) = app.run_on_main_thread(move || {
            if let Some(window) = window_app.get_webview_window("main") {
                let role = presentator_visual_lab::participant_id().unwrap_or("agent");
                apply_visual_lab_window(&window, role);
            }
        }) {
            presentator_diagnostics::jlog!("[VisualLab] WINDOW_SUBSCRIBE_FAILED error={error}");
        }
    }));
    if let Err(error) = result {
        presentator_diagnostics::jlog!("[VisualLab] SESSION_SUBSCRIBE_FAILED error={error}");
    }
}

#[cfg(test)]
mod tests {
    use super::controller_window_geometry;

    #[test]
    fn clean_controller_uses_large_enough_centered_window() {
        let (position, size) = controller_window_geometry(None, &[[0.0, 0.0, 1920.0, 1040.0]]);
        assert_eq!(size, [1366.0, 860.0]);
        assert_eq!(position, [277.0, 90.0]);
    }

    #[test]
    fn small_saved_window_is_expanded_to_work_area() {
        let (_, size) = controller_window_geometry(
            Some([20.0, 20.0, 700.0, 500.0]),
            &[[0.0, 0.0, 1280.0, 680.0]],
        );
        assert_eq!(size, [1280.0, 680.0]);
    }

    #[test]
    fn valid_saved_geometry_is_preserved_and_offscreen_is_clamped() {
        let areas = [
            [0.0, 0.0, 1920.0, 1040.0],
            [-1366.0, 0.0, 1366.0, 728.0],
        ];
        let saved = [-1200.0, 30.0, 1200.0, 650.0];
        let (position, size) = controller_window_geometry(Some(saved), &areas);
        assert_eq!(position, [-1200.0, 30.0]);
        assert_eq!(size, [1200.0, 650.0]);
        let (position, size) = controller_window_geometry(
            Some([5000.0, 5000.0, 5000.0, 4000.0]),
            &areas,
        );
        assert_eq!(size, [1920.0, 1040.0]);
        assert!(position[0] >= 0.0 && position[1] >= 0.0);
        assert!(position[0] + size[0] <= 1920.0);
        assert!(position[1] + size[1] <= 1040.0);
    }

    #[test]
    fn invalid_saved_values_do_not_escape_work_area() {
        let (position, size) = controller_window_geometry(
            Some([f64::NAN, 0.0, -10.0, f64::INFINITY]),
            &[[0.0, 0.0, 1366.0, 728.0]],
        );
        assert_eq!(size, [1366.0, 728.0]);
        assert_eq!(position, [0.0, 0.0]);
    }
}

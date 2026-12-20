use crate::ui::agent::runtime::{AgentEventRegistry, AgentRuntimeHandle};
use presentator_api::{ApiError, ApiErrorCode, ApiResult};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::composition::FrontendReadyReport;

pub struct AgentState {
    pub runtime: Arc<AgentRuntimeHandle>,
    pub events: AgentEventRegistry,
    shutdown_started: AtomicBool,
    frontend_ready: AtomicBool,
    frontend_report: Mutex<Option<FrontendReadyReport>>,
}

impl AgentState {
    pub fn start(app: tauri::AppHandle) -> Result<Arc<Self>, String> {
        use tauri::Manager;
        let window = app
            .get_webview_window("main")
            .ok_or_else(|| "главное окно Agent не создано".to_string())?;
        let main_hwnd = window
            .hwnd()
            .map(|hwnd| hwnd.0 as isize)
            .unwrap_or_default();
        window
            .set_title(&crate::agent_window_title())
            .map_err(|error| error.to_string())?;
        if presentator_visual_lab::is_active() {
            let _ = window.hide();
            super::geometry::apply_visual_lab_window(&window, "agent");
        } else {
            let _ = window.set_min_size(Some(tauri::Size::Logical(tauri::LogicalSize {
                width: 360.0,
                height: 480.0,
            })));
            let _ = window.set_size(tauri::Size::Logical(tauri::LogicalSize {
                width: 720.0,
                height: 650.0,
            }));
        }
        crate::theme::apply_titlebar(main_hwnd, crate::load_main_config().dark);
        let runtime =
            AgentRuntimeHandle::start(main_hwnd, crate::storage::profile::auto_connect())?;
        Ok(Arc::new(Self {
            runtime,
            events: AgentEventRegistry::default(),
            shutdown_started: AtomicBool::new(false),
            frontend_ready: AtomicBool::new(false),
            frontend_report: Mutex::new(None),
        }))
    }

    pub fn mark_frontend_ready(&self, report: FrontendReadyReport) -> ApiResult<()> {
        if report.api_version != crate::ui::agent::runtime::AGENT_API_VERSION {
            return Err(ApiError::new(
                ApiErrorCode::InvalidVersion,
                "React Agent API version не совпадает",
            ));
        }
        if report.runtime_instance_id != self.runtime.runtime_instance_id() {
            return Err(ApiError::new(
                ApiErrorCode::StaleIdentity,
                "React Agent относится к другому Runtime",
            ));
        }
        if report.snapshot_revision.is_empty() || report.lifecycle.is_empty() {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "Agent readiness report неполон",
            ));
        }
        *self
            .frontend_report
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(report);
        self.frontend_ready.store(true, Ordering::SeqCst);
        presentator_visual_lab::report_frontend_ready(true);
        presentator_diagnostics::jlog!("[TauriAgent] FRONTEND_READY accepted");
        Ok(())
    }

    pub fn frontend_ready(&self) -> bool {
        self.frontend_ready.load(Ordering::SeqCst)
    }

    pub fn frontend_report(&self) -> Option<FrontendReadyReport> {
        self.frontend_report
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn stop_for_role_switch(&self) -> Result<(), Vec<String>> {
        if self.shutdown_started.swap(true, Ordering::SeqCst) {
            return Err(vec!["Agent shutdown уже инициирован другой операцией".into()]);
        }
        self.events.clear();
        self.runtime.request_shutdown();
        if self.runtime.shutdown_and_wait(Duration::from_secs(15)) {
            Ok(())
        } else {
            let lifecycle = self.runtime.snapshot().lifecycle;
            let unconfirmed = if lifecycle.unconfirmed.is_empty() {
                vec!["Agent Runtime не подтвердил остановку за 15 с".into()]
            } else {
                lifecycle.unconfirmed
            };
            presentator_diagnostics::jlog!(
                "[TauriAgent] SHUTDOWN_UNCONFIRMED pending={}",
                unconfirmed.join(",")
            );
            Err(unconfirmed)
        }
    }

    pub fn begin_exit_with_code(self: &Arc<Self>, app: tauri::AppHandle, exit_code: i32) {
        if self.shutdown_started.swap(true, Ordering::SeqCst) {
            return;
        }
        self.runtime.request_shutdown();
        let state = self.clone();
        let _ = std::thread::Builder::new()
            .name("tauri-agent-shutdown".into())
            .spawn(move || {
                let confirmed = state.runtime.shutdown_and_wait(Duration::from_secs(15));
                if !confirmed {
                    let lifecycle = state.runtime.snapshot().lifecycle;
                    presentator_diagnostics::jlog!(
                        "[TauriAgent] SHUTDOWN_UNCONFIRMED state={} pending={}",
                        lifecycle.state,
                        lifecycle.unconfirmed.join(",")
                    );
                }
                app.exit(exit_code);
            });
    }
}

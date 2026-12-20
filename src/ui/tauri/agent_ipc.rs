use super::composition::FrontendReadyReport;
use super::lifecycle::ShellState;
use crate::ui::agent::runtime::{
    AgentCommandReceipt, AgentCommandRequest, AgentEventBatch, AgentSnapshotDto,
    AgentSubscriptionStart, AGENT_API_VERSION,
};
use presentator_api::{ApiError, ApiErrorCode, ApiResult};
use serde::Serialize;
use std::sync::Arc;
use tauri::State;

type ManagedAgent<'a> = State<'a, Arc<ShellState>>;

#[derive(Clone, Debug, Serialize)]
pub struct FrontendRoleDto {
    pub role: String,
    pub lifecycle: String,
    pub runtime_instance_id: Option<String>,
    pub frontend_session_id: String,
    pub controller_api_version: u32,
    pub agent_api_version: u32,
}

#[tauri::command]
pub fn frontend_role(state: State<'_, Arc<ShellState>>) -> FrontendRoleDto {
    FrontendRoleDto {
        role: state.role().into(),
        lifecycle: state.lifecycle().into(),
        runtime_instance_id: state.runtime_instance_id(),
        frontend_session_id: state.frontend_session_id(),
        controller_api_version: presentator_api::APPLICATION_API_VERSION,
        agent_api_version: AGENT_API_VERSION,
    }
}

#[tauri::command]
pub fn agent_api_version() -> u32 {
    AGENT_API_VERSION
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_frontend_ready(state: ManagedAgent<'_>, report: FrontendReadyReport) -> ApiResult<()> {
    state.mark_agent_ready(report)
}

#[tauri::command]
pub fn agent_snapshot(state: ManagedAgent<'_>) -> ApiResult<AgentSnapshotDto> {
    Ok(state.agent()?.runtime.snapshot())
}

#[tauri::command]
pub fn agent_snapshot_and_subscribe(state: ManagedAgent<'_>) -> ApiResult<AgentSubscriptionStart> {
    let state = state.agent()?;
    state.events.subscribe(&state.runtime)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_poll_events(
    state: ManagedAgent<'_>,
    subscription_id: String,
) -> ApiResult<AgentEventBatch> {
    let state = state.agent()?;
    state.events.poll(&state.runtime, &subscription_id)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_unsubscribe_events(state: ManagedAgent<'_>, subscription_id: String) -> ApiResult<bool> {
    Ok(state.agent()?.events.unsubscribe(&subscription_id))
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_submit_command(
    state: ManagedAgent<'_>,
    request: AgentCommandRequest,
) -> Result<AgentCommandReceipt, ApiError> {
    let runtime = state.agent()?.runtime.clone();
    tauri::async_runtime::spawn_blocking(move || runtime.submit(request))
        .await
        .map_err(join_error)?
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_command_result(
    state: ManagedAgent<'_>,
    request_id: String,
) -> ApiResult<AgentCommandReceipt> {
    state.agent()?.runtime.command_result(&request_id).ok_or_else(|| {
        ApiError::new(
            ApiErrorCode::ResourceNotFound,
            "Agent command result не найден",
        )
    })
}

#[tauri::command]
pub async fn agent_pick_enrollment() -> Result<Option<String>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .add_filter("Presentator Fleet", &["fleet"])
            .set_title("Файл подключения Presentator")
            .pick_file()
            .map(|path| path.to_string_lossy().into_owned())
    })
    .await
    .map_err(join_error)
}

#[tauri::command]
pub async fn agent_pick_cache_files() -> Result<Vec<String>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut extensions = vec![presentator_fleet::offline::PACK_EXTENSION];
        extensions.extend(presentator_core::material::POWERPOINT_EXTS);
        extensions.extend(presentator_core::material::IMAGE_EXTS);
        extensions.extend(presentator_core::material::VIDEO_EXTS);
        extensions.push("pdf");
        rfd::FileDialog::new()
            .add_filter("Пакеты и материалы Presentator", &extensions)
            .pick_files()
            .map(|paths| {
                paths
                    .into_iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    })
    .await
    .map_err(join_error)
}

#[tauri::command]
pub fn agent_request_shutdown(state: ManagedAgent<'_>, app: tauri::AppHandle) -> ApiResult<AgentSnapshotDto> {
    let snapshot = state.agent()?.runtime.snapshot();
    state.begin_exit(app);
    Ok(snapshot)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_attach(
    state: ManagedAgent<'_>,
    request: presentator_api::OoxmlPlayerAttachRequest,
) -> ApiResult<presentator_api::OoxmlPlayerSession> {
    let result = state.agent()?.runtime.pse().attach(request);
    presentator_diagnostics::jlog!("[TauriAgent] PSE_ATTACH result={}", result.is_ok());
    result
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_pending(
    state: ManagedAgent<'_>,
    request: presentator_api::OoxmlPlayerRequest,
) -> ApiResult<Vec<presentator_api::OoxmlPlayerOperation>> {
    state.agent()?.runtime.pse().pending(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_detach(state: ManagedAgent<'_>, request: presentator_api::OoxmlPlayerRequest) -> ApiResult<()> {
    state.agent()?.runtime.pse().detach(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_observe(
    state: ManagedAgent<'_>,
    observation: presentator_api::OoxmlPlayerObservation,
) -> ApiResult<()> {
    presentator_diagnostics::jlog!("[TauriAgent] PSE_OBSERVE phase={:?} effect={:?}", observation.phase, observation.effect_id);
    state.agent()?.runtime.pse().observe(observation)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn agent_pse_resource(
    state: ManagedAgent<'_>,
    request: presentator_api::OoxmlResourceRequest,
) -> Result<tauri::ipc::Response, ApiError> {
    let pse = state.agent()?.runtime.pse();
    let bytes = tauri::async_runtime::spawn_blocking(move || pse.resource(request))
        .await
        .map_err(join_error)??;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_activate(
    state: ManagedAgent<'_>,
    request: presentator_api::OoxmlPlayerInteractionRequest,
) -> ApiResult<presentator_api::OoxmlInteractionResult> {
    state.agent()?.runtime.pse().activate(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_activate_trigger(
    state: ManagedAgent<'_>,
    request: presentator_api::OoxmlPlayerTriggerRequest,
) -> ApiResult<presentator_api::OoxmlInteractionResult> {
    state.agent()?.runtime.pse().activate_trigger(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_media_control(
    state: ManagedAgent<'_>,
    request: presentator_api::OoxmlPlayerMediaRequest,
) -> ApiResult<presentator_api::OoxmlInteractionResult> {
    state.agent()?.runtime.pse().activate_media(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_frontend_error(message: String) {
    presentator_diagnostics::jlog!("[TauriAgent] PSE_FRONTEND_ERROR {}", message);
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_stage(
    state: ManagedAgent<'_>,
    window: tauri::WebviewWindow,
    active: bool,
) -> ApiResult<()> {
    let protected = state.agent()?.runtime.stage_active();
    presentator_diagnostics::jlog!("[TauriAgent] PSE_STAGE active={active} protected={protected}");
    if active && presentator_visual_lab::is_active() {
        super::geometry::apply_visual_lab_window(&window, "agent");
        window
            .unminimize()
            .and_then(|_| window.show())
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        if let (Ok(hwnd), Some(rect)) = (window.hwnd(), presentator_visual_lab::viewport_rect()) {
            #[cfg(windows)]
            unsafe {
                use windows::Win32::Foundation::HWND;
                use windows::Win32::UI::WindowsAndMessaging::{
                    SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
                };
                let stage = crate::ppt::own_stage_window();
                if stage != 0 {
                    let _ = SetWindowPos(
                        HWND(stage as *mut _),
                        HWND(hwnd.0 as *mut _),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
            let rect = presentator_visual_lab::Rect {
                x: rect.0,
                y: rect.1,
                width: rect.2,
                height: rect.3,
            };
            let _ = presentator_visual_lab::window::place_window(hwnd.0 as isize, rect, true);
            presentator_visual_lab::report_window("pse", hwnd.0 as isize);
        }
    } else if active {
        window
            .unminimize()
            .and_then(|_| window.show())
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        let monitor = crate::bootstrap::load_main_config().monitor;
        if let Some(target) = crate::platform::windows::display::target(&monitor) {
            let rect = target.rect;
            window
                .set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(rect.0, rect.1)))
                .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
            window
                .set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
                    (rect.2 - rect.0).max(1) as u32,
                    (rect.3 - rect.1).max(1) as u32,
                )))
                .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        }
        window
            .set_decorations(false)
            .and_then(|_| window.set_always_on_top(true))
            .and_then(|_| window.set_fullscreen(true))
            .and_then(|_| window.set_focus())
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
    } else if presentator_visual_lab::is_active() {
        window
            .set_always_on_top(false)
            .and_then(|_| window.hide())
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        presentator_visual_lab::report_window("pse", 0);
    } else if protected {
        window
            .set_always_on_top(false)
            .and_then(|_| window.hide())
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
    } else {
        window
            .set_fullscreen(false)
            .and_then(|_| window.set_always_on_top(false))
            .and_then(|_| window.set_decorations(true))
            .and_then(|_| {
                window.set_size(tauri::Size::Logical(tauri::LogicalSize {
                    width: 720.0,
                    height: 650.0,
                }))
            })
            .and_then(|_| window.unminimize())
            .and_then(|_| window.show())
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
    }
    Ok(())
}

fn join_error(error: impl std::fmt::Display) -> ApiError {
    ApiError::new(
        ApiErrorCode::InternalError,
        format!("Agent IPC worker завершился: {error}"),
    )
}

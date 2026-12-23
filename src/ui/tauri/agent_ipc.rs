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
pub fn agent_pse_detach(
    state: ManagedAgent<'_>,
    window: tauri::WebviewWindow,
    request: presentator_api::OoxmlPlayerRequest,
    cleanup: Option<presentator_api::OoxmlPlayerCleanup>,
) -> ApiResult<()> {
    let pse = state.agent()?.runtime.pse();
    if matches!(cleanup, Some(presentator_api::OoxmlPlayerCleanup::Released)) {
        pse.validate_player_request(&request)?;
        update_pse_stage(&state, &window, false)?;
    }
    pse.detach_with_cleanup(request, cleanup)
}

#[tauri::command(rename_all = "camelCase")]
pub fn agent_pse_observe(
    state: ManagedAgent<'_>,
    window: tauri::WebviewWindow,
    observation: presentator_api::OoxmlPlayerObservation,
) -> ApiResult<()> {
    let pse = state.agent()?.runtime.pse();
    if observation.phase == presentator_api::OoxmlPlayerPhase::Closed {
        pse.validate_player_observation(&observation)?;
        update_pse_stage(&state, &window, false)?;
    }
    if matches!(
        observation.phase,
        presentator_api::OoxmlPlayerPhase::Ready | presentator_api::OoxmlPlayerPhase::Playing
    ) {
        pse.validate_presentation(&observation)?;
        if let Err(error) = update_pse_stage(&state, &window, true) {
            let mut failed = observation;
            failed.phase = presentator_api::OoxmlPlayerPhase::Failed;
            failed.error = Some(format!("PSE surface не видим: {error}"));
            presentator_diagnostics::jlog!(
                "[TauriAgent] PSE_SURFACE_FAILED show={} generation={} reason={error}",
                failed.group_id,
                failed.engine_generation
            );
            return pse.observe(failed);
        }
    }
    presentator_diagnostics::jlog!("[TauriAgent] PSE_OBSERVE phase={:?} effect={:?}", observation.phase, observation.effect_id);
    pse.observe(observation)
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
    update_pse_stage(&state, &window, active)
}

fn pse_surface_visible(window: &presentator_visual_lab::WindowManifest) -> bool {
    window.kind == "pse"
        && window.hwnd != 0
        && window.owner_pid == std::process::id()
        && window.class == "Tauri Window"
        && window.visible
        && !window.minimized
        && window.rect.size().is_some()
}

fn update_pse_stage(
    state: &Arc<ShellState>,
    window: &tauri::WebviewWindow,
    active: bool,
) -> ApiResult<()> {
    let protected = state.agent()?.runtime.stage_active();
    presentator_diagnostics::jlog!("[TauriAgent] PSE_STAGE active={active} protected={protected}");
    let hwnd = window
        .hwnd()
        .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?
        .0 as isize;
    if let (true, Some(expected)) = (active, presentator_visual_lab::viewport_rect()) {
        let expected = presentator_visual_lab::Rect {
            x: expected.0,
            y: expected.1,
            width: expected.2,
            height: expected.3,
        };
        if presentator_visual_lab::window::inspect_window("pse", hwnd)
            .is_some_and(|actual| pse_surface_visible(&actual) && actual.rect == expected)
        {
            presentator_visual_lab::report_window("pse", hwnd);
            return Ok(());
        }
    }
    if active && presentator_visual_lab::is_active() {
        super::geometry::apply_visual_lab_window(window, "agent");
        #[cfg(windows)]
        unsafe {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_RESTORE};
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_RESTORE);
        }
        window
            .unminimize()
            .and_then(|_| window.show())
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        if let Some(rect) = presentator_visual_lab::viewport_rect() {
            #[cfg(windows)]
            unsafe {
                use windows::Win32::Foundation::HWND;
                use windows::Win32::UI::WindowsAndMessaging::{
                    SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
                };
                let stage = crate::ppt::own_stage_window();
                if stage != 0 {
                    SetWindowPos(
                        HWND(stage as *mut _),
                        HWND(hwnd as *mut _),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )
                    .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
                }
                SetWindowPos(
                    HWND(hwnd as *mut _),
                    HWND_TOP,
                    rect.0,
                    rect.1,
                    rect.2,
                    rect.3,
                    SWP_NOACTIVATE,
                )
                .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
            }
        }
    } else if active {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_RESTORE};
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_RESTORE);
        }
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
    if active {
        #[cfg(windows)]
        unsafe {
            windows::Win32::Graphics::Dwm::DwmFlush()
                .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        }
        let actual = presentator_visual_lab::window::inspect_window("pse", hwnd);
        if !actual.as_ref().is_some_and(pse_surface_visible) {
            return Err(ApiError::new(
                ApiErrorCode::NotReady,
                format!("фактическое состояние HWND={hwnd:#x}: {actual:?}"),
            ));
        }
        if let (Some(actual), Some(expected)) = (actual.as_ref(), presentator_visual_lab::viewport_rect()) {
            let expected = presentator_visual_lab::Rect::new(expected.0, expected.1, expected.2, expected.3)
                .map_err(|error| ApiError::new(ApiErrorCode::InvalidRequest, error))?;
            if actual.rect != expected {
                return Err(ApiError::new(
                    ApiErrorCode::NotReady,
                    format!("PSE surface rect={:?}, ожидается {expected:?}", actual.rect),
                ));
            }
        }
        presentator_visual_lab::report_window("pse", hwnd);
        presentator_diagnostics::jlog!(
            "[TauriAgent] PSE_SURFACE_READY hwnd={hwnd:#x} pid={} rect={:?}",
            std::process::id(),
            actual.as_ref().map(|window| window.rect)
        );
    }
    Ok(())
}

fn join_error(error: impl std::fmt::Display) -> ApiError {
    ApiError::new(
        ApiErrorCode::InternalError,
        format!("Agent IPC worker завершился: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::pse_surface_visible;
    use presentator_visual_lab::{Rect, WindowManifest};

    fn surface() -> WindowManifest {
        WindowManifest {
            kind: "pse".into(),
            hwnd: 42,
            owner_pid: std::process::id(),
            class: "Tauri Window".into(),
            visible: true,
            rect: Rect::new(960, 60, 960, 478).unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn pse_surface_requires_visible_owned_window() {
        assert!(pse_surface_visible(&surface()));
        for (field, value) in [("visible", false), ("minimized", true)] {
            let mut window = surface();
            match field {
                "visible" => window.visible = value,
                "minimized" => window.minimized = value,
                _ => unreachable!(),
            }
            assert!(!pse_surface_visible(&window), "{field}={value}");
        }
        let mut wrong_owner = surface();
        wrong_owner.owner_pid += 1;
        assert!(!pse_surface_visible(&wrong_owner));
        let mut wrong_class = surface();
        wrong_class.class = "PresentatorAgentNativeStage".into();
        assert!(!pse_surface_visible(&wrong_class));
        let mut empty = surface();
        empty.rect = Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
        assert!(!pse_surface_visible(&empty));
    }
}

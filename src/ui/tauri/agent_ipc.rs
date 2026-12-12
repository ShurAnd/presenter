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

fn join_error(error: impl std::fmt::Display) -> ApiError {
    ApiError::new(
        ApiErrorCode::InternalError,
        format!("Agent IPC worker завершился: {error}"),
    )
}

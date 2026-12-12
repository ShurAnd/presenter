use std::sync::Arc;

use presentator_api::{ApiError, ApiErrorCode, ApiResult};
use serde::{Deserialize, Serialize};
use tauri::State;

use super::lifecycle::ShellState;

pub const ROLE_SWITCH_API_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleSwitchTarget {
    Controller,
    Agent,
}

impl RoleSwitchTarget {
    pub fn mode(self) -> presentator_core::AppMode {
        match self {
            Self::Controller => presentator_core::AppMode::Controller,
            Self::Agent => presentator_core::AppMode::Agent,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleSwitchRequest {
    pub api_version: u32,
    pub frontend_session_id: String,
    pub runtime_instance_id: String,
    pub target_role: RoleSwitchTarget,
}

#[derive(Clone, Debug, Serialize)]
pub struct RoleSwitchStatusDto {
    pub api_version: u32,
    pub operation_id: String,
    pub phase: String,
    pub current_role: String,
    pub target_role: Option<String>,
    pub runtime_instance_id: Option<String>,
    pub previous_runtime_instance_id: Option<String>,
    pub frontend_session_id: String,
    pub error: Option<String>,
    pub unconfirmed: Vec<String>,
    pub cancellable: bool,
}

#[tauri::command]
pub fn role_switch_state(state: State<'_, Arc<ShellState>>) -> RoleSwitchStatusDto {
    state.role_switch_status()
}

#[tauri::command(rename_all = "camelCase")]
pub async fn request_role_switch(
    state: State<'_, Arc<ShellState>>,
    app: tauri::AppHandle,
    request: RoleSwitchRequest,
) -> Result<RoleSwitchStatusDto, ApiError> {
    let shell = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || shell.switch_role(app, request))
        .await
        .map_err(|error| {
            ApiError::new(
                ApiErrorCode::InternalError,
                format!("role switch worker завершился: {error}"),
            )
        })?
}

#[tauri::command]
pub fn role_switch_exit(state: State<'_, Arc<ShellState>>, app: tauri::AppHandle) {
    state.begin_exit_with_code(app, 0);
}

#[tauri::command(rename_all = "camelCase")]
pub fn cancel_role_switch(
    state: State<'_, Arc<ShellState>>,
    api_version: u32,
    frontend_session_id: String,
) -> ApiResult<bool> {
    if api_version != ROLE_SWITCH_API_VERSION {
        return Err(ApiError::new(
            ApiErrorCode::InvalidVersion,
            "Role Switch API version не совпадает",
        ));
    }
    state.cancel_role_switch(&frontend_session_id)
}

//! Versioned IPC allowlist. Frontend never receives AppCommand, observations,
//! trusted effect results, raw recovery or AgentRegistry mutation.

use std::sync::Arc;

use presentator_api::commands::UserWorkflowAdapter;
use presentator_api::{
    ApiError, ApiErrorCode, ApiResult, ApiVersioned, ApplicationSnapshotDto, CancelCommandRequest,
    CancellationReceipt, CommandReceipt, CommandRequest, CommandResultRequest, LifecycleStatusDto,
    OoxmlPlayerAttachRequest, OoxmlPlayerInteractionRequest, OoxmlPlayerObservation,
    OoxmlPlayerMediaRequest, OoxmlPlayerRequest, OoxmlPlayerSession, OoxmlPlayerOperation,
    OoxmlPlayerTriggerRequest, OoxmlProbeRegionsRequest,
    OoxmlResourceRequest, PreviewResourceRequest, SecretCommandRequest,
    ThumbnailResourceRequest,
};
use tauri::State;

use super::composition::{FrontendReadyReport, VideoSurfaceRequest};
use super::events::SubscriptionStart;
use super::lifecycle::ShellState;
use super::resources;

type ManagedState<'a> = State<'a, Arc<ShellState>>;

#[tauri::command]
pub fn api_version() -> u32 {
    presentator_api::APPLICATION_API_VERSION
}

/// Диагностическая отметка, что production JS bundle реально выполняется в
/// WebView2. Не является подтверждением React mount; для него есть
/// `frontend_ready`.
#[tauri::command]
pub fn frontend_boot() -> u32 {
    presentator_diagnostics::jlog!("[TauriFrontend] BOOT script executed");
    presentator_api::APPLICATION_API_VERSION
}

/// React подтверждает фактический mount и первый успешный snapshot.
#[tauri::command(rename_all = "camelCase")]
pub fn frontend_ready(
    state: ManagedState<'_>,
    report: FrontendReadyReport,
) -> Result<(), ApiError> {
    state.mark_controller_ready(report)
}

#[tauri::command]
pub fn lifecycle_status(state: ManagedState<'_>) -> ApiResult<LifecycleStatusDto> {
    Ok(state.controller()?.api.lifecycle_status())
}

#[tauri::command]
pub fn initial_snapshot(state: ManagedState<'_>) -> ApiResult<ApplicationSnapshotDto> {
    Ok(state.controller()?.api.snapshot())
}

#[tauri::command]
pub fn snapshot(state: ManagedState<'_>) -> ApiResult<ApplicationSnapshotDto> {
    Ok(state.controller()?.api.snapshot())
}

#[tauri::command(rename_all = "camelCase")]
pub fn snapshot_and_subscribe(
    state: ManagedState<'_>,
    capacity: usize,
) -> ApiResult<SubscriptionStart> {
    let state = state.controller()?;
    state.events.subscribe(&state.api, capacity)
}

#[tauri::command(rename_all = "camelCase")]
pub fn poll_events(
    state: ManagedState<'_>,
    subscription_id: String,
    limit: usize,
) -> ApiResult<presentator_api::EventBatch> {
    state.controller()?.events.poll(&subscription_id, limit)
}

#[tauri::command(rename_all = "camelCase")]
pub fn unsubscribe_events(state: ManagedState<'_>, subscription_id: String) -> ApiResult<bool> {
    Ok(state.controller()?.events.unsubscribe(&subscription_id))
}

#[tauri::command(rename_all = "camelCase")]
pub async fn submit_command(
    state: ManagedState<'_>,
    request: CommandRequest,
) -> Result<CommandReceipt, ApiError> {
    let api = state.controller()?.api.clone();
    tauri::async_runtime::spawn_blocking(move || api.submit(request))
        .await
        .map_err(join_error)?
}

#[tauri::command(rename_all = "camelCase")]
pub async fn submit_secret_command(
    state: ManagedState<'_>,
    request: SecretCommandRequest,
) -> Result<CommandReceipt, ApiError> {
    let api = state.controller()?.api.clone();
    tauri::async_runtime::spawn_blocking(move || api.submit_secret(request))
        .await
        .map_err(join_error)?
}

#[tauri::command(rename_all = "camelCase")]
pub fn command_result(
    state: ManagedState<'_>,
    request: CommandResultRequest,
) -> ApiResult<CommandReceipt> {
    state.controller()?.api.command_result(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn cancel_command(
    state: ManagedState<'_>,
    request: CancelCommandRequest,
) -> ApiResult<CancellationReceipt> {
    state.controller()?.api.cancel(request)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn preview_resource_bytes(
    state: ManagedState<'_>,
    request: PreviewResourceRequest,
) -> Result<tauri::ipc::Response, ApiError> {
    let api = state.controller()?.api.clone();
    tauri::async_runtime::spawn_blocking(move || resources::preview_bytes(&api, request))
        .await
        .map_err(join_error)?
}

#[tauri::command(rename_all = "camelCase")]
pub fn preview_resource_presented(
    state: ManagedState<'_>,
    request: PreviewResourceRequest,
) -> ApiResult<()> {
    state.controller()?.api.present_preview_resource(request)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn thumbnail_resource_bytes(
    state: ManagedState<'_>,
    request: ThumbnailResourceRequest,
) -> Result<tauri::ipc::Response, ApiError> {
    let api = state.controller()?.api.clone();
    tauri::async_runtime::spawn_blocking(move || resources::thumbnail_bytes(&api, request))
        .await
        .map_err(join_error)?
}

#[tauri::command(rename_all = "camelCase")]
pub fn update_video_surface(
    state: ManagedState<'_>,
    request: VideoSurfaceRequest,
) -> ApiResult<()> {
    state.controller()?.update_video_surface(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn ooxml_player_attach(
    state: ManagedState<'_>,
    request: OoxmlPlayerAttachRequest,
) -> ApiResult<OoxmlPlayerSession> {
    state.controller()?.ooxml.attach(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn ooxml_player_pending(
    state: ManagedState<'_>,
    request: OoxmlPlayerRequest,
) -> ApiResult<Vec<OoxmlPlayerOperation>> {
    state.controller()?.ooxml.pending(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn ooxml_player_detach(
    state: ManagedState<'_>,
    request: OoxmlPlayerRequest,
    cleanup: Option<presentator_api::OoxmlPlayerCleanup>,
) -> ApiResult<()> {
    state.controller()?.ooxml.detach(request, cleanup)
}

#[tauri::command(rename_all = "camelCase")]
pub fn ooxml_player_activate(
    state: ManagedState<'_>,
    request: OoxmlPlayerInteractionRequest,
) -> ApiResult<presentator_api::OoxmlInteractionResult> {
    let result = state.controller()?.ooxml.activate(request);
    if std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some() {
        println!("EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_HOST result={result:?}");
    }
    result
}

#[tauri::command(rename_all = "camelCase")]
pub fn ooxml_player_activate_trigger(
    state: ManagedState<'_>,
    request: OoxmlPlayerTriggerRequest,
) -> ApiResult<presentator_api::OoxmlInteractionResult> {
    state.controller()?.ooxml.activate_trigger(request)
}

#[tauri::command(rename_all = "camelCase")]
pub fn ooxml_player_media_control(
    state: ManagedState<'_>,
    request: OoxmlPlayerMediaRequest,
) -> ApiResult<presentator_api::OoxmlInteractionResult> {
    state.controller()?.ooxml.activate_media(request)
}

#[tauri::command]
pub fn ooxml_probe_lifecycle(event: String, generation: String) {
    if std::env::var_os("PRESENTATOR_PROBE_INTEGRATED").is_none() {
        return;
    }
    if event.len() > 80 || generation.len() > 40 || !event.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')) || !generation.bytes().all(|byte| byte.is_ascii_digit()) {
        return;
    }
    presentator_diagnostics::jlog!("OOXML_UI_LIFECYCLE event={event} generation={generation}");
}

#[tauri::command(rename_all = "camelCase")]
pub fn ooxml_probe_regions(
    webview: tauri::WebviewWindow,
    state: ManagedState<'_>,
    request: OoxmlProbeRegionsRequest,
) -> ApiResult<()> {
    if std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_none()
        && std::env::var_os("PRESENTATOR_PROBE_TRIGGER").is_none()
        && std::env::var_os("PRESENTATOR_PROBE_MEDIA").is_none()
        && std::env::var_os("PRESENTATOR_PROBE_INTEGRATED").is_none()
    {
        return Err(ApiError::unsupported("OOXML probe regions доступны только в interactive Lab"));
    }
    if request.regions.len() > 256
        || request.regions.iter().any(|region| {
            !region.x.is_finite()
                || !region.y.is_finite()
                || region.text.len() > 200
                || region.action.len() > 512
                || region.target.len() > 2048
        })
    {
        return Err(ApiError::invalid("некорректные OOXML probe regions"));
    }
    println!(
        "EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_TARGETS count={}",
        request.regions.len()
    );
    presentator_diagnostics::jlog!(
        "EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_TARGETS count={}",
        request.regions.len()
    );
    state.controller()?.ooxml.validate_player_request(&OoxmlPlayerRequest {
        api_version: request.api_version,
        runtime_instance_id: request.runtime_instance_id.clone(),
        player_instance: request.player_instance.clone(),
    })?;
    state.controller()?.ooxml.record_probe_regions(&request);
    let scale = webview.scale_factor().map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
    let outer_position = webview.outer_position().map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
    let outer = webview.outer_size().map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
    let inner = webview.inner_size().map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
    let border_x = outer.width.saturating_sub(inner.width) / 2;
    let top = outer
        .height
        .saturating_sub(inner.height)
        .saturating_sub(border_x);
    let zoom = presentator_visual_lab::viewport()
        .map(|viewport| presentator_visual_lab::geometry::operator_zoom(&viewport))
        .unwrap_or(1.0);
    for mut region in request.regions {
        region.x = outer_position.x as f64
            + border_x as f64
            + (region.x * scale * zoom).round();
        region.y = outer_position.y as f64 + top as f64 + (region.y * scale * zoom).round();
        let json = serde_json::to_string(&region).map_err(|error| ApiError::new(ApiErrorCode::InternalError, error.to_string()))?;
        println!("EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_TARGET {json}");
        presentator_diagnostics::jlog!("EMBEDDED_PLAYER_PROBE OOXML_HYPERLINK_TARGET {json}");
    }
    Ok(())
}

#[tauri::command(rename_all = "camelCase")]
pub fn ooxml_player_observe(
    state: ManagedState<'_>,
    observation: OoxmlPlayerObservation,
) -> ApiResult<()> {
    state.controller()?.ooxml.observe(observation)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn ooxml_resource_bytes(
    state: ManagedState<'_>,
    request: OoxmlResourceRequest,
) -> Result<tauri::ipc::Response, ApiError> {
    let controller = state.controller()?;
    controller.ooxml.validate_resource(&request)?;
    let api = controller.api.clone();
    tauri::async_runtime::spawn_blocking(move || resources::ooxml_bytes(&api, request))
        .await
        .map_err(join_error)?
}

#[tauri::command(rename_all = "camelCase")]
pub fn fleet_setup_snapshot(
    state: ManagedState<'_>,
    request: ApiVersioned<()>,
) -> ApiResult<presentator_api::FleetSetupSnapshot> {
    let controller = state.controller()?;
    request.validate(controller.api.runtime_instance_id().to_u64())?;
    controller.workflow.fleet_setup_snapshot()
}

#[tauri::command(rename_all = "camelCase")]
pub async fn fleet_setup_execute(
    state: ManagedState<'_>,
    request: ApiVersioned<presentator_api::FleetSetupCommand>,
) -> Result<presentator_api::FleetSetupOutcome, ApiError> {
    let controller = state.controller()?;
    request.validate(controller.api.runtime_instance_id().to_u64())?;
    let workflow = controller.workflow.clone();
    let command = request.payload;
    tauri::async_runtime::spawn_blocking(move || workflow.fleet_setup_execute(command))
        .await
        .map_err(join_error)?
}

#[tauri::command]
pub async fn pick_material_files(kind: Option<String>) -> Result<Vec<String>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        let dialog = rfd::FileDialog::new();
        let picker = match kind.as_deref() {
            Some("audio") => dialog.add_filter("Аудио", presentator_core::material::MaterialKind::Audio.extensions()),
            Some("event") => return dialog.add_filter("Мероприятие", &["json"])
                .pick_file().into_iter().map(|p| p.to_string_lossy().into_owned()).collect(),
            _ => dialog.add_filter(
                "Материалы Presentator",
                &[
                    "pptx", "ppsx", "ppt", "pps", "pdf", "png", "jpg", "jpeg", "bmp", "gif",
                    "webp", "mp4", "m4v", "mov", "wmv", "avi", "mkv", "mpg", "mpeg", "ts",
                    "m2ts", "webm", "3gp",
                ],
            ),
        };
        picker.pick_files()
            .map(|paths| {
                paths
                    .into_iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    })
    .await
    .map_err(join_error)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn pick_save_path(default_name: String) -> Result<Option<String>, ApiError> {
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_file_name(&default_name)
            .save_file()
            .map(|path| path.to_string_lossy().into_owned())
    })
    .await
    .map_err(join_error)
}

#[tauri::command]
pub fn request_shutdown(
    state: ManagedState<'_>,
    app: tauri::AppHandle,
) -> ApiResult<LifecycleStatusDto> {
    let controller = state.controller()?;
    let status = controller.api.request_shutdown();
    state.begin_exit(app);
    Ok(status)
}

fn join_error(error: impl std::fmt::Display) -> ApiError {
    ApiError::new(
        ApiErrorCode::InternalError,
        format!("IPC worker завершился: {error}"),
    )
}

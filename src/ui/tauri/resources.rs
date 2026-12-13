//! Preview/thumbnail bytes are returned as a raw Tauri IPC response, not as
//! base64 inside JSON. Identity is validated by `presentator-api` before the
//! trusted adapter reads the local cache file.

use presentator_api::{
    ApiResult, OoxmlResourceRequest, PreviewResourceRequest, ThumbnailResourceRequest,
};

pub fn preview_bytes(
    api: &presentator_api::ApplicationApi,
    request: PreviewResourceRequest,
) -> ApiResult<tauri::ipc::Response> {
    let resource = api.preview_resource(request)?;
    Ok(tauri::ipc::Response::new(resource.bytes))
}

pub fn thumbnail_bytes(
    api: &presentator_api::ApplicationApi,
    request: ThumbnailResourceRequest,
) -> ApiResult<tauri::ipc::Response> {
    let resource = api.thumbnail_resource(request)?;
    Ok(tauri::ipc::Response::new(resource.bytes))
}

pub fn ooxml_bytes(
    api: &presentator_api::ApplicationApi,
    request: OoxmlResourceRequest,
) -> ApiResult<tauri::ipc::Response> {
    let resource = api.ooxml_resource(request)?;
    Ok(tauri::ipc::Response::new(resource.bytes))
}

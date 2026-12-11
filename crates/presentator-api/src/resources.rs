use presentator_application::snapshot::ApplicationSnapshot;
use serde::{Deserialize, Serialize};

use crate::commands::material_kind_name;
use crate::error::{ApiError, ApiErrorCode, ApiResult};
use crate::identity::{
    EngineGeneration, GenerationId, MaterialId, RuntimeInstanceId,
};
use crate::submission::ApplicationApi;

pub const MAX_PREVIEW_RESOURCE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFormatDto {
    Unknown,
    Png,
    Jpeg,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewResourceRef {
    pub resource_id: String,
    pub runtime_instance_id: RuntimeInstanceId,
    pub preview_generation: GenerationId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_id: Option<MaterialId>,
    pub material_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_generation: Option<EngineGeneration>,
}

impl PreviewResourceRef {
    pub(crate) fn from_snapshot(snapshot: &ApplicationSnapshot) -> Option<Self> {
        let preview = &snapshot.preview;
        if !preview.ready || preview.sha256.is_empty() {
            return None;
        }
        let material_id = preview.material_id.map(MaterialId::from_u64);
        let engine_generation = (snapshot.show.playback.engine_generation.0 != 0)
            .then(|| EngineGeneration::from_u64(snapshot.show.playback.engine_generation.0));
        let kind = preview.kind.map(material_kind_name).map(str::to_string);
        let reference = Self {
            resource_id: String::new(),
            runtime_instance_id: RuntimeInstanceId::from_u64(snapshot.instance_id),
            preview_generation: GenerationId::from_u64(preview.generation),
            material_id,
            material_sha256: preview.sha256.to_ascii_lowercase(),
            page: preview.target_slide,
            kind,
            engine_generation,
        };
        Some(Self {
            resource_id: reference.compute_id(),
            ..reference
        })
    }

    fn compute_id(&self) -> String {
        format!(
            "prv1:{}:{}:{}:{}:{}:{}",
            self.runtime_instance_id,
            self.preview_generation,
            self.material_id
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| "sha".into()),
            self.material_sha256,
            self.page.map_or(0, |page| page),
            self.engine_generation
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| "0".into()),
        )
    }

    pub fn validate(&self) -> ApiResult<()> {
        if self.resource_id != self.compute_id()
            || self.material_sha256.len() != 64
            || !self
                .material_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "некорректная preview resource identity",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewResourceRequest {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub resource: PreviewResourceRef,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewResourceMetadata {
    pub resource: PreviewResourceRef,
    pub width: u32,
    pub height: u32,
    pub format: ImageFormatDto,
}

#[derive(Clone)]
pub struct PreviewResource {
    pub metadata: PreviewResourceMetadata,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for PreviewResource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreviewResource")
            .field("metadata", &self.metadata)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl ApplicationApi {
    pub fn preview_resource(
        &self,
        request: PreviewResourceRequest,
    ) -> ApiResult<PreviewResource> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        request.resource.validate()?;
        let current = PreviewResourceRef::from_snapshot(&self.handle.snapshot()).ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::ResourceNotFound,
                "активный preview resource отсутствует",
            )
        })?;
        if current != request.resource {
            return Err(ApiError::stale(
                "preview сменил material/page/generation; запросите актуальный snapshot",
            ));
        }
        let resource = self.adapter.preview_resource(&request.resource)?;
        if resource.metadata.resource != request.resource {
            return Err(ApiError::new(
                ApiErrorCode::StaleIdentity,
                "resource adapter вернул изображение с другой identity",
            ));
        }
        let metadata = &resource.metadata;
        if metadata.width == 0
            || metadata.height == 0
            || metadata.format == ImageFormatDto::Unknown
            || resource.bytes.is_empty()
            || resource.bytes.len() > MAX_PREVIEW_RESOURCE_BYTES
        {
            return Err(ApiError::new(
                ApiErrorCode::InternalError,
                "resource adapter вернул некорректные метаданные или размер изображения",
            ));
        }
        let valid_payload = match metadata.format {
            ImageFormatDto::Png => resource.bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            ImageFormatDto::Jpeg => resource.bytes.starts_with(&[0xff, 0xd8, 0xff]),
            ImageFormatDto::Unknown => false,
        };
        if !valid_payload {
            return Err(ApiError::new(
                ApiErrorCode::InternalError,
                "содержимое resource не соответствует заявленному формату",
            ));
        }
        Ok(resource)
    }
}


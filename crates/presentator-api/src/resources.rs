use presentator_application::commands::AppCommand;
use presentator_application::snapshot::ApplicationSnapshot;
use serde::{Deserialize, Serialize};
use sha2::Digest;

use crate::commands::material_kind_name;
use crate::error::{ApiError, ApiErrorCode, ApiResult};
use crate::identity::{
    EngineGeneration, GenerationId, MaterialId, RuntimeInstanceId,
};
use crate::submission::ApplicationApi;

pub const MAX_PREVIEW_RESOURCE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_OOXML_RESOURCE_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OoxmlResourceRef {
    pub resource_id: String,
    pub runtime_instance_id: RuntimeInstanceId,
    pub material_id: MaterialId,
    pub material_sha256: String,
    pub engine_generation: EngineGeneration,
    pub group_id: crate::identity::GroupId,
}

impl OoxmlResourceRef {
    pub fn new(
        runtime_instance_id: RuntimeInstanceId,
        material_id: MaterialId,
        material_sha256: String,
        engine_generation: EngineGeneration,
        group_id: crate::identity::GroupId,
    ) -> Self {
        let mut reference = Self {
            resource_id: String::new(),
            runtime_instance_id,
            material_id,
            material_sha256: material_sha256.to_ascii_lowercase(),
            engine_generation,
            group_id,
        };
        reference.resource_id = reference.compute_id();
        reference
    }

    fn compute_id(&self) -> String {
        format!(
            "ooxml1:{}:{}:{}:{}:{}",
            self.runtime_instance_id,
            self.material_id,
            self.material_sha256,
            self.engine_generation,
            self.group_id,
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
            return Err(ApiError::invalid("некорректная OOXML resource identity"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlResourceRequest {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub player_instance: String,
    pub resource: OoxmlResourceRef,
}

#[derive(Clone)]
pub struct OoxmlResource {
    pub reference: OoxmlResourceRef,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for OoxmlResource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OoxmlResource")
            .field("reference", &self.reference)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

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

/// Thumbnail не обязан быть активным preview: identity строится по
/// material_id/SHA-256/page и проверяется по полному snapshot материалов.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThumbnailResourceRequest {
    /// Request the full PDF page for browsing without changing playback.
    #[serde(default)]
    pub full_pdf: bool,
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub material_id: MaterialId,
    pub material_sha256: String,
    pub page: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThumbnailResourceMetadata {
    pub material_id: MaterialId,
    pub material_sha256: String,
    pub page: u32,
    pub width: u32,
    pub height: u32,
    pub format: ImageFormatDto,
    pub resource_id: String,
}

#[derive(Clone)]
pub struct ThumbnailResource {
    pub metadata: ThumbnailResourceMetadata,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for ThumbnailResource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ThumbnailResource")
            .field("metadata", &self.metadata)
            .field("bytes", &self.bytes.len())
            .finish()
    }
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
    pub fn ooxml_resource(&self, request: OoxmlResourceRequest) -> ApiResult<OoxmlResource> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        request.resource.validate()?;
        if request.player_instance.is_empty() || request.player_instance.len() > 128 {
            return Err(ApiError::invalid("некорректная OOXML player identity"));
        }
        let snapshot = self.handle.snapshot();
        let playback = &snapshot.show.playback_lifecycle;
        if playback.kind != Some(presentator_core::material::MaterialKind::PowerPoint)
            || playback.material_id != Some(request.resource.material_id.to_u64())
            || playback.group_id != request.resource.group_id.to_u64()
            || playback.generation.0 != request.resource.engine_generation.to_u64()
            || !playback
                .material_sha256
                .eq_ignore_ascii_case(&request.resource.material_sha256)
        {
            return Err(ApiError::stale(
                "OOXML resource относится к другому material/group/generation",
            ));
        }
        let resource = self.adapter.ooxml_resource(&request.resource)?;
        if resource.reference != request.resource
            || resource.bytes.is_empty()
            || resource.bytes.len() > MAX_OOXML_RESOURCE_BYTES
            || !resource.bytes.starts_with(b"PK\x03\x04")
        {
            return Err(ApiError::new(
                ApiErrorCode::InternalError,
                "OOXML adapter вернул неверную identity, размер или ZIP signature",
            ));
        }
        let actual = format!("{:x}", sha2::Sha256::digest(&resource.bytes));
        if !actual.eq_ignore_ascii_case(&request.resource.material_sha256) {
            return Err(ApiError::new(
                ApiErrorCode::StaleIdentity,
                "SHA-256 прочитанного PPTX не совпадает с зарегистрированным материалом",
            ));
        }
        Ok(resource)
    }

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

    /// Ограниченное подтверждение WebView onLoad. Это не EffectResult и не
    /// подтверждение Open: resource identity должна совпасть с актуальным
    /// PreviewService target, а наблюдение не меняет playback authority.
    pub fn present_preview_resource(&self, request: PreviewResourceRequest) -> ApiResult<()> {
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
                "подтверждение относится к прежнему preview resource",
            ));
        }
        self.handle
            .try_submit(AppCommand::Preview(
                presentator_application::preview::PreviewCommand::ObservePresented {
                    generation: request.resource.preview_generation.to_u64(),
                    sha256: request.resource.material_sha256.clone(),
                    slide: request.resource.page,
                },
            ))
            .map_err(|error| ApiError::new(ApiErrorCode::Busy, error.message))?;
        Ok(())
    }

    pub fn thumbnail_resource(
        &self,
        request: ThumbnailResourceRequest,
    ) -> ApiResult<ThumbnailResource> {
        self.validate(request.api_version, &request.runtime_instance_id)?;
        if request.material_sha256.len() != 64
            || !request
                .material_sha256
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || request.page == 0
        {
            return Err(ApiError::invalid(
                "некорректная identity миниатюры материала",
            ));
        }
        let snapshot = self.handle.snapshot();
        let material = snapshot
            .materials
            .get(request.material_id.to_u64())
            .ok_or_else(|| {
                ApiError::new(ApiErrorCode::ResourceNotFound, "материал не найден")
            })?;
        let material_sha = material.sha256.clone().ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::ResourceNotFound,
                "SHA-256 материала ещё не подтверждён",
            )
        })?;
        if !material_sha.eq_ignore_ascii_case(&request.material_sha256) {
            return Err(ApiError::stale(
                "материал сменил SHA-256; запросите актуальный snapshot",
            ));
        }
        let pages = u32::try_from(material.pages).unwrap_or(u32::MAX);
        use presentator_core::material::MaterialKind;
        if request.full_pdf && material.kind != MaterialKind::Pdf {
            return Err(ApiError::invalid("полный размер доступен только для PDF"));
        }
        let pages = if material.kind == MaterialKind::Video { 1 } else { pages };
        if request.page > pages {
            return Err(ApiError::new(
                ApiErrorCode::ResourceNotFound,
                "страница вне диапазона материала",
            ));
        }
        let resource_id = format!(
            "{}:{}:{}:{}:{}",
            if request.full_pdf { "pdf1" } else { "thb1" },
            self.runtime_instance_id(),
            request.material_id,
            material_sha.to_ascii_lowercase(),
            request.page
        );
        let resource = self.adapter.thumbnail_resource(&request)?;
        if resource.metadata.material_id != request.material_id
            || !resource
                .metadata
                .material_sha256
                .eq_ignore_ascii_case(&material_sha)
            || resource.metadata.page != request.page
            || resource.metadata.resource_id != resource_id
        {
            return Err(ApiError::new(
                ApiErrorCode::StaleIdentity,
                "thumbnail adapter вернул изображение с другой identity",
            ));
        }
        if resource.metadata.width == 0
            || resource.metadata.height == 0
            || resource.metadata.format == ImageFormatDto::Unknown
            || resource.bytes.is_empty()
            || resource.bytes.len() > MAX_PREVIEW_RESOURCE_BYTES
        {
            return Err(ApiError::new(
                ApiErrorCode::InternalError,
                "thumbnail adapter вернул некорректные метаданные или размер",
            ));
        }
        let valid_payload = match resource.metadata.format {
            ImageFormatDto::Png => resource.bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            ImageFormatDto::Jpeg => resource.bytes.starts_with(&[0xff, 0xd8, 0xff]),
            ImageFormatDto::Unknown => false,
        };
        if !valid_payload {
            return Err(ApiError::new(
                ApiErrorCode::InternalError,
                "содержимое thumbnail не соответствует заявленному формату",
            ));
        }
        Ok(resource)
    }
}


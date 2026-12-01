use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const RASTER_PROFILE_1920X1080: &str = "raster-1920x1080";
pub const RASTER_EXPORT_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RasterSlideMetadata {
    pub presentation_sha256: String,
    pub slide: u32,
    pub total_slides: u32,
    pub profile: String,
    pub export_version: u32,
    pub width: u32,
    pub height: u32,
    pub image_sha256: String,
    pub image_size: u64,
}

impl RasterSlideMetadata {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_sha(&self.presentation_sha256) || !valid_sha(&self.image_sha256) {
            return Err("Raster содержит некорректный SHA-256".into());
        }
        if self.slide == 0 || self.total_slides == 0 || self.slide > self.total_slides {
            return Err("Raster содержит некорректный номер или количество слайдов".into());
        }
        if self.profile.is_empty()
            || self.profile.len() > 64
            || !self
                .profile
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("Raster содержит некорректный профиль".into());
        }
        if self.export_version == 0 || self.width == 0 || self.height == 0 {
            return Err("Raster содержит некорректную версию или размеры".into());
        }
        if self.image_size == 0 {
            return Err("Raster содержит пустой PNG".into());
        }
        Ok(())
    }

    pub fn matches_file(&self, sha256: &str, size: u64, name: &str) -> bool {
        self.image_sha256.eq_ignore_ascii_case(sha256)
            && self.image_size == size
            && std::path::Path::new(name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RasterManifest {
    pub presentation_sha256: String,
    pub profile: String,
    pub export_version: u32,
    pub total_slides: u32,
    #[serde(default)]
    pub slides: BTreeMap<u32, RasterSlideMetadata>,
}

impl RasterManifest {
    pub fn new(metadata: &RasterSlideMetadata) -> Self {
        Self {
            presentation_sha256: metadata.presentation_sha256.to_ascii_lowercase(),
            profile: metadata.profile.clone(),
            export_version: metadata.export_version,
            total_slides: metadata.total_slides,
            slides: BTreeMap::new(),
        }
    }

    pub fn key(&self) -> String {
        manifest_key(
            &self.presentation_sha256,
            &self.profile,
            self.export_version,
        )
    }

    pub fn insert(&mut self, metadata: RasterSlideMetadata) -> Result<(), String> {
        metadata.validate()?;
        if !self
            .presentation_sha256
            .eq_ignore_ascii_case(&metadata.presentation_sha256)
            || self.profile != metadata.profile
            || self.export_version != metadata.export_version
            || self.total_slides != metadata.total_slides
        {
            return Err("слайд не принадлежит этому RasterManifest".into());
        }
        self.slides.insert(metadata.slide, metadata);
        Ok(())
    }

    pub fn validate(&self) -> bool {
        if !valid_sha(&self.presentation_sha256)
            || self.total_slides == 0
            || self.export_version == 0
            || self.profile.is_empty()
        {
            return false;
        }
        self.slides.iter().all(|(slide, metadata)| {
            *slide == metadata.slide
                && metadata.validate().is_ok()
                && metadata
                    .presentation_sha256
                    .eq_ignore_ascii_case(&self.presentation_sha256)
                && metadata.profile == self.profile
                && metadata.export_version == self.export_version
                && metadata.total_slides == self.total_slides
        })
    }

    #[allow(dead_code)] // API проверки полной готовности для 7.IMG.3
    pub fn is_complete(&self) -> bool {
        self.slides.len() == self.total_slides as usize
            && (1..=self.total_slides).all(|slide| self.slides.contains_key(&slide))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterSlideQuery {
    pub presentation_sha256: String,
    pub slide: u32,
    pub profile: String,
    pub export_version: u32,
}

impl RasterSlideQuery {
    #[allow(dead_code)] // API 7.IMG.3
    pub fn new(
        presentation_sha256: impl Into<String>,
        slide: u32,
        profile: impl Into<String>,
        export_version: u32,
    ) -> Self {
        Self {
            presentation_sha256: presentation_sha256.into().to_ascii_lowercase(),
            slide,
            profile: profile.into(),
            export_version,
        }
    }
}

pub fn manifest_key(presentation_sha256: &str, profile: &str, export_version: u32) -> String {
    format!(
        "{}:{}:v{}",
        presentation_sha256.to_ascii_lowercase(),
        profile,
        export_version
    )
}

fn valid_sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || (b'A'..=b'F').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn metadata(slide: u32, total: u32) -> RasterSlideMetadata {
        RasterSlideMetadata {
            presentation_sha256: "a".repeat(64),
            slide,
            total_slides: total,
            profile: RASTER_PROFILE_1920X1080.into(),
            export_version: RASTER_EXPORT_VERSION,
            width: 1920,
            height: 1080,
            image_sha256: format!("{:064x}", slide),
            image_size: 100 + slide as u64,
        }
    }

    #[test]
    fn manifest_is_gradual_and_bound_to_source_profile_and_version() {
        let mut manifest = RasterManifest::new(&metadata(1, 3));
        manifest.insert(metadata(1, 3)).unwrap();
        manifest.insert(metadata(3, 3)).unwrap();
        assert!(!manifest.is_complete());
        manifest.insert(metadata(2, 3)).unwrap();
        assert!(manifest.is_complete());
        let mut other = metadata(2, 3);
        other.presentation_sha256 = "b".repeat(64);
        assert!(manifest.insert(other).is_err());
        let mut wrong_total = metadata(2, 4);
        wrong_total.slide = 2;
        assert!(manifest.insert(wrong_total).is_err());
    }

    #[test]
    fn invalid_metadata_is_not_accepted() {
        for invalid in [
            RasterSlideMetadata { slide: 0, ..metadata(1, 2) },
            RasterSlideMetadata { slide: 3, ..metadata(1, 2) },
            RasterSlideMetadata { image_size: 0, ..metadata(1, 2) },
            RasterSlideMetadata { profile: "../bad".into(), ..metadata(1, 2) },
            RasterSlideMetadata { image_sha256: "x".into(), ..metadata(1, 2) },
        ] {
            assert!(invalid.validate().is_err());
        }
    }
}

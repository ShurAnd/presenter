use serde::{Deserialize, Serialize};
use std::path::Path;

pub const POWERPOINT_EXTS: [&str; 4] = ["pptx", "ppt", "ppsx", "pps"];
pub const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "bmp", "gif", "webp"];
pub const VIDEO_EXTS: [&str; 12] = [
    "mp4", "m4v", "mov", "wmv", "avi", "mkv", "mpg", "mpeg", "ts", "m2ts", "webm", "3gp"
];
pub const AUDIO_EXTS: [&str; 12] = [
    "mp3", "wav", "flac", "ogg", "oga", "opus", "m4a", "aac", "wma", "aif", "aiff", "mka"
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    #[serde(rename = "powerpoint")]
    PowerPoint,
    Pdf,
    Image,
    Video,
    Audio
}

impl MaterialKind {
    pub const ALL: [Self; 5] = [
        Self::PowerPoint,
        Self::Pdf,
        Self::Image,
        Self::Video,
        Self::Audio
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Self::from_path(Path::new(name))
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_string_lossy().to_ascii_lowercase();
        Self::from_extension(&extension)
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        if POWERPOINT_EXTS.contains(&extension) {
            Some(Self::PowerPoint)
        } else if extension == "pdf" {
            Some(Self::Pdf)
        } else if IMAGE_EXTS.contains(&extension) {
            Some(Self::Image)
        } else if VIDEO_EXTS.contains(&extension) {
            Some(Self::Video)
        } else if AUDIO_EXTS.contains(&extension) {
            Some(Self::Audio)
        } else {
            None
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::PowerPoint => &POWERPOINT_EXTS,
            Self::Pdf => &["pdf"],
            Self::Image => &IMAGE_EXTS,
            Self::Video => &VIDEO_EXTS,
            Self::Audio => &AUDIO_EXTS
        }
    }

    pub fn initial_position(self) -> ShowPosition {
        match self {
            Self::PowerPoint | Self::Pdf => ShowPosition::Indexed(1),
            Self::Image => ShowPosition::Single,
            Self::Video | Self::Audio => ShowPosition::NotApplicable
        }
    }

    pub fn supports_navigation(self) -> bool {
        matches!(self, Self::PowerPoint | Self::Pdf)
    }

    pub fn has_remote_runtime(self) -> bool {
        matches!(self, Self::PowerPoint | Self::Pdf | Self::Image | Self::Video)
    }

    pub fn position_label(self) -> &'static str {
        match self {
            Self::Pdf => "страница",
            Self::Image => "изображение",
            _ => "слайд",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PowerPoint => "PowerPoint",
            Self::Pdf => "PDF",
            Self::Image => "изображение",
            Self::Video => "видео",
            Self::Audio => "аудио"
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    /// Существующий Native runtime: PowerPoint, PDF или изображение.
    #[default]
    Native,
    /// Последовательность статических PNG, подготовленных Controller.
    Raster
}

impl DisplayMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Native => "PowerPoint",
            Self::Raster => "изображения слайдов"
        }
    }

    /// Raster относится к PowerPoint, а не к отдельному MaterialKind.
    pub fn applies_to(self, kind: Option<MaterialKind>) -> bool {
        match self {
            Self::Native => kind.is_some(),
            Self::Raster => kind == Some(MaterialKind::PowerPoint)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowPosition {
    Indexed(u32),
    Single,
    NotApplicable
}

impl ShowPosition {
    pub fn index(self) -> Option<u32> {
        match self {
            Self::Indexed(index) => Some(index),
            Self::Single | Self::NotApplicable => None
        }
    }
}

impl std::fmt::Display for ShowPosition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Indexed(index) => write!(f, "{index}"),
            Self::Single => f.write_str("1"),
            Self::NotApplicable => f.write_str("—")
        }
    }
}

impl From<u32> for ShowPosition {
    fn from(index: u32) -> Self {
        Self::Indexed(index)
    }
}

impl PartialEq<u32> for ShowPosition {
    fn eq(&self, other: &u32) -> bool {
        self.index() == Some(*other)
    }
}

impl PartialEq<ShowPosition> for u32 {
    fn eq(&self, other: &ShowPosition) -> bool {
        other == self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_is_shared_case_insensitive_and_complete() {
        for (name, expected) in [
            ("deck.PPTX", MaterialKind::PowerPoint),
            ("show.pps", MaterialKind::PowerPoint),
            ("document.pdf", MaterialKind::Pdf),
            ("photo.JpEg", MaterialKind::Image),
            ("clip.MP4", MaterialKind::Video),
            ("sound.opus", MaterialKind::Audio)
        ] {
            assert_eq!(MaterialKind::from_name(name), Some(expected));
        }
        for kind in MaterialKind::ALL {
            for extension in kind.extensions() {
                assert_eq!(MaterialKind::from_extension(extension), Some(kind));
            }
        }
    }

    #[test]
    fn display_mode_is_separate_from_material_kind_and_defaults_to_native() {
        assert_eq!(DisplayMode::default(), DisplayMode::Native);
        assert!(DisplayMode::Native.applies_to(Some(MaterialKind::Pdf)));
        assert!(DisplayMode::Raster.applies_to(Some(MaterialKind::PowerPoint)));
        assert!(!DisplayMode::Raster.applies_to(Some(MaterialKind::Pdf)));
        assert!(!DisplayMode::Raster.applies_to(None));
        let legacy: DisplayMode = serde_json::from_str(r#""native""#).unwrap();
        assert_eq!(legacy, DisplayMode::Native);
        assert_eq!(serde_json::to_string(&DisplayMode::Raster).unwrap(), r#""raster""#);
    }

    #[test]
    fn unknown_extension_and_position_semantics_are_explicit() {
        for name in ["deck", "deck.exe", ".pptx", "archive.pptx.zip"] {
            assert_eq!(MaterialKind::from_name(name), None);
        }
        assert_eq!(MaterialKind::PowerPoint.initial_position().index(), Some(1));
        assert_eq!(MaterialKind::Pdf.initial_position().index(), Some(1));
        assert_eq!(MaterialKind::Image.initial_position(), ShowPosition::Single);
        assert_eq!(
            MaterialKind::Video.initial_position(),
            ShowPosition::NotApplicable
        );
        assert_eq!(MaterialKind::Audio.initial_position().index(), None);
        assert!(MaterialKind::PowerPoint.has_remote_runtime());
        assert!(MaterialKind::Pdf.has_remote_runtime());
        assert!(MaterialKind::Image.has_remote_runtime());
        assert!(MaterialKind::Video.has_remote_runtime());
        assert!(!MaterialKind::Audio.has_remote_runtime());
    }
}

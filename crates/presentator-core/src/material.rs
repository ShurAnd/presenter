use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileMeta {
    pub sha256: String,
    pub size: u64,
    pub name: String
}

pub const LOCAL_TARGET: &str = "controller-local";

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
    /// Microsoft PowerPoint/COM для PPTX и общий Native runtime для остальных форматов.
    Native,
    /// Общий Presentator Slide Engine без Microsoft PowerPoint/COM.
    #[default]
    Pse
}

impl DisplayMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Native => "Native",
            Self::Pse => "PSE"
        }
    }

    pub fn applies_to(self, kind: Option<MaterialKind>) -> bool {
        match self {
            Self::Native => kind.is_some(),
            Self::Pse => kind == Some(MaterialKind::PowerPoint)
        }
    }
}

/// Чтение долговременных настроек. Сетевой decoder этого правила не использует:
/// старая Raster-команда отклоняется, а не превращается в другой показ.
pub fn deserialize_saved_display_mode<'de, D>(deserializer: D) -> Result<DisplayMode, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    match value.as_str() {
        "native" => Ok(DisplayMode::Native),
        "pse" | "raster" => Ok(DisplayMode::Pse),
        _ => Err(serde::de::Error::unknown_variant(&value, &["native", "pse"])),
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

/// Достоверность шага обычных анимаций Native PowerPoint для доступности
/// кнопок навигации. `Unknown` не равно нулевому шагу: при отсутствии
/// подтверждённых данных потенциально допустимый переход не блокируется.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavStep {
    /// Шаг текущего слайда известен: ClickIndex/ClickCount.
    At { index: i32, count: Option<i32> },
    /// Native PowerPoint есть, но шаг ещё не подтверждён или устарел.
    Unknown,
    /// Native-анимации недоступны: PDF или участник без GoToClick.
    Unsupported
}

/// Доступность кнопок «назад/вперёд» для текущего материала.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavigationAvailability {
    pub prev: bool,
    pub next: bool
}

/// Общая доступность шага навигации для локального и группового показа.
/// `slide` — номер с единицы, `total` — всего слайдов/страниц, если известно.
/// Для Native PowerPoint учитывается фактический шаг анимаций. `Unknown`
/// не считается нулевым и не блокирует потенциально допустимый шаг только
/// по номеру слайда; защиту от завершения показа после последней анимации
/// по-прежнему выполняет COM.
pub fn navigation_availability(
    kind: Option<MaterialKind>,
    slide: u32,
    total: Option<u32>,
    step: NavStep
) -> NavigationAvailability {
    let page_prev = slide > 1;
    let page_next = total.is_none_or(|total| slide < total);
    match kind {
        Some(MaterialKind::PowerPoint) => match step {
            NavStep::Unsupported => NavigationAvailability { prev: page_prev, next: page_next },
            NavStep::Unknown => NavigationAvailability { prev: true, next: true },
            NavStep::At { index, count } if index >= 0 => NavigationAvailability {
                prev: page_prev || index > 0,
                // Неизвестное количество шагов не превращаем в ноль:
                // потенциальный следующий шаг остаётся доступным.
                next: page_next || count.is_none_or(|count| index < count)
            },
            NavStep::At { index: -2, count } => NavigationAvailability {
                // -2 — служебное состояние «после всех анимаций».
                prev: page_prev || count.is_none_or(|count| count > 0),
                next: page_next
            },
            // Прочие служебные/повреждённые значения не считаем нулевым шагом.
            NavStep::At { .. } => NavigationAvailability { prev: true, next: true }
        },
        Some(MaterialKind::Pdf) => NavigationAvailability { prev: page_prev, next: page_next },
        _ => NavigationAvailability::default()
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
    fn display_mode_defaults_to_pse_and_saved_raster_migrates_explicitly() {
        #[derive(Deserialize)]
        struct Saved {
            #[serde(deserialize_with = "deserialize_saved_display_mode")]
            mode: DisplayMode,
        }

        assert_eq!(DisplayMode::default(), DisplayMode::Pse);
        assert!(DisplayMode::Native.applies_to(Some(MaterialKind::Pdf)));
        assert!(DisplayMode::Pse.applies_to(Some(MaterialKind::PowerPoint)));
        assert!(!DisplayMode::Pse.applies_to(Some(MaterialKind::Pdf)));
        assert!(!DisplayMode::Pse.applies_to(None));
        for (saved, expected) in [
            (r#"{"mode":"native"}"#, DisplayMode::Native),
            (r#"{"mode":"pse"}"#, DisplayMode::Pse),
            (r#"{"mode":"raster"}"#, DisplayMode::Pse),
        ] {
            assert_eq!(serde_json::from_str::<Saved>(saved).unwrap().mode, expected);
        }
        assert!(serde_json::from_str::<DisplayMode>(r#""raster""#).is_err());
        assert_eq!(serde_json::to_string(&DisplayMode::Pse).unwrap(), r#""pse""#);
    }

    #[test]
    fn native_powerpoint_navigation_uses_animation_steps_at_slide_boundaries() {
        let nav = |slide, total, index, count| {
            navigation_availability(
                Some(MaterialKind::PowerPoint),
                slide,
                total,
                NavStep::At { index, count }
            )
        };
        // Первый слайд до анимаций: назад нельзя, вперёд можно.
        assert_eq!(nav(1, Some(3), 0, Some(3)), NavigationAvailability { prev: false, next: true });
        // Первый слайд после нескольких шагов: назад уже можно.
        assert_eq!(nav(1, Some(3), 2, Some(3)), NavigationAvailability { prev: true, next: true });
        // Последний слайд с оставшимися анимациями: вперёд ещё можно.
        assert_eq!(nav(3, Some(3), 1, Some(3)), NavigationAvailability { prev: true, next: true });
        // Последний слайд после всех анимаций: вперёд нельзя.
        assert_eq!(nav(3, Some(3), 3, Some(3)), NavigationAvailability { prev: true, next: false });
        // Единственный слайд с анимациями.
        assert_eq!(nav(1, Some(1), 0, Some(2)), NavigationAvailability { prev: false, next: true });
        assert_eq!(nav(1, Some(1), 2, Some(2)), NavigationAvailability { prev: true, next: false });
        // Единственный слайд без анимаций.
        assert_eq!(nav(1, Some(1), 0, Some(0)), NavigationAvailability { prev: false, next: false });
        // -2 — после всех анимаций: назад к последнему шагу можно.
        assert_eq!(nav(1, Some(1), -2, Some(2)), NavigationAvailability { prev: true, next: false });
    }

    #[test]
    fn unknown_powerpoint_step_is_not_treated_as_zero_or_a_slide_bound() {
        let unknown = navigation_availability(
            Some(MaterialKind::PowerPoint),
            1,
            Some(1),
            NavStep::Unknown
        );
        assert_eq!(unknown, NavigationAvailability { prev: true, next: true });
        let unknown_last = navigation_availability(
            Some(MaterialKind::PowerPoint),
            10,
            Some(10),
            NavStep::Unknown
        );
        assert_eq!(unknown_last, NavigationAvailability { prev: true, next: true });
        let unknown_count = navigation_availability(
            Some(MaterialKind::PowerPoint),
            1,
            Some(1),
            NavStep::At { index: 0, count: None }
        );
        assert_eq!(unknown_count, NavigationAvailability { prev: false, next: true });
    }

    #[test]
    fn pdf_pse_and_single_materials_keep_their_usual_bounds() {
        let pdf_first = navigation_availability(Some(MaterialKind::Pdf), 1, Some(3), NavStep::Unsupported);
        assert_eq!(pdf_first, NavigationAvailability { prev: false, next: true });
        let pdf_last = navigation_availability(Some(MaterialKind::Pdf), 3, Some(3), NavStep::Unsupported);
        assert_eq!(pdf_last, NavigationAvailability { prev: true, next: false });
        // PSE не имеет Native ClickIndex: обычные границы слайдов.
        let pse_first = navigation_availability(
            Some(MaterialKind::PowerPoint),
            1,
            Some(3),
            NavStep::Unsupported
        );
        assert_eq!(pse_first, NavigationAvailability { prev: false, next: true });
        let pse_last = navigation_availability(
            Some(MaterialKind::PowerPoint),
            3,
            Some(3),
            NavStep::Unsupported
        );
        assert_eq!(pse_last, NavigationAvailability { prev: true, next: false });
        // Изображению и отдельному видео стрелки не нужны.
        assert_eq!(
            navigation_availability(Some(MaterialKind::Image), 1, Some(1), NavStep::Unsupported),
            NavigationAvailability::default()
        );
        assert_eq!(
            navigation_availability(Some(MaterialKind::Video), 1, Some(1), NavStep::Unsupported),
            NavigationAvailability::default()
        );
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

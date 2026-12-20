use presentator_core::material::{DisplayMode, MaterialKind, ShowPosition};

pub type RequestId = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EngineKind {
    #[default]
    None,
    NativePowerPoint,
    OoxmlPowerPoint,
    Pdf,
    Image,
    Video,
    Audio,
    Raster,
    /// Только внутренняя точка расширения Player API; не является MaterialKind.
    Html,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineResolutionError {
    pub material: Option<MaterialKind>,
    pub display_mode: DisplayMode,
}

impl std::fmt::Display for EngineResolutionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "недопустимое сочетание MaterialKind={:?} и DisplayMode={:?}",
            self.material, self.display_mode
        )
    }
}

impl std::error::Error for EngineResolutionError {}

impl EngineKind {
    pub fn resolve(
        kind: Option<MaterialKind>,
        mode: DisplayMode,
    ) -> Result<Self, EngineResolutionError> {
        match (kind, mode) {
            (Some(MaterialKind::PowerPoint), DisplayMode::Native) => Ok(Self::NativePowerPoint),
            (Some(MaterialKind::PowerPoint), DisplayMode::Pse) => Ok(Self::OoxmlPowerPoint),
            (Some(MaterialKind::PowerPoint), DisplayMode::Raster) => Ok(Self::Raster),
            (Some(MaterialKind::Pdf), DisplayMode::Native) => Ok(Self::Pdf),
            (Some(MaterialKind::Image), DisplayMode::Native) => Ok(Self::Image),
            (Some(MaterialKind::Video), DisplayMode::Native) => Ok(Self::Video),
            (Some(MaterialKind::Audio), DisplayMode::Native) => Ok(Self::Audio),
            (None, DisplayMode::Native) => Ok(Self::None),
            _ => Err(EngineResolutionError {
                material: kind,
                display_mode: mode,
            }),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::NativePowerPoint => "native-powerpoint",
            Self::OoxmlPowerPoint => "ooxml-powerpoint",
            Self::Pdf => "pdf",
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Raster => "raster",
            Self::Html => "html",
        }
    }

    pub fn capabilities(self) -> PlayerCapabilities {
        let presented = PlayerCapabilities {
            position_observation: true,
            first_frame_observation: true,
            confirmed_release: true,
            ..PlayerCapabilities::default()
        };
        match self {
            Self::None | Self::Html => PlayerCapabilities::default(),
            Self::NativePowerPoint => PlayerCapabilities {
                navigation: true,
                absolute_slide: true,
                sequential_navigation: true,
                animation_step: true,
                animation_steps: true,
                absolute_click: true,
                hyperlinks: false,
                triggers: true,
                embedded_media: true,
                video_controls: true,
                audio_controls: true,
                embedded_media_mute: true,
                supported_recovery: RecoveryCapability::AbsolutePosition,
                ..presented
            },
            Self::OoxmlPowerPoint => PlayerCapabilities {
                navigation: true,
                absolute_slide: true,
                sequential_navigation: true,
                animation_step: true,
                animation_steps: true,
                hyperlinks: true,
                triggers: true,
                embedded_media: true,
                video_controls: true,
                audio_controls: true,
                embedded_media_mute: true,
                supported_recovery: RecoveryCapability::AbsoluteSemanticPosition,
                ..presented
            },
            Self::Pdf => PlayerCapabilities {
                navigation: true,
                absolute_slide: true,
                sequential_navigation: true,
                supported_recovery: RecoveryCapability::AbsolutePosition,
                ..presented
            },
            Self::Raster => PlayerCapabilities {
                navigation: true,
                absolute_slide: true,
                sequential_navigation: true,
                raster: true,
                supported_recovery: RecoveryCapability::AbsolutePosition,
                ..presented
            },
            Self::Image => presented,
            Self::Video => PlayerCapabilities {
                video_playback: true,
                video_controls: true,
                audio_controls: true,
                seek: true,
                mute: true,
                supported_recovery: RecoveryCapability::AbsolutePosition,
                ..presented
            },
            Self::Audio => PlayerCapabilities {
                audio_controls: true,
                seek: true,
                mute: true,
                supported_recovery: RecoveryCapability::AbsolutePosition,
                ..presented
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecoveryCapability {
    #[default]
    None,
    AbsolutePosition,
    AbsoluteSemanticPosition,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerCapabilities {
    pub navigation: bool,
    pub absolute_slide: bool,
    pub sequential_navigation: bool,
    pub animation_step: bool,
    pub animation_steps: bool,
    pub absolute_click: bool,
    pub hyperlinks: bool,
    pub triggers: bool,
    pub embedded_media: bool,
    pub embedded_media_mute: bool,
    pub video_playback: bool,
    pub video_controls: bool,
    pub audio_controls: bool,
    pub seek: bool,
    pub mute: bool,
    pub position_observation: bool,
    pub first_frame_observation: bool,
    pub confirmed_release: bool,
    pub supported_recovery: RecoveryCapability,
    pub raster: bool,
}

pub type EngineCapabilities = PlayerCapabilities;

impl PlayerCapabilities {
    pub fn supports(&self, command: &crate::adapter::PlayerCommand) -> crate::adapter::CapabilitySupport {
        use crate::adapter::PlayerCommand;
        let supported = match command {
            PlayerCommand::Prepare(_) | PlayerCommand::Open(_) | PlayerCommand::Close
            | PlayerCommand::Cancel { .. } | PlayerCommand::ReleaseObservation
            | PlayerCommand::Rebind { .. } => true,
            PlayerCommand::Next | PlayerCommand::Previous => self.sequential_navigation,
            PlayerCommand::GoToSlide { .. } => self.absolute_slide,
            PlayerCommand::GoToClick { .. } => self.absolute_click,
            PlayerCommand::Recover(_) => self.supported_recovery != RecoveryCapability::None,
            PlayerCommand::LastViewed { .. } => self.hyperlinks,
            PlayerCommand::Play | PlayerCommand::Pause | PlayerCommand::Resume
            | PlayerCommand::Stop | PlayerCommand::Restart => self.video_controls,
            PlayerCommand::Seek { .. } => self.seek,
            PlayerCommand::Mute(_) => self.mute,
            PlayerCommand::Hyperlink(_) => self.hyperlinks,
            PlayerCommand::Trigger(_) => self.triggers,
            PlayerCommand::EmbeddedMedia { control, .. } => {
                self.embedded_media
                    && (!matches!(control, crate::adapter::EmbeddedMediaControl::Mute
                        | crate::adapter::EmbeddedMediaControl::Unmute) || self.embedded_media_mute)
            }
        };
        if supported {
            crate::adapter::CapabilitySupport::Supported
        } else {
            crate::adapter::CapabilitySupport::Unsupported
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineGeneration(pub u64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineIdentity {
    pub group_id: u64,
    pub material_sha256: String,
    pub generation: EngineGeneration,
    pub authority_epoch: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackPhase {
    #[default]
    Idle,
    Preparing,
    Opening,
    Active,
    Closing,
    Failed,
    Unconfirmed,
}

impl PlaybackPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Preparing => "preparing",
            Self::Opening => "opening",
            Self::Active => "active",
            Self::Closing => "closing",
            Self::Failed => "failed",
            Self::Unconfirmed => "unconfirmed",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaybackPosition {
    pub slide: Option<u32>,
    pub click: Option<i32>,
    pub click_count: Option<i32>,
}

impl PlaybackPosition {
    pub fn from_show(position: ShowPosition, click: Option<i32>, click_count: Option<i32>) -> Self {
        Self {
            slide: position.index(),
            click,
            click_count,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VideoObservation {
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    pub stopped: bool,
    pub muted: Option<bool>,
    pub seek_available: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngineObservation {
    pub group_id: u64,
    pub material_sha256: String,
    pub generation: EngineGeneration,
    pub kind: EngineKind,
    pub phase: PlaybackPhase,
    pub position: Option<PlaybackPosition>,
    pub video: Option<VideoObservation>,
    pub authority_epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EngineOperation {
    Open,
    Close,
    Cancel,
    Next,
    Previous,
    Seek { seconds: f64, relative: bool },
    Pause,
    Resume,
    Stop,
    Mute(bool),
    Restore(PlaybackPosition),
}

#[derive(Clone, Debug, PartialEq)]
pub struct EngineRequest {
    pub request_id: RequestId,
    pub identity: EngineIdentity,
    pub operation: EngineOperation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecutionOutcome {
    Accepted,
    Dispatched,
    Executed,
    Ready,
    Shown,
    Failed(String),
    Unconfirmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseOutcome {
    Started,
    AlreadyReleased,
    NeverCreated,
    Unknown,
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_display_engine_resolution_is_complete_and_unambiguous() {
        for material in MaterialKind::ALL {
            for mode in [DisplayMode::Native, DisplayMode::Pse, DisplayMode::Raster] {
                let resolved = EngineKind::resolve(Some(material), mode);
                let expected = match (material, mode) {
                    (MaterialKind::PowerPoint, DisplayMode::Native) => Some(EngineKind::NativePowerPoint),
                    (MaterialKind::PowerPoint, DisplayMode::Pse) => Some(EngineKind::OoxmlPowerPoint),
                    (MaterialKind::PowerPoint, DisplayMode::Raster) => Some(EngineKind::Raster),
                    (MaterialKind::Pdf, DisplayMode::Native) => Some(EngineKind::Pdf),
                    (MaterialKind::Image, DisplayMode::Native) => Some(EngineKind::Image),
                    (MaterialKind::Video, DisplayMode::Native) => Some(EngineKind::Video),
                    (MaterialKind::Audio, DisplayMode::Native) => Some(EngineKind::Audio),
                    _ => None,
                };
                assert_eq!(resolved.ok(), expected, "{material:?} x {mode:?}");
            }
        }
        assert_eq!(EngineKind::resolve(None, DisplayMode::Native), Ok(EngineKind::None));
        for mode in [DisplayMode::Pse, DisplayMode::Raster] {
            assert!(EngineKind::resolve(None, mode).is_err());
        }
        assert_ne!(
            EngineKind::resolve(Some(MaterialKind::PowerPoint), DisplayMode::Pse),
            Ok(EngineKind::NativePowerPoint)
        );
    }
}


#[cfg(test)]
mod capability_tests {
    use super::*;
    use crate::adapter::{CapabilitySupport, EmbeddedMediaControl, PlayerCommand};

    #[test]
    fn embedded_mute_is_separate_from_video_file_mute() {
        for engine in [EngineKind::NativePowerPoint, EngineKind::OoxmlPowerPoint] {
            let capabilities = engine.capabilities();
            assert!(capabilities.embedded_media_mute);
            assert!(!capabilities.mute);
            assert_eq!(
                capabilities.supports(&PlayerCommand::Mute(true)),
                CapabilitySupport::Unsupported
            );
            assert_eq!(
                capabilities.supports(&PlayerCommand::EmbeddedMedia {
                    slide: 1,
                    shape_id: 6,
                    media: None,
                    control: EmbeddedMediaControl::Mute,
                }),
                CapabilitySupport::Supported
            );
        }
        assert_eq!(
            EngineKind::Video.capabilities().supports(&PlayerCommand::Mute(true)),
            CapabilitySupport::Supported
        );
    }
}

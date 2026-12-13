use presentator_core::material::{DisplayMode, MaterialKind, ShowPosition};

pub type RequestId = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
}

impl EngineKind {
    pub fn from_material(kind: Option<MaterialKind>, mode: DisplayMode) -> Self {
        match (kind, mode) {
            (_, DisplayMode::Raster) => Self::Raster,
            (Some(MaterialKind::PowerPoint), _) => Self::NativePowerPoint,
            (Some(MaterialKind::Pdf), _) => Self::Pdf,
            (Some(MaterialKind::Image), _) => Self::Image,
            (Some(MaterialKind::Video), _) => Self::Video,
            (Some(MaterialKind::Audio), _) => Self::Audio,
            (None, _) => Self::None,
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
        }
    }

    pub fn capabilities(self) -> EngineCapabilities {
        match self {
            Self::None => EngineCapabilities::default(),
            Self::NativePowerPoint => EngineCapabilities {
                navigation: true,
                animation_step: true,
                video_playback: false,
                seek: false,
                mute: false,
                embedded_media: true,
                raster: false,
            },
            Self::OoxmlPowerPoint => EngineCapabilities {
                navigation: true,
                animation_step: true,
                video_playback: false,
                seek: false,
                mute: false,
                embedded_media: false,
                raster: false,
            },
            Self::Pdf | Self::Raster => EngineCapabilities {
                navigation: true,
                animation_step: false,
                video_playback: false,
                seek: false,
                mute: false,
                embedded_media: false,
                raster: self == Self::Raster,
            },
            Self::Image => EngineCapabilities::default(),
            Self::Video => EngineCapabilities {
                navigation: false,
                animation_step: false,
                video_playback: true,
                seek: true,
                mute: true,
                embedded_media: false,
                raster: false,
            },
            Self::Audio => EngineCapabilities {
                navigation: false,
                animation_step: false,
                video_playback: false,
                seek: true,
                mute: true,
                embedded_media: false,
                raster: false,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngineCapabilities {
    pub navigation: bool,
    pub animation_step: bool,
    pub video_playback: bool,
    pub seek: bool,
    pub mute: bool,
    pub embedded_media: bool,
    pub raster: bool,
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

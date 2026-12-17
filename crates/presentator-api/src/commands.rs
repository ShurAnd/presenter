use std::collections::BTreeMap;
use std::path::PathBuf;

use presentator_application::audio::AudioCommand;
use presentator_application::commands::{AppCommand, NavigationCommand, ShowCommand};
use presentator_application::material_runtime::{EventCommand, MaterialCommand};
use presentator_application::materials::NewMaterial;
use presentator_application::offline::OfflineExportCommand;
use presentator_application::playback::PlaybackCommand;
use presentator_application::preview::PreviewCommand;
use presentator_application::raster::RasterCommand;
use presentator_application::scene::SceneCommand;
use presentator_application::sync::SyncCommand;
use presentator_application::vinteo::{
    VinteoCommand, VinteoConfigInput,
};
use presentator_core::material::{DisplayMode, MaterialKind};
use presentator_core::Screen;
use presentator_fleet::protocol::{MediaControl, SceneKind, VideoControl};
use presentator_vinteo::models::Favorite;
use presentator_vinteo::protocol::CallProtocol;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::identity::{GenerationId, MaterialId};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayModeDto {
    #[default]
    Native,
    Pse,
    Raster,
}

impl From<DisplayModeDto> for DisplayMode {
    fn from(value: DisplayModeDto) -> Self {
        match value {
            DisplayModeDto::Native => Self::Native,
            DisplayModeDto::Pse => Self::Pse,
            DisplayModeDto::Raster => Self::Raster,
        }
    }
}

impl From<DisplayMode> for DisplayModeDto {
    fn from(value: DisplayMode) -> Self {
        match value {
            DisplayMode::Native => Self::Native,
            DisplayMode::Pse => Self::Pse,
            DisplayMode::Raster => Self::Raster,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoControlDto {
    Start,
    Pause,
    Resume,
    Stop,
    Restart,
    SetMuted { muted: bool },
    Seek { seconds: f64 },
}

impl TryFrom<VideoControlDto> for VideoControl {
    type Error = ApiError;

    fn try_from(value: VideoControlDto) -> Result<Self, Self::Error> {
        match value {
            VideoControlDto::Start => Ok(Self::Start),
            VideoControlDto::Pause => Ok(Self::Pause),
            VideoControlDto::Resume => Ok(Self::Resume),
            VideoControlDto::Stop => Ok(Self::Stop),
            VideoControlDto::Restart => Ok(Self::Restart),
            VideoControlDto::SetMuted { muted } => Ok(Self::SetMuted(muted)),
            VideoControlDto::Seek { seconds } if seconds.is_finite() && seconds >= 0.0 => {
                Ok(Self::Seek(seconds))
            }
            VideoControlDto::Seek { .. } => Err(ApiError::invalid(
                "позиция видео должна быть конечным неотрицательным числом секунд",
            )),
        }
    }
}

impl From<VideoControl> for VideoControlDto {
    fn from(value: VideoControl) -> Self {
        match value {
            VideoControl::Start => Self::Start,
            VideoControl::Pause => Self::Pause,
            VideoControl::Resume => Self::Resume,
            VideoControl::Stop => Self::Stop,
            VideoControl::Restart => Self::Restart,
            VideoControl::SetMuted(muted) => Self::SetMuted { muted },
            VideoControl::Seek(seconds) => Self::Seek { seconds },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaControlDto {
    Play,
    Pause,
    Resume,
    Stop,
    Restart,
    Mute,
    Unmute,
}

impl From<MediaControl> for MediaControlDto {
    fn from(value: MediaControl) -> Self {
        match value {
            MediaControl::Play => Self::Play,
            MediaControl::Pause => Self::Pause,
            MediaControl::Resume => Self::Resume,
            MediaControl::Stop => Self::Stop,
            MediaControl::Restart => Self::Restart,
            MediaControl::Mute => Self::Mute,
            MediaControl::Unmute => Self::Unmute,
        }
    }
}

impl From<MediaControlDto> for MediaControl {
    fn from(value: MediaControlDto) -> Self {
        match value {
            MediaControlDto::Play => Self::Play,
            MediaControlDto::Pause => Self::Pause,
            MediaControlDto::Resume => Self::Resume,
            MediaControlDto::Stop => Self::Stop,
            MediaControlDto::Restart => Self::Restart,
            MediaControlDto::Mute => Self::Mute,
            MediaControlDto::Unmute => Self::Unmute,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SceneKindDto {
    Background,
    Clock,
    Timer,
}

impl From<SceneKindDto> for SceneKind {
    fn from(value: SceneKindDto) -> Self {
        match value {
            SceneKindDto::Background => Self::Background,
            SceneKindDto::Clock => Self::Clock,
            SceneKindDto::Timer => Self::Timer,
        }
    }
}

impl From<SceneKind> for SceneKindDto {
    fn from(value: SceneKind) -> Self {
        match value {
            SceneKind::Background => Self::Background,
            SceneKind::Clock => Self::Clock,
            SceneKind::Timer => Self::Timer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenDto {
    Background,
    Clock,
    Timer,
}

impl From<ScreenDto> for Screen {
    fn from(value: ScreenDto) -> Self {
        match value {
            ScreenDto::Background => Self::Background,
            ScreenDto::Clock => Self::Clock,
            ScreenDto::Timer => Self::Timer,
        }
    }
}

impl From<Screen> for ScreenDto {
    fn from(value: Screen) -> Self {
        match value {
            Screen::Background => Self::Background,
            Screen::Clock => Self::Clock,
            Screen::Timer => Self::Timer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallProtocolDto {
    Auto,
    H323,
    Sip,
}

impl From<CallProtocolDto> for CallProtocol {
    fn from(value: CallProtocolDto) -> Self {
        match value {
            CallProtocolDto::Auto => Self::Auto,
            CallProtocolDto::H323 => Self::H323,
            CallProtocolDto::Sip => Self::Sip,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialFileInput {
    pub path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShowTarget {
    pub agent_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_mode: Option<DisplayModeDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncLimits {
    pub max_parallel: u8,
    pub rate_mbit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetStartInput {
    pub sync: SyncLimits,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FavoriteDto {
    pub name: String,
    pub address: String,
}

impl From<FavoriteDto> for Favorite {
    fn from(value: FavoriteDto) -> Self {
        Self {
            name: value.name,
            address: value.address,
        }
    }
}

impl From<Favorite> for FavoriteDto {
    fn from(value: Favorite) -> Self {
        Self {
            name: value.name,
            address: value.address,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VinteoPublicSettings {
    pub base_url: String,
    pub username: String,
    pub save_password: bool,
    pub insecure: bool,
    pub connection_timeout: String,
    pub request_timeout: String,
    pub poll_interval: String,
    pub protocol: CallProtocolDto,
}

impl VinteoPublicSettings {
    pub(crate) fn into_internal(
        self,
        typed_password: Option<presentator_application::vinteo::VinteoPassword>,
    ) -> VinteoConfigInput {
        VinteoConfigInput {
            base_url: self.base_url,
            username: self.username,
            save_password: self.save_password,
            insecure: self.insecure,
            connection_timeout: self.connection_timeout,
            request_timeout: self.request_timeout,
            poll_interval: self.poll_interval,
            protocol: CallProtocol::from(self.protocol).as_str().to_string(),
            typed_password,
        }
    }
}

/// Только пользовательские намерения. Internal observations, raw recovery,
/// ParticipantSeed, transport handles и debug injection здесь отсутствуют.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "params", rename_all = "snake_case")]
pub enum UserCommand {
    AddMaterials { files: Vec<MaterialFileInput> },
    RemoveMaterial { material_id: MaterialId },
    RenameMaterial { material_id: MaterialId, name: String },
    MoveMaterial { material_id: MaterialId, up: bool },
    SetMaterialRepeat { material_id: MaterialId, repeat: bool },
    PrepareMaterial { material_id: MaterialId },
    RetryMaterialPreparation { material_id: MaterialId },
    CancelMaterialPreparation { material_id: MaterialId },
    SelectPreviewMaterial {
        material_id: Option<MaterialId>,
        /// Необязательный статический слайд; отсутствие сохраняет старый выбор.
        #[serde(default)]
        slide: Option<u32>,
    },
    PrepareRaster { material_id: MaterialId },
    CancelRasterPreparation,

    NewEvent,
    OpenEvent { path: PathBuf, fallback_path: Option<PathBuf> },
    SaveEvent,
    SaveEventAs { path: PathBuf },
    CloseEvent,

    /// Основной запуск: участники определяются Application Runtime.
    StartShow { material_id: MaterialId },
    /// Legacy/scoped запуск по явно выбранным Agent.
    StartShowSelected { material_id: MaterialId, targets: Vec<ShowTarget> },
    SetAgentShowEnabled { agent_id: String, enabled: bool },
    SetAllAgentsShowEnabled { enabled: bool },
    CloseShow,
    ForceFinish,
    ForceResetShow,
    ForceResetAgentShow { agent_id: String },
    Next,
    Previous,
    GoToSlide { slide: u32 },
    Synchronize,
    RestoreAll,
    RestoreDevice { agent_id: String },
    SetChairman { agent_id: String },
    CancelChairman,
    CaptureControl,
    DiscardRecovery,
    ContinueRecovery { finish: bool },
    SetTargetSelected { agent_id: String, selected: bool },
    SelectAllTargets { agent_ids: Vec<String>, selected: bool },
    SetDisplayMode { agent_id: String, mode: DisplayModeDto, active: bool },
    /// Принудительный PPTX режим для следующего показа; None — Agent preferences.
    SetForcedDisplayMode { mode: Option<DisplayModeDto> },
    OpenStandalone { material_id: MaterialId },
    CloseStandalone,
    ReopenStandalone,
    SetLocalPlaybackEnabled { enabled: bool },
    VideoControl { agent_id: Option<String>, control: VideoControlDto },
    EmbeddedMediaControl {
        slide: u32,
        shape_id: i32,
        control: MediaControlDto,
        #[serde(default)]
        agent_id: Option<String>
    },

    AudioAdd { tracks: Vec<MaterialFileInput> },
    AudioRemove { track_id: MaterialId },
    AudioMove { track_id: MaterialId, up: bool },
    AudioClear,
    AudioPlay { track_id: MaterialId },
    AudioInsert { track_id: MaterialId },
    AudioEndInsert,
    AudioToggle,
    AudioStop,
    AudioNext,
    AudioPrevious,
    AudioSeek { seconds: u32 },
    AudioSetMode { list: bool, repeat: bool },
    AudioSetVolume { volume: u8 },

    ShowScene { kind: SceneKindDto },
    CloseScene,
    SetLocalScene { screen: ScreenDto },
    SetTimer { countdown: bool, seconds: u32 },
    RunTimer { run: bool },
    ResetTimer,

    StartFleet { input: FleetStartInput },
    StopFleet,
    ForgetAgent { agent_id: String },
    RenameAgent { agent_id: String, name: String },
    StartSync { limits: SyncLimits },
    StopSync,
    RetrySync,
    SetSyncLimits { limits: SyncLimits },
    RecheckRaster {
        agent_id: String,
        material_key: String,
        profile: String,
        export_version: u32,
        slide: u32,
    },
    OfflineExport {
        destination: PathBuf,
        material_ids: Vec<MaterialId>,
        include_original: bool,
        include_raster: bool,
    },
    CancelOfflineExport { generation: Option<GenerationId> },
    OfflineImport { package_path: PathBuf },
    CancelOfflineImport,

    VinteoConnect,
    VinteoDisconnect,
    VinteoCheckOnce,
    VinteoCall { address: String },
    VinteoHangUp,
    VinteoAcknowledge,
    VinteoSetEnabled { enabled: bool },
    VinteoApplySettings { settings: VinteoPublicSettings },
    VinteoSetProtocol { protocol: CallProtocolDto },
    VinteoSaveFavorite { original: Option<FavoriteDto>, favorite: FavoriteDto },
    VinteoRemoveFavorite { favorite: FavoriteDto },
    VinteoClearCredentials,
}

/// Trusted composition services needed by user workflows. Methods returning
/// `unsupported` are explicit legacy handoff items, not successful placeholders.
pub trait UserWorkflowAdapter: Send + Sync {
    fn slides_root(&self) -> ApiResult<PathBuf>;

    fn start_fleet(&self, _input: FleetStartInput) -> ApiResult<AppCommand> {
        Err(ApiError::unsupported(
            "запуск Fleet требует desktop transport composition adapter",
        ))
    }

    fn stop_fleet(&self) -> ApiResult<AppCommand> {
        Err(ApiError::unsupported(
            "остановка Fleet требует desktop transport composition adapter",
        ))
    }

    fn fleet_setup_snapshot(&self) -> ApiResult<crate::fleet_setup::FleetSetupSnapshot> {
        Err(ApiError::unsupported(
            "Fleet Setup требует desktop security and transport composition adapter",
        ))
    }

    fn fleet_setup_execute(
        &self,
        _command: crate::fleet_setup::FleetSetupCommand,
    ) -> ApiResult<crate::fleet_setup::FleetSetupOutcome> {
        Err(ApiError::unsupported(
            "Fleet Setup требует desktop security and transport composition adapter",
        ))
    }

    fn offline_import(&self, _package_path: PathBuf) -> ApiResult<AppCommand> {
        Err(ApiError::unsupported(
            "offline import принадлежит Agent composition и требует legacy adapter",
        ))
    }

    fn cancel_offline_import(&self) -> ApiResult<AppCommand> {
        Err(ApiError::unsupported(
            "отмена offline import принадлежит Agent composition и требует legacy adapter",
        ))
    }

    fn continue_recovery(&self, _finish: bool) -> ApiResult<AppCommand> {
        Err(ApiError::unsupported(
            "Continue Recovery требует desktop restore adapter и подтверждение engine lifecycle",
        ))
    }

    fn preview_resource(
        &self,
        _resource: &crate::resources::PreviewResourceRef,
    ) -> ApiResult<crate::resources::PreviewResource> {
        Err(ApiError::unsupported(
            "preview bytes требует trusted desktop resource adapter",
        ))
    }

    fn thumbnail_resource(
        &self,
        _request: &crate::resources::ThumbnailResourceRequest,
    ) -> ApiResult<crate::resources::ThumbnailResource> {
        Err(ApiError::unsupported(
            "thumbnail bytes требует trusted desktop resource adapter",
        ))
    }

    fn ooxml_resource(
        &self,
        _resource: &crate::resources::OoxmlResourceRef,
    ) -> ApiResult<crate::resources::OoxmlResource> {
        Err(ApiError::unsupported(
            "PPTX bytes требуют trusted desktop OOXML resource adapter",
        ))
    }
}

pub fn map_user_command(
    command: UserCommand,
    adapter: &dyn UserWorkflowAdapter,
) -> ApiResult<AppCommand> {
    use UserCommand as U;
    let command = match command {
        U::AddMaterials { files } => {
            validate_files(&files)?;
            AppCommand::Material(MaterialCommand::AddMaterials {
                materials: files
                    .into_iter()
                    .map(|file| NewMaterial {
                        path: file.path,
                        name: file.name,
                    })
                    .collect(),
                slides_root: adapter.slides_root()?,
            })
        }
        U::RemoveMaterial { material_id } => AppCommand::Material(
            MaterialCommand::RemoveMaterial { id: material_id.to_u64() },
        ),
        U::RenameMaterial { material_id, name } => {
            validate_name(&name)?;
            AppCommand::Material(MaterialCommand::RenameMaterial {
                id: material_id.to_u64(),
                name,
            })
        }
        U::MoveMaterial { material_id, up } => AppCommand::Material(
            MaterialCommand::MoveMaterial { id: material_id.to_u64(), up },
        ),
        U::SetMaterialRepeat { material_id, repeat } => AppCommand::Material(
            MaterialCommand::SetRepeat { id: material_id.to_u64(), repeat },
        ),
        U::PrepareMaterial { material_id } => AppCommand::Material(
            MaterialCommand::PrepareMaterial { id: material_id.to_u64() },
        ),
        U::RetryMaterialPreparation { material_id } => AppCommand::Material(
            MaterialCommand::RetryPreparation { id: material_id.to_u64() },
        ),
        U::CancelMaterialPreparation { material_id } => AppCommand::Material(
            MaterialCommand::CancelPreparation { id: material_id.to_u64() },
        ),
        U::SelectPreviewMaterial { material_id, slide } => AppCommand::Preview(match slide {
            Some(slide) if material_id.is_some() => PreviewCommand::SelectSlide {
                item_id: material_id.expect("checked").to_u64(),
                slide,
            },
            _ => PreviewCommand::SelectMaterial(material_id.map(|id| id.to_u64())),
        }),
        U::PrepareRaster { material_id } => AppCommand::Raster(
            RasterCommand::PrepareItem(material_id.to_u64()),
        ),
        U::CancelRasterPreparation => AppCommand::Raster(RasterCommand::Cancel),
        U::NewEvent => AppCommand::Event(EventCommand::New {
            slides_root: adapter.slides_root()?,
        }),
        U::OpenEvent { path, fallback_path } => AppCommand::Event(EventCommand::Load {
            path,
            fallback: fallback_path,
            slides_root: adapter.slides_root()?,
        }),
        U::SaveEvent => AppCommand::Event(EventCommand::Save { path: None }),
        U::SaveEventAs { path } => AppCommand::Event(EventCommand::Save { path: Some(path) }),
        U::CloseEvent => AppCommand::Event(EventCommand::Close),
        U::StartShow { material_id } => AppCommand::Show(ShowCommand::StartAuto {
            material_id: material_id.to_u64(),
        }),
        U::StartShowSelected { material_id, targets } => {
            validate_targets(&targets)?;
            let mut modes = BTreeMap::new();
            let mut agent_ids = Vec::with_capacity(targets.len());
            for target in targets {
                if agent_ids.contains(&target.agent_id) {
                    return Err(ApiError::invalid("цель показа указана повторно"));
                }
                if let Some(mode) = target.display_mode {
                    modes.insert(target.agent_id.clone(), DisplayMode::from(mode));
                }
                agent_ids.push(target.agent_id);
            }
            AppCommand::Show(ShowCommand::StartSelected {
                material_id: material_id.to_u64(),
                targets: agent_ids,
                modes,
            })
        }
        U::SetAgentShowEnabled { agent_id, enabled } => {
            if agent_id.is_empty()
                || agent_id.len() > 256
                || agent_id == presentator_application::show_coordinator::LOCAL_TARGET
            {
                return Err(ApiError::new(
                    crate::ApiErrorCode::InvalidScope,
                    "недопустимый идентификатор Agent",
                ));
            }
            AppCommand::Show(ShowCommand::SetAgentShowEnabled { agent_id, enabled })
        }
        U::SetAllAgentsShowEnabled { enabled } => {
            AppCommand::Show(ShowCommand::SetAllAgentsShowEnabled { enabled })
        }
        U::CloseShow => AppCommand::Show(ShowCommand::Close { saved: None }),
        U::ForceFinish => AppCommand::Show(ShowCommand::ForceFinish { saved: None }),
        U::ForceResetShow => AppCommand::Show(ShowCommand::ForceResetShow),
        U::ForceResetAgentShow { agent_id } => {
            if agent_id.is_empty() || agent_id.len() > 256 {
                return Err(ApiError::invalid("недопустимый идентификатор Agent"));
            }
            AppCommand::Show(ShowCommand::ForceResetAgentShow { agent_id })
        }
        U::Next => AppCommand::Navigate(NavigationCommand::Next),
        U::Previous => AppCommand::Navigate(NavigationCommand::Previous),
        U::GoToSlide { slide } if slide > 0 => AppCommand::Show(ShowCommand::GoToSlide(slide)),
        U::GoToSlide { .. } => return Err(ApiError::invalid("номер слайда начинается с 1")),
        U::Synchronize => AppCommand::Show(ShowCommand::Synchronize),
        U::RestoreAll => AppCommand::Show(ShowCommand::RestoreAll),
        U::RestoreDevice { agent_id } => AppCommand::Show(ShowCommand::RestoreDevice(agent_id)),
        U::SetChairman { agent_id } => AppCommand::Show(ShowCommand::SetChairman(agent_id)),
        U::CancelChairman => AppCommand::Show(ShowCommand::CancelChairman),
        U::CaptureControl => AppCommand::Show(ShowCommand::CaptureControl),
        U::DiscardRecovery => AppCommand::Recovery(
            presentator_application::commands::RecoveryCommand::Discard,
        ),
        U::ContinueRecovery { finish } => {
            AppCommand::Show(ShowCommand::ContinueRecovery { finish })
        }
        U::SetTargetSelected { agent_id, selected } => {
            AppCommand::Show(ShowCommand::SetTargetSelected { agent_id, selected })
        }
        U::SelectAllTargets { agent_ids, selected } => {
            if agent_ids.len() > 512 {
                return Err(ApiError::invalid("слишком много целей показа"));
            }
            AppCommand::Show(ShowCommand::SelectAll { agent_ids, selected })
        }
        U::SetDisplayMode { agent_id, mode, active } => {
            AppCommand::Show(ShowCommand::SetDisplayMode {
                agent_id,
                mode: mode.into(),
                active,
            })
        }
        U::SetForcedDisplayMode { mode } => AppCommand::Show(
            ShowCommand::SetForcedDisplayMode {
                mode: mode.map(Into::into),
            },
        ),
        U::OpenStandalone { material_id } => AppCommand::Playback(
            PlaybackCommand::OpenStandalone { item_id: material_id.to_u64() },
        ),
        U::CloseStandalone => AppCommand::Playback(PlaybackCommand::CloseCurrent {
            reason: "standalone_close".into(),
        }),
        U::ReopenStandalone => AppCommand::Playback(PlaybackCommand::ReopenCurrent),
        U::SetLocalPlaybackEnabled { enabled } => {
            AppCommand::Playback(PlaybackCommand::SetEnabled(enabled))
        }
        U::VideoControl { agent_id, control } => AppCommand::VideoControl {
            agent_id,
            control: control.try_into()?,
        },
        U::EmbeddedMediaControl { slide, shape_id, control, agent_id } => {
            AppCommand::Show(ShowCommand::MediaControl {
                slide,
                shape_id,
                control: control.into(),
                agent_id,
            })
        }
        U::AudioAdd { tracks } => {
            validate_files(&tracks)?;
            AppCommand::Audio(AudioCommand::AddMany {
                tracks: tracks
                    .into_iter()
                    .map(|track| {
                        let name = track.name.unwrap_or_else(|| {
                            track
                                .path
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        });
                        (track.path, name)
                    })
                    .collect(),
            })
        }
        U::AudioRemove { track_id } => AppCommand::Audio(AudioCommand::Remove {
            id: track_id.to_u64(),
        }),
        U::AudioMove { track_id, up } => AppCommand::Audio(AudioCommand::Move {
            id: track_id.to_u64(),
            up,
        }),
        U::AudioClear => AppCommand::Audio(AudioCommand::Clear),
        U::AudioPlay { track_id } => AppCommand::Audio(AudioCommand::Play {
            id: track_id.to_u64(),
        }),
        U::AudioInsert { track_id } => AppCommand::Audio(AudioCommand::Insert {
            id: track_id.to_u64(),
        }),
        U::AudioEndInsert => AppCommand::Audio(AudioCommand::EndInsert),
        U::AudioToggle => AppCommand::Audio(AudioCommand::Toggle),
        U::AudioStop => AppCommand::Audio(AudioCommand::Stop),
        U::AudioNext => AppCommand::Audio(AudioCommand::Next),
        U::AudioPrevious => AppCommand::Audio(AudioCommand::Prev),
        U::AudioSeek { seconds } => AppCommand::Audio(AudioCommand::Seek { secs: seconds }),
        U::AudioSetMode { list, repeat } => {
            AppCommand::Audio(AudioCommand::SetMode { list, repeat })
        }
        U::AudioSetVolume { volume } if volume <= 100 => {
            AppCommand::Audio(AudioCommand::SetVolume { volume })
        }
        U::AudioSetVolume { .. } => {
            return Err(ApiError::invalid("громкость должна быть в диапазоне 0..=100"))
        }
        U::ShowScene { kind } => AppCommand::Scene(SceneCommand::Show { kind: kind.into() }),
        U::CloseScene => AppCommand::Scene(SceneCommand::Close),
        U::SetLocalScene { screen } => {
            AppCommand::Scene(SceneCommand::SetLocal { screen: screen.into() })
        }
        U::SetTimer { countdown, seconds } if seconds > 0 => {
            AppCommand::Scene(SceneCommand::SetTimer { countdown, secs: seconds })
        }
        U::SetTimer { .. } => {
            return Err(ApiError::invalid("длительность таймера должна быть больше нуля"))
        }
        U::RunTimer { run } => AppCommand::Scene(SceneCommand::RunTimer { run }),
        U::ResetTimer => AppCommand::Scene(SceneCommand::ResetTimer),
        U::StartFleet { input } => adapter.start_fleet(input)?,
        U::StopFleet => adapter.stop_fleet()?,
        U::ForgetAgent { agent_id } => AppCommand::Fleet(
            presentator_application::commands::FleetCommand::ForgetAgent(agent_id),
        ),
        U::RenameAgent { agent_id, name } => {
            validate_name(&name)?;
            AppCommand::Fleet(presentator_application::commands::FleetCommand::RenameAgent {
                agent_id,
                name,
            })
        }
        U::StartSync { limits } => AppCommand::Sync(SyncCommand::Start {
            max_parallel: limits.max_parallel,
            rate_mbit: limits.rate_mbit,
        }),
        U::StopSync => AppCommand::Sync(SyncCommand::Stop),
        U::RetrySync => AppCommand::Sync(SyncCommand::Retry),
        U::SetSyncLimits { limits } => AppCommand::Sync(SyncCommand::SetNetworkLimits {
            max_parallel: limits.max_parallel,
            rate_mbit: limits.rate_mbit,
        }),
        U::RecheckRaster {
            agent_id,
            material_key,
            profile,
            export_version,
            slide,
        } => AppCommand::Sync(SyncCommand::RecheckRaster {
            agent_id,
            material_key,
            profile,
            export_version,
            slide,
        }),
        U::OfflineExport {
            destination,
            material_ids,
            include_original,
            include_raster,
        } => AppCommand::OfflineExport(OfflineExportCommand::Export {
            destination,
            selected: material_ids.iter().map(MaterialId::to_u64).collect(),
            include_original,
            include_raster,
        }),
        U::CancelOfflineExport { generation } => {
            AppCommand::OfflineExport(OfflineExportCommand::Cancel {
                generation: generation.map(|id| id.to_u64()),
            })
        }
        U::OfflineImport { package_path } => adapter.offline_import(package_path)?,
        U::CancelOfflineImport => adapter.cancel_offline_import()?,
        U::VinteoConnect => AppCommand::Vinteo(VinteoCommand::Connect),
        U::VinteoDisconnect => AppCommand::Vinteo(VinteoCommand::Disconnect),
        U::VinteoCheckOnce => AppCommand::Vinteo(VinteoCommand::CheckOnce),
        U::VinteoCall { address } => AppCommand::Vinteo(VinteoCommand::Call { address }),
        U::VinteoHangUp => AppCommand::Vinteo(VinteoCommand::HangUp),
        U::VinteoAcknowledge => AppCommand::Vinteo(VinteoCommand::Acknowledge),
        U::VinteoSetEnabled { enabled } => {
            AppCommand::Vinteo(VinteoCommand::SetEnabled(enabled))
        }
        U::VinteoApplySettings { settings } => {
            AppCommand::Vinteo(VinteoCommand::ApplyConfig(settings.into_internal(None)))
        }
        U::VinteoSetProtocol { protocol } => {
            AppCommand::Vinteo(VinteoCommand::SetProtocol(protocol.into()))
        }
        U::VinteoSaveFavorite { original, favorite } => {
            AppCommand::Vinteo(VinteoCommand::SaveFavorite {
                original: original.map(Into::into),
                favorite: favorite.into(),
            })
        }
        U::VinteoRemoveFavorite { favorite } => {
            AppCommand::Vinteo(VinteoCommand::RemoveFavorite(favorite.into()))
        }
        U::VinteoClearCredentials => AppCommand::Vinteo(VinteoCommand::ClearCredentials),
    };
    Ok(command)
}

fn validate_files(files: &[MaterialFileInput]) -> ApiResult<()> {
    if files.is_empty() || files.len() > 128 {
        return Err(ApiError::invalid("допускается от 1 до 128 файлов за команду"));
    }
    for file in files {
        if file.path.as_os_str().is_empty() {
            return Err(ApiError::invalid("путь файла не может быть пустым"));
        }
        if let Some(name) = &file.name {
            validate_name(name)?;
        }
    }
    Ok(())
}

fn validate_name(name: &str) -> ApiResult<()> {
    if name.trim().is_empty() || name.len() > 1024 || name.chars().any(|ch| ch == '\0') {
        return Err(ApiError::invalid("имя пустое, слишком длинное или содержит NUL"));
    }
    Ok(())
}

fn validate_targets(targets: &[ShowTarget]) -> ApiResult<()> {
    if targets.is_empty() || targets.len() > 512 {
        return Err(ApiError::invalid("выберите от 1 до 512 целей показа"));
    }
    for target in targets {
        if target.agent_id.is_empty()
            || target.agent_id == presentator_application::show_coordinator::LOCAL_TARGET
            || target.agent_id.len() > 256
        {
            return Err(ApiError::new(
                crate::ApiErrorCode::InvalidScope,
                "недопустимый идентификатор цели показа",
            ));
        }
    }
    Ok(())
}

pub fn material_kind_name(kind: MaterialKind) -> &'static str {
    match kind {
        MaterialKind::PowerPoint => "powerpoint",
        MaterialKind::Pdf => "pdf",
        MaterialKind::Video => "video",
        MaterialKind::Image => "image",
        MaterialKind::Audio => "audio",
    }
}

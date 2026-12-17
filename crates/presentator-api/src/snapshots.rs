use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use presentator_application::material_snapshot::{
    AgentReadiness, EventState, MaterialView, PreparationStatus, TransferStatus,
};
use presentator_application::offline::OfflineExportState;
use presentator_application::operations::{OperationState, OperationView};
use presentator_application::playback::{
    PlaybackLifecycleSnapshot, PlaybackPhase, PlaybackPosition, PlaybackSnapshot,
};
use presentator_application::snapshot::{ApplicationSnapshot, ShutdownReport};
use presentator_core::material::{DisplayMode, MaterialKind, ShowPosition};
use presentator_core::AppMode;
use presentator_engine_api::AudioState;
use presentator_fleet::protocol::PresentationPhase;
use presentator_fleet::registry::AgentConnectionState;
use presentator_vinteo::models::{AuthState, Availability, CallState, Freshness, PendingOp};
use serde::{Deserialize, Serialize};

use crate::commands::{
    material_kind_name, DisplayModeDto, FavoriteDto, SceneKindDto, ScreenDto,
};
use crate::events::EventSubscription;
use crate::identity::*;
use crate::resources::PreviewResourceRef;
use crate::submission::ApplicationApi;
use crate::version::APPLICATION_API_VERSION;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppModeDto {
    Controller,
    Agent,
}

impl From<AppMode> for AppModeDto {
    fn from(value: AppMode) -> Self {
        match value {
            AppMode::Controller => Self::Controller,
            AppMode::Agent => Self::Agent,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeLifecycleDto {
    Starting,
    Running,
    StartupFailed,
    ShuttingDown,
    Stopped,
    Unconfirmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessReason {
    NoActiveShow,
    NoReadyMaterial,
    NoTargets,
    FleetNotRunning,
    RecoveryPending,
    Preparing,
    Unsupported,
    Busy,
    NotConnected,
    NotParticipating,
    AlreadyRunning,
    Closing,
    NavigationBoundary,
    OperationPending,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessDto {
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ReadinessReason>,
}

impl ReadinessDto {
    pub fn yes() -> Self {
        Self {
            available: true,
            reason: None,
        }
    }

    pub fn no(reason: ReadinessReason) -> Self {
        Self {
            available: false,
            reason: Some(reason),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessStateDto {
    Disconnected,
    Preparing,
    Transferring,
    Ready,
    Showing,
    SyncRequired,
    Error,
    Unconfirmed,
    NotParticipating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreparationStatusDto {
    Preparing,
    Ready,
    Error,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatusDto {
    Missing,
    Queued,
    Transferring,
    Ready,
    Failed,
}

impl From<TransferStatus> for TransferStatusDto {
    fn from(value: TransferStatus) -> Self {
        match value {
            TransferStatus::Missing => Self::Missing,
            TransferStatus::Queued => Self::Queued,
            TransferStatus::Transferring => Self::Transferring,
            TransferStatus::Ready => Self::Ready,
            TransferStatus::Failed => Self::Failed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferDto {
    pub status: TransferStatusDto,
    pub progress: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentReadinessDto {
    pub state: ReadinessStateDto,
    pub ready: bool,
    pub online: bool,
    pub known: bool,
    pub recheck: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl AgentReadinessDto {
    fn from_internal(value: &AgentReadiness, transfer: TransferStatus) -> Self {
        let state = if !value.known {
            ReadinessStateDto::NotParticipating
        } else if !value.online {
            ReadinessStateDto::Disconnected
        } else if value.error.is_some() {
            ReadinessStateDto::Error
        } else if value.ready {
            ReadinessStateDto::Ready
        } else if value.recheck {
            ReadinessStateDto::SyncRequired
        } else if transfer == TransferStatus::Transferring {
            ReadinessStateDto::Transferring
        } else {
            ReadinessStateDto::SyncRequired
        };
        Self {
            state,
            ready: value.ready,
            online: value.online,
            known: value.known,
            recheck: value.recheck,
            error: value.error.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialDto {
    pub id: MaterialId,
    pub revision: RevisionId,
    pub name: String,
    pub kind: String,
    pub status: PreparationStatusDto,
    pub pages: u32,
    pub repeat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<JsId>,
    pub hash_generation: GenerationId,
    pub native_ready: bool,
    pub raster_ready: bool,
    pub raster_slides: u32,
    pub transfer: TransferDto,
    pub agents: BTreeMap<String, AgentReadinessDto>,
    pub selected_for_preview: bool,
    pub shown: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialsDto {
    pub revision: RevisionId,
    pub items: Vec<MaterialDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_material_id: Option<MaterialId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventStateDto {
    Idle,
    Loading,
    Ready,
    Saving,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventDto {
    pub revision: RevisionId,
    pub event_id: JsId,
    pub name: String,
    pub dirty: bool,
    pub saved_revision: RevisionId,
    pub state: EventStateDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_material_id: Option<MaterialId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click_count: Option<i32>,
    pub single: bool,
}

impl PositionDto {
    fn from_show(position: ShowPosition, click: Option<i32>, click_count: Option<i32>) -> Self {
        Self {
            slide: position.index(),
            click,
            click_count,
            single: position == ShowPosition::Single,
        }
    }

    fn from_playback(position: PlaybackPosition) -> Self {
        Self {
            slide: position.slide,
            click: position.click,
            click_count: position.click_count,
            single: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentationPhaseDto {
    Idle,
    Preparing,
    Starting,
    Shown,
    Closing,
    Failed,
}

impl From<PresentationPhase> for PresentationPhaseDto {
    fn from(value: PresentationPhase) -> Self {
        match value {
            PresentationPhase::Idle => Self::Idle,
            PresentationPhase::Preparing => Self::Preparing,
            PresentationPhase::Starting => Self::Starting,
            PresentationPhase::Shown => Self::Shown,
            PresentationPhase::Closing => Self::Closing,
            PresentationPhase::Failed => Self::Failed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParticipantDto {
    pub agent_id: String,
    pub session_id: SessionId,
    pub show_id: ShowId,
    pub display_mode: DisplayModeDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_display_mode: Option<DisplayModeDto>,
    pub online: bool,
    pub phase: PresentationPhaseDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_position: Option<PositionDto>,
    pub locally_closed: bool,
    pub recovering: bool,
    pub pending: bool,
    pub slide_sync: bool,
    pub animation_sync: bool,
    pub native_action: bool,
    pub video_seek: bool,
    pub embedded_media: bool,
    #[serde(default)]
    pub embedded_media_mute: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreResultDto {
    pub outcome: String,
    pub detail: String,
}

impl From<presentator_application::show_coordinator::RestoreResult> for RestoreResultDto {
    fn from(value: presentator_application::show_coordinator::RestoreResult) -> Self {
        use presentator_application::show_coordinator::RestoreOutcome;
        let outcome = match value.outcome {
            RestoreOutcome::AlreadyHealthy => "already_healthy",
            RestoreOutcome::Restored => "restored",
            RestoreOutcome::InProgress => "in_progress",
            RestoreOutcome::Unavailable => "unavailable",
            RestoreOutcome::Impossible => "impossible",
            RestoreOutcome::Unconfirmed => "unconfirmed",
        };
        Self {
            outcome: outcome.into(),
            detail: value.detail,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActiveShowDto {
    pub group_id: GroupId,
    pub intent_seq: JsId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_id: Option<MaterialId>,
    pub material_name: String,
    pub material_sha256: String,
    pub material_size: JsId,
    pub kind: Option<String>,
    pub target: PositionDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_slides: Option<u32>,
    pub closing: bool,
    pub restoring: bool,
    #[serde(default)]
    pub restore_results: BTreeMap<String, RestoreResultDto>,
    pub participants: BTreeMap<String, ParticipantDto>,
    pub retired_count: usize,
    pub pending_confirmations: usize,
    pub dispatch_failures: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_elapsed_ms: Option<JsId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_error: Option<String>,
    /// Назначенный/активный Chairman; операторское право навигации постоянно.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chairman_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chairman_status: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmergencyResetTargetDto {
    pub agent_id: String,
    pub session_id: SessionId,
    pub show_id: ShowId,
    pub operation_id: JsId,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmergencyResetDto {
    pub id: JsId,
    pub group_id: GroupId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub state: String,
    pub targets: Vec<EmergencyResetTargetDto>,
}

impl From<presentator_application::show_runtime::EmergencyResetView> for EmergencyResetDto {
    fn from(value: presentator_application::show_runtime::EmergencyResetView) -> Self {
        Self {
            id: JsId::from_u64(value.id),
            group_id: GroupId::from_u64(value.group_id),
            agent_id: value.agent_id,
            state: value.state,
            targets: value
                .targets
                .into_iter()
                .map(|target| EmergencyResetTargetDto {
                    agent_id: target.agent_id,
                    session_id: SessionId::from_u64(target.session_id),
                    show_id: ShowId::from_u64(target.show_id),
                    operation_id: JsId::from_u64(target.operation_id),
                    state: target.state,
                    error: target.error,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackPhaseDto {
    Idle,
    Preparing,
    Opening,
    Active,
    Closing,
    Failed,
    Unconfirmed,
}

impl From<PlaybackPhase> for PlaybackPhaseDto {
    fn from(value: PlaybackPhase) -> Self {
        match value {
            PlaybackPhase::Idle => Self::Idle,
            PlaybackPhase::Preparing => Self::Preparing,
            PlaybackPhase::Opening => Self::Opening,
            PlaybackPhase::Active => Self::Active,
            PlaybackPhase::Closing => Self::Closing,
            PlaybackPhase::Failed => Self::Failed,
            PlaybackPhase::Unconfirmed => Self::Unconfirmed,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoTelemetryDto {
    pub position_seconds: f64,
    pub duration_seconds: f64,
    pub playing: bool,
    pub stopped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    pub seek_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationPositionDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_count: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation_running: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationOutcomeDto {
    pub operation_id: JsId,
    pub effect_id: JsId,
    pub engine_generation: JsId,
    pub outcome: String,
    pub before: NavigationPositionDto,
    pub after: NavigationPositionDto,
    pub native_action_count: usize,
    pub synchronization: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_id: Option<JsId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_sequence: Option<JsId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controller_sequence: Option<JsId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_revision: Option<JsId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNavigationDto {
    pub agent_id: String,
    pub session_id: JsId,
    pub show_id: JsId,
    #[serde(default)]
    pub display_mode: DisplayModeDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<JsId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation_intent_id: Option<JsId>,
    pub phase: String,
    pub queue_depth: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_slide: Option<u32>,
    pub observed: NavigationPositionDto,
    pub semantic_native_mapping_known: bool,
    pub requires_reconciliation: bool,
    pub visual_phase_unknown: bool,
    pub correction_attempts: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ack_ms: Option<JsId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaybackDto {
    pub group_id: GroupId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_id: Option<MaterialId>,
    /// Legacy compatibility projection; production StartShow от него не зависит.
    pub local_playback_enabled: bool,
    pub material_sha256: String,
    pub engine: String,
    pub engine_generation: EngineGeneration,
    pub authority_epoch: AuthorityEpoch,
    pub phase: PlaybackPhaseDto,
    pub standalone: bool,
    /// Forced PPTX mode следующего показа; None — использовать Agent preferences.
    #[serde(default)]
    pub forced_display_mode: Option<DisplayModeDto>,
    pub pending_open: bool,
    pub closing: bool,
    pub suppressed: bool,
    pub desired: PositionDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed: Option<PositionDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoTelemetryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_elapsed_ms: Option<JsId>,
    pub pending_operations: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_local_navigation: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_navigation: Option<NavigationOutcomeDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_navigation: Option<NavigationOutcomeDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub navigation_history: Vec<NavigationOutcomeDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agent_navigation: Vec<AgentNavigationDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationDto {
    pub next: ReadinessDto,
    pub previous: ReadinessDto,
    pub go_to: ReadinessDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_slides: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewModeDto {
    None,
    ActiveGroup,
    Standalone,
    Selected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewPriorityDto {
    Idle,
    Selected,
    Standalone,
    ActiveGroup,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThumbnailMetadataDto {
    pub material_id: MaterialId,
    pub name: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    pub expected_pages: u32,
    pub priority: PreviewPriorityDto,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreviewDto {
    pub revision: RevisionId,
    pub generation: GenerationId,
    pub mode: PreviewModeDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_material_id: Option<MaterialId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_material_id: Option<MaterialId>,
    pub material_sha256: String,
    pub name: String,
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub cache_ready: bool,
    pub ready: bool,
    /// Фактический onLoad текущего identity-checked ресурса.
    pub presented: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<PreviewResourceRef>,
    pub thumbnails: Vec<ThumbnailMetadataDto>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentConnectionStateDto {
    Offline,
    Online,
    Incompatible,
    Error,
}

impl From<AgentConnectionState> for AgentConnectionStateDto {
    fn from(value: AgentConnectionState) -> Self {
        match value {
            AgentConnectionState::Offline => Self::Offline,
            AgentConnectionState::Online => Self::Online,
            AgentConnectionState::Incompatible => Self::Incompatible,
            AgentConnectionState::Error => Self::Error,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentCapabilitiesDto {
    pub powerpoint: bool,
    pub pdf: bool,
    pub video: bool,
    pub image: bool,
    pub file_transfer: bool,
    pub slide_sync: bool,
    pub slide_animations: bool,
    pub embedded_media: bool,
    #[serde(default)]
    pub embedded_media_mute: bool,
    pub raster_show: bool,
    pub video_show: bool,
    pub video_seek: bool,
    pub chairman_control: bool,
    pub chairman_ack: bool,
    pub native_action: bool,
    pub scene_control: bool,
    pub remote_materials: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentDto {
    pub agent_id: String,
    pub name: String,
    pub state: AgentConnectionStateDto,
    pub session_id: SessionId,
    pub protocol_version: u32,
    pub app_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ping_ms: Option<JsId>,
    pub last_error: String,
    pub capabilities: AgentCapabilitiesDto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticipationChangeDto {
    Enabling,
    Disabling,
}

/// Независимые состояния одного Agent для нового операторского интерфейса.
/// `connected`, `authorized`, `ready`, `show_enabled`, `participating` и
/// `showing` намеренно не свёрнуты в один boolean.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentParticipationDto {
    pub agent_id: String,
    pub name: String,
    pub connected: bool,
    pub authorized: bool,
    pub ready: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readiness_state: Option<ReadinessStateDto>,
    pub show_enabled: bool,
    pub participating: bool,
    pub showing: bool,
    pub close_pending: bool,
    pub close_confirmed: bool,
    pub close_unconfirmed: bool,
    /// Есть подтверждённое observation (active participant или retired lease).
    pub actual_state_known: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_change: Option<ParticipationChangeDto>,
    pub pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<PresentationPhaseDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_mode: Option<DisplayModeDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actual_display_mode: Option<DisplayModeDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_position: Option<PositionDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_slide: Option<u32>,
    pub playback_state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub embedded_muted_by_shape: BTreeMap<i32, bool>,
    #[serde(default)]
    pub embedded_media_mute: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub restore_available: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParticipationDto {
    pub revision: RevisionId,
    pub auto_plan_active: bool,
    /// Только Agent с ручным отличием от default (disabled/pending/error).
    pub disabled_agent_ids: Vec<String>,
    pub agents: Vec<AgentParticipationDto>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FleetDto {
    pub attached: bool,
    pub generation: GenerationId,
    pub server_running: bool,
    pub server_address: String,
    pub server_error: String,
    pub backpressure: bool,
    pub pending_forward: usize,
    pub event_overflows: JsId,
    pub agents: Vec<AgentDto>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncLifecycleDto {
    NeverStarted,
    Running,
    StopPending,
    ConfirmedStopped,
    Unconfirmed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncDto {
    pub active: bool,
    pub revision: RevisionId,
    pub lifecycle: SyncLifecycleDto,
    pub controller_generation: GenerationId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_generation: Option<GenerationId>,
    pub desired_materials: usize,
    pub active_transfers: usize,
    pub errors: usize,
    pub capable_agents: usize,
    pub online_agents: usize,
    pub known_agents: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub stop_posted: bool,
    pub stop_confirmed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioStateDto {
    Stopped,
    Playing,
    Paused,
    Stopping,
}

impl From<AudioState> for AudioStateDto {
    fn from(value: AudioState) -> Self {
        match value {
            AudioState::Stopped => Self::Stopped,
            AudioState::Playing => Self::Playing,
            AudioState::Paused => Self::Paused,
            AudioState::Stopping => Self::Stopping,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioTrackDto {
    pub id: JsId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioDto {
    pub revision: RevisionId,
    pub tracks: Vec<AudioTrackDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_id: Option<JsId>,
    pub state: AudioStateDto,
    pub position_seconds: u32,
    pub duration_seconds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_id: Option<JsId>,
    pub insert_state: AudioStateDto,
    pub insert_position_seconds: u32,
    pub insert_duration_seconds: u32,
    pub list: bool,
    pub repeat: bool,
    pub volume: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub can_seek: ReadinessDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerDto {
    pub countdown: bool,
    pub total_seconds: u32,
    pub elapsed_ms: JsId,
    pub remaining_ms: JsId,
    pub running: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneTargetDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmed: Option<SceneKindDto>,
    pub pending: bool,
    pub locally_closed: bool,
    pub unconfirmed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneDto {
    pub revision: RevisionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<SceneKindDto>,
    pub targets: BTreeMap<String, SceneTargetDto>,
    pub local_screen: ScreenDto,
    pub local_timer: TimerDto,
    pub pending: usize,
    pub unconfirmed: usize,
    pub errors: usize,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VinteoAvailabilityDto {
    Disabled,
    Unknown,
    Connecting,
    Online,
    Offline,
}

impl From<Availability> for VinteoAvailabilityDto {
    fn from(value: Availability) -> Self {
        match value {
            Availability::Disabled => Self::Disabled,
            Availability::Unknown => Self::Unknown,
            Availability::Connecting => Self::Connecting,
            Availability::Online => Self::Online,
            Availability::Offline => Self::Offline,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VinteoAuthStateDto {
    NotRequired,
    Unknown,
    Authenticating,
    Authenticated,
    Expired,
    Failed,
}

impl From<AuthState> for VinteoAuthStateDto {
    fn from(value: AuthState) -> Self {
        match value {
            AuthState::NotRequired => Self::NotRequired,
            AuthState::Unknown => Self::Unknown,
            AuthState::Authenticating => Self::Authenticating,
            AuthState::Authenticated => Self::Authenticated,
            AuthState::Expired => Self::Expired,
            AuthState::Failed => Self::Failed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VinteoCallStateDto {
    Unknown,
    Idle,
    Dialing,
    Ringing,
    Incoming,
    Connected,
    Disconnecting,
    Failed,
}

impl From<CallState> for VinteoCallStateDto {
    fn from(value: CallState) -> Self {
        match value {
            CallState::Unknown => Self::Unknown,
            CallState::Idle => Self::Idle,
            CallState::Dialing => Self::Dialing,
            CallState::Ringing => Self::Ringing,
            CallState::Incoming => Self::Incoming,
            CallState::Connected => Self::Connected,
            CallState::Disconnecting => Self::Disconnecting,
            CallState::Failed => Self::Failed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VinteoPendingDto {
    None,
    DialRequest,
    AwaitDial,
    HangUpRequest,
    AwaitHangUp,
    Reconcile,
}

impl From<PendingOp> for VinteoPendingDto {
    fn from(value: PendingOp) -> Self {
        match value {
            PendingOp::None => Self::None,
            PendingOp::DialRequest => Self::DialRequest,
            PendingOp::AwaitDial => Self::AwaitDial,
            PendingOp::HangUpRequest => Self::HangUpRequest,
            PendingOp::AwaitHangUp => Self::AwaitHangUp,
            PendingOp::Reconcile => Self::Reconcile,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VinteoDto {
    pub revision: RevisionId,
    pub generation: GenerationId,
    pub enabled: bool,
    pub base_url: String,
    pub username: String,
    pub insecure: bool,
    pub connection_timeout: String,
    pub request_timeout: String,
    pub poll_interval: String,
    pub call_protocol: String,
    pub favorites: Vec<FavoriteDto>,
    pub has_password: bool,
    pub has_stored_password: bool,
    pub has_session_password: bool,
    pub save_password: bool,
    pub password_prompt: bool,
    pub connected: bool,
    pub availability: VinteoAvailabilityDto,
    pub confirmed: bool,
    pub hardware_tested: bool,
    pub auth: VinteoAuthStateDto,
    pub call_state: VinteoCallStateDto,
    pub call_peer: String,
    pub call_participant: String,
    pub participants: usize,
    pub stale: bool,
    pub pending: VinteoPendingDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_elapsed_ms: Option<JsId>,
    pub unresolved_origins: usize,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub can_call: ReadinessDto,
    pub can_hang_up: ReadinessDto,
    pub can_check: ReadinessDto,
    pub can_acknowledge: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfflineExportStateDto {
    Idle,
    Planned,
    WaitingForRaster,
    ReadyToExport,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl From<OfflineExportState> for OfflineExportStateDto {
    fn from(value: OfflineExportState) -> Self {
        match value {
            OfflineExportState::Idle => Self::Idle,
            OfflineExportState::Planned => Self::Planned,
            OfflineExportState::WaitingForRaster => Self::WaitingForRaster,
            OfflineExportState::ReadyToExport => Self::ReadyToExport,
            OfflineExportState::Running => Self::Running,
            OfflineExportState::Done => Self::Done,
            OfflineExportState::Failed => Self::Failed,
            OfflineExportState::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfflineProgressDto {
    pub phase: String,
    pub done: usize,
    pub total: usize,
    pub bytes: JsId,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfflineDto {
    pub revision: RevisionId,
    pub generation: GenerationId,
    pub state: OfflineExportStateDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<PathBuf>,
    pub selected_materials: usize,
    pub include_original: bool,
    pub include_raster: bool,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<OfflineProgressDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub cancel_requested: bool,
    pub raster_ready: usize,
    pub raster_total: usize,
    pub import_supported: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecoveryDto {
    pub enabled: bool,
    pub prompt_available: bool,
    pub finish_pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chairman_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_item_id: Option<MaterialId>,
    pub write_disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_saved_at_unix_ms: Option<JsId>,
    pub tracking: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OperationStateDto {
    Running,
    Completed,
    Failed,
    Dispatched,
    Partial,
}

impl From<OperationState> for OperationStateDto {
    fn from(value: OperationState) -> Self {
        match value {
            OperationState::Running => Self::Running,
            OperationState::Completed => Self::Completed,
            OperationState::Failed => Self::Failed,
            OperationState::Dispatched => Self::Dispatched,
            OperationState::Partial => Self::Partial,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperationDto {
    pub id: OperationId,
    pub kind: String,
    pub label: String,
    pub state: OperationStateDto,
    pub message: String,
}

impl From<OperationView> for OperationDto {
    fn from(value: OperationView) -> Self {
        Self {
            id: OperationId::from_internal(value.id),
            kind: value.kind.to_string(),
            label: value.label,
            state: value.state.into(),
            message: value.message,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShutdownDto {
    /// Runtime thread завершился и опубликовал ShutdownReport. Само по себе не
    /// означает подтверждённого освобождения платформенных ресурсов.
    pub confirmed: bool,
    /// Все доступные подтверждения получены; `unconfirmed_reasons` пуст.
    pub resources_confirmed: bool,
    pub unconfirmed_reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_flush_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_save_error: Option<String>,
    pub cancelled_commands: usize,
    pub unflushed_forward_events: usize,
    pub playback_unconfirmed: bool,
    pub audio_release_confirmed: bool,
    pub sync_release_confirmed: bool,
    pub preview_requests_cancelled: usize,
    pub raster_plan_cancelled: bool,
    pub offline_export_state: OfflineExportStateDto,
    pub vinteo_release_confirmed: bool,
    pub vinteo_unresolved_operations: usize,
    pub scene_pending_targets: usize,
    pub scene_unconfirmed_targets: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeMetricsDto {
    pub iterations: JsId,
    pub commands: JsId,
    pub observations: JsId,
    pub deadline_fires: JsId,
    pub snapshots: JsId,
    pub event_gaps: JsId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceReadinessDto {
    pub can_start: ReadinessDto,
    pub can_close: ReadinessDto,
    pub can_next: ReadinessDto,
    pub can_previous: ReadinessDto,
    pub can_seek: ReadinessDto,
    pub can_restore: ReadinessDto,
    pub can_synchronize: ReadinessDto,
    pub can_call: ReadinessDto,
    pub can_hang_up: ReadinessDto,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApplicationSnapshotDto {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub revision: SnapshotRevision,
    pub lifecycle: RuntimeLifecycleDto,
    pub mode: AppModeDto,
    pub materials: MaterialsDto,
    pub event: EventDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_show: Option<ActiveShowDto>,
    pub selected_targets: Vec<String>,
    /// Авторитетная политика show_enabled и фактическое участие каждого Agent.
    pub participation: ParticipationDto,
    pub playback: PlaybackDto,
    pub navigation: NavigationDto,
    pub preview: PreviewDto,
    pub fleet: FleetDto,
    pub sync: SyncDto,
    pub audio: AudioDto,
    pub scene: SceneDto,
    pub vinteo: VinteoDto,
    pub offline: OfflineDto,
    pub recovery: RecoveryDto,
    #[serde(default)]
    pub emergency: Vec<EmergencyResetDto>,
    pub operations: Vec<OperationDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shutdown: Option<ShutdownDto>,
    pub readiness: InterfaceReadinessDto,
    pub metrics: RuntimeMetricsDto,
}

impl ApplicationApi {
    pub fn snapshot(&self) -> ApplicationSnapshotDto {
        let mut snapshot = application_snapshot_to_dto(&self.handle.snapshot());
        if self.handle.startup_failed().is_some() {
            snapshot.lifecycle = RuntimeLifecycleDto::StartupFailed;
        } else if self.handle.done_flag().load(std::sync::atomic::Ordering::SeqCst) {
            snapshot.lifecycle = if snapshot
                .shutdown
                .as_ref()
                .is_some_and(|shutdown| shutdown.resources_confirmed)
            {
                RuntimeLifecycleDto::Stopped
            } else {
                RuntimeLifecycleDto::Unconfirmed
            };
        }
        snapshot
    }

    pub fn snapshot_and_subscribe(
        self: &Arc<Self>,
        capacity: usize,
    ) -> crate::ApiResult<(ApplicationSnapshotDto, EventSubscription)> {
        if capacity == 0 || capacity > 1024 {
            return Err(crate::ApiError::invalid(
                "ёмкость подписки должна быть в диапазоне 1..=1024",
            ));
        }
        let (snapshot, cursor) = self.handle.snapshot_and_subscribe(capacity);
        let mut snapshot = application_snapshot_to_dto(&snapshot);
        if self.handle.startup_failed().is_some() {
            snapshot.lifecycle = RuntimeLifecycleDto::StartupFailed;
        }
        Ok((snapshot, self.subscription_from_cursor(cursor)))
    }
}

fn application_snapshot_to_dto(snapshot: &ApplicationSnapshot) -> ApplicationSnapshotDto {
    let now = Instant::now();
    let active_material_id = snapshot.show.active().and_then(|active| {
        snapshot
            .materials
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(&active.material.sha256))
            })
            .map(|material| material.id)
    });
    let active_show = snapshot.show.active().map(|show| ActiveShowDto {
        group_id: GroupId::from_u64(show.group_id),
        intent_seq: JsId::from_u64(show.intent_seq),
        material_id: active_material_id.map(JsId::from_u64),
        material_name: show.material.name.clone(),
        material_sha256: show.material.sha256.clone(),
        material_size: JsId::from_u64(show.material.size),
        kind: show.kind.map(material_kind_name).map(str::to_string),
        target: PositionDto::from_show(
            show.target_slide,
            show.target_click,
            show.target_click_count,
        ),
        total_slides: show.total_slides,
        closing: show.closing,
        restoring: show.restoring,
        restore_results: show
            .restore_results
            .clone()
            .into_iter()
            .map(|(agent_id, result)| (agent_id, result.into()))
            .collect(),
        participants: show
            .participants
            .values()
            .map(|participant| {
                let observed_position = participant.current_position.map(|position| {
                    PositionDto::from_show(
                        position,
                        participant.current_click,
                        participant.current_click_count,
                    )
                });
                (
                    participant.agent_id.clone(),
                    ParticipantDto {
                        agent_id: participant.agent_id.clone(),
                        session_id: SessionId::from_u64(participant.session_id),
                        show_id: ShowId::from_u64(participant.show_id),
                        display_mode: participant.display_mode.into(),
                        actual_display_mode: participant.actual_display_mode.map(Into::into),
                        online: participant.online,
                        phase: participant.phase.into(),
                        observed_position,
                        locally_closed: participant.locally_closed,
                        recovering: participant.recovery.is_some()
                            || participant.video_recovery.is_some(),
                        pending: participant.pending.is_some()
                            || participant.display_transition.is_some(),
                        slide_sync: participant.slide_sync,
                        animation_sync: participant.animation_sync,
                        native_action: participant.native_action,
                        video_seek: participant.video_seek,
                        embedded_media: participant.embedded_media,
                        embedded_media_mute: participant.embedded_media_mute,
                        error: participant
                            .error
                            .clone()
                            .or_else(|| participant.last_status_error.clone()),
                    },
                )
            })
            .collect(),
        retired_count: show.retired.len(),
        pending_confirmations: show.pending_confirmations,
        dispatch_failures: show.dispatch_failures,
        started_elapsed_ms: show
            .started_elapsed(now)
            .map(|elapsed| JsId::from_u64(duration_ms(elapsed))),
        platform_error: show
            .platform_error
            .clone()
            .or_else(|| show.last_effect_status.clone()),
        chairman_agent_id: match &show.control_source {
            presentator_application::show_coordinator::ControlSource::Chairman(agent_id) => {
                Some(agent_id.clone())
            }
            presentator_application::show_coordinator::ControlSource::Operator => show
                .chairman_transfer
                .as_ref()
                .map(|transfer| transfer.candidate.clone()),
        },
        chairman_status: match &show.control_source {
            presentator_application::show_coordinator::ControlSource::Chairman(agent_id) => {
                show.participants.get(agent_id).map(|participant| {
                    if !participant.online {
                        "unavailable"
                    } else if participant.recovery.is_some() {
                        "recovering"
                    } else {
                        "active"
                    }
                    .to_string()
                })
            }
            presentator_application::show_coordinator::ControlSource::Operator => show
                .chairman_transfer
                .as_ref()
                .map(|transfer| match transfer.phase {
                    presentator_application::show_coordinator::ChairmanTransferPhase::Failed => {
                        "failed"
                    }
                    _ => "assigning",
                }
                .to_string()),
        },
    });
    let playback = playback_to_dto(
        &snapshot.show.playback,
        &snapshot.show.playback_lifecycle,
        snapshot.show.forced_display_mode,
        now,
    );
    let preview = preview_to_dto(snapshot);
    let vinteo = vinteo_to_dto(snapshot, now);
    let navigation = navigation_to_dto(snapshot, &playback);
    let readiness = readiness_to_dto(snapshot, &navigation, &vinteo);
    ApplicationSnapshotDto {
        api_version: APPLICATION_API_VERSION,
        runtime_instance_id: RuntimeInstanceId::from_u64(snapshot.instance_id),
        revision: SnapshotRevision::from_u64(snapshot.revision),
        lifecycle: if let Some(shutdown) = &snapshot.shutdown {
            if shutdown_confirmation(shutdown).0 {
                RuntimeLifecycleDto::Stopped
            } else {
                // Runtime thread завершён, но платформенные ресурсы не
                // подтвердили освобождение. Не выдаём это за Stopped.
                RuntimeLifecycleDto::Unconfirmed
            }
        } else if snapshot.shutting_down {
            RuntimeLifecycleDto::ShuttingDown
        } else {
            RuntimeLifecycleDto::Running
        },
        mode: snapshot.mode.into(),
        materials: MaterialsDto {
            revision: RevisionId::from_u64(snapshot.materials.revision),
            items: snapshot
                .materials
                .materials
                .iter()
                .map(|material| material_to_dto(material, snapshot, active_material_id))
                .collect(),
            active_material_id: snapshot.materials.active_material.map(JsId::from_u64),
        },
        event: event_to_dto(snapshot),
        active_show,
        selected_targets: {
            let mut targets: Vec<_> = snapshot.show.selected_targets.iter().cloned().collect();
            targets.sort();
            targets
        },
        participation: participation_to_dto(snapshot),
        playback,
        navigation,
        preview,
        fleet: fleet_to_dto(snapshot),
        sync: sync_to_dto(snapshot),
        audio: audio_to_dto(snapshot),
        scene: scene_to_dto(snapshot),
        vinteo,
        offline: offline_to_dto(snapshot),
        recovery: RecoveryDto {
            enabled: snapshot.recovery.enabled,
            prompt_available: snapshot.recovery.prompt.is_some(),
            finish_pending: snapshot.recovery.finish_pending,
            load_error: snapshot.recovery.load_error.clone(),
            source_error: snapshot.recovery.source_error.clone(),
            chairman_hint: snapshot.recovery.chairman_hint.clone(),
            material_item_id: snapshot.recovery.material_item_id.map(JsId::from_u64),
            write_disabled: snapshot.recovery.write_disabled,
            store_error: snapshot.recovery.store_error.clone(),
            last_saved_at_unix_ms: snapshot.recovery.last_saved_at.map(JsId::from_u64),
            tracking: snapshot.recovery.tracking,
        },
        emergency: snapshot
            .show
            .emergency
            .iter()
            .cloned()
            .map(EmergencyResetDto::from)
            .collect(),
        operations: snapshot
            .operations
            .iter()
            .cloned()
            .map(OperationDto::from)
            .collect(),
        shutdown: snapshot.shutdown.as_ref().map(shutdown_to_dto),
        readiness,
        metrics: RuntimeMetricsDto {
            iterations: JsId::from_u64(snapshot.metrics.iterations),
            commands: JsId::from_u64(snapshot.metrics.commands),
            observations: JsId::from_u64(snapshot.metrics.observations),
            deadline_fires: JsId::from_u64(snapshot.metrics.deadline_fires),
            snapshots: JsId::from_u64(snapshot.metrics.snapshots),
            event_gaps: JsId::from_u64(snapshot.metrics.event_gaps),
        },
    }
}

fn material_to_dto(
    material: &MaterialView,
    snapshot: &ApplicationSnapshot,
    active_material_id: Option<u64>,
) -> MaterialDto {
    let status = match &material.status {
        PreparationStatus::Preparing => PreparationStatusDto::Preparing,
        PreparationStatus::Ready => PreparationStatusDto::Ready,
        PreparationStatus::Error(_) => PreparationStatusDto::Error,
        PreparationStatus::Cancelled => PreparationStatusDto::Cancelled,
    };
    MaterialDto {
        id: MaterialId::from_u64(material.id),
        revision: RevisionId::from_u64(material.revision),
        name: material.name.clone(),
        kind: material_kind_name(material.kind).to_string(),
        status,
        pages: u32::try_from(material.pages).unwrap_or(u32::MAX),
        repeat: material.repeat,
        sha256: material.sha256.clone(),
        size: material.size.map(JsId::from_u64),
        hash_generation: GenerationId::from_u64(material.hash_generation),
        native_ready: material.native_ready,
        raster_ready: material.raster_ready,
        raster_slides: material.raster_slides,
        transfer: TransferDto {
            status: material.transfer.into(),
            progress: material.transfer_progress,
            error: material.transfer_error.clone(),
        },
        agents: material
            .agents
            .iter()
            .map(|(id, readiness)| {
                (
                    id.clone(),
                    AgentReadinessDto::from_internal(readiness, material.transfer),
                )
            })
            .collect(),
        selected_for_preview: snapshot.preview.selected_material == Some(material.id),
        shown: active_material_id == Some(material.id),
    }
}

fn event_to_dto(snapshot: &ApplicationSnapshot) -> EventDto {
    let (state, state_error) = match &snapshot.event.state {
        EventState::Idle => (EventStateDto::Idle, None),
        EventState::Loading => (EventStateDto::Loading, None),
        EventState::Ready => (EventStateDto::Ready, None),
        EventState::Saving => (EventStateDto::Saving, None),
        EventState::Error(error) => (EventStateDto::Error, Some(error.clone())),
    };
    EventDto {
        revision: RevisionId::from_u64(snapshot.event.revision),
        event_id: JsId::from_u64(snapshot.event.event_id),
        name: snapshot.event.name.clone(),
        dirty: snapshot.event.dirty,
        saved_revision: RevisionId::from_u64(snapshot.event.saved_revision),
        state,
        state_error,
        selected_material_id: snapshot.event.active_material.map(JsId::from_u64),
    }
}

fn video_to_dto(video: Option<presentator_application::playback::VideoObservation>) -> Option<VideoTelemetryDto> {
    video.map(|video| VideoTelemetryDto {
        position_seconds: video.position,
        duration_seconds: video.duration,
        playing: video.playing,
        stopped: video.stopped,
        muted: video.muted,
        seek_available: video.seek_available,
    })
}

fn navigation_outcome_dto(
    navigation: &presentator_engine_api::NavigationIntentSnapshot,
) -> NavigationOutcomeDto {
    fn position(
        position: presentator_engine_api::NavigationPosition,
    ) -> NavigationPositionDto {
        NavigationPositionDto {
            slide: position.slide,
            step: position.step,
            step_count: position.step_count,
            animation_running: position.animation_running,
        }
    }
    use presentator_engine_api::{NavigationOutcome, NavigationSynchronization};
    let (source, source_agent_id, intent_id, source_sequence) = match &navigation.source {
        presentator_engine_api::NavigationIntentSource::Operator => {
            (Some("operator".into()), None, None, None)
        }
        presentator_engine_api::NavigationIntentSource::ChairmanExplicit {
            agent_id,
            intent_id,
            source_sequence,
        } => (
            Some("chairman_explicit".into()),
            Some(agent_id.clone()),
            Some(JsId::from_u64(*intent_id)),
            Some(JsId::from_u64(*source_sequence)),
        ),
    };
    NavigationOutcomeDto {
        operation_id: JsId::from_u64(navigation.operation_id),
        effect_id: JsId::from_u64(navigation.effect_id),
        engine_generation: JsId::from_u64(navigation.engine_generation),
        outcome: match navigation.outcome {
            NavigationOutcome::TriggerStarted => "trigger_started",
            NavigationOutcome::MediaActionApplied => "media_action_applied",
            NavigationOutcome::AnimationStarted => "animation_started",
            NavigationOutcome::AnimationCompleted => "animation_completed",
            NavigationOutcome::SlideChanged => "slide_changed",
            NavigationOutcome::PreviousStep => "previous_step",
            NavigationOutcome::Held => "held",
            NavigationOutcome::EndOfShow => "end_of_show",
            NavigationOutcome::Unsupported => "unsupported",
            NavigationOutcome::Failed => "failed",
            NavigationOutcome::Cancelled => "cancelled",
            NavigationOutcome::Unconfirmed => "unconfirmed",
        }
        .into(),
        before: position(navigation.before),
        after: position(navigation.after),
        native_action_count: navigation.native_action_count,
        synchronization: match navigation.synchronization {
            NavigationSynchronization::Pending => "pending",
            NavigationSynchronization::ActionSent => "action_sent",
            NavigationSynchronization::SlideObserved => "slide_observed",
            NavigationSynchronization::AnimationStepObserved => "animation_step_observed",
            NavigationSynchronization::VisualPhaseUnknown => "visual_phase_unknown",
            NavigationSynchronization::RequiresReconciliation => "requires_reconciliation",
            NavigationSynchronization::NotRequired => "not_required",
            NavigationSynchronization::Unconfirmed => "unconfirmed",
            NavigationSynchronization::Failed => "failed",
        }
        .into(),
        source,
        source_agent_id,
        intent_id,
        source_sequence,
        controller_sequence: (navigation.controller_sequence > 0)
            .then(|| JsId::from_u64(navigation.controller_sequence)),
        target_revision: (navigation.target_revision > 0)
            .then(|| JsId::from_u64(navigation.target_revision)),
    }
}

fn agent_navigation_dto(
    navigation: &presentator_engine_api::AgentNavigationSnapshot,
) -> AgentNavigationDto {
    use presentator_engine_api::AgentNavigationPhase;
    AgentNavigationDto {
        agent_id: navigation.agent_id.clone(),
        session_id: JsId::from_u64(navigation.session_id),
        show_id: JsId::from_u64(navigation.show_id),
        display_mode: navigation.display_mode.into(),
        operation_id: navigation.operation_id.map(JsId::from_u64),
        navigation_intent_id: navigation.navigation_intent_id.map(JsId::from_u64),
        phase: match navigation.phase {
            AgentNavigationPhase::Pending => "pending",
            AgentNavigationPhase::Queued => "queued",
            AgentNavigationPhase::ActionSent => "action_sent",
            AgentNavigationPhase::ActionCompleted => "action_completed",
            AgentNavigationPhase::SlideObserved => "slide_observed",
            AgentNavigationPhase::AnimationStepObserved => "animation_step_observed",
            AgentNavigationPhase::VisualPhaseUnknown => "visual_phase_unknown",
            AgentNavigationPhase::RequiresReconciliation => "requires_reconciliation",
            AgentNavigationPhase::Unconfirmed => "unconfirmed",
            AgentNavigationPhase::Failed => "failed",
            AgentNavigationPhase::Cancelled => "cancelled",
            AgentNavigationPhase::Offline => "offline",
            AgentNavigationPhase::NotRequired => "not_required",
        }
        .into(),
        queue_depth: navigation.queue_depth,
        target_slide: navigation.target_slide,
        observed: NavigationPositionDto {
            slide: navigation.observed.slide,
            step: navigation.observed.step,
            step_count: navigation.observed.step_count,
            animation_running: navigation.observed.animation_running,
        },
        semantic_native_mapping_known: navigation.semantic_native_mapping_known,
        requires_reconciliation: navigation.requires_reconciliation,
        visual_phase_unknown: navigation.visual_phase_unknown,
        correction_attempts: navigation.correction_attempts,
        last_outcome: navigation.last_outcome.clone(),
        last_ack_ms: navigation.last_ack_ms.map(JsId::from_u64),
    }
}

fn playback_to_dto(
    playback: &PlaybackSnapshot,
    lifecycle: &PlaybackLifecycleSnapshot,
    forced_display_mode: Option<DisplayMode>,
    now: Instant,
) -> PlaybackDto {
    if lifecycle.standalone {
        return PlaybackDto {
            group_id: GroupId::from_u64(lifecycle.group_id),
            material_id: lifecycle.material_id.map(JsId::from_u64),
            local_playback_enabled: lifecycle.enabled,
            material_sha256: lifecycle.material_sha256.clone(),
            engine: (lifecycle.engine != presentator_engine_api::EngineKind::None)
                .then(|| lifecycle.engine.label().to_string())
                .unwrap_or_else(|| match lifecycle.kind {
                    Some(presentator_core::material::MaterialKind::Video) => "video",
                    Some(presentator_core::material::MaterialKind::Pdf) => "pdf",
                    Some(presentator_core::material::MaterialKind::Image) => "image",
                    Some(presentator_core::material::MaterialKind::PowerPoint) => "native",
                    _ => "none",
                }
                .to_string()),
            engine_generation: EngineGeneration::from_u64(lifecycle.generation.0),
            authority_epoch: AuthorityEpoch::from_u64(0),
            phase: lifecycle.phase.into(),
            standalone: true,
            forced_display_mode: forced_display_mode.map(Into::into),
            pending_open: lifecycle.pending_open,
            closing: lifecycle.closing,
            suppressed: lifecycle.suppressed,
            desired: PositionDto::from_playback(lifecycle.position),
            observed: (lifecycle.phase == PlaybackPhase::Active)
                .then(|| PositionDto::from_playback(lifecycle.position)),
            video: video_to_dto(lifecycle.video),
            observed_elapsed_ms: None,
            pending_operations: playback.pending.len(),
            pending_local_navigation: Some(playback.pending_local_navigation),
            current_navigation: None,
            last_navigation: None,
            navigation_history: Vec::new(),
            agent_navigation: Vec::new(),
            error: lifecycle.error.clone(),
        };
    }
    PlaybackDto {
        group_id: GroupId::from_u64(playback.group_id),
        material_id: lifecycle.material_id.map(JsId::from_u64),
        local_playback_enabled: lifecycle.enabled,
        material_sha256: playback.material_sha256.clone(),
        engine: (lifecycle.engine != presentator_engine_api::EngineKind::None)
            .then(|| lifecycle.engine.label().to_string())
            .unwrap_or_else(|| playback.engine.label().to_string()),
        engine_generation: if lifecycle.generation.0 != 0 {
            EngineGeneration::from_u64(lifecycle.generation.0)
        } else {
            EngineGeneration::from_u64(playback.engine_generation.0)
        },
        authority_epoch: AuthorityEpoch::from_u64(playback.authority_epoch),
        phase: lifecycle.phase.into(),
        standalone: lifecycle.standalone,
        forced_display_mode: forced_display_mode.map(Into::into),
        pending_open: lifecycle.pending_open,
        closing: lifecycle.closing,
        suppressed: lifecycle.suppressed,
        desired: PositionDto::from_playback(playback.desired),
        observed: playback.operator_observed.map(PositionDto::from_playback),
        video: video_to_dto(lifecycle.video),
        observed_elapsed_ms: playback.operator_observed_at.map(|at| {
            JsId::from_u64(duration_ms(now.saturating_duration_since(at)))
        }),
        pending_operations: playback.pending.len(),
        pending_local_navigation: Some(playback.pending_local_navigation),
        current_navigation: playback.current_navigation.as_ref().map(navigation_outcome_dto),
        last_navigation: playback.last_navigation.as_ref().map(navigation_outcome_dto),
        navigation_history: playback.navigation_history.iter().map(navigation_outcome_dto).collect(),
        agent_navigation: playback.agent_navigation.iter().map(agent_navigation_dto).collect(),
        error: lifecycle
            .error
            .clone()
            .or_else(|| playback.engine_error.clone())
            .or_else(|| lifecycle.last_effect_status.clone()),
    }
}

fn navigation_to_dto(snapshot: &ApplicationSnapshot, playback: &PlaybackDto) -> NavigationDto {
    let active = snapshot.show.active();
    let (next, previous) = if let Some(active) = active {
        (
            if active.navigation.next {
                ReadinessDto::yes()
            } else {
                ReadinessDto::no(ReadinessReason::NavigationBoundary)
            },
            if active.navigation.prev {
                ReadinessDto::yes()
            } else {
                ReadinessDto::no(ReadinessReason::NavigationBoundary)
            },
        )
    } else if playback.phase == PlaybackPhaseDto::Active
        && (snapshot.show.playback.capabilities.navigation
            || (playback.standalone
                && matches!(playback.engine.as_str(), "native" | "native-powerpoint" | "ooxml-powerpoint" | "pdf")))
    {
        (ReadinessDto::yes(), ReadinessDto::yes())
    } else {
        (
            ReadinessDto::no(ReadinessReason::NoActiveShow),
            ReadinessDto::no(ReadinessReason::NoActiveShow),
        )
    };
    NavigationDto {
        next,
        previous,
        go_to: if active.is_some_and(|show| {
            matches!(show.kind, Some(MaterialKind::PowerPoint | MaterialKind::Pdf))
        }) || (playback.standalone
            && matches!(playback.engine.as_str(), "ooxml-powerpoint" | "pdf"))
        {
            ReadinessDto::yes()
        } else {
            ReadinessDto::no(ReadinessReason::Unsupported)
        },
        total_slides: snapshot.show.total_slides.or_else(|| {
            playback.material_id.as_ref().and_then(|id| {
                snapshot
                    .materials
                    .get(id.to_u64())
                    .map(|material| u32::try_from(material.pages).unwrap_or(u32::MAX))
                    .filter(|pages| *pages > 0)
            })
        }),
    }
}

fn preview_to_dto(snapshot: &ApplicationSnapshot) -> PreviewDto {
    let preview = &snapshot.preview;
    let mode = match preview.mode {
        presentator_application::preview::PreviewMode::None => PreviewModeDto::None,
        presentator_application::preview::PreviewMode::ActiveGroup => PreviewModeDto::ActiveGroup,
        presentator_application::preview::PreviewMode::Standalone => PreviewModeDto::Standalone,
        presentator_application::preview::PreviewMode::Selected => PreviewModeDto::Selected,
    };
    let resource = PreviewResourceRef::from_snapshot(snapshot);
    PreviewDto {
        revision: RevisionId::from_u64(preview.revision),
        generation: GenerationId::from_u64(preview.generation),
        mode,
        selected_material_id: preview.selected_material.map(JsId::from_u64),
        target_material_id: preview.material_id.map(JsId::from_u64),
        material_sha256: preview.sha256.clone(),
        name: preview.name.clone(),
        kind: preview.kind.map(material_kind_name).map(str::to_string),
        page: preview.target_slide,
        cache_ready: preview.cache_ready,
        ready: preview.ready,
        presented: preview.presented,
        error: preview.error.clone(),
        resource,
        thumbnails: preview
            .thumbnails
            .iter()
            .map(|thumbnail| ThumbnailMetadataDto {
                material_id: MaterialId::from_u64(thumbnail.item_id),
                name: thumbnail.name.clone(),
                kind: material_kind_name(thumbnail.kind).to_string(),
                sha256: thumbnail.sha256.clone(),
                expected_pages: thumbnail.expected,
                priority: match thumbnail.priority {
                    presentator_application::preview::PreviewPriority::Idle => {
                        PreviewPriorityDto::Idle
                    }
                    presentator_application::preview::PreviewPriority::Selected => {
                        PreviewPriorityDto::Selected
                    }
                    presentator_application::preview::PreviewPriority::Standalone => {
                        PreviewPriorityDto::Standalone
                    }
                    presentator_application::preview::PreviewPriority::ActiveGroup => {
                        PreviewPriorityDto::ActiveGroup
                    }
                },
            })
            .collect(),
    }
}

fn fleet_to_dto(snapshot: &ApplicationSnapshot) -> FleetDto {
    FleetDto {
        attached: snapshot.fleet.attached,
        generation: GenerationId::from_u64(snapshot.fleet.generation),
        server_running: snapshot.fleet.server_running,
        server_address: snapshot.fleet.server_address.clone(),
        server_error: snapshot.fleet.server_error.clone(),
        backpressure: snapshot.fleet.backpressure,
        pending_forward: snapshot.fleet.pending_forward,
        event_overflows: JsId::from_u64(snapshot.fleet.event_overflows),
        agents: snapshot
            .fleet
            .registry
            .agents()
            .iter()
            .map(|agent| AgentDto {
                agent_id: agent.agent_id.clone(),
                name: agent.name.clone(),
                state: agent.state.into(),
                session_id: SessionId::from_u64(agent.session_id),
                protocol_version: agent.protocol_version,
                app_version: agent.app_version.clone(),
                ping_ms: agent.ping_ms.map(JsId::from_u64),
                last_error: agent.last_error.clone(),
                capabilities: AgentCapabilitiesDto {
                    powerpoint: agent.capabilities.powerpoint
                        != presentator_fleet::protocol::Capability::Unavailable,
                    pdf: agent.capabilities.pdf,
                    video: agent.capabilities.video,
                    image: agent.capabilities.image,
                    file_transfer: agent.capabilities.file_transfer,
                    slide_sync: agent.capabilities.slide_sync,
                    slide_animations: agent.capabilities.slide_animations,
                    embedded_media: agent.capabilities.embedded_media,
                    embedded_media_mute: agent.capabilities.supports_embedded_media_mute(),
                    raster_show: agent.capabilities.supports_raster_show(),
                    video_show: agent.capabilities.video_show,
                    video_seek: agent.capabilities.video_seek,
                    chairman_control: agent.capabilities.supports_chairman_control(),
                    chairman_ack: agent.capabilities.supports_chairman_ack(),
                    native_action: agent.capabilities.supports_native_action(),
                    scene_control: agent.capabilities.scene_control,
                    remote_materials: agent
                        .capabilities
                        .remote_show_materials
                        .iter()
                        .map(|kind| material_kind_name(*kind).to_string())
                        .collect(),
                },
            })
            .collect(),
    }
}

fn participation_to_dto(snapshot: &ApplicationSnapshot) -> ParticipationDto {
    use std::collections::BTreeSet;

    let active = snapshot.show.active();
    let readiness_material = snapshot
        .materials
        .active_material
        .or(snapshot.preview.selected_material)
        .and_then(|id| snapshot.materials.get(id));
    let mut ids: BTreeSet<String> = snapshot
        .fleet
        .registry
        .agents()
        .iter()
        .map(|agent| agent.agent_id.clone())
        .collect();
    ids.extend(snapshot.participation.disabled.iter().cloned());
    ids.extend(snapshot.participation.targets.keys().cloned());
    let agents = ids
        .into_iter()
        .map(|agent_id| {
            let record = snapshot.fleet.registry.get(&agent_id);
            let policy = snapshot.participation.targets.get(&agent_id);
            let participant = active
                .and_then(|show| show.participants.get(&agent_id));
            let retired = snapshot
                .show
                .retired()
                .find(|retired| retired.participant.agent_id == agent_id);
            let retired_pending = retired.is_some_and(|retired| {
                retired.participant.phase
                    != presentator_fleet::protocol::PresentationPhase::Idle
            });
            let connected_online = record.is_some_and(|record| {
                record.state == presentator_fleet::registry::AgentConnectionState::Online
            });
            let close_confirmed = retired.is_none()
                && participant.is_none()
                && !snapshot.participation.show_enabled(&agent_id)
                && connected_online;
            let readiness = readiness_material.and_then(|material| {
                material
                    .agents
                    .get(&agent_id)
                    .map(|value| AgentReadinessDto::from_internal(value, material.transfer))
            });
            let observed_position = participant.and_then(|participant| {
                participant.current_position.map(|position| {
                    PositionDto::from_show(
                        position,
                        participant.current_click,
                        participant.current_click_count,
                    )
                })
            });
            // Только observed позиция. Target slide не выдаётся за факт.
            let current_slide = observed_position.as_ref().and_then(|position| position.slide);
            let video = participant.and_then(|participant| participant.video.status.as_ref());
            let phase = participant.map(|participant| participant.phase);
            let playback_state = match (phase, video) {
                (_, Some(video)) => format!("video:{:?}", video.state),
                (Some(phase), None) => format!("presentation:{phase:?}"),
                (None, None) => "not_participating".into(),
            };
            AgentParticipationDto {
                agent_id: agent_id.clone(),
                name: record
                    .map(|record| record.name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| agent_id.clone()),
                connected: record.is_some_and(|record| {
                    record.state == presentator_fleet::registry::AgentConnectionState::Online
                }),
                authorized: record.is_some_and(|record| {
                    record.state == presentator_fleet::registry::AgentConnectionState::Online
                        && record.session_id != 0
                }),
                ready: readiness.as_ref().is_some_and(|readiness| readiness.ready),
                readiness_state: readiness.as_ref().map(|readiness| readiness.state),
                show_enabled: snapshot.participation.show_enabled(&agent_id),
                participating: participant.is_some(),
                showing: phase == Some(presentator_fleet::protocol::PresentationPhase::Shown),
                close_pending: retired_pending
                    || participant.is_some_and(|participant| {
                        participant.recovery.is_some()
                            || participant.video_recovery.is_some()
                            || participant.pending.is_some()
                    }),
                close_confirmed,
                close_unconfirmed: retired.is_some_and(|retired| {
                    retired.participant.phase
                        != presentator_fleet::protocol::PresentationPhase::Idle
                        && !retired.participant.online
                }),
                actual_state_known: participant.is_some() || retired.is_some() || close_confirmed,
                pending_change: policy
                    .and_then(|policy| policy.pending)
                    .map(|pending| match pending {
                        presentator_application::participation::ParticipationChange::Enabling => {
                            ParticipationChangeDto::Enabling
                        }
                        presentator_application::participation::ParticipationChange::Disabling => {
                            ParticipationChangeDto::Disabling
                        }
                    })
                    .or_else(|| {
                        if retired_pending && !snapshot.participation.show_enabled(&agent_id) {
                            Some(ParticipationChangeDto::Disabling)
                        } else if participant.is_some_and(|participant| {
                            participant.recovery.is_some()
                                || participant.video_recovery.is_some()
                        }) && snapshot.participation.show_enabled(&agent_id)
                        {
                            Some(ParticipationChangeDto::Enabling)
                        } else {
                            None
                        }
                    }),
                pending: participant.is_some_and(|participant| {
                    participant.pending.is_some()
                        || participant.inflight.is_some()
                        || participant.recovery.is_some()
                        || participant.video_recovery.is_some()
                        || participant.display_transition.is_some()
                }) || policy.is_some_and(|policy| policy.pending.is_some())
                    || retired_pending,
                phase: phase
                    .map(Into::into)
                    .or_else(|| {
                        retired_pending.then_some(PresentationPhaseDto::Closing)
                    }),
                display_mode: participant.map(|participant| participant.display_mode.into()),
                actual_display_mode: participant
                    .and_then(|participant| participant.actual_display_mode)
                    .map(Into::into),
                current_position: observed_position,
                current_slide,
                playback_state,
                position_seconds: video.and_then(|video| video.position),
                muted: video.map(|video| video.muted_confirmed.unwrap_or(video.muted_desired)),
                embedded_muted_by_shape: participant.map(|participant| {
                    participant.current_media.as_ref().into_iter().flatten()
                        .filter_map(|media| media.muted.map(|muted| (media.shape_id, muted)))
                        .collect()
                }).unwrap_or_default(),
                embedded_media_mute: participant.is_some_and(|participant| participant.embedded_media_mute),
                error: participant
                    .and_then(|participant| {
                        participant
                            .error
                            .clone()
                            .or_else(|| participant.last_status_error.clone())
                    })
                    .or_else(|| {
                        retired.and_then(|retired| {
                            retired
                                .participant
                                .error
                                .clone()
                                .or_else(|| retired.participant.last_status_error.clone())
                        })
                    })
                    .or_else(|| policy.and_then(|policy| policy.last_error.clone())),
                restore_available: participant.is_some_and(|participant| {
                    participant.locally_closed
                        || participant.phase != presentator_fleet::protocol::PresentationPhase::Shown
                        || participant.recovery.is_some()
                        || participant.video_recovery.is_some()
                }),
            }
        })
        .collect();
    ParticipationDto {
        revision: RevisionId::from_u64(snapshot.participation.revision),
        auto_plan_active: snapshot.show.auto_plan,
        disabled_agent_ids: snapshot.participation.disabled.iter().cloned().collect(),
        agents,
    }
}

fn sync_to_dto(snapshot: &ApplicationSnapshot) -> SyncDto {
    let sync = &snapshot.sync;
    let worker = sync.snapshot.as_ref();
    SyncDto {
        active: sync.active,
        revision: RevisionId::from_u64(sync.revision),
        lifecycle: match sync.lifecycle {
            presentator_application::sync::SyncLifecycle::NeverStarted => {
                SyncLifecycleDto::NeverStarted
            }
            presentator_application::sync::SyncLifecycle::Running => SyncLifecycleDto::Running,
            presentator_application::sync::SyncLifecycle::StopPending => {
                SyncLifecycleDto::StopPending
            }
            presentator_application::sync::SyncLifecycle::ConfirmedStopped => {
                SyncLifecycleDto::ConfirmedStopped
            }
            presentator_application::sync::SyncLifecycle::Unconfirmed => {
                SyncLifecycleDto::Unconfirmed
            }
        },
        controller_generation: GenerationId::from_u64(sync.controller_generation),
        worker_generation: sync.worker_generation.map(GenerationId::from_u64),
        desired_materials: sync.desired.len(),
        active_transfers: worker.map_or(0, |worker| worker.active_transfers),
        errors: worker.map_or(0, |worker| worker.errors),
        capable_agents: worker.map_or(0, |worker| worker.capable_agents),
        online_agents: worker.map_or(0, |worker| worker.online_agents),
        known_agents: worker.map_or(0, |worker| worker.known_agents),
        last_error: sync.last_error.clone(),
        stop_posted: sync.stop_posted,
        stop_confirmed: sync.stop_confirmed,
    }
}

fn audio_to_dto(snapshot: &ApplicationSnapshot) -> AudioDto {
    let audio = &snapshot.audio;
    let seekable = if audio.info.insert.is_some() {
        audio.info.insert_dur > 0 && audio.info.insert_state != AudioState::Stopped
    } else {
        audio.info.current.is_some() && audio.info.dur > 0 && audio.info.state != AudioState::Stopped
    };
    AudioDto {
        revision: RevisionId::from_u64(audio.revision),
        tracks: audio
            .tracks
            .iter()
            .map(|track| AudioTrackDto {
                id: JsId::from_u64(track.id),
                name: track.name.clone(),
            })
            .collect(),
        current_id: audio.info.current.map(JsId::from_u64),
        state: audio.info.state.into(),
        position_seconds: audio.info.pos,
        duration_seconds: audio.info.dur,
        insert_state: audio.info.insert_state.into(),
        insert_position_seconds: audio.info.insert_pos,
        insert_duration_seconds: audio.info.insert_dur,
        insert_id: audio.info.insert.map(JsId::from_u64),
        list: audio.info.list,
        repeat: audio.info.repeat,
        volume: audio.info.volume,
        message: audio.message.clone(),
        can_seek: if seekable {
            ReadinessDto::yes()
        } else {
            ReadinessDto::no(ReadinessReason::NoActiveShow)
        },
    }
}

fn scene_to_dto(snapshot: &ApplicationSnapshot) -> SceneDto {
    let scene = &snapshot.scene;
    let elapsed = scene.local_timer.elapsed;
    let total_ms = u64::from(scene.local_timer.total).saturating_mul(1000);
    SceneDto {
        revision: RevisionId::from_u64(scene.revision),
        kind: scene.kind.map(Into::into),
        targets: scene
            .targets
            .iter()
            .map(|(agent_id, target)| {
                (
                    agent_id.clone(),
                    SceneTargetDto {
                        confirmed: target.confirmed.as_ref().map(|state| state.kind.into()),
                        pending: target.pending,
                        locally_closed: target.locally_closed,
                        unconfirmed: target.unconfirmed,
                        error: target.error.clone(),
                    },
                )
            })
            .collect(),
        local_screen: scene.local_screen.into(),
        local_timer: TimerDto {
            countdown: scene.local_timer.countdown,
            total_seconds: scene.local_timer.total,
            elapsed_ms: JsId::from_u64(elapsed),
            remaining_ms: JsId::from_u64(if scene.local_timer.countdown {
                total_ms.saturating_sub(elapsed)
            } else {
                0
            }),
            running: scene.local_timer.running,
        },
        pending: scene.pending,
        unconfirmed: scene.unconfirmed,
        errors: scene.errors,
        message: scene.message.clone(),
    }
}

fn vinteo_to_dto(snapshot: &ApplicationSnapshot, now: Instant) -> VinteoDto {
    let vinteo = &snapshot.vinteo;
    let can_call = match vinteo.can_dial() {
        Ok(()) => ReadinessDto::yes(),
        Err(_) if vinteo.pending.busy() => ReadinessDto::no(ReadinessReason::Busy),
        Err(_) if !vinteo.connected => ReadinessDto::no(ReadinessReason::NotConnected),
        Err(_) => ReadinessDto::no(ReadinessReason::Unsupported),
    };
    let can_hang_up = match vinteo.can_hangup() {
        Ok(()) => ReadinessDto::yes(),
        Err(_) if vinteo.pending.busy() => ReadinessDto::no(ReadinessReason::Busy),
        Err(_) => ReadinessDto::no(ReadinessReason::NoActiveShow),
    };
    let can_check = match vinteo.can_check() {
        Ok(()) => ReadinessDto::yes(),
        Err(_) if vinteo.pending.busy() => ReadinessDto::no(ReadinessReason::Busy),
        Err(_) => ReadinessDto::no(ReadinessReason::NotConnected),
    };
    VinteoDto {
        revision: RevisionId::from_u64(vinteo.revision),
        generation: GenerationId::from_u64(vinteo.generation),
        enabled: vinteo.enabled,
        base_url: vinteo.base_url.clone(),
        username: vinteo.username.clone(),
        insecure: vinteo.insecure,
        connection_timeout: vinteo.connection_timeout.clone(),
        request_timeout: vinteo.request_timeout.clone(),
        poll_interval: vinteo.poll_interval.clone(),
        call_protocol: vinteo.call_protocol.clone(),
        favorites: vinteo.favorites.iter().cloned().map(FavoriteDto::from).collect(),
        has_password: vinteo.has_password,
        has_stored_password: vinteo.has_stored_password,
        has_session_password: vinteo.has_session_password,
        save_password: vinteo.save_password,
        password_prompt: vinteo.password_prompt,
        connected: vinteo.connected,
        availability: vinteo.avail.into(),
        confirmed: vinteo.confirmed,
        hardware_tested: vinteo.hardware_tested,
        auth: vinteo.auth.into(),
        call_state: vinteo.call.into(),
        call_peer: vinteo.call_peer.clone(),
        call_participant: vinteo.call_participant.clone(),
        participants: vinteo.participants,
        stale: vinteo.call_fresh != Freshness::Fresh,
        pending: vinteo.pending.into(),
        pending_elapsed_ms: vinteo.pending_at.map(|at| {
            JsId::from_u64(duration_ms(now.saturating_duration_since(at)))
        }),
        unresolved_origins: vinteo.unresolved_origins,
        status: vinteo.status.clone(),
        error: vinteo.error.as_ref().map(|error| error.text.clone()),
        can_call,
        can_hang_up,
        can_check,
        can_acknowledge: vinteo.can_acknowledge,
    }
}

fn offline_to_dto(snapshot: &ApplicationSnapshot) -> OfflineDto {
    let offline = &snapshot.offline_export;
    OfflineDto {
        revision: RevisionId::from_u64(offline.revision),
        generation: GenerationId::from_u64(offline.generation),
        state: offline.state.into(),
        destination: offline.plan.as_ref().map(|plan| plan.destination.clone()),
        selected_materials: offline.plan.as_ref().map_or(0, |plan| plan.materials.len()),
        include_original: offline.plan.as_ref().is_some_and(|plan| plan.include_original),
        include_raster: offline.plan.as_ref().is_some_and(|plan| plan.include_raster),
        warnings: offline.warnings.clone(),
        progress: offline.progress.as_ref().map(|progress| OfflineProgressDto {
            phase: progress.phase.clone(),
            done: progress.done,
            total: progress.total,
            bytes: JsId::from_u64(progress.bytes),
            message: progress.message.clone(),
        }),
        error: offline.error.clone(),
        cancel_requested: offline.cancel_requested,
        raster_ready: offline.raster_ready,
        raster_total: offline.raster_total,
        import_supported: false,
    }
}

fn shutdown_unconfirmed_reasons(shutdown: &ShutdownReport) -> Vec<String> {
    let mut reasons = Vec::new();
    if shutdown.flush_error.is_some() {
        reasons.push("recovery_flush_failed".into());
    }
    if shutdown.material_save_error.is_some() {
        reasons.push("material_save_failed".into());
    }
    if shutdown.playback.unconfirmed {
        reasons.push("playback_resources_unconfirmed".into());
    }
    if matches!(
        shutdown.sync.lifecycle,
        presentator_application::sync::SyncLifecycle::Unconfirmed
    ) || (shutdown.sync.was_active && !shutdown.sync.release_confirmed)
    {
        reasons.push("sync_worker_unconfirmed".into());
    }
    if shutdown.audio.tracks > 0 && !shutdown.audio.release_confirmed {
        // Audio engine не выдаёт подтверждение освобождения libmpv. Это
        // ограничение не скрывается: shutdown остаётся Unconfirmed.
        reasons.push("audio_release_unconfirmed".into());
    }
    if matches!(
        shutdown.vinteo.lifecycle,
        presentator_application::vinteo::VinteoLifecycle::Unconfirmed
            | presentator_application::vinteo::VinteoLifecycle::Running
            | presentator_application::vinteo::VinteoLifecycle::StopPending
    ) || shutdown.vinteo.pending_operation
        || shutdown.vinteo.unresolved_operations > 0
    {
        reasons.push("vinteo_release_unconfirmed".into());
    }
    if shutdown.scene.pending_targets > 0 || shutdown.scene.unconfirmed_targets > 0 {
        reasons.push("scene_targets_unconfirmed".into());
    }
    reasons
}

fn shutdown_confirmation(shutdown: &ShutdownReport) -> (bool, Vec<String>) {
    let reasons = shutdown_unconfirmed_reasons(shutdown);
    (reasons.is_empty(), reasons)
}

fn shutdown_to_dto(shutdown: &ShutdownReport) -> ShutdownDto {
    let (resources_confirmed, unconfirmed_reasons) = shutdown_confirmation(shutdown);
    ShutdownDto {
        confirmed: true,
        resources_confirmed,
        unconfirmed_reasons,
        recovery_flush_error: shutdown.flush_error.clone(),
        material_save_error: shutdown.material_save_error.clone(),
        cancelled_commands: shutdown.cancelled_commands,
        unflushed_forward_events: shutdown.unflushed_forward_events,
        playback_unconfirmed: shutdown.playback.unconfirmed,
        audio_release_confirmed: shutdown.audio.release_confirmed,
        sync_release_confirmed: shutdown.sync.release_confirmed,
        preview_requests_cancelled: shutdown.preview_requests_cancelled,
        raster_plan_cancelled: shutdown.raster_plan_cancelled,
        offline_export_state: shutdown.offline_export_state.into(),
        vinteo_release_confirmed: shutdown.vinteo.release_confirmed,
        vinteo_unresolved_operations: shutdown.vinteo.unresolved_operations,
        scene_pending_targets: shutdown.scene.pending_targets,
        scene_unconfirmed_targets: shutdown.scene.unconfirmed_targets,
    }
}

fn readiness_to_dto(
    snapshot: &ApplicationSnapshot,
    navigation: &NavigationDto,
    vinteo: &VinteoDto,
) -> InterfaceReadinessDto {
    let has_ready_material = snapshot.materials.materials.iter().any(|material| {
        material.ready()
            && matches!(
                material.kind,
                MaterialKind::PowerPoint | MaterialKind::Pdf | MaterialKind::Image | MaterialKind::Video
            )
    });
    let can_start = if snapshot.recovery_blocks_show() {
        ReadinessDto::no(ReadinessReason::RecoveryPending)
    } else if !has_ready_material {
        ReadinessDto::no(ReadinessReason::NoReadyMaterial)
    } else if snapshot.show.closing || snapshot.show.playback_lifecycle.closing {
        ReadinessDto::no(ReadinessReason::Closing)
    } else {
        // Agent, Fleet и legacy local_playback_enabled не ограничивают запуск
        // готового материала во встроенном проигрывателе.
        ReadinessDto::yes()
    };
    let can_close = if snapshot.show.active().is_some()
        || !snapshot.show.retired.is_empty()
        || snapshot.show.playback_lifecycle.phase != PlaybackPhase::Idle
    {
        ReadinessDto::yes()
    } else {
        ReadinessDto::no(ReadinessReason::NoActiveShow)
    };
    let can_seek = if (snapshot.show.playback.capabilities.seek
        || (snapshot.show.playback_lifecycle.standalone
            && snapshot.show.playback_lifecycle.kind == Some(MaterialKind::Video)))
        && snapshot.show.playback_lifecycle.phase == PlaybackPhase::Active
    {
        ReadinessDto::yes()
    } else {
        ReadinessDto::no(ReadinessReason::Unsupported)
    };
    let can_restore = if snapshot.show.active().is_some_and(|show| {
        !show.participants.is_empty() && !show.restoring
    }) {
        ReadinessDto::yes()
    } else if snapshot.show.restoring {
        ReadinessDto::no(ReadinessReason::Busy)
    } else {
        ReadinessDto::no(ReadinessReason::NoActiveShow)
    };
    let can_synchronize = if snapshot.show.active().is_some_and(|show| !show.closing) {
        ReadinessDto::yes()
    } else if snapshot.show.closing {
        ReadinessDto::no(ReadinessReason::Closing)
    } else {
        ReadinessDto::no(ReadinessReason::NoActiveShow)
    };
    InterfaceReadinessDto {
        can_start,
        can_close,
        can_next: navigation.next.clone(),
        can_previous: navigation.previous.clone(),
        can_seek,
        can_restore,
        can_synchronize,
        can_call: vinteo.can_call.clone(),
        can_hang_up: vinteo.can_hang_up.clone(),
    }
}

fn duration_ms(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}


#[cfg(test)]
#[test]
fn operator_snapshot_fields() {
    let mut snapshot = ApplicationSnapshot::initial(
        1, AppMode::Controller, Default::default(), Default::default(),
    );
    snapshot.audio.info.insert = Some(u64::MAX);
    snapshot.audio.info.insert_pos = 3;
    snapshot.audio.info.insert_dur = 7;
    snapshot.audio.info.insert_state = AudioState::Playing;
    snapshot.vinteo.connection_timeout = "1.5".into();
    snapshot.vinteo.request_timeout = "19".into();
    snapshot.vinteo.poll_interval = "8".into();
    snapshot.vinteo.insecure = true;
    let result = application_snapshot_to_dto(&snapshot);
    let value = serde_json::to_value(result).unwrap();
    assert_eq!(value["audio"]["insert_id"], u64::MAX.to_string());
    assert_eq!(value["audio"]["insert_position_seconds"], 3);
    assert_eq!(value["audio"]["insert_duration_seconds"], 7);
    assert_eq!(value["audio"]["can_seek"]["available"], true);
    assert_eq!(value["vinteo"]["connection_timeout"], "1.5");
    assert_eq!(value["vinteo"]["request_timeout"], "19");
    assert_eq!(value["vinteo"]["poll_interval"], "8");
    assert_eq!(value["vinteo"]["insecure"], true);
    assert!(value["vinteo"].get("password").is_none());
}

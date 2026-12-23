use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use presentator_application::commands::{AppCommand, ShowCommand};
use presentator_application::effects::{
    EffectStatus, PlatformEffect, PlatformEffectResult,
};
use presentator_application::material_runtime::MaterialEffect;
use presentator_application::runtime::ApplicationHandle;
use presentator_core::interactive::{
    EmbeddedMedia, ExternalLinkKind, InteractiveRegion, InteractiveRegionId, InteractiveTrigger,
    MediaIdentity, TriggerIdentity,
};
use crate::commands::MediaControlDto;
use serde::{Deserialize, Serialize};

use crate::identity::{EffectId, GenerationId, GroupId, JsId};

const MAX_PENDING_RESULTS: usize = 128;
const MAX_RESULTS_PER_EFFECT: usize = 16;

pub use presentator_application::audio::{AudioPort, AudioPortFactory};
pub use presentator_core::{Clock, SecretProtector};
pub use presentator_storage::ports::{
    ConfigFileLockProvider, FileLockProvider, FileSafety,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedEffectIdentity {
    pub effect_id: EffectId,
    pub generation: GenerationId,
    pub group_id: GroupId,
    pub material_sha256: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_remaining_ms: Option<JsId>,
}

pub fn effect_identity(effect: &PlatformEffect, now: Instant) -> TrustedEffectIdentity {
    let (group_id, material_sha256) = match effect {
        PlatformEffect::CloseLocalGroup {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::VideoControl {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::SceneMaterialStarted {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalOpen {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalClose {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalStep {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalMediaControl {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalRebind {
            group_id,
            material_sha256,
            ..
        }
        | PlatformEffect::LocalVideoControl {
            group_id,
            material_sha256,
            ..
        } => (*group_id, material_sha256.clone()),
    };
    TrustedEffectIdentity {
        effect_id: EffectId::from_u64(effect.id()),
        generation: GenerationId::from_u64(effect.generation()),
        group_id: GroupId::from_u64(group_id),
        material_sha256,
        kind: effect.kind().to_string(),
        deadline_remaining_ms: Some(JsId::from_u64(
            u64::try_from(
                effect
                    .expires_at()
                    .saturating_duration_since(now)
                    .as_millis(),
            )
            .unwrap_or(u64::MAX),
        )),
    }
}

pub enum TrustedResult {
    Platform(AppCommand),
    Material(AppCommand),
}

#[derive(Default)]
pub struct TrustedExecution {
    pub results: Vec<TrustedResult>,
}

impl TrustedExecution {
    pub fn deferred() -> Self {
        Self::default()
    }

    pub fn with_results(results: Vec<TrustedResult>) -> Self {
        Self { results }
    }
}

/// Вызывается только на назначенном platform thread. Executor владеет своими
/// COM/HWND/media resources; dispatcher не переносит их на async worker.
pub trait PlatformEffectExecutor: Send {
    fn execute(&mut self, effect: PlatformEffect) -> TrustedExecution;
}

/// Preparation/hash workers возвращают identity-aware terminal commands через
/// тот же ApplicationHandle. Обычный frontend этот trait не реализует.
pub trait MaterialEffectExecutor: Send {
    fn execute(&mut self, effect: MaterialEffect) -> TrustedExecution;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectPumpReport {
    pub platform_effects: usize,
    pub material_effects: usize,
    pub delivered_results: usize,
    pub pending_results: usize,
}

pub struct TrustedEffectDispatcher {
    handle: Arc<ApplicationHandle>,
    platform: Box<dyn PlatformEffectExecutor>,
    material: Box<dyn MaterialEffectExecutor>,
    pending: VecDeque<TrustedResult>,
}

impl TrustedEffectDispatcher {
    pub fn new(
        handle: Arc<ApplicationHandle>,
        platform: Box<dyn PlatformEffectExecutor>,
        material: Box<dyn MaterialEffectExecutor>,
    ) -> Self {
        Self {
            handle,
            platform,
            material,
            pending: VecDeque::new(),
        }
    }

    /// Неблокирующий шаг назначенного adapter thread. React render/Tauri IPC
    /// не участвуют в scheduling. Effects забираются строго по одному и только
    /// когда terminal backlog пуст: уже извлечённый effect не может быть
    /// потерян из-за Busy при отправке результата.
    pub fn pump(&mut self, limit: usize) -> EffectPumpReport {
        let mut report = EffectPumpReport::default();
        self.flush_pending(&mut report);
        if !self.pending.is_empty() {
            report.pending_results = self.pending.len();
            return report;
        }
        let limit = limit.clamp(1, 32);

        let mut platform_done = 0usize;
        while platform_done < limit && self.pending.is_empty() {
            let mut drained = self.handle.drain_platform_effects(1);
            let Some(effect) = drained.pop() else { break };
            platform_done += 1;
            report.platform_effects += 1;
            // Cancellation/identity/deadline проверяются непосредственно перед
            // фактическим исполнением, после извлечения из runtime queue.
            let cancelled = self.handle.take_effect_cancelled(effect.id());
            let expired = Instant::now() >= effect.expires_at();
            if cancelled || expired {
                self.pending.push_back(TrustedResult::Platform(AppCommand::Show(
                    ShowCommand::EffectResult(PlatformEffectResult {
                        id: effect.id(),
                        generation: effect.generation(),
                        status: EffectStatus::Cancelled,
                        error: Some(if cancelled {
                            "effect cancelled before execution".into()
                        } else {
                            "effect deadline expired before execution".into()
                        }),
                    }),
                )));
            } else {
                let execution = self.platform.execute(effect);
                self.enqueue_execution(execution);
            }
            self.flush_pending(&mut report);
        }

        let mut material_done = 0usize;
        while material_done < limit && self.pending.is_empty() {
            let mut drained = self.handle.drain_material_effects(1);
            let Some(effect) = drained.pop() else { break };
            material_done += 1;
            report.material_effects += 1;
            // MaterialRuntime сам проверяет generation/identity по terminal
            // command; adapter не создаёт второй очереди.
            let execution = self.material.execute(effect);
            self.enqueue_execution(execution);
            self.flush_pending(&mut report);
        }
        report.pending_results = self.pending.len();
        report
    }

    fn enqueue_execution(&mut self, mut execution: TrustedExecution) {
        if execution.results.len() > MAX_RESULTS_PER_EFFECT {
            presentator_diagnostics::jlog!(
                "[ApplicationApi] adapter_result_contract_violation count={} limit={MAX_RESULTS_PER_EFFECT}; results_rejected",
                execution.results.len()
            );
            execution.results.clear();
        }
        let available = MAX_PENDING_RESULTS.saturating_sub(self.pending.len());
        if execution.results.len() > available {
            // Contract violation: один adapter вернул больше terminal outcomes,
            // чем допускает bounded backlog. Лишние результаты не исполняются
            // повторно; runtime всё равно применит deadline/reconciliation.
            presentator_diagnostics::jlog!(
                "[ApplicationApi] pending_result_limit count={} available={} limit={MAX_PENDING_RESULTS}; excess_rejected",
                execution.results.len(),
                available
            );
            execution.results.truncate(available);
        }
        self.pending.extend(execution.results);
    }

    fn flush_pending(&mut self, report: &mut EffectPumpReport) {
        loop {
            let Some(result) = self.pending.pop_front() else { break };
            let delivered = match result {
                TrustedResult::Platform(command) => self
                    .handle
                    .try_submit_retain(command)
                    .map(|_| ())
                    .map_err(|(error, command)| {
                        (error, TrustedResult::Platform(command))
                    }),
                TrustedResult::Material(command) => self
                    .handle
                    .try_submit_material_result(command)
                    .map(|_| ())
                    .map_err(|(error, command)| {
                        (error, TrustedResult::Material(command))
                    }),
            };
            match delivered {
                Ok(()) => report.delivered_results += 1,
                Err((_error, result)) => {
                    self.pending.push_front(result);
                    break;
                }
            }
        }
    }
}

/// Ограниченный исполнительный контракт OOXML player. JavaScript не получает
/// AppCommand и не выбирает EffectStatus: trusted bridge сопоставляет observation
/// с ранее выданной операцией и сам формирует внутренний terminal result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OoxmlPlayerAction {
    Open,
    Close,
    Next,
    Previous,
    GoToSlide,
    ActivateTrigger,
    MediaControl,
    Rebind,
}

impl OoxmlPlayerAction {
    pub fn replay_on_player_change(self) -> bool {
        matches!(self, Self::Open | Self::Close | Self::Rebind)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OoxmlPlayerPhase {
    Loading,
    Ready,
    Playing,
    Closing,
    Closed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OoxmlOperationOutcome {
    Completed,
    Failed,
    Cancelled,
    Busy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OoxmlCapability {
    Supported,
    Partial,
    Unsupported,
    NotVerified,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OoxmlCapabilities {
    pub render: OoxmlCapability,
    pub basic_navigation: OoxmlCapability,
    pub animation_playback: OoxmlCapability,
    pub animation_step_completion: OoxmlCapability,
    pub previous_step: OoxmlCapability,
    pub go_to_slide: OoxmlCapability,
    pub embedded_media: OoxmlCapability,
    pub internal_hyperlinks: OoxmlCapability,
    pub triggers: OoxmlCapability,
}

impl Default for OoxmlCapabilities {
    fn default() -> Self {
        Self {
            render: OoxmlCapability::Supported,
            basic_navigation: OoxmlCapability::Supported,
            animation_playback: OoxmlCapability::Supported,
            animation_step_completion: OoxmlCapability::Supported,
            previous_step: OoxmlCapability::Partial,
            go_to_slide: OoxmlCapability::Supported,
            embedded_media: OoxmlCapability::Partial,
            internal_hyperlinks: OoxmlCapability::Supported,
            triggers: OoxmlCapability::Supported,
        }
    }
}

fn default_operation_authority() -> crate::identity::AuthorityEpoch {
    crate::identity::AuthorityEpoch::from_u64(0)
}

fn default_show_id() -> crate::identity::ShowId {
    crate::identity::ShowId::from_u64(0)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OoxmlPlayerOperation {
    pub effect_id: EffectId,
    /// Authority, при которой Controller создал именно эту operation.
    #[serde(default = "default_operation_authority")]
    pub authority_epoch: crate::identity::AuthorityEpoch,
    pub action: OoxmlPlayerAction,
    pub engine_generation: GenerationId,
    pub group_id: GroupId,
    #[serde(default = "default_show_id")]
    pub show_id: crate::identity::ShowId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_group_id: Option<GroupId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_id: Option<crate::identity::MaterialId>,
    pub material_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_slide: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_click: Option<i32>,
    #[serde(default)]
    pub suppress_auto_media: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<TriggerIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_control: Option<MediaControlDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standalone: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlPlayerAttachRequest {
    pub api_version: u32,
    pub runtime_instance_id: crate::identity::RuntimeInstanceId,
    pub engine_generation: GenerationId,
    pub group_id: GroupId,
    pub material_id: crate::identity::MaterialId,
    pub material_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OoxmlPlayerSession {
    pub player_instance: String,
    pub authority_epoch: crate::identity::AuthorityEpoch,
    #[serde(default = "default_show_id")]
    pub show_id: crate::identity::ShowId,
    pub restore_slide: Option<u32>,
    pub restore_click: Option<i32>,
    pub operations: Vec<OoxmlPlayerOperation>,
    pub capabilities: OoxmlCapabilities,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interactive_regions: Vec<InteractiveRegion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interactive_triggers: Vec<InteractiveTrigger>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embedded_media: Vec<EmbeddedMedia>,
    #[serde(default)]
    pub probe_hyperlinks: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlPlayerInteractionRequest {
    pub api_version: u32,
    pub runtime_instance_id: crate::identity::RuntimeInstanceId,
    pub player_instance: String,
    pub activation_id: String,
    pub engine_generation: GenerationId,
    pub group_id: GroupId,
    pub show_id: crate::identity::ShowId,
    pub authority_epoch: crate::identity::AuthorityEpoch,
    pub region: InteractiveRegionId,
    #[serde(default)]
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlPlayerTriggerRequest {
    pub api_version: u32,
    pub runtime_instance_id: crate::identity::RuntimeInstanceId,
    pub player_instance: String,
    pub activation_id: String,
    pub engine_generation: GenerationId,
    pub group_id: GroupId,
    pub show_id: crate::identity::ShowId,
    pub authority_epoch: crate::identity::AuthorityEpoch,
    pub trigger: TriggerIdentity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlPlayerMediaRequest {
    pub api_version: u32,
    pub runtime_instance_id: crate::identity::RuntimeInstanceId,
    pub player_instance: String,
    pub activation_id: String,
    pub engine_generation: GenerationId,
    pub group_id: GroupId,
    pub show_id: crate::identity::ShowId,
    pub authority_epoch: crate::identity::AuthorityEpoch,
    pub media: MediaIdentity,
    pub control: MediaControlDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OoxmlMediaObservation {
    pub media: MediaIdentity,
    pub control: MediaControlDto,
    pub playing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OoxmlInteractionStatus {
    Accepted,
    Duplicate,
    Held,
    ConfirmationRequired,
    Blocked,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OoxmlInteractionResult {
    pub status: OoxmlInteractionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_kind: Option<ExternalLinkKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlProbeRegion {
    pub shape_id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide_number: Option<u32>,
    pub matched: bool,
    pub action: String,
    pub target: String,
    pub text: String,
    pub x: f64,
    pub y: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<TriggerIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<MediaIdentity>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlProbeRegionsRequest {
    pub api_version: u32,
    pub runtime_instance_id: crate::identity::RuntimeInstanceId,
    pub player_instance: String,
    pub regions: Vec<OoxmlProbeRegion>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlPlayerRequest {
    pub api_version: u32,
    pub runtime_instance_id: crate::identity::RuntimeInstanceId,
    pub player_instance: String,
}

/// Результат физического cleanup конкретного frontend player. Это отдельный
/// аргумент внутреннего detach IPC, а не новое поле Application API v1 request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum OoxmlPlayerCleanup {
    Released,
    Failed { error: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OoxmlPlayerObservation {
    pub api_version: u32,
    pub runtime_instance_id: crate::identity::RuntimeInstanceId,
    pub player_instance: String,
    pub material_id: crate::identity::MaterialId,
    pub material_sha256: String,
    pub engine_generation: GenerationId,
    pub group_id: GroupId,
    pub authority_epoch: crate::identity::AuthorityEpoch,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect_id: Option<EffectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_outcome: Option<OoxmlOperationOutcome>,
    pub phase: OoxmlPlayerPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_slide: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_slides: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_step: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_count: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation_running: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub navigation: Option<presentator_engine_api::NavigationObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<TriggerIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<OoxmlMediaObservation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

//! Чистая policy согласования одного Agent. Проекции создаются из
//! ShowCoordinator/AgentSession, а исполнение остаётся в ShowRuntime.

use std::hash::{Hash, Hasher};
use std::time::Instant;

use presentator_core::material::{DisplayMode, MaterialKind, ShowPosition};
use presentator_fleet::protocol::{FileMeta, PresentationPhase, VideoStatus};

pub const MAX_AUTOMATIC_RECOVERY_ATTEMPTS: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowIntent {
    Open,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryPermission {
    Automatic,
    ExplicitOnly,
    Forbidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationGoal {
    NotApplicable,
    SlideOnly,
    NativeClick(i32),
    SemanticStep(i32),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesiredShowState {
    pub runtime_instance: u64,
    pub agent_id: String,
    pub group_id: u64,
    pub show_id: u64,
    pub material: FileMeta,
    pub material_kind: Option<MaterialKind>,
    pub position: ShowPosition,
    pub semantic_step: Option<i32>,
    pub animation: AnimationGoal,
    pub display_mode: DisplayMode,
    pub participates: bool,
    pub intent: ShowIntent,
    pub recovery: RecoveryPermission,
    pub intent_revision: u64,
    pub reset_epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObservationConfidence {
    Unknown,
    Known,
    Pending,
    Unconfirmed,
    Failed,
    Offline,
    Confirmed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ReconciliationCapabilities {
    pub absolute_position: bool,
    pub absolute_native_click: bool,
    pub display_transition: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ObservedAgentState {
    pub agent_id: String,
    pub session_id: u64,
    pub session_authority: bool,
    pub confidence: ObservationConfidence,
    pub show_id: Option<u64>,
    pub material: Option<FileMeta>,
    pub actual_display_mode: Option<DisplayMode>,
    pub phase: PresentationPhase,
    pub position: Option<ShowPosition>,
    pub native_click: Option<i32>,
    pub semantic_step: Option<i32>,
    pub semantic_animation_running: Option<bool>,
    pub video: Option<VideoStatus>,
    pub last_accepted_state_seq: u64,
    pub active_operations: Vec<u64>,
    pub error: Option<String>,
    pub capabilities: ReconciliationCapabilities,
}

impl ObservedAgentState {
    /// Содержательная revision observation. Heartbeat и state_seq сюда не входят.
    pub fn meaningful_revision(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.agent_id.hash(&mut hasher);
        self.session_id.hash(&mut hasher);
        self.session_authority.hash(&mut hasher);
        self.confidence.hash(&mut hasher);
        self.show_id.hash(&mut hasher);
        if let Some(material) = &self.material {
            material.sha256.to_ascii_lowercase().hash(&mut hasher);
            material.size.hash(&mut hasher);
        } else {
            None::<u8>.hash(&mut hasher);
        }
        self.actual_display_mode.map(|mode| mode.label()).hash(&mut hasher);
        (self.phase as u8).hash(&mut hasher);
        self.position.map(|position| match position {
            ShowPosition::Indexed(index) => (0u8, index),
            ShowPosition::Single => (1, 0),
            ShowPosition::NotApplicable => (2, 0),
        }).hash(&mut hasher);
        self.native_click.hash(&mut hasher);
        self.semantic_step.hash(&mut hasher);
        self.semantic_animation_running.hash(&mut hasher);
        if let Some(video) = &self.video {
            video.generation.hash(&mut hasher);
            video.show_id.hash(&mut hasher);
            video.material_sha256.to_ascii_lowercase().hash(&mut hasher);
            (video.state as u8).hash(&mut hasher);
            video.duration.map(f64::to_bits).hash(&mut hasher);
            video.position.map(f64::to_bits).hash(&mut hasher);
            video.muted_confirmed.hash(&mut hasher);
            video.playback_error.hash(&mut hasher);
        } else {
            None::<u8>.hash(&mut hasher);
        }
        self.error.hash(&mut hasher);
        self.capabilities.hash(&mut hasher);
        hasher.finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceOrigin {
    Unknown,
    Desired,
    KnownPrevious,
    Foreign,
}

#[derive(Clone, Debug)]
pub struct RecoveryContext {
    pub material_ready: bool,
    pub open_requested: bool,
    pub failed: bool,
    pub explicit_restore: bool,
    pub attempts: u8,
    pub retry_at: Option<Instant>,
    pub pending_operation: Option<u64>,
    pub resource_origin: ResourceOrigin,
    pub waiting_for_resource_release: bool,
}

impl Default for RecoveryContext {
    fn default() -> Self {
        Self {
            material_ready: false,
            open_requested: false,
            failed: false,
            explicit_restore: false,
            attempts: 0,
            retry_at: None,
            pending_operation: None,
            resource_origin: ResourceOrigin::Unknown,
            waiting_for_resource_release: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconciliationIdentity {
    pub runtime_instance: u64,
    pub agent_id: String,
    pub session_id: u64,
    pub group_id: u64,
    pub show_id: u64,
    pub material_sha256: String,
    pub material_size: u64,
    pub intent_revision: u64,
    pub reset_epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconciliationDecision {
    NoAction,
    AlreadySynchronized,
    WaitForConnection,
    WaitForMaterial,
    WaitForObservation,
    WaitForPendingOperation,
    WaitForRetry,
    WaitForResourceRelease,
    OpenMaterial,
    ClosePrevious,
    CorrectAbsolutePosition,
    RestoreDisplay,
    Limited,
    Unconfirmed,
    ManualRecoveryRequired,
    RecoveryFailed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconciliationPlan {
    pub identity: ReconciliationIdentity,
    pub observed_revision: u64,
    pub decision: ReconciliationDecision,
    pub reason: &'static str,
    pub operation_id: Option<u64>,
}

impl ReconciliationPlan {
    pub fn is_current(&self, desired: &DesiredShowState, observed: &ObservedAgentState) -> bool {
        self.observed_revision == observed.meaningful_revision()
            && self.identity == identity(desired, observed.session_id)
    }

    pub fn permits_open(&self, agent_id: &str, session_id: u64, show_id: u64, intent_revision: u64, material: &FileMeta) -> bool {
        self.decision == ReconciliationDecision::OpenMaterial
            && self.identity.agent_id == agent_id
            && self.identity.session_id == session_id
            && self.identity.show_id == show_id
            && self.identity.intent_revision == intent_revision
            && self.identity.material_size == material.size
            && self.identity.material_sha256.eq_ignore_ascii_case(&material.sha256)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GoalMatch {
    Match,
    Mismatch,
    Unknown,
}

pub fn reconcile(
    desired: &DesiredShowState,
    observed: &ObservedAgentState,
    recovery: &RecoveryContext,
    now: Instant,
) -> ReconciliationPlan {
    let observed_revision = observed.meaningful_revision();
    let identity = identity(desired, observed.session_id);
    let plan = |decision, reason| ReconciliationPlan {
        identity: identity.clone(),
        observed_revision,
        decision,
        reason,
        operation_id: recovery.pending_operation,
    };

    if !desired.participates || desired.recovery == RecoveryPermission::Forbidden {
        return plan(ReconciliationDecision::NoAction, "участие запрещено оператором или Reset boundary");
    }
    if observed.confidence == ObservationConfidence::Offline {
        return plan(ReconciliationDecision::WaitForConnection, "ожидается новая авторизованная сессия");
    }
    if !observed.session_authority || observed.agent_id != desired.agent_id {
        return plan(ReconciliationDecision::NoAction, "observation не принадлежит актуальной session authority");
    }
    if matches!(observed.confidence, ObservationConfidence::Unknown | ObservationConfidence::Unconfirmed)
        && !recovery.explicit_restore
    {
        return plan(ReconciliationDecision::WaitForObservation, "фактическое состояние ещё не подтверждено");
    }
    if recovery.pending_operation.is_some() || !observed.active_operations.is_empty() {
        return plan(ReconciliationDecision::WaitForPendingOperation, "действующая операция не дублируется");
    }
    if desired.intent == ShowIntent::Close {
        return if observed.confidence == ObservationConfidence::Known && observed.phase == PresentationPhase::Idle {
            plan(ReconciliationDecision::AlreadySynchronized, "закрытие подтверждено observation")
        } else if recovery.waiting_for_resource_release || observed.phase == PresentationPhase::Closing {
            plan(ReconciliationDecision::WaitForResourceRelease, "Closed или disconnect не доказывают release")
        } else {
            plan(ReconciliationDecision::ClosePrevious, "требуется адресный Close известного ShowId")
        };
    }
    if recovery.failed && !recovery.explicit_restore {
        return plan(ReconciliationDecision::RecoveryFailed, "автоматическое восстановление остановлено до явного Restore");
    }

    let identity_matches = observed.show_id == Some(desired.show_id)
        && material_matches(&desired.material, observed.material.as_ref());
    if observed.phase == PresentationPhase::Shown && identity_matches {
        if desired.material_kind == Some(MaterialKind::PowerPoint)
            && observed.actual_display_mode != Some(desired.display_mode)
        {
            return if observed.capabilities.display_transition {
                plan(ReconciliationDecision::RestoreDisplay, "материал совпадает, требуется управляемый DisplayMode transition")
            } else {
                plan(ReconciliationDecision::Limited, "Agent не подтвердил безопасный DisplayMode transition")
            };
        }
        if desired.material_kind == Some(MaterialKind::Video) {
            return match observed.video.as_ref().map(|video| video.state) {
                Some(state) if state.is_ready() => plan(
                    ReconciliationDecision::AlreadySynchronized,
                    "video state подтверждён; playhead drift не вызывает seek или restart",
                ),
                Some(_) => plan(ReconciliationDecision::WaitForPendingOperation, "VideoRuntime ещё готовится"),
                None => plan(ReconciliationDecision::WaitForObservation, "video state неизвестен"),
            };
        }
        if observed.error.is_some() && goal_match(desired, observed) == GoalMatch::Match {
            return plan(ReconciliationDecision::Unconfirmed, "позиция совпадает, но Agent сообщил ошибку показа");
        }
        return match goal_match(desired, observed) {
            GoalMatch::Match => plan(ReconciliationDecision::AlreadySynchronized, "material, ShowId, режим и позиция подтверждены"),
            GoalMatch::Unknown => plan(ReconciliationDecision::Unconfirmed, "позиция или animation phase неизвестны"),
            GoalMatch::Mismatch if !observed.capabilities.absolute_position => {
                plan(ReconciliationDecision::Limited, "Agent не поддерживает безопасную абсолютную позицию")
            }
            GoalMatch::Mismatch if matches!(desired.animation, AnimationGoal::NativeClick(_))
                && !observed.capabilities.absolute_native_click =>
            {
                plan(ReconciliationDecision::Limited, "Native ClickIndex не имеет подтверждённого absolute mapping")
            }
            GoalMatch::Mismatch => plan(ReconciliationDecision::CorrectAbsolutePosition, "требуется одна абсолютная коррекция без replay Next/Previous"),
        };
    }

    if matches!(observed.phase, PresentationPhase::Preparing | PresentationPhase::Starting)
        && identity_matches
    {
        return plan(ReconciliationDecision::WaitForPendingOperation, "исходный Open продолжается после reconnect");
    }
    if recovery.waiting_for_resource_release {
        return plan(ReconciliationDecision::WaitForResourceRelease, "прежний известный ресурс ещё не освобождён");
    }
    if recovery.resource_origin == ResourceOrigin::Foreign {
        return plan(ReconciliationDecision::ManualRecoveryRequired, "посторонний показ не закрывается автоматически");
    }
    if !recovery.open_requested && !recovery.explicit_restore {
        return plan(ReconciliationDecision::NoAction, "новый recovery не разрешён без reconnect или явного Restore");
    }
    if recovery.retry_at.is_some_and(|deadline| now < deadline) && !recovery.explicit_restore {
        return plan(ReconciliationDecision::WaitForRetry, "ожидание backoff не расходует новую попытку");
    }
    if recovery.attempts >= MAX_AUTOMATIC_RECOVERY_ATTEMPTS && !recovery.explicit_restore {
        return plan(ReconciliationDecision::RecoveryFailed, "исчерпаны три автоматические попытки неизменной цели");
    }
    if !recovery.material_ready {
        return plan(ReconciliationDecision::WaitForMaterial, "ожидается существующий FileSync; Open не отправляется");
    }
    if observed.confidence == ObservationConfidence::Failed {
        return plan(ReconciliationDecision::OpenMaterial, "подтверждённый Failed допускает bounded idempotent Open");
    }
    if observed.phase == PresentationPhase::Idle
        || recovery.open_requested
        || recovery.explicit_restore
    {
        return plan(ReconciliationDecision::OpenMaterial, "разрешён Open актуального material/ShowId/mode");
    }
    plan(ReconciliationDecision::Unconfirmed, "наблюдение не даёт безопасного автоматического действия")
}

fn identity(desired: &DesiredShowState, session_id: u64) -> ReconciliationIdentity {
    ReconciliationIdentity {
        runtime_instance: desired.runtime_instance,
        agent_id: desired.agent_id.clone(),
        session_id,
        group_id: desired.group_id,
        show_id: desired.show_id,
        material_sha256: desired.material.sha256.clone(),
        material_size: desired.material.size,
        intent_revision: desired.intent_revision,
        reset_epoch: desired.reset_epoch,
    }
}

pub fn material_matches(desired: &FileMeta, observed: Option<&FileMeta>) -> bool {
    observed.is_some_and(|observed| {
        desired.size == observed.size && desired.sha256.eq_ignore_ascii_case(&observed.sha256)
    })
}

fn goal_match(desired: &DesiredShowState, observed: &ObservedAgentState) -> GoalMatch {
    let position = match desired.position {
        ShowPosition::Indexed(index) => match observed.position {
            Some(ShowPosition::Indexed(actual)) if actual == index => GoalMatch::Match,
            Some(_) => GoalMatch::Mismatch,
            None => GoalMatch::Unknown,
        },
        ShowPosition::Single => match observed.position {
            Some(ShowPosition::Single) => GoalMatch::Match,
            Some(_) => GoalMatch::Mismatch,
            None => GoalMatch::Unknown,
        },
        ShowPosition::NotApplicable => GoalMatch::Match,
    };
    if position != GoalMatch::Match {
        return position;
    }
    match desired.animation {
        AnimationGoal::NotApplicable | AnimationGoal::SlideOnly => GoalMatch::Match,
        AnimationGoal::Unknown => GoalMatch::Unknown,
        AnimationGoal::NativeClick(click) => match observed.native_click {
            Some(actual) if actual == click => GoalMatch::Match,
            Some(_) => GoalMatch::Mismatch,
            None => GoalMatch::Unknown,
        },
        AnimationGoal::SemanticStep(step) => match observed.semantic_step {
            Some(actual) if actual == step => GoalMatch::Match,
            Some(_) => GoalMatch::Mismatch,
            None => GoalMatch::Unknown,
        },
    }
}

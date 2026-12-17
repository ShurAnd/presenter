use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationOutcome {
    TriggerStarted,
    MediaActionApplied,
    AnimationStarted,
    AnimationCompleted,
    SlideChanged,
    PreviousStep,
    Held,
    EndOfShow,
    Unsupported,
    Failed,
    Cancelled,
    Unconfirmed,
}

impl NavigationOutcome {
    pub fn is_confirmed_action(self) -> bool {
        matches!(
            self,
            Self::TriggerStarted
                | Self::MediaActionApplied
                | Self::AnimationStarted
                | Self::AnimationCompleted
                | Self::SlideChanged
                | Self::PreviousStep
                | Self::Held
                | Self::EndOfShow
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationPosition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slide: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_count: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation_running: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavigationObservation {
    pub outcome: NavigationOutcome,
    pub before: NavigationPosition,
    pub after: NavigationPosition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationSynchronization {
    Pending,
    ActionSent,
    SlideObserved,
    AnimationStepObserved,
    VisualPhaseUnknown,
    RequiresReconciliation,
    NotRequired,
    Unconfirmed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentNavigationPhase {
    Pending,
    Queued,
    ActionSent,
    ActionCompleted,
    SlideObserved,
    AnimationStepObserved,
    VisualPhaseUnknown,
    RequiresReconciliation,
    Unconfirmed,
    Failed,
    Cancelled,
    Offline,
    NotRequired,
}

#[derive(Clone, Debug)]
pub struct AgentNavigationSnapshot {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub display_mode: presentator_core::material::DisplayMode,
    pub operation_id: Option<u64>,
    pub navigation_intent_id: Option<u64>,
    pub phase: AgentNavigationPhase,
    pub queue_depth: usize,
    pub target_slide: Option<u32>,
    pub observed: NavigationPosition,
    pub semantic_native_mapping_known: bool,
    pub requires_reconciliation: bool,
    pub visual_phase_unknown: bool,
    pub correction_attempts: u8,
    pub last_outcome: Option<String>,
    pub last_ack_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationIntentSource {
    Operator,
    ChairmanExplicit {
        agent_id: String,
        intent_id: u64,
        source_sequence: u64,
    },
}

#[derive(Clone, Debug)]
pub struct NavigationIntentSnapshot {
    pub operation_id: u64,
    pub effect_id: u64,
    pub engine_generation: u64,
    pub outcome: NavigationOutcome,
    pub before: NavigationPosition,
    pub after: NavigationPosition,
    pub native_action_count: usize,
    pub synchronization: NavigationSynchronization,
    pub source: NavigationIntentSource,
    pub controller_sequence: u64,
    pub target_revision: u64,
}

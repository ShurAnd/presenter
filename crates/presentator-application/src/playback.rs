//! Read-only playback contract and application-owned position authority.
//!
//! Platform adapters (COM/PowerPoint, PDFium, mpv/MFPlay, windows and GPU
//! resources) remain in the GUI thread. Neutral engine identity and observations
//! have their single implementation in `presentator-engine-api`; this module
//! keeps application authority, correction policy and lifecycle snapshots.

use std::time::Instant;

use presentator_core::material::{DisplayMode, MaterialKind};

pub use presentator_engine_api::{
    AgentNavigationPhase, AgentNavigationSnapshot, EngineCapabilities, EngineGeneration, EngineKind,
    EngineObservation as LocalEngineObservation, NavigationIntentSnapshot, NavigationObservation,
    NavigationOutcome, NavigationPosition, NavigationSynchronization, PlaybackPhase,
    PlaybackPosition, VideoObservation,
};

#[derive(Clone, Debug)]
pub struct LocalNavigationOutcome {
    pub effect_id: u64,
    pub engine_generation: u64,
    pub group_id: u64,
    pub material_sha256: String,
    pub authority_epoch: u64,
    pub action: PlaybackNavAction,
    pub observation: NavigationObservation,
}

/// Policy route for the current target. Chairman is an additional navigation
/// source; Operator always retains navigation and administrative rights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaybackAuthority {
    Operator,
    Chairman(String),
    Recovery,
}

impl PlaybackAuthority {
    pub fn label(&self) -> String {
        match self {
            Self::Operator => "operator".into(),
            Self::Chairman(agent_id) => format!("chairman:{agent_id}"),
            Self::Recovery => "recovery".into(),
        }
    }
}

/// Origin of the current target. It is the key distinction between an
/// explicit operator command (the local engine must follow) and a local
/// observation/old Agent telemetry (the local engine must not be moved back).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TargetOrigin {
    #[default]
    OperatorCommand,
    LocalObservation,
    Chairman,
    Recovery,
    Synchronization,
    AgentTelemetry,
}

impl TargetOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::OperatorCommand => "operator-command",
            Self::LocalObservation => "local-observation",
            Self::Chairman => "chairman",
            Self::Recovery => "recovery",
            Self::Synchronization => "synchronization",
            Self::AgentTelemetry => "agent-telemetry",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackOperationKind {
    NativeNext,
    NativePrevious,
    NativeTrigger,
}

impl PlaybackOperationKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::NativeNext => "native-next",
            Self::NativePrevious => "native-previous",
            Self::NativeTrigger => "native-trigger",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PendingPlaybackOperation {
    pub operation_id: u64,
    pub kind: PlaybackOperationKind,
    pub requested_at: Instant,
    pub deadline: Instant,
}

/// Application-owned решение о коррекции локального движка под авторитетную
/// цель. Adapter исполняет решение, но не выводит его из target_origin/времени
/// самостоятельно. Это сохраняет правило «при Operator authority Agent
/// подстраивается под оператора, а запоздалая телеметрия не откатывает его».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaybackCorrection {
    pub apply: bool,
    pub target: PlaybackPosition,
    pub reason: CorrectionReason,
    /// Изменяется вместе с authoritative target/authority.
    pub intent_seq: u64,
}

impl Default for PlaybackCorrection {
    fn default() -> Self {
        Self {
            apply: false,
            target: PlaybackPosition::default(),
            reason: CorrectionReason::NoActiveShow,
            intent_seq: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CorrectionReason {
    #[default]
    NoActiveShow,
    /// Локальное наблюдение — уже выполненное действие, назад не двигаем.
    LocalObservation,
    /// Запоздалая телеметрия Agent не возвращает оператора назад.
    AgentTelemetryStale,
    /// Локального движка ещё нет: цель Agent допустима.
    AgentTelemetryAccepted,
    /// Явная команда оператора новее локального наблюдения.
    OperatorCommandNewer,
    /// Старая команда оператора уже обогнана локальным наблюдением.
    OperatorCommandObsolete,
    Chairman,
    Recovery,
    Synchronization,
}

impl CorrectionReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::NoActiveShow => "no-active-show",
            Self::LocalObservation => "local-observation",
            Self::AgentTelemetryStale => "agent-telemetry-stale",
            Self::AgentTelemetryAccepted => "agent-telemetry-accepted",
            Self::OperatorCommandNewer => "operator-command-newer",
            Self::OperatorCommandObsolete => "operator-command-obsolete",
            Self::Chairman => "chairman",
            Self::Recovery => "recovery",
            Self::Synchronization => "synchronization",
        }
    }
}

/// Read-only application snapshot for the local playback control loop.
///
/// It intentionally excludes images, textures, video buffers, COM objects and
/// window handles. `operator_observed` is a fact reported by the platform
/// adapter; it never changes `desired` by itself.
#[derive(Clone, Debug, Default)]
pub struct PlaybackSnapshot {
    pub group_id: u64,
    pub material_sha256: String,
    pub kind: Option<MaterialKind>,
    pub engine: EngineKind,
    pub capabilities: EngineCapabilities,
    pub engine_generation: EngineGeneration,
    pub phase: PlaybackPhase,
    pub engine_error: Option<String>,
    pub authority: PlaybackAuthority,
    pub authority_epoch: u64,
    pub target_origin: TargetOrigin,
    /// Application-owned решение: нужна ли коррекция локального движка и по
    /// какой адресной цели. Adapter не пересчитывает политику сам.
    pub correction: PlaybackCorrection,
    pub desired: PlaybackPosition,
    pub target_changed_at: Option<Instant>,
    pub operator_observed: Option<PlaybackPosition>,
    pub operator_observed_at: Option<Instant>,
    pub pending: Vec<PendingPlaybackOperation>,
    pub pending_capacity: usize,
    pub last_operation_outcome: Option<String>,
    pub animation_step: (Option<i32>, Option<i32>),
    pub current_navigation: Option<NavigationIntentSnapshot>,
    pub last_navigation: Option<NavigationIntentSnapshot>,
    pub navigation_history: Vec<NavigationIntentSnapshot>,
    pub pending_local_navigation: usize,
    pub agent_navigation: Vec<AgentNavigationSnapshot>,
    /// Авторитетное состояние группового видео, выбранное Application
    /// Runtime. Adapter только применяет изменение и не выбирает участника.
    pub video: Option<presentator_fleet::protocol::VideoStatus>,
    pub intent_seq: u64,
    pub revision: u64,
}

impl Default for PlaybackAuthority {
    fn default() -> Self {
        Self::Operator
    }
}

/// Application-owned lifecycle view. It is published in ShowSnapshot and is
/// the only source of "open/close/replace engine" decisions for the GUI.
#[derive(Clone, Debug, Default)]
pub struct PlaybackLifecycleSnapshot {
    pub generation: EngineGeneration,
    pub engine: EngineKind,
    pub material_id: Option<u64>,
    pub enabled: bool,
    pub phase: PlaybackPhase,
    pub group_id: u64,
    pub material_sha256: String,
    pub kind: Option<MaterialKind>,
    pub standalone: bool,
    pub position: PlaybackPosition,
    /// Последняя фактическая локальная видеотелеметрия. `None` — backend не
    /// сообщил её для текущего lease.
    pub video: Option<VideoObservation>,
    pub pending_open: bool,
    pub pending_generation: Option<EngineGeneration>,
    pub closing: bool,
    /// Явно принятый CloseCurrent удерживает повторное открытие той же
    /// identity до нового пользовательского намерения.
    pub suppressed: bool,
    pub retired: usize,
    pub error: Option<String>,
    pub last_effect_status: Option<String>,
}

/// Единая форма terminal-наблюдения освобождения локального движка.
/// Используется production adapter'ом и probe, чтобы Idle/Failed identity не
/// расходилась между проверкой и реальной доставкой.
pub fn release_observation(
    group_id: u64,
    material_sha256: &str,
    generation: EngineGeneration,
    kind: MaterialKind,
    phase: PlaybackPhase,
    authority_epoch: u64,
) -> LocalEngineObservation {
    LocalEngineObservation {
        group_id,
        material_sha256: material_sha256.to_ascii_lowercase(),
        generation,
        kind: EngineKind::resolve(Some(kind), DisplayMode::Native)
            .expect("Native material resolution"),
        phase,
        position: None,
        video: None,
        authority_epoch,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackNavAction {
    Next,
    Previous,
    GoTo(u32),
    /// PowerPoint не запускает Auto media повторно при LastViewed.
    GoToLastViewed(u32),
    /// Identity передаётся отдельно в trusted LocalStep и Coordinator source.
    ActivateTrigger,
    MediaControl(presentator_fleet::protocol::MediaControl),
}

/// Итог остановки локального playback. Поля намеренно разделяют
/// подтверждённое освобождение и неизвестный результат: отправка Close или
/// снятие lease не является доказательством освобождения COM/PDF/видео.
#[derive(Clone, Debug, Default)]
pub struct PlaybackShutdownReport {
    pub pending_open_cancelled: bool,
    /// Active lease снят runtime'ом, но adapter не подтвердил освобождение.
    pub active_retired: bool,
    /// Closing lease снят runtime'ом, но terminal release не подтверждён.
    pub closing_retired: bool,
    pub pending_effects_cancelled: usize,
    /// Только подтверждённые Idle/Completed освобождения (не включает
    /// активный/закрывающийся lease, снятый при shutdown).
    pub confirmed_retired: usize,
    /// Active/closing lease и отправленные, но не подтверждённые операции.
    pub unconfirmed_retired: usize,
    /// Отправленные adapter'у эффекты, результат которых неизвестен.
    pub unknown_sent_operations: usize,
    pub unconfirmed: bool,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum PlaybackCommand {
    /// Открыть самостоятельный локальный показ выбранного материала.
    OpenStandalone { item_id: u64 },
    /// Семантическое действие локального Native/OOXML PowerPoint.
    Step { action: PlaybackNavAction },
    /// Транспортная команда самостоятельного локального видео.
    VideoControl { control: presentator_fleet::protocol::VideoControl },
    /// Закрыть текущий локальный движок без выбора нового материала.
    CloseCurrent { reason: String },
    /// Повторное открытие после Failed/Idle/потери окна.
    ReopenCurrent,
    /// Пользовательская настройка локального показа.
    SetEnabled(bool),
}

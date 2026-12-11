//! Read-only playback contract and application-owned position authority.
//!
//! Platform adapters (COM/PowerPoint, PDFium, mpv/MFPlay, windows and GPU
//! resources) remain in the GUI thread. Neutral engine identity and observations
//! have their single implementation in `presentator-engine-api`; this module
//! keeps application authority, correction policy and lifecycle snapshots.

use std::time::Instant;

use crate::core::material::{DisplayMode, MaterialKind};

pub(crate) use presentator_engine_api::{
    EngineCapabilities, EngineGeneration, EngineKind, EngineObservation as LocalEngineObservation,
    PlaybackPhase, PlaybackPosition,
};

/// Who is allowed to change the authoritative desired position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlaybackAuthority {
    Operator,
    Chairman(String),
    Recovery,
}

impl PlaybackAuthority {
    pub(crate) fn label(&self) -> String {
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
pub(crate) enum TargetOrigin {
    #[default]
    OperatorCommand,
    LocalObservation,
    Chairman,
    Recovery,
    Synchronization,
    AgentTelemetry,
}

impl TargetOrigin {
    pub(crate) fn label(self) -> &'static str {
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
pub(crate) enum PlaybackOperationKind {
    NativeNext,
    NativePrevious,
}

impl PlaybackOperationKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::NativeNext => "native-next",
            Self::NativePrevious => "native-previous",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PendingPlaybackOperation {
    pub(crate) operation_id: u64,
    pub(crate) kind: PlaybackOperationKind,
    pub(crate) requested_at: Instant,
    pub(crate) deadline: Instant,
}

/// Application-owned решение о коррекции локального движка под авторитетную
/// цель. Adapter исполняет решение, но не выводит его из target_origin/времени
/// самостоятельно. Это сохраняет правило «при Operator authority Agent
/// подстраивается под оператора, а запоздалая телеметрия не откатывает его».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlaybackCorrection {
    pub(crate) apply: bool,
    pub(crate) target: PlaybackPosition,
    pub(crate) reason: CorrectionReason,
    /// Изменяется вместе с authoritative target/authority.
    pub(crate) intent_seq: u64,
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
pub(crate) enum CorrectionReason {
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
    pub(crate) fn label(self) -> &'static str {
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
pub(crate) struct PlaybackSnapshot {
    pub(crate) group_id: u64,
    pub(crate) material_sha256: String,
    pub(crate) kind: Option<MaterialKind>,
    pub(crate) engine: EngineKind,
    pub(crate) capabilities: EngineCapabilities,
    pub(crate) engine_generation: EngineGeneration,
    pub(crate) phase: PlaybackPhase,
    pub(crate) engine_error: Option<String>,
    pub(crate) authority: PlaybackAuthority,
    pub(crate) authority_epoch: u64,
    pub(crate) target_origin: TargetOrigin,
    /// Application-owned решение: нужна ли коррекция локального движка и по
    /// какой адресной цели. Adapter не пересчитывает политику сам.
    pub(crate) correction: PlaybackCorrection,
    pub(crate) desired: PlaybackPosition,
    pub(crate) target_changed_at: Option<Instant>,
    pub(crate) operator_observed: Option<PlaybackPosition>,
    pub(crate) operator_observed_at: Option<Instant>,
    pub(crate) pending: Vec<PendingPlaybackOperation>,
    pub(crate) pending_capacity: usize,
    pub(crate) last_operation_outcome: Option<String>,
    pub(crate) animation_step: (Option<i32>, Option<i32>),
    /// Авторитетное состояние группового видео, выбранное Application
    /// Runtime. Adapter только применяет изменение и не выбирает участника.
    pub(crate) video: Option<crate::fleet::protocol::VideoStatus>,
    pub(crate) intent_seq: u64,
    pub(crate) revision: u64,
}

impl Default for PlaybackAuthority {
    fn default() -> Self {
        Self::Operator
    }
}

/// Application-owned lifecycle view. It is published in ShowSnapshot and is
/// the only source of "open/close/replace engine" decisions for the GUI.
#[derive(Clone, Debug, Default)]
pub(crate) struct PlaybackLifecycleSnapshot {
    pub(crate) generation: EngineGeneration,
    pub(crate) phase: PlaybackPhase,
    pub(crate) group_id: u64,
    pub(crate) material_sha256: String,
    pub(crate) kind: Option<MaterialKind>,
    pub(crate) standalone: bool,
    pub(crate) pending_open: bool,
    pub(crate) pending_generation: Option<EngineGeneration>,
    pub(crate) closing: bool,
    /// Явно принятый CloseCurrent удерживает повторное открытие той же
    /// identity до нового пользовательского намерения.
    pub(crate) suppressed: bool,
    pub(crate) retired: usize,
    pub(crate) error: Option<String>,
    pub(crate) last_effect_status: Option<String>,
}

/// Единая форма terminal-наблюдения освобождения локального движка.
/// Используется production adapter'ом и probe, чтобы Idle/Failed identity не
/// расходилась между проверкой и реальной доставкой.
pub(crate) fn release_observation(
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
        kind: EngineKind::from_material(Some(kind), DisplayMode::Native),
        phase,
        position: None,
        authority_epoch,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaybackNavAction {
    Next,
    Previous,
}

/// Итог остановки локального playback. Поля намеренно разделяют
/// подтверждённое освобождение и неизвестный результат: отправка Close или
/// снятие lease не является доказательством освобождения COM/PDF/видео.
#[derive(Clone, Debug, Default)]
pub(crate) struct PlaybackShutdownReport {
    pub(crate) pending_open_cancelled: bool,
    /// Active lease снят runtime'ом, но adapter не подтвердил освобождение.
    pub(crate) active_retired: bool,
    /// Closing lease снят runtime'ом, но terminal release не подтверждён.
    pub(crate) closing_retired: bool,
    pub(crate) pending_effects_cancelled: usize,
    /// Только подтверждённые Idle/Completed освобождения (не включает
    /// активный/закрывающийся lease, снятый при shutdown).
    pub(crate) confirmed_retired: usize,
    /// Active/closing lease и отправленные, но не подтверждённые операции.
    pub(crate) unconfirmed_retired: usize,
    /// Отправленные adapter'у эффекты, результат которых неизвестен.
    pub(crate) unknown_sent_operations: usize,
    pub(crate) unconfirmed: bool,
    pub(crate) last_error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum PlaybackCommand {
    /// Открыть самостоятельный локальный показ выбранного материала.
    OpenStandalone { item_id: u64 },
    /// Семантическое действие локального Native PowerPoint.
    Step { action: PlaybackNavAction },
    /// Транспортная команда самостоятельного локального видео.
    VideoControl { control: crate::fleet::protocol::VideoControl },
    /// Закрыть текущий локальный движок без выбора нового материала.
    CloseCurrent { reason: String },
    /// Повторное открытие после Failed/Idle/потери окна.
    ReopenCurrent,
    /// Пользовательская настройка локального показа.
    SetEnabled(bool),
}

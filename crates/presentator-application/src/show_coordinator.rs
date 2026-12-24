pub(crate) mod media;

use presentator_diagnostics::jlog;
use presentator_fleet::protocol::{
    ChairmanAuthorityAck, ChairmanAuthorityState, ChairmanInputMode, ChairmanNavigationEvent, FileMeta,
    InteractiveAction, InteractiveIntent, InteractiveIntentAck, InteractiveIntentOutcome,
    MediaControl, PresentationFocus, PresentationPhase, PresentationStatus,
    ShowReturnPhase, ShowReturnState
};
use presentator_core::material::{
    DisplayMode, MaterialKind, NavStep, NavigationAvailability, ShowPosition,
    navigation_availability
};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use crate::agent_session::PendingPresentationKind;
use crate::reconciliation::{
    reconcile, material_matches, AnimationGoal, DesiredShowState, ReconciliationDecision,
    ReconciliationPlan, RecoveryContext, RecoveryPermission,
    ResourceOrigin, ShowIntent,
};

use crate::playback::{
    AgentNavigationPhase, AgentNavigationSnapshot, CorrectionReason, EngineGeneration, EngineKind, LocalNavigationOutcome,
    NavigationIntentSnapshot, NavigationOutcome, NavigationPosition, NavigationSynchronization,
    PendingPlaybackOperation, PlaybackAuthority, PlaybackCorrection, PlaybackOperationKind,
    PlaybackPosition, PlaybackSnapshot, TargetOrigin,
};

pub use presentator_core::material::LOCAL_TARGET;
/// Ограниченная последовательность прямых Native-действий. Переполнение
/// отклоняется явно: молча потерять Next/Previous нельзя.
pub const MAX_NATIVE_ACTIONS: usize = 32;
pub const MAX_NATIVE_ACTIONS_PER_AGENT: usize = 4;
const MAX_NATIVE_ACTION_HISTORY: usize = 64;
const MAX_SEMANTIC_CLICK_MAPPINGS: usize = 512;
const MAX_NATIVE_CORRECTIONS: u8 = 1;
/// Прямое действие не повторяется автоматически: если подтверждение не
/// пришло, результат считается неизвестным, а операция освобождает очередь.
pub const NATIVE_ACTION_CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_LOCAL_NAVIGATION_INTENTS: usize = 32;
const LOCAL_NAVIGATION_CONFIRM_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_NAVIGATION_HISTORY: usize = 64;
const MAX_INTERACTIVE_INTENT_HISTORY: usize = 128;
const SLIDE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);
/// Подготовка PNG до управляемого переключения режима.
const DISPLAY_PREPARE_TIMEOUT: Duration = Duration::from_secs(60);
/// Закрытие/открытие runtime при переключении режима.
const DISPLAY_SWITCH_TIMEOUT: Duration = Duration::from_secs(30);
const RECOVERY_RETRY_DELAY: Duration = Duration::from_secs(1);
const RECOVERY_OPEN_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_RECOVERY_OPENS: u8 = 3;
const MAX_RETIRED_CLOSE_SENDS: u8 = 3;
const CLOSE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(45);
/// Подготовка режимов и позиции перед выдачей полномочий.
const CHAIRMAN_PREPARE_TIMEOUT: Duration = Duration::from_secs(60);
/// Ожидание подтверждения применения полномочий Agent.
const CHAIRMAN_AUTHORITY_TIMEOUT: Duration = Duration::from_secs(5);
const CHAIRMAN_RETRY_DELAY: Duration = Duration::from_millis(500);
const MAX_CHAIRMAN_ATTEMPTS: u8 = 3;
const RESTORE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(150);
/// 6.6.3: групповая перемотка подтверждается только всеми обязательными
/// получателями. Допуск фиксированный: он не расширяется со временем, иначе
/// обычное воспроизведение выдавалось бы за выполненный Seek.
pub const VIDEO_SEEK_CONFIRM_TIMEOUT: Duration = Duration::from_secs(4);
pub const VIDEO_SEEK_POSITION_TOLERANCE: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreOutcome {
    AlreadyHealthy,
    Restored,
    InProgress,
    Unavailable,
    Impossible,
    Unconfirmed
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreResult {
    pub outcome: RestoreOutcome,
    pub detail: String
}

#[derive(Clone, Debug)]
struct RestoreOperation {
    group_id: u64,
    material_sha256: String,
    started_at: Instant,
    deadline: Instant,
    action_required: bool,
    intent_seq: u64,
    ooxml_sync: bool,
    target_click: Option<i32>,
    animation_running: Option<bool>,
    result: RestoreResult
}

impl RestoreOperation {
    fn new(group_id: u64, material_sha256: String, now: Instant) -> Self {
        Self {
            group_id,
            material_sha256,
            started_at: now,
            deadline: now + RESTORE_CONFIRM_TIMEOUT,
            action_required: false,
            intent_seq: 0,
            ooxml_sync: false,
            target_click: None,
            animation_running: None,
            result: RestoreResult {
                outcome: RestoreOutcome::InProgress,
                detail: "Проверка фактического состояния показа".into()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlideSyncState {
    Synchronized,
    OutOfSync,
    Pending,
    Unknown,
    Offline,
    Unsupported,
    Recovering,
    WaitingMaterial,
    RecoveryFailed
}

#[derive(Clone, Copy, Debug)]
struct RetiredCloseState {
    session_id: u64,
    operation_id: u64,
    sends: u8,
    retry_at: Option<Instant>
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlSource {
    Operator,
    Chairman(String)
}

#[derive(Clone, Debug)]
struct DeferredChairmanNavigation {
    event: ChairmanNavigationEvent,
    pending_operation: Option<u64>,
    local_intent_seq: Option<u64>,
}

#[derive(Clone, Debug)]
struct InteractiveIntentRecord {
    intent: InteractiveIntent,
    ack: InteractiveIntentAck,
}

#[derive(Clone, Debug)]
pub struct ChairmanAuthority {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub material_sha256: String,
    pub kind: MaterialKind,
    pub authority_epoch: u64,
    /// Последняя последовательность навигации PowerPoint.
    pub last_sequence: u64,
    pub input_mode: ChairmanInputMode,
    last_explicit_sequence: u64,
    interactive_history: VecDeque<InteractiveIntentRecord>,
    /// Observation correction запускается не более одного раза, включая повтор
    /// уже завершённого outcome с новым effect_id.
    started_navigation_sequence: Option<u64>,
    /// Отдельная последовательность команд видео.
    pub last_video_sequence: u64,
    /// Отдельная последовательность команд встроенному медиа PowerPoint.
    pub last_media_sequence: u64,
    /// Последняя принятая Native позиция председателя. Это не OOXML step и
    /// используется только как before-state для доказанного относительного mapping.
    last_click_index: Option<i32>,
    last_click_count: Option<i32>,
    /// Не более одного отложенного observation. Более новое заменяет прежнее;
    /// повторное применение проходит все актуальные identity/pending проверки.
    deferred_navigation: Option<DeferredChairmanNavigation>
}

/// Этап автоматической подготовки председателя. Назначение устройства,
/// действующие полномочия и подготовка хранятся отдельно.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChairmanTransferPhase {
    /// Ожидание переключения режимов и готовности кандидата.
    Preparing,
    /// Кандидат уже Native, но позиция/подтверждение ещё не актуальны.
    AwaitingPosition,
    /// Полномочия отправлены, ожидается ack Agent.
    AwaitingAuthority,
    /// Подготовка остановлена; управление у оператора, показана причина.
    Failed
}

#[derive(Clone, Debug)]
pub struct ChairmanTransfer {
    pub candidate: String,
    pub session_id: u64,
    /// Формат, для которого выдаётся право: PowerPoint или Video.
    pub kind: MaterialKind,
    /// Поколение намерения назначения. Отличает A→B→C и поздние ack.
    pub intent_seq: u64,
    pub phase: ChairmanTransferPhase,
    pub authority_epoch: u64,
    pub show_id: u64,
    pub material_sha256: String,
    /// Поколение цели, при котором было выдано это право. Позволяет отличить
    /// ручной переход председателя от изменения цели оператором.
    pub issued_intent_seq: u64,
    pub requires_ack: bool,
    pub delivered: bool,
    pub delivery_attempts: u8,
    pub authority_attempts: u8,
    pub retry_at: Option<Instant>,
    pub deadline: Instant,
    pub error: Option<String>
}

impl ChairmanTransfer {
    fn new(
        candidate: String,
        session_id: u64,
        kind: MaterialKind,
        intent_seq: u64,
        requires_ack: bool,
        now: Instant
    ) -> Self {
        Self {
            candidate,
            session_id,
            kind,
            intent_seq,
            phase: ChairmanTransferPhase::Preparing,
            authority_epoch: 0,
            show_id: 0,
            material_sha256: String::new(),
            issued_intent_seq: 0,
            requires_ack,
            delivered: false,
            delivery_attempts: 0,
            authority_attempts: 0,
            retry_at: None,
            deadline: now + CHAIRMAN_PREPARE_TIMEOUT,
            error: None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryPhase {
    AwaitingStatus,
    WaitingMaterial,
    Opening,
    Navigating,
    Closing,
    Failed
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoRecoveryPhase {
    WaitingStatus,
    WaitingMaterial,
    Opening,
    Ready,
    Failed
}

/// Восстановление только видеопроигрывателя: материал тот же, позиция времени
/// не является целью, после Ready воспроизведение не запускается.
#[derive(Clone, Debug)]
pub struct VideoRecovery {
    pub session_id: u64,
    pub intent_seq: u64,
    pub phase: VideoRecoveryPhase,
    pub operation_id: Option<u64>,
    pub attempts: u8,
    pub retry_at: Option<Instant>,
    pub operation_deadline: Option<Instant>,
    pub error: Option<String>,
    /// Явный Restore разрешает один новый запуск после terminal failure.
    pub explicit: bool
}

impl VideoRecovery {
    fn new(session_id: u64, intent_seq: u64, _now: Instant) -> Self {
        Self {
            session_id,
            intent_seq,
            phase: VideoRecoveryPhase::WaitingStatus,
            operation_id: None,
            attempts: 0,
            retry_at: None,
            operation_deadline: None,
            error: None,
            explicit: false
        }
    }
}

#[derive(Clone, Debug)]
pub struct RecoveryState {
    pub session_id: u64,
    pub intent_seq: u64,
    pub phase: RecoveryPhase,
    pub open_attempts: u8,
    pub operation_id: Option<u64>,
    pub close_operations: BTreeMap<u64, u64>,
    pub retry_at: Option<Instant>,
    /// Единый срок конкретного Opening, включая продолжение после reconnect.
    pub operation_deadline: Option<Instant>,
    /// Ownership conflict не превращается в retryable timeout.
    pub terminal_conflict: bool,
    pub error: Option<String>,
    /// Потеря связи произошла во время управляемого переключения режима.
    /// Idle с тем же show_id после такой потери означает отсутствующий runtime,
    /// а не намеренный локальный Escape.
    pub resume_transition: bool,
    /// Состояние восстановлено после перезапуска Controller. Позволяет один раз
    /// согласовать неизвестный runtime или выдать новому runtime новый show_id.
    pub restored: bool,
    /// Явный Restore/включение разрешает один Open до первого observation.
    pub explicit: bool
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RetiredObservation {
    Ignored,
    AcceptedNonTerminal,
    AcceptedFailed,
    AcceptedRelease,
}

impl RecoveryState {
    fn new(session_id: u64, intent_seq: u64) -> Self {
        Self {
            session_id,
            intent_seq,
            phase: RecoveryPhase::AwaitingStatus,
            open_attempts: 0,
            operation_id: None,
            close_operations: BTreeMap::new(),
            retry_at: None,
            operation_deadline: None,
            terminal_conflict: false,
            error: None,
            resume_transition: false,
            restored: false,
            explicit: false
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayTransitionPhase {
    /// Ожидание готовности нового runtime (PNG или оригинального PPTX).
    Preparing,
    /// Отправлено Close прежнего runtime, ожидается подтверждённый Idle.
    ClosingOld,
    /// Отправлен Open нового runtime с отдельным show_id, ожидается Shown.
    OpeningNew,
    /// Новый runtime показан; восстанавливается последняя цель группы.
    Navigating,
    /// Переключение остановлено; желаемый режим сохранён для повтора/выбора.
    Failed
}

#[derive(Clone, Debug)]
pub struct DisplayTransition {
    pub desired: DisplayMode,
    pub phase: DisplayTransitionPhase,
    /// Прежний runtime-показ участника. Нужен для сопоставления Idle.
    pub old_show_id: u64,
    /// Новый runtime-показ участника; 0 до подтверждённого закрытия старого.
    pub new_show_id: u64,
    /// Режим, который был запрошен для нового runtime. Позволяет отличить
    /// изменение желания оператора от фактической подмены режима Agent.
    pub open_mode: Option<DisplayMode>,
    pub close_operation: u64,
    pub open_operation: u64,
    pub error: Option<String>,
    pub deadline: Instant
}

impl DisplayTransition {
    fn preparing(desired: DisplayMode, old_show_id: u64, now: Instant) -> Self {
        Self {
            desired,
            phase: DisplayTransitionPhase::Preparing,
            old_show_id,
            new_show_id: 0,
            open_mode: None,
            close_operation: 0,
            open_operation: 0,
            error: None,
            deadline: now + DISPLAY_PREPARE_TIMEOUT
        }
    }
}

#[derive(Clone, Debug)]
pub struct ParticipantSeed {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub slide_sync: bool,
    pub chairman_control: bool,
    /// Agent подтверждает применение полномочий.
    pub chairman_ack: bool
}

#[derive(Clone, Debug)]
pub struct PendingSlide {
    pub operation_id: u64,
    pub target_slide: u32,
    /// 6.7.2: целевой шаг анимации; None — только номер слайда.
    pub target_click: Option<i32>,
    /// 7.6.4.4: абсолютная коррекция шага, не последовательные Next.
    pub absolute_click: bool,
    pub sent: bool,
    pub accepted: bool,
    pub deadline: Instant,
    pub error: Option<String>,
    /// Ручная синхронизация: совпадение позиции не считается подтверждением
    /// нормального показа, переход отправляется принудительно.
    pub force: bool
}

#[derive(Clone, Debug, Default)]
pub struct NativeParticipantNavigation {
    pub inflight: Option<u64>,
    pub requires_reconciliation: bool,
    pub visual_phase_unknown: bool,
    pub correction_attempts: u8,
    pub last_outcome: Option<String>,
    pub last_ack_ms: Option<u64>,
    pub last_operation_id: Option<u64>,
}

pub use crate::agent_session::AgentSession;
/// Совместимое имя существующих read-only projections; изменяемое состояние
/// принадлежит только AgentSession.
pub type Participant = AgentSession;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShowCommand {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    /// NotApplicable - Close; Indexed - абсолютный переход PowerPoint/PDF.
    pub position: ShowPosition,
    /// 6.7.2: абсолютный шаг анимации Native PowerPoint. `None` — обычный
    /// GoToSlide (PSE, старый Agent, PDF или шаг неизвестен).
    pub click_index: Option<i32>,
    /// 7.6.4.4: абсолютное восстановление шага без последовательных Next.
    /// Отправляется только Agent с подтверждённой capability.
    pub absolute_click: bool
}

pub type SlideCommand = ShowCommand;

#[derive(Clone, Debug, PartialEq)]
pub struct OpenCommand {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    pub intent_seq: u64,
    pub file: FileMeta,
    pub display_mode: DisplayMode,
    /// Опциональная начальная позиция; для Native задаётся последующим GoTo.
    pub slide: Option<u32>,
    pub total_slides: Option<u32>
}

#[derive(Clone, Debug)]
pub struct NativeActionCommand {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    pub action: presentator_fleet::protocol::NativeAction
}

#[derive(Clone, Debug)]
pub struct VideoGroupCommand {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    pub control: presentator_fleet::protocol::VideoControl
}

#[derive(Clone, Debug, Default)]
pub struct VideoParticipantState {
    pub status: Option<presentator_fleet::protocol::VideoStatus>,
    /// Последнее намерение оператора; сохраняется при offline/reconnect.
    pub desired_muted: bool,
    pub muted_pending: Option<bool>,
    pub last_operation: u64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoSeekPhase {
    Pending,
    Confirmed,
    Failed
}

#[derive(Clone, Debug)]
pub struct VideoSeekRecipient {
    pub operation_id: u64,
    pub session_id: u64,
    pub show_id: u64,
    pub generation: u64,
    pub confirmed: bool,
    pub position: Option<f64>,
    pub observed_operation: Option<u64>,
    pub error: Option<String>
}

#[derive(Clone, Debug)]
pub struct VideoSeekState {
    pub target: f64,
    pub phase: VideoSeekPhase,
    pub deadline: Instant,
    pub recipients: BTreeMap<String, VideoSeekRecipient>,
    pub error: Option<String>
}

impl VideoSeekState {
    pub fn confirmed_count(&self) -> usize {
        self.recipients
            .values()
            .filter(|recipient| recipient.confirmed)
            .count()
    }

    pub fn required_count(&self) -> usize {
        self.recipients.len()
    }

    pub fn diagnostic(&self) -> String {
        if let Some(error) = self.error.as_deref() {
            return error.to_string();
        }
        match self.phase {
            VideoSeekPhase::Pending => format!(
                "перемотка на {:.1} с: подтверждено {}/{}",
                self.target,
                self.confirmed_count(),
                self.required_count()
            ),
            VideoSeekPhase::Confirmed => {
                format!("перемотка на {:.1} с подтверждена всеми участниками", self.target)
            }
            VideoSeekPhase::Failed => format!("перемотка на {:.1} с не подтверждена", self.target)
        }
    }

    fn expire(&mut self, now: Instant) {
        if self.phase != VideoSeekPhase::Pending || now < self.deadline {
            return;
        }
        self.phase = VideoSeekPhase::Failed;
        let pending: Vec<String> = self
            .recipients
            .iter()
            .filter(|(_, recipient)| !recipient.confirmed)
            .map(|(agent_id, recipient)| {
                let observed = recipient
                    .position
                    .map(|position| format!("{position:.1} с"))
                    .unwrap_or_else(|| "позиция неизвестна".into());
                format!("{agent_id}: {observed}")
            })
            .collect();
        self.error = Some(format!(
            "перемотка не подтверждена всеми участниками ({}/{}): {}",
            self.confirmed_count(),
            self.required_count(),
            if pending.is_empty() {
                "нет данных".into()
            } else {
                pending.join(", ")
            }
        ));
    }

    fn mark_failed(&mut self, error: impl Into<String>) {
        if self.phase != VideoSeekPhase::Confirmed {
            self.phase = VideoSeekPhase::Failed;
            self.error = Some(error.into());
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct VideoSeekView {
    pub target: f64,
    pub phase: Option<VideoSeekPhase>,
    pub confirmed: usize,
    pub required: usize,
    pub diagnostic: String
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeActionSendState {
    Queued,
    Planned,
    Sent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SemanticNativeGuard {
    AnimationCompletion { slide: u32 },
    PreviousStep { slide: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NativeSequentialDecision {
    Dispatch,
    AwaitClickCount,
    Withhold(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeActionResult {
    ActionCompleted,
    SlideObserved,
    AnimationStepObserved,
    TriggerObserved,
    VisualPhaseUnknown,
    Failed,
    Cancelled,
    Unconfirmed,
}

#[derive(Clone, Debug)]
pub struct NativeActionTracking {
    pub action: presentator_fleet::protocol::NativeAction,
    pub operation_id: u64,
    pub navigation_intent_id: Option<u64>,
    /// Фактический получатель. Каждый Agent имеет собственную operation identity.
    pub authority_agent: String,
    pub session_id: u64,
    pub show_id: u64,
    pub group_id: u64,
    pub material_sha256: String,
    pub authority_epoch: u64,
    pub send_state: NativeActionSendState,
    pub baseline_slide: Option<u32>,
    pub baseline_click: Option<i32>,
    pub observed_slide: Option<u32>,
    pub observed_click: Option<i32>,
    pub since: Instant,
    pub sent_at: Option<Instant>,
    pub deadline: Instant,
    pub intent_seq: u64,
    pub correction: bool,
    pub superseded: bool,
}

#[derive(Clone, Debug)]
pub struct NativeActionTerminal {
    pub tracking: NativeActionTracking,
    pub result: NativeActionResult,
    pub completed_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NativeIntentParticipantState {
    Pending(u64),
    Skipped,
    NotRequired,
    Terminal(NativeActionResult),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum LocalNavigationSource {
    Operator,
    OperatorHyperlink {
        interaction_id: String,
        region: presentator_core::interactive::InteractiveRegionId,
    },
    OperatorTrigger {
        interaction_id: String,
        trigger: presentator_core::interactive::TriggerIdentity,
    },
    OperatorMedia {
        interaction_id: String,
        media: presentator_core::interactive::MediaIdentity,
        control: MediaControl,
    },
    ChairmanExplicit {
        agent_id: String,
        session_id: u64,
        authority_epoch: u64,
        intent_id: u64,
        source_sequence: u64,
    },
    Chairman {
        agent_id: String,
        session_id: u64,
        authority_epoch: u64,
        sequence: u64,
    },
}

#[derive(Clone, Debug)]
struct LocalNavigationIntent {
    operation_id: u64,
    effect_id: u64,
    engine_generation: u64,
    controller_sequence: u64,
    target_revision: u64,
    action: crate::playback::PlaybackNavAction,
    source: LocalNavigationSource,
    before: crate::playback::NavigationPosition,
    requested_at: Instant,
    deadline: Instant,
    terminal: Option<LocalNavigationOutcome>,
}

fn navigation_intent_source(source: &LocalNavigationSource) -> presentator_engine_api::NavigationIntentSource {
    match source {
        LocalNavigationSource::ChairmanExplicit {
            agent_id,
            intent_id,
            source_sequence,
            ..
        } => presentator_engine_api::NavigationIntentSource::ChairmanExplicit {
            agent_id: agent_id.clone(),
            intent_id: *intent_id,
            source_sequence: *source_sequence,
        },
        _ => presentator_engine_api::NavigationIntentSource::Operator,
    }
}

#[derive(Clone, Debug)]
pub struct MediaGroupCommand {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    pub presentation_sha256: String,
    pub slide_number: u32,
    pub shape_id: i32,
    pub control: MediaControl,
    pub media: Option<presentator_core::interactive::MediaIdentity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnimationStepState {
    /// Нет Native-участников с поддержкой GoToClick — обычная навигация.
    Unsupported,
    /// COM ещё не подтвердил шаг на текущем слайде; переход по слайду
    /// запрещён, чтобы не пропустить анимации.
    Waiting,
    Step {
        slide: u32,
        /// -2 — состояние после всех анимаций.
        click: i32,
        count: Option<i32>
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChairmanNavigationDisposition {
    Accepted,
    Duplicate,
    Stale,
    Deferred,
    SamePosition,
    RequiresReconciliation,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChairmanNavigationOutcome {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub material_sha256: String,
    pub authority_epoch: u64,
    pub sequence: u64,
    pub slide: u32,
    pub click_index: Option<i32>,
    pub click_count: Option<i32>,
    pub disposition: ChairmanNavigationDisposition,
    pub ooxml_action: Option<crate::playback::PlaybackNavAction>,
}

impl ChairmanNavigationOutcome {
    pub(crate) fn new(
        agent_id: &str,
        session_id: u64,
        event: &ChairmanNavigationEvent,
        disposition: ChairmanNavigationDisposition,
        ooxml_action: Option<crate::playback::PlaybackNavAction>,
    ) -> Self {
        Self {
            agent_id: agent_id.to_string(),
            session_id,
            show_id: event.show_id,
            material_sha256: event.presentation_sha256.clone(),
            authority_epoch: event.authority_epoch,
            sequence: event.sequence,
            slide: event.slide,
            click_index: event.click_index,
            click_count: event.click_count,
            disposition,
            ooxml_action,
        }
    }
}

#[derive(Clone, Debug)]
pub struct InteractiveIntentDecision {
    pub ack: InteractiveIntentAck,
    pub action: Option<crate::playback::PlaybackNavAction>,
    pub effect_id: u64,
}

pub fn interactive_intent_ack(
    intent: &InteractiveIntent,
    outcome: InteractiveIntentOutcome,
    reason: Option<String>,
) -> InteractiveIntentAck {
    InteractiveIntentAck {
        intent_id: intent.intent_id,
        source_sequence: intent.source_sequence,
        show_id: intent.show_id,
        authority_epoch: intent.authority_epoch,
        controller_sequence: 0,
        target_revision: 0,
        operation_id: None,
        outcome,
        reason,
    }
}

#[derive(Clone, Debug, Default)]
pub struct NavigationPlan {
    pub commands: Vec<SlideCommand>,
    /// 6.6.4: прямые действия Native PowerPoint без ClickIndex.
    pub native_actions: Vec<NativeActionCommand>,
    /// 6.7.3: команды встроенному медиа Native-участников.
    pub media: Vec<MediaGroupCommand>,
    /// Принятые, но ещё не отправленные намерения, ожидающие media readiness.
    pub media_pending: usize,
    pub open: Vec<OpenCommand>,
    /// Open, созданный управляемым переключением режима, а не recovery.
    pub transition_open: Vec<OpenCommand>,
    pub close: Vec<SlideCommand>,
    /// Абсолютные команды видео для Agent.
    pub video: Vec<VideoGroupCommand>,
    /// Явное ограничение навигации, которое оператор должен увидеть.
    pub notice: Option<String>,
    /// Результат принятия именно текущего Chairman observation. Не является
    /// сетевой командой и не исполняется dispatcher'ом.
    pub chairman_navigation: Option<ChairmanNavigationOutcome>
}

#[derive(Clone, Debug)]
pub struct ActiveShow {
    pub group_id: u64,
    pub material: FileMeta,
    pub kind: Option<MaterialKind>,
    pub participants: BTreeMap<String, AgentSession>,
    /// Active Start override для scoped rejoin; не является next preference.
    pub(crate) assigned_display_modes: BTreeMap<String, DisplayMode>,
    /// Прежнее имя поля сохранено для компактной миграции; тип описывает
    /// слайд, страницу, одиночный материал или отсутствие позиции.
    pub target_slide: ShowPosition,
    /// 6.7.2: целевой шаг анимации на target_slide. None — навигация только
    /// по слайду. -2 означает «после всех анимаций» для Previous.
    pub target_click: Option<i32>,
    /// Независимая XML-оценка обычных шагов по слайдам. Используется только
    /// при неизвестном фактическом ClickCount и не подменяет телеметрию Agent.
    pub animation_expectations: BTreeMap<u32, u32>,
    /// Количество шагов на целевом слайде, если было известно при переходе.
    pub target_click_count: Option<i32>,
    /// 6.7.4: сохранённый шаг из recovery, который не применяется
    /// автоматически. Первое явное действие оператора восстанавливает его.
    pub restore_click: Option<i32>,
    pub total_slides: Option<u32>,
    /// Первый подтверждённый Shown участник этой группы.
    pub started_at: Option<Instant>,
    pub closing: bool,
    pub close_deadline: Option<Instant>,
    /// Поколение последнего намерения оператора, а не фактического статуса Agent.
    pub intent_seq: u64,
    /// Общий Controller order явных Operator/Chairman intentions.
    controller_order: u64,
    /// Источник текущей цели. Локальное наблюдение оператора является фактом,
    /// а не разрешением двигать его окно назад.
    pub target_origin: TargetOrigin,
    /// Момент последнего изменения application target. Позволяет отличить
    /// новую явную коррекцию от старого target, который оператор уже обогнал.
    pub target_changed_at: Option<Instant>,
    /// Идентичность и фаза локального платформенного движка. HWND/COM сюда
    /// не попадают.
    pub local_engine_generation: EngineGeneration,
    pub local_engine_phase: crate::playback::PlaybackPhase,
    pub local_engine_error: Option<String>,
    /// Последняя фактическая позиция локального операторского движка. Само
    /// наличие наблюдения означает, что операторский движок участвует в показе.
    pub operator_observed: Option<PlaybackPosition>,
    pub operator_observed_at: Option<Instant>,
    /// 6.6.3: последняя групповая/индивидуальная перемотка видео. Состояние
    /// хранится до следующего Seek или смены показа, чтобы UI мог отличить
    /// подтверждение от простого отсутствия ожидания.
    pub video_seek: Option<VideoSeekState>,
    /// Ограниченная FIFO-последовательность прямых Native-действий. Каждое
    /// действие имеет свой operation id и intent_seq; подтверждения
    /// обрабатываются по идентичности, а не по порядку поступления.
    pub native_actions: VecDeque<NativeActionTracking>,
    native_action_history: VecDeque<NativeActionTerminal>,
    native_intent_participants: BTreeMap<u64, BTreeMap<String, NativeIntentParticipantState>>,
    local_navigation: VecDeque<LocalNavigationIntent>,
    semantic_native_intent: Option<u64>,
    latest_semantic_native_intent: Option<u64>,
    pub(crate) local_ooxml: bool,
    /// Последнее принятое пользовательское намерение и последний применённый
    /// в FIFO-порядке результат оператора — разные состояния.
    pub current_navigation: Option<NavigationIntentSnapshot>,
    pub last_navigation: Option<NavigationIntentSnapshot>,
    navigation_history: VecDeque<NavigationIntentSnapshot>,
    /// Последний terminal outcome прямого действия (таймаут, offline,
    /// смена authority). Позднее подтверждение его не переписывает.
    pub native_action_outcome: Option<String>,
}

fn native_result_label(result: NativeActionResult) -> &'static str {
    match result {
        NativeActionResult::ActionCompleted => "action_completed",
        NativeActionResult::SlideObserved => "slide_observed",
        NativeActionResult::AnimationStepObserved => "animation_step_observed",
        NativeActionResult::TriggerObserved => "trigger_observed",
        NativeActionResult::VisualPhaseUnknown => "visual_phase_unknown",
        NativeActionResult::Failed => "failed",
        NativeActionResult::Cancelled => "cancelled",
        NativeActionResult::Unconfirmed => "unconfirmed",
    }
}

fn finish_native_action(
    active: &mut ActiveShow,
    index: usize,
    result: NativeActionResult,
    now: Instant,
) {
    let tracking = active.native_actions.remove(index).expect("tracking position checked");
    if let Some(intent) = tracking.navigation_intent_id {
        if let Some(participants) = active.native_intent_participants.get_mut(&intent) {
            let state = participants.entry(tracking.authority_agent.clone()).or_insert(
                NativeIntentParticipantState::Terminal(result),
            );
            let newer_pending = matches!(
                *state,
                NativeIntentParticipantState::Pending(operation)
                    if operation != 0 && operation != tracking.operation_id
            );
            if !newer_pending {
                *state = NativeIntentParticipantState::Terminal(result);
            }
        }
    }
    let elapsed = tracking.sent_at.unwrap_or(tracking.since);
    let newer_pending = active.native_actions.iter().any(|pending| {
        pending.authority_agent == tracking.authority_agent
            && pending.operation_id > tracking.operation_id
    });
    if let Some(participant) = active.participants.get_mut(&tracking.authority_agent) {
        if participant.native_navigation.inflight == Some(tracking.operation_id) {
            participant.native_navigation.inflight = None;
        }
        let stale_projection = newer_pending
            || participant
                .native_navigation
                .last_operation_id
                .is_some_and(|operation| operation > tracking.operation_id);
        if !stale_projection {
            participant.native_navigation.last_operation_id = Some(tracking.operation_id);
            participant.native_navigation.last_ack_ms = Some(
                now.saturating_duration_since(elapsed).as_millis().min(u64::MAX as u128) as u64
            );
            participant.native_navigation.last_outcome = Some(native_result_label(result).into());
            participant.native_navigation.visual_phase_unknown = matches!(
                result,
                NativeActionResult::VisualPhaseUnknown | NativeActionResult::Unconfirmed
            );
            if matches!(result, NativeActionResult::Failed | NativeActionResult::Unconfirmed) {
                participant.native_navigation.requires_reconciliation = true;
            }
        }
    }
    jlog!(
        "[ShowCoordinator] NATIVE_ACTION_TERMINAL agent={} operation={} intent={:?} result={} correction={} elapsed_ms={}",
        tracking.authority_agent,
        tracking.operation_id,
        tracking.navigation_intent_id,
        native_result_label(result),
        tracking.correction,
        now.saturating_duration_since(tracking.since).as_millis()
    );
    active.native_action_history.push_back(NativeActionTerminal {
        tracking,
        result,
        completed_at: now,
    });
    while active.native_action_history.len() > MAX_NATIVE_ACTION_HISTORY {
        active.native_action_history.pop_front();
    }
}

fn semantic_native_click(participant: &Participant, slide: u32, step: i32) -> Option<i32> {
    if step == 0 {
        // Абсолютный GoToSlide/GotoClick(0) имеет подтверждённую начальную
        // фазу. Остальные соответствия изучаются только по ACK semantic intent.
        Some(0)
    } else {
        participant.semantic_clicks.get(&(slide, step)).copied()
    }
}

fn current_ooxml_step(active: &ActiveShow) -> Option<(u32, i32)> {
    let observed = active.operator_observed?;
    Some((observed.slide?, observed.click?))
}

fn confirmed_animation_step(participant: &Participant) -> Option<i32> {
    match participant.display_mode {
        DisplayMode::Native => participant.current_click,
        DisplayMode::Pse => participant.current_semantic_step,
    }
}

fn current_ooxml_animation_running(active: &ActiveShow) -> Option<bool> {
    let (slide, step) = current_ooxml_step(active)?;
    active.last_navigation.as_ref().and_then(|navigation| {
        (navigation.outcome.is_confirmed_action()
            && navigation.after.slide == Some(slide)
            && navigation.after.step == Some(step))
        .then_some(navigation.after.animation_running)
        .flatten()
    })
}

fn ooxml_recovery_click(active: &ActiveShow, participant: &Participant) -> Option<i32> {
    if !participant.animation_sync
        || !participant.absolute_click
        || participant.display_mode != DisplayMode::Native
    {
        return None;
    }
    let (slide, step) = current_ooxml_step(active)?;
    if active.target_slide.index() != Some(slide) {
        return None;
    }
    semantic_native_click(participant, slide, step)
}

fn remember_semantic_click(participant: &mut Participant, slide: u32, step: i32, click: i32) {
    if step < 0 || click < 0 {
        return;
    }
    if participant.semantic_clicks.len() >= MAX_SEMANTIC_CLICK_MAPPINGS
        && !participant.semantic_clicks.contains_key(&(slide, step))
    {
        participant.semantic_clicks.clear();
    }
    participant.semantic_clicks.insert((slide, step), click);
}

fn pump_native_action(
    active: &mut ActiveShow,
    agent_id: &str,
    now: Instant,
    plan: &mut NavigationPlan,
) {
    let Some(participant) = active.participants.get(agent_id) else { return };
    if participant.native_navigation.inflight.is_some()
        || participant.pending.is_some()
        || participant.inflight.is_some()
        || !participant.online
        || participant.phase != PresentationPhase::Shown
        || participant.locally_closed
    {
        return;
    }
    let Some(index) = active.native_actions.iter().position(|tracking| {
        tracking.authority_agent == agent_id
            && tracking.send_state == NativeActionSendState::Queued
            && !tracking.superseded
    }) else {
        return;
    };
    let (baseline_slide, baseline_click) = {
        let participant = active.participants.get(agent_id).expect("participant checked");
        (
            participant.current_position.and_then(ShowPosition::index),
            participant.current_click,
        )
    };
    let tracking = active.native_actions[index].clone();
    if let Some(intent_id) = tracking.navigation_intent_id {
        if let Some(navigation) = active
            .navigation_history
            .iter()
            .find(|navigation| navigation.operation_id == intent_id)
            .cloned()
        {
            let participant = active.participants.get(agent_id).expect("participant checked");
            let sequential = matches!(
                navigation.outcome,
                NavigationOutcome::AnimationStarted
                    | NavigationOutcome::AnimationCompleted
                    | NavigationOutcome::PreviousStep
            );
            let expected_click = (navigation.outcome == NavigationOutcome::AnimationCompleted)
                .then(|| {
                    navigation.before.slide.and_then(|slide| {
                        navigation.before.step.and_then(|step| {
                            semantic_native_click(participant, slide, step)
                        })
                    })
                })
                .flatten();
            let before_click = navigation.before.slide.and_then(|slide| {
                navigation.before.step.and_then(|step| {
                    semantic_native_click(participant, slide, step)
                })
            });
            let legacy_relative = !participant.absolute_click || !participant.animation_sync;
            let decision = if !sequential {
                NativeSequentialDecision::Dispatch
            } else if navigation.before.slide != baseline_slide {
                NativeSequentialDecision::Withhold("slide_mismatch")
            } else if participant.display_mode == DisplayMode::Pse {
                let current_step = confirmed_animation_step(participant);
                if navigation.outcome == NavigationOutcome::PreviousStep
                    && current_step.is_some_and(|step| step <= 0)
                {
                    NativeSequentialDecision::Withhold("previous_pse_boundary")
                } else if navigation.outcome == NavigationOutcome::AnimationStarted
                    && current_step.zip(participant.current_semantic_step_count).is_some_and(
                        |(step, count)| count > 0 && step >= count,
                    )
                {
                    NativeSequentialDecision::Withhold("pse_last_step")
                } else if current_step == navigation.before.step {
                    NativeSequentialDecision::Dispatch
                } else {
                    NativeSequentialDecision::AwaitClickCount
                }
            } else {
                match navigation.outcome {
                    NavigationOutcome::AnimationCompleted => {
                        let initial_completion = navigation.before.step == Some(1)
                            && baseline_click == Some(0);
                        let mapped_completion = expected_click.is_some()
                            && expected_click == baseline_click;
                        if initial_completion || mapped_completion {
                            NativeSequentialDecision::Dispatch
                        } else {
                            NativeSequentialDecision::Withhold("completion_mapping_mismatch")
                        }
                    }
                    NavigationOutcome::PreviousStep => {
                        let mapping_contradicts = !legacy_relative
                            && before_click.is_some_and(|click| Some(click) != baseline_click);
                        if mapping_contradicts {
                            NativeSequentialDecision::Withhold("previous_mapping_mismatch")
                        } else if baseline_click.is_some_and(|click| click > 0) {
                            NativeSequentialDecision::Dispatch
                        } else {
                            NativeSequentialDecision::Withhold("previous_native_boundary")
                        }
                    }
                    NavigationOutcome::AnimationStarted => {
                        let mapping_contradicts = !legacy_relative
                            && before_click.is_some_and(|click| Some(click) != baseline_click);
                        if mapping_contradicts {
                            NativeSequentialDecision::Withhold("next_mapping_mismatch")
                        } else {
                            match baseline_click.zip(participant.current_click_count) {
                                Some((click, count)) if count > 0 && click < count => {
                                    NativeSequentialDecision::Dispatch
                                }
                                Some((click, count)) if count > 0 && click >= count => {
                                    NativeSequentialDecision::Withhold("native_last_click")
                                }
                                Some((_, count)) if count >= 0 => {
                                    NativeSequentialDecision::AwaitClickCount
                                }
                                _ if baseline_click.is_none() => {
                                    NativeSequentialDecision::Withhold("native_click_unknown")
                                }
                                _ => NativeSequentialDecision::AwaitClickCount,
                            }
                        }
                    }
                    _ => NativeSequentialDecision::Dispatch,
                }
            };
            match decision {
                NativeSequentialDecision::Dispatch => {}
                NativeSequentialDecision::AwaitClickCount => {
                    if let Some(participant) = active.participants.get_mut(agent_id) {
                        let first_wait = participant.native_navigation.last_outcome.as_deref()
                            != Some("native_click_count_pending");
                        participant.native_navigation.last_outcome =
                            Some("native_click_count_pending".into());
                        if first_wait {
                            jlog!(
                                "[ShowCoordinator] NATIVE_CLICK_COUNT_WAIT agent={} operation={} intent={} actual={:?}/{:?} count={:?}",
                                agent_id,
                                tracking.operation_id,
                                intent_id,
                                baseline_slide,
                                baseline_click,
                                participant.current_click_count
                            );
                        }
                    }
                    return;
                }
                NativeSequentialDecision::Withhold(reason) => {
                    finish_native_action(active, index, NativeActionResult::Cancelled, now);
                    if let Some(participant) = active.participants.get_mut(agent_id) {
                        participant.native_navigation.requires_reconciliation = true;
                        participant.native_navigation.visual_phase_unknown = true;
                        participant.native_navigation.last_outcome = Some("stale_native_baseline".into());
                    }
                    refresh_navigation_synchronization(active, intent_id);
                    let diagnostic_click = if navigation.outcome == NavigationOutcome::AnimationCompleted {
                        expected_click
                    } else {
                        before_click
                    };
                    jlog!(
                        "[ShowCoordinator] NATIVE_STALE_BASELINE_WITHHELD agent={} operation={} intent={} expected={:?}/{:?} actual={:?}/{:?} reason={}",
                        agent_id,
                        tracking.operation_id,
                        intent_id,
                        navigation.before.slide,
                        diagnostic_click,
                        baseline_slide,
                        baseline_click,
                        reason
                    );
                    return;
                }
            }
            if navigation.outcome == NavigationOutcome::AnimationStarted
                && participant.display_mode == DisplayMode::Native
                && before_click.is_none()
                && !legacy_relative
            {
                jlog!(
                    "[ShowCoordinator] NATIVE_SEMANTIC_MAPPING_PROBE agent={} operation={} intent={} slide={:?} step={:?} baseline={:?}/{:?}",
                    agent_id,
                    tracking.operation_id,
                    intent_id,
                    navigation.before.slide,
                    navigation.before.step,
                    baseline_slide,
                    baseline_click
                );
            }
        }
    }
    let command = {
        let tracking = &mut active.native_actions[index];
        tracking.baseline_slide = baseline_slide;
        tracking.baseline_click = baseline_click;
        tracking.send_state = NativeActionSendState::Planned;
        tracking.sent_at = Some(now);
        tracking.deadline = now + NATIVE_ACTION_CONFIRM_TIMEOUT;
        NativeActionCommand {
            agent_id: agent_id.to_string(),
            session_id: tracking.session_id,
            show_id: tracking.show_id,
            operation_id: tracking.operation_id,
            action: tracking.action.clone(),
        }
    };
    if let Some(participant) = active.participants.get_mut(agent_id) {
        participant.native_navigation.inflight = Some(command.operation_id);
        participant.native_navigation.visual_phase_unknown = false;
    }
    plan.native_actions.push(command);
}

fn refresh_navigation_synchronization(active: &mut ActiveShow, navigation_intent_id: u64) {
    let mut pending = 0usize;
    let mut skipped = 0usize;
    let mut not_required = 0usize;
    let mut results = Vec::new();
    if let Some(participants) = active.native_intent_participants.get(&navigation_intent_id) {
        for state in participants.values() {
            match state {
                NativeIntentParticipantState::Pending(_) => pending += 1,
                NativeIntentParticipantState::Skipped => skipped += 1,
                NativeIntentParticipantState::NotRequired => not_required += 1,
                NativeIntentParticipantState::Terminal(result) => results.push(*result),
            }
        }
    } else {
        let mut agents = Vec::<String>::new();
        for tracking in active
            .native_actions
            .iter()
            .map(|tracking| tracking)
            .chain(active.native_action_history.iter().map(|terminal| &terminal.tracking))
            .filter(|tracking| tracking.navigation_intent_id == Some(navigation_intent_id))
        {
            if !agents.contains(&tracking.authority_agent) {
                agents.push(tracking.authority_agent.clone());
            }
        }
        for agent in agents {
            if active.native_actions.iter().any(|tracking| {
                tracking.authority_agent == agent
                    && tracking.navigation_intent_id == Some(navigation_intent_id)
            }) {
                pending += 1;
            } else if let Some(terminal) = active.native_action_history.iter().rev().find(|terminal| {
                terminal.tracking.authority_agent == agent
                    && terminal.tracking.navigation_intent_id == Some(navigation_intent_id)
            }) {
                results.push(terminal.result);
            }
        }
    }
    let synchronization = if pending > 0 {
        NavigationSynchronization::ActionSent
    } else if results.iter().any(|result| *result == NativeActionResult::Failed) {
        NavigationSynchronization::Failed
    } else if skipped > 0 || results.iter().any(|result| *result == NativeActionResult::Cancelled) {
        NavigationSynchronization::RequiresReconciliation
    } else if results.iter().any(|result| *result == NativeActionResult::Unconfirmed) {
        NavigationSynchronization::Unconfirmed
    } else if results
        .iter()
        .any(|result| *result == NativeActionResult::VisualPhaseUnknown)
    {
        NavigationSynchronization::VisualPhaseUnknown
    } else if !results.is_empty()
        && results
            .iter()
            .all(|result| matches!(*result, NativeActionResult::AnimationStepObserved | NativeActionResult::TriggerObserved))
    {
        NavigationSynchronization::AnimationStepObserved
    } else if !results.is_empty()
        && results.iter().all(|result| *result == NativeActionResult::SlideObserved)
    {
        NavigationSynchronization::SlideObserved
    } else if results.is_empty() && not_required > 0 {
        NavigationSynchronization::NotRequired
    } else if results.is_empty() {
        return;
    } else {
        NavigationSynchronization::VisualPhaseUnknown
    };
    if let Some(last) = active
        .last_navigation
        .as_mut()
        .filter(|last| last.operation_id == navigation_intent_id)
    {
        last.synchronization = synchronization;
    }
    if let Some(current) = active
        .current_navigation
        .as_mut()
        .filter(|current| current.operation_id == navigation_intent_id)
    {
        current.synchronization = synchronization;
    }
}

fn cancel_queued_native_actions(
    active: &mut ActiveShow,
    agent_id: Option<&str>,
    now: Instant,
) {
    let mut intents = HashSet::new();
    loop {
        let Some(index) = active.native_actions.iter().position(|tracking| {
            agent_id.is_none_or(|agent| tracking.authority_agent == agent)
                && tracking.send_state == NativeActionSendState::Queued
        }) else {
            break;
        };
        if let Some(intent) = active.native_actions[index].navigation_intent_id {
            intents.insert(intent);
        }
        finish_native_action(active, index, NativeActionResult::Cancelled, now);
    }
    for intent in intents {
        refresh_navigation_synchronization(active, intent);
    }
}

fn unconfirm_native_action(active: &mut ActiveShow, index: usize, now: Instant) {
    let tracking = active.native_actions[index].clone();
    finish_native_action(active, index, NativeActionResult::Unconfirmed, now);
    cancel_queued_native_actions(active, Some(&tracking.authority_agent), now);
    if let Some(participant) = active.participants.get_mut(&tracking.authority_agent) {
        participant.native_navigation.requires_reconciliation = true;
        participant.native_navigation.visual_phase_unknown = true;
        participant.native_navigation.last_outcome = Some("unconfirmed".into());
    }
    active.native_action_outcome = Some(format!(
        "NativeAction {:?} operation={} agent={} не подтверждено; результат неизвестен",
        tracking.action, tracking.operation_id, tracking.authority_agent
    ));
    if let Some(intent) = tracking.navigation_intent_id {
        refresh_navigation_synchronization(active, intent);
    }
}

fn supersede_stale_corrections(
    active: &mut ActiveShow,
    navigation_intent_id: u64,
    now: Instant,
) {
    loop {
        let Some(index) = active.native_actions.iter().position(|tracking| {
            tracking.correction
                && tracking.navigation_intent_id != Some(navigation_intent_id)
                && tracking.send_state == NativeActionSendState::Queued
        }) else {
            break;
        };
        finish_native_action(active, index, NativeActionResult::Cancelled, now);
    }
    for tracking in &mut active.native_actions {
        if tracking.correction && tracking.navigation_intent_id != Some(navigation_intent_id) {
            tracking.superseded = true;
        }
    }
}

fn queue_native_correction(
    active: &mut ActiveShow,
    tracking: &NativeActionTracking,
    status: &PresentationStatus,
    now: Instant,
    next_operation: &mut dyn FnMut() -> u64,
) -> bool {
    let Some(navigation_intent_id) = tracking.navigation_intent_id else {
        return false;
    };
    let no_progress = tracking.baseline_slide == status.current_slide
        && tracking.baseline_click.is_some()
        && tracking.baseline_click == status.click_index;
    let next_click_confirmed = status
        .click_index
        .zip(status.click_count)
        .is_some_and(|(click, count)| count > 0 && click < count);
    let newer_action = active
        .native_actions
        .iter()
        .any(|pending| pending.authority_agent == tracking.authority_agent);
    let can_correct = active
        .last_navigation
        .as_ref()
        .is_some_and(|last| last.operation_id == navigation_intent_id
            && last.outcome == NavigationOutcome::AnimationStarted)
        && active.latest_semantic_native_intent == Some(navigation_intent_id)
        && active.target_slide.index() == status.current_slide
        && active
            .participants
            .get(&tracking.authority_agent)
            .is_some_and(|participant| {
                participant.animation_sync
                    && participant.pending.is_none()
                    && participant.inflight.is_none()
                    && !participant.native_navigation.requires_reconciliation
                    && participant.native_navigation.correction_attempts < MAX_NATIVE_CORRECTIONS
            });
    if !no_progress
        || !next_click_confirmed
        || tracking.correction
        || tracking.superseded
        || newer_action
        || !can_correct
    {
        return false;
    }
    let operation_id = next_operation();
    if let Some(participants) = active.native_intent_participants.get_mut(&navigation_intent_id) {
        participants.insert(
            tracking.authority_agent.clone(),
            NativeIntentParticipantState::Pending(operation_id),
        );
    }
    if let Some(participant) = active.participants.get_mut(&tracking.authority_agent) {
        participant.native_navigation.correction_attempts += 1;
        participant.native_navigation.last_outcome = Some("correction_queued".into());
    }
    active.native_actions.push_back(NativeActionTracking {
        action: presentator_fleet::protocol::NativeAction::Next,
        operation_id,
        navigation_intent_id: Some(navigation_intent_id),
        authority_agent: tracking.authority_agent.clone(),
        session_id: tracking.session_id,
        show_id: tracking.show_id,
        group_id: tracking.group_id,
        material_sha256: tracking.material_sha256.clone(),
        authority_epoch: tracking.authority_epoch,
        send_state: NativeActionSendState::Queued,
        baseline_slide: status.current_slide,
        baseline_click: status.click_index,
        observed_slide: None,
        observed_click: None,
        since: now,
        sent_at: None,
        deadline: now + LOCAL_NAVIGATION_CONFIRM_TIMEOUT,
        intent_seq: active.intent_seq,
        correction: true,
        superseded: false,
    });
    jlog!(
        "[ShowCoordinator] NATIVE_STEP_CORRECTION_QUEUED agent={} source_operation={} correction_operation={} intent={} baseline={:?}/{:?}",
        tracking.authority_agent,
        tracking.operation_id,
        operation_id,
        navigation_intent_id,
        status.current_slide,
        status.click_index
    );
    true
}

fn queue_absolute_slide_recovery(
    active: &mut ActiveShow,
    agent_id: &str,
    actual_slide: u32,
    now: Instant,
    next_operation: &mut dyn FnMut() -> u64,
) -> Option<SlideCommand> {
    let target_slide = active.target_slide.index()?;
    let target_click = active.participants.get(agent_id).and_then(|participant| {
        if active.local_ooxml {
            if participant.display_mode == DisplayMode::Pse {
                current_ooxml_step(active).map(|(_, step)| step)
            } else {
                ooxml_recovery_click(active, participant)
            }
        } else {
            active.target_click.filter(|_| {
                participant.animation_sync && participant.display_mode == DisplayMode::Native
            })
        }
    });
    cancel_queued_native_actions(active, Some(agent_id), now);
    for tracking in &mut active.native_actions {
        if tracking.authority_agent == agent_id {
            tracking.superseded = true;
        }
    }
    let participant = active.participants.get_mut(agent_id)?;
    if !participant.online
        || participant.locally_closed
        || !matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
        || !participant.slide_sync
        || participant.phase != PresentationPhase::Shown
        || participant.actual_show_id != Some(participant.show_id)
    {
        return None;
    }
    let operation_id = next_operation();
    // Новая accepted target заменяет ещё не исполненную absolute цель. Если
    // прежняя команда уже отправлена, send_pending дождётся именно её terminal
    // ACK и только затем отправит актуальную absolute operation.
    participant.pending = Some(PendingSlide {
        operation_id,
        target_slide,
        target_click,
        absolute_click: target_click.is_some()
            && participant.absolute_click
            && participant.display_mode == DisplayMode::Native,
        sent: false,
        accepted: false,
        deadline: now + SLIDE_CONFIRM_TIMEOUT,
        error: None,
        force: true,
    });
    participant.native_navigation.requires_reconciliation = true;
    participant.native_navigation.visual_phase_unknown = true;
    participant.native_navigation.last_outcome = Some("absolute_slide_recovery".into());
    jlog!(
        "[ShowCoordinator] NATIVE_ABSOLUTE_RECOVERY agent={} operation={} actual={} target={} click={:?} relative_replay=false",
        agent_id,
        operation_id,
        actual_slide,
        target_slide,
        target_click
    );
    let mut plan = NavigationPlan::default();
    send_pending(participant, &mut plan);
    (!plan.commands.is_empty()).then(|| plan.commands.remove(0))
}

fn record_navigation(active: &mut ActiveShow, snapshot: NavigationIntentSnapshot) {
    if active
        .current_navigation
        .as_ref()
        .is_some_and(|current| current.operation_id == snapshot.operation_id)
    {
        active.current_navigation = Some(snapshot.clone());
    }
    active.last_navigation = Some(snapshot.clone());
    active.navigation_history.push_back(snapshot);
    while active.navigation_history.len() > MAX_NAVIGATION_HISTORY {
        if let Some(expired) = active.navigation_history.pop_front() {
            active.native_intent_participants.remove(&expired.operation_id);
        }
    }
    while active.native_intent_participants.len() > MAX_NAVIGATION_HISTORY {
        if let Some(oldest) = active.native_intent_participants.keys().next().copied() {
            active.native_intent_participants.remove(&oldest);
        }
    }
}

/// Прогнозируемый target_click не может быть больше подтверждённого
/// ClickCount текущего слайда. None остаётся неизвестным, а не нулём.
fn normalize_animation_click(click: Option<i32>, count: Option<i32>) -> Option<i32> {
    match (click, count) {
        (Some(click), Some(count)) if click >= 0 && count >= 0 && click > count => Some(count),
        _ => click,
    }
}

#[derive(Clone, Debug)]
pub struct RetiredShow {
    pub material: FileMeta,
    pub participant: AgentSession
}

#[derive(Clone, Debug, Default)]
pub struct StartPlan {
    pub close: Vec<SlideCommand>,
    pub close_local: bool
}

/// 7.6.3: компактная сводка завершения. `closing` — онлайн-участники,
/// которые ещё не подтвердили Idle; `offline` и `failed` учитываются отдельно.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CloseSummary {
    pub total: usize,
    pub confirmed: usize,
    pub closing: usize,
    pub offline: usize,
    pub failed: usize
}

#[derive(Clone, Debug, Default)]
pub struct ShowCoordinator {
    selected_targets: HashSet<String>,
    /// Поколение действующего Runtime/Fleet handle для identity recovery plan.
    runtime_instance: u64,
    /// Монотонная граница Close/ForceReset; не зависит от SessionId и wall clock.
    reset_epoch: u64,
    active: Option<ActiveShow>,
    retired: BTreeMap<(String, u64), RetiredShow>,
    /// Отправленный автоматический Close retired-показа. Повтор в той же
    /// сессии допускается только после ограниченного числа неудачных отправок.
    retired_close_ops: BTreeMap<(String, u64), RetiredCloseState>,
    /// Текущая авторизованная сессия Agent. Статусы других сессий не применяются.
    authorized: BTreeMap<String, u64>,
    /// Единственный председатель активного мероприятия.
    chairman: Option<ChairmanAuthority>,
    /// Выбранное оператором устройство, которое сохраняется между PPTX-докладами.
    chairman_appointment: Option<String>,
    /// Текущая автоматическая подготовка/согласование полномочий.
    chairman_transfer: Option<ChairmanTransfer>,
    /// Поколение намерения назначения; отдельно от authority_epoch и intent_seq.
    chairman_intent_seq: u64,
    /// Один ожидающий transport-отзыв прежнего Native Chairman.
    chairman_revocation: Option<(String, u64)>,
    /// Монотонное поколение права управления; не связано с intent_seq позиции.
    authority_epoch: u64,
    /// Дополнительное время мероприятия до перезапуска Controller. Таймер
    /// складывает его с текущим Instant и не зависит от uptime компьютера.
    timer_offset: Duration,
    /// Выбранный оператором режим для следующего запуска. Не является режимом
    /// активной группы и не подменяет желаемые режимы участников.
    next_display_modes: BTreeMap<String, DisplayMode>,
    /// Глобальный forced mode применяется только к следующему PPTX показу.
    forced_display_mode: Option<DisplayMode>,
    /// Явные операции 8.8. Ключ — участник активной группы; результаты не
    /// переносятся на другой group_id или материал.
    restore_operations: BTreeMap<String, RestoreOperation>
}

impl ShowCoordinator {
    pub fn selected_targets(&self) -> &HashSet<String> {
        &self.selected_targets
    }

    pub(crate) fn set_runtime_instance(&mut self, runtime_instance: u64) {
        self.runtime_instance = runtime_instance;
    }

    fn desired_state(&self, agent_id: &str) -> Option<DesiredShowState> {
        let active = self.active.as_ref()?;
        let participant = active.participants.get(agent_id)?;
        Some(desired_projection(
            self.runtime_instance,
            self.reset_epoch,
            active,
            participant,
        ))
    }

    pub fn reconciliation_plan(
        &self,
        agent_id: &str,
        material_ready: bool,
        now: Instant,
    ) -> Option<ReconciliationPlan> {
        let desired = self.desired_state(agent_id)?;
        let active = self.active.as_ref()?;
        let participant = active.participants.get(agent_id)?;
        let session_authority = self
            .authorized
            .get(agent_id)
            .is_none_or(|session_id| *session_id == participant.session_id);
        let observed = participant.observed_state(session_authority);
        let identity_matches = observed.show_id == Some(participant.show_id)
            && material_matches(&active.material, observed.material.as_ref());
        let resource_origin = if identity_matches {
            ResourceOrigin::Desired
        } else if let Some(show_id) = observed.show_id {
            let known = self
                .retired
                .get(&(agent_id.to_string(), show_id))
                .is_some_and(|retired| material_matches(&retired.material, observed.material.as_ref()));
            if known {
                ResourceOrigin::KnownPrevious
            } else if observed.material.is_some() && observed.phase != PresentationPhase::Idle {
                ResourceOrigin::Foreign
            } else {
                ResourceOrigin::Unknown
            }
        } else {
            ResourceOrigin::Unknown
        };
        let recovery = participant.recovery.as_ref();
        let video_recovery = participant.video_recovery.as_ref();
        let video = active.kind == Some(MaterialKind::Video);
        let context = RecoveryContext {
            material_ready,
            open_requested: if video {
                video_recovery.is_some_and(|recovery| {
                    matches!(recovery.phase, VideoRecoveryPhase::WaitingStatus | VideoRecoveryPhase::WaitingMaterial)
                })
            } else {
                recovery.is_some_and(|recovery| recovery.phase == RecoveryPhase::WaitingMaterial)
            },
            failed: if video {
                video_recovery.is_some_and(|recovery| recovery.phase == VideoRecoveryPhase::Failed)
            } else {
                recovery.is_some_and(|recovery| recovery.phase == RecoveryPhase::Failed)
            },
            explicit_restore: if video {
                video_recovery.is_some_and(|recovery| recovery.explicit)
            } else {
                recovery.is_some_and(|recovery| recovery.explicit)
            },
            attempts: if video {
                video_recovery.map_or(0, |recovery| recovery.attempts)
            } else {
                recovery.map_or(0, |recovery| recovery.open_attempts)
            },
            retry_at: if video {
                video_recovery.and_then(|recovery| recovery.retry_at)
            } else {
                recovery.and_then(|recovery| recovery.retry_at)
            },
            pending_operation: if video {
                video_recovery.and_then(|recovery| recovery.operation_id)
            } else {
                recovery.and_then(|recovery| recovery.operation_id)
            },
            resource_origin,
            waiting_for_resource_release: recovery.is_some_and(|recovery| recovery.restored)
                && resource_origin == ResourceOrigin::KnownPrevious,
        };
        Some(reconcile(&desired, &observed, &context, now))
    }

    /// Назначенный дополнительный источник управления, а не эксклюзивный
    /// владелец навигации. Operator сохраняет право при любом значении.
    pub fn control_source(&self) -> ControlSource {
        match &self.chairman {
            Some(chairman) => ControlSource::Chairman(chairman.agent_id.clone()),
            None => ControlSource::Operator
        }
    }

    /// Локальный движок оператора закрылся/пересоздаётся: его прежняя
    /// позиция больше не является наблюдением текущего показа.
    pub fn clear_local_observation(&mut self) {
        if let Some(active) = self.active.as_mut() {
            active.operator_observed = None;
            active.operator_observed_at = None;
        }
    }

    /// Принять identity/phase локального платформенного движка. Наблюдение
    /// относится только к текущей группе и SHA-256; более старое поколение
    /// игнорируется.
    pub fn observe_local_engine(
        &mut self,
        observation: crate::playback::LocalEngineObservation,
        now: Instant,
    ) {
        let Some(active) = self.active.as_mut() else { return };
        if active.group_id != observation.group_id
            || !active
                .material
                .sha256
                .eq_ignore_ascii_case(&observation.material_sha256)
            || observation.generation < active.local_engine_generation
            || observation.authority_epoch != self.authority_epoch
        {
            return;
        }
        if observation.generation == active.local_engine_generation
            && matches!(
                active.local_engine_phase,
                crate::playback::PlaybackPhase::Closing
                    | crate::playback::PlaybackPhase::Idle
                    | crate::playback::PlaybackPhase::Failed
                    | crate::playback::PlaybackPhase::Unconfirmed
            )
            && active.local_engine_generation.0 != 0
            && matches!(
                observation.phase,
                crate::playback::PlaybackPhase::Opening | crate::playback::PlaybackPhase::Active
            )
        {
            return;
        }
        active.local_engine_generation = observation.generation;
        active.local_engine_phase = observation.phase;
        active.local_ooxml = observation.kind == EngineKind::OoxmlPowerPoint;
        active.local_engine_error = (observation.phase
            == crate::playback::PlaybackPhase::Failed)
            .then(|| "локальный движок сообщил об ошибке".to_string());
        match observation.phase {
            crate::playback::PlaybackPhase::Active => {
                if let Some(position) = observation.position {
                    active.operator_observed = Some(position);
                    active.operator_observed_at = Some(now);
                }
            }
            crate::playback::PlaybackPhase::Preparing
            | crate::playback::PlaybackPhase::Opening => {
                active.operator_observed = None;
                active.operator_observed_at = None;
            }
            crate::playback::PlaybackPhase::Closing
            | crate::playback::PlaybackPhase::Idle
            | crate::playback::PlaybackPhase::Failed
            | crate::playback::PlaybackPhase::Unconfirmed => {
                active.operator_observed = None;
                active.operator_observed_at = None;
            }
        }
        if active.local_ooxml && active.local_engine_phase == crate::playback::PlaybackPhase::Active {
            let unmapped: Vec<String> = active.participants.values()
                .filter(|participant| {
                    participant.agent_id != LOCAL_TARGET
                        && participant.display_mode == DisplayMode::Native
                        && participant.online
                        && participant.phase == PresentationPhase::Shown
                        && ooxml_recovery_click(active, participant).is_none()
                })
                .map(|participant| participant.agent_id.clone())
                .collect();
            for agent_id in unmapped {
                if let Some(participant) = active.participants.get_mut(&agent_id) {
                    participant.native_navigation.requires_reconciliation = true;
                    participant.native_navigation.visual_phase_unknown = true;
                    participant.native_navigation.last_outcome =
                        Some("ooxml_phase_mapping_unknown".into());
                }
            }
        }
    }

    /// Read-only playback view for the local operator adapter and future
    /// OOXML frontend. It derives authority from the same coordinator that
    /// dispatches group commands, so no second control loop is introduced.
    pub fn playback_snapshot(&self, revision: u64) -> PlaybackSnapshot {
        let Some(active) = self.active.as_ref() else {
            return PlaybackSnapshot {
                authority: PlaybackAuthority::Operator,
                pending_capacity: MAX_NATIVE_ACTIONS,
                revision,
                ..PlaybackSnapshot::default()
            };
        };
        let authority = match self.control_source() {
            ControlSource::Chairman(agent_id) => PlaybackAuthority::Chairman(agent_id),
            ControlSource::Operator if self.restore_running() || active.target_origin == TargetOrigin::Recovery => {
                PlaybackAuthority::Recovery
            }
            ControlSource::Operator => PlaybackAuthority::Operator,
        };
        let engine = match EngineKind::resolve(
            active.kind,
            if active.local_ooxml { DisplayMode::Pse } else { DisplayMode::Native },
        ) {
            Ok(engine) => engine,
            Err(error) => {
                jlog!("[ShowCoordinator] ENGINE_RESOLUTION_FAILED reason={error}");
                EngineKind::None
            }
        };
        let desired = PlaybackPosition::from_show(
            active.target_slide,
            active.restore_click.or(active.target_click),
            active.target_click_count,
        );
        let correction = {
            use CorrectionReason as Reason;
            let authority_correction = |reason: CorrectionReason| PlaybackCorrection {
                apply: true,
                target: desired,
                reason,
                intent_seq: active.intent_seq,
            };
            match &authority {
                PlaybackAuthority::Chairman(_) => {
                    authority_correction(Reason::Chairman)
                }
                PlaybackAuthority::Recovery => authority_correction(Reason::Recovery),
                PlaybackAuthority::Operator => match active.target_origin {
                    TargetOrigin::LocalObservation => PlaybackCorrection {
                        apply: false,
                        target: desired,
                        reason: Reason::LocalObservation,
                        intent_seq: active.intent_seq,
                    },
                    TargetOrigin::AgentTelemetry => {
                        let accepted = active.local_engine_phase
                            != crate::playback::PlaybackPhase::Active
                            && active.operator_observed.is_none();
                        PlaybackCorrection {
                            apply: accepted,
                            target: desired,
                            reason: if accepted {
                                Reason::AgentTelemetryAccepted
                            } else {
                                Reason::AgentTelemetryStale
                            },
                            intent_seq: active.intent_seq,
                        }
                    }
                    TargetOrigin::Chairman => authority_correction(Reason::Chairman),
                    TargetOrigin::Recovery => authority_correction(Reason::Recovery),
                    TargetOrigin::Synchronization => {
                        authority_correction(Reason::Synchronization)
                    }
                    TargetOrigin::OperatorCommand => {
                        let apply = match (
                            active.target_changed_at,
                            active.operator_observed_at,
                        ) {
                            (_, None) => true,
                            (None, Some(_)) => false,
                            (Some(target_at), Some(observed_at)) => target_at > observed_at,
                        };
                        PlaybackCorrection {
                            apply,
                            target: desired,
                            reason: if apply {
                                Reason::OperatorCommandNewer
                            } else {
                                Reason::OperatorCommandObsolete
                            },
                            intent_seq: active.intent_seq,
                        }
                    }
                },
            }
        };
        let video = if active.kind == Some(MaterialKind::Video) {
            active
                .participants
                .values()
                .filter(|participant| participant.online)
                .find_map(|participant| {
                    participant
                        .video
                        .status
                        .as_ref()
                        .filter(|status| {
                            status.material_sha256.is_empty()
                                || status
                                    .material_sha256
                                    .eq_ignore_ascii_case(&active.material.sha256)
                        })
                        .cloned()
                })
        } else {
            None
        };
        let agent_navigation = active
            .participants
            .values()
            .filter(|participant| participant.agent_id != LOCAL_TARGET)
            .map(|participant| {
                let tracking = participant
                    .native_navigation
                    .inflight
                    .and_then(|operation_id| {
                        active.native_actions.iter().find(|tracking| {
                            tracking.authority_agent == participant.agent_id
                                && tracking.operation_id == operation_id
                        })
                    })
                    .or_else(|| {
                        active.native_actions.iter().find(|tracking| {
                            tracking.authority_agent == participant.agent_id
                        })
                    });
                let terminal = active.native_action_history.iter().rev().find(|terminal| {
                    terminal.tracking.authority_agent == participant.agent_id
                });
                let queue_depth = active
                    .native_actions
                    .iter()
                    .filter(|pending| pending.authority_agent == participant.agent_id)
                    .count();
                let phase = if !participant.online {
                    AgentNavigationPhase::Offline
                } else if participant.native_navigation.requires_reconciliation {
                    AgentNavigationPhase::RequiresReconciliation
                } else if participant.native_navigation.visual_phase_unknown {
                    AgentNavigationPhase::VisualPhaseUnknown
                } else if let Some(tracking) = tracking {
                    match tracking.send_state {
                        NativeActionSendState::Queued | NativeActionSendState::Planned => {
                            AgentNavigationPhase::Queued
                        }
                        NativeActionSendState::Sent => AgentNavigationPhase::ActionSent,
                    }
                } else if let Some(terminal) = terminal {
                    match terminal.result {
                        NativeActionResult::ActionCompleted => AgentNavigationPhase::ActionCompleted,
                        NativeActionResult::SlideObserved => AgentNavigationPhase::SlideObserved,
                        NativeActionResult::AnimationStepObserved | NativeActionResult::TriggerObserved => {
                            AgentNavigationPhase::AnimationStepObserved
                        }
                        NativeActionResult::VisualPhaseUnknown => {
                            AgentNavigationPhase::VisualPhaseUnknown
                        }
                        NativeActionResult::Failed => AgentNavigationPhase::Failed,
                        NativeActionResult::Cancelled => AgentNavigationPhase::Cancelled,
                        NativeActionResult::Unconfirmed => AgentNavigationPhase::Unconfirmed,
                    }
                } else if queue_depth > 0 {
                    AgentNavigationPhase::Queued
                } else {
                    AgentNavigationPhase::NotRequired
                };
                AgentNavigationSnapshot {
                    agent_id: participant.agent_id.clone(),
                    session_id: participant.session_id,
                    show_id: participant.show_id,
                    display_mode: participant.display_mode,
                    operation_id: tracking.map_or_else(
                        || terminal.map(|terminal| terminal.tracking.operation_id),
                        |tracking| Some(tracking.operation_id),
                    ),
                    navigation_intent_id: tracking.map_or_else(
                        || terminal.and_then(|terminal| terminal.tracking.navigation_intent_id),
                        |tracking| tracking.navigation_intent_id,
                    ),
                    phase,
                    queue_depth,
                    target_slide: active.target_slide.index(),
                    observed: NavigationPosition {
                        slide: participant.current_position.and_then(ShowPosition::index),
                        step: match participant.display_mode {
                            DisplayMode::Native => participant.current_click,
                            DisplayMode::Pse => participant.current_semantic_step,
                                            },
                        step_count: match participant.display_mode {
                            DisplayMode::Native => participant.current_click_count,
                            DisplayMode::Pse => participant.current_semantic_step_count,
                                            },
                        animation_running: (participant.display_mode == DisplayMode::Pse)
                            .then_some(participant.current_semantic_animation_running)
                            .flatten(),
                    },
                    semantic_native_mapping_known: !active.local_ooxml
                        || participant.display_mode != DisplayMode::Native
                        || ooxml_recovery_click(active, participant).is_some(),
                    requires_reconciliation: participant.native_navigation.requires_reconciliation,
                    visual_phase_unknown: participant.native_navigation.visual_phase_unknown,
                    correction_attempts: participant.native_navigation.correction_attempts,
                    last_outcome: participant.native_navigation.last_outcome.clone(),
                    last_ack_ms: participant.native_navigation.last_ack_ms,
                }
            })
            .collect();
        PlaybackSnapshot {
            group_id: active.group_id,
            material_sha256: active.material.sha256.clone(),
            kind: active.kind,
            engine,
            capabilities: engine.capabilities(),
            engine_generation: active.local_engine_generation,
            phase: active.local_engine_phase,
            engine_error: active.local_engine_error.clone(),
            authority,
            authority_epoch: self.authority_epoch,
            target_origin: active.target_origin,
            correction,
            desired,
            target_changed_at: active.target_changed_at,
            operator_observed: active.operator_observed,
            operator_observed_at: active.operator_observed_at,
            pending: active
                .native_actions
                .iter()
                .map(|tracking| PendingPlaybackOperation {
                    operation_id: tracking.operation_id,
                    kind: match tracking.action {
                        presentator_fleet::protocol::NativeAction::Next => PlaybackOperationKind::NativeNext,
                        presentator_fleet::protocol::NativeAction::Previous => {
                            PlaybackOperationKind::NativePrevious
                        }
                        presentator_fleet::protocol::NativeAction::ActivateTrigger { .. } => {
                            PlaybackOperationKind::NativeTrigger
                        }
                    },
                    requested_at: tracking.since,
                    deadline: tracking.deadline,
                })
                .collect(),
            pending_capacity: MAX_NATIVE_ACTIONS,
            last_operation_outcome: active.native_action_outcome.clone(),
            animation_step: (active.target_click, active.target_click_count),
            current_navigation: active.current_navigation.clone(),
            last_navigation: active.last_navigation.clone(),
            navigation_history: active.navigation_history.iter().cloned().collect(),
            pending_local_navigation: active.local_navigation.len(),
            agent_navigation,
            video,
            intent_seq: active.intent_seq,
            revision,
        }
    }

    /// Текущая автоматическая подготовка выбранного кандидата.
    pub fn chairman_transfer(&self) -> Option<&ChairmanTransfer> {
        self.chairman_transfer.as_ref()
    }

    /// Выбранное оператором устройство, сохраняемое между PPTX-докладами.
    pub fn chairman_appointment(&self) -> Option<&str> {
        self.chairman_appointment.as_deref()
    }

    pub fn chairman_state_for_agent(&self, agent_id: &str) -> Option<ChairmanAuthorityState> {
        if let Some(chairman) = self.chairman.as_ref() {
            if chairman.agent_id == agent_id
                && self.authorized.get(agent_id) == Some(&chairman.session_id)
            {
                return Some(ChairmanAuthorityState {
                    show_id: chairman.show_id,
                    presentation_sha256: chairman.material_sha256.clone(),
                    authority_epoch: chairman.authority_epoch
                });
            }
        }
        let transfer = self.chairman_transfer.as_ref()?;
        if transfer.candidate != agent_id
            || transfer.phase != ChairmanTransferPhase::AwaitingAuthority
            || transfer.authority_epoch == 0
            || self.authorized.get(agent_id) != Some(&transfer.session_id)
        {
            return None;
        }
        Some(ChairmanAuthorityState {
            show_id: transfer.show_id,
            presentation_sha256: transfer.material_sha256.clone(),
            authority_epoch: transfer.authority_epoch
        })
    }

    /// Начать автоматическую подготовку председателя. Кандидат может сейчас
    /// использовать PSE или Native: режимы переключаются существующими переходами.
    /// `Ok(false)` означает, что это устройство уже действует как председатель.
    pub fn begin_chairman_transfer(&mut self, agent_id: &str, now: Instant) -> Result<bool, String> {
        let (session_id, requires_ack, modes, kind) = {
            let active = self.active.as_ref().ok_or("нет активного мероприятия")?;
            if active.closing {
                return Err("мероприятие завершается".into());
            }
            let kind = active
                .kind
                .ok_or("формат активного материала неизвестен")?;
            if !matches!(kind, MaterialKind::PowerPoint | MaterialKind::Video) {
                return Err("председатель поддерживается только для PowerPoint и видео".into());
            }
            if agent_id == LOCAL_TARGET {
                return Err("локальный Controller не может быть удалённым председателем".into());
            }
            let participant = active
                .participants
                .get(agent_id)
                .ok_or("Agent не участвует в активном мероприятии")?;
            let supported = if kind == MaterialKind::Video {
                participant.chairman_video
            } else {
                participant.chairman_control
            };
            if !supported {
                return Err(if kind == MaterialKind::Video {
                    "Agent не поддерживает полномочия председателя видео".into()
                } else {
                    "Agent не поддерживает режим председателя".into()
                });
            }
            if !participant.online {
                return Err("Agent не подключён".into());
            }
            if self.authorized.get(agent_id) != Some(&participant.session_id) {
                return Err("сессия Agent не авторизована".into());
            }
            if participant.locally_closed {
                return Err("показ Agent локально закрыт; сначала восстановите его".into());
            }
            if participant.last_status_error.is_some() {
                return Err("runtime Agent сообщил ошибку".into());
            }
            if kind == MaterialKind::Video {
                let video = participant
                    .video
                    .status
                    .as_ref()
                    .filter(|video| {
                        !matches!(
                            video.state,
                            presentator_fleet::protocol::VideoPhase::Failed
                                | presentator_fleet::protocol::VideoPhase::Closing
                                | presentator_fleet::protocol::VideoPhase::Closed
                        )
                    })
                    .ok_or("актуальный VideoRuntime не подтверждён")?;
                if participant.phase == PresentationPhase::Failed {
                    return Err("VideoRuntime Agent сообщил ошибку".into());
                }
                if participant.actual_show_id != Some(participant.show_id) {
                    return Err("фактический show_id видео не подтверждён".into());
                }
                if !participant.actual_material.as_ref().is_some_and(|file| {
                    file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                        && file.size == active.material.size
                }) {
                    return Err("фактический материал видео не совпадает с активным".into());
                }
                if video.material_sha256.is_empty()
                    || !video
                        .material_sha256
                        .eq_ignore_ascii_case(&active.material.sha256)
                {
                    return Err("VideoRuntime относится к другому материалу".into());
                }
            }
            if self.chairman.as_ref().is_some_and(|chairman| {
                chairman.agent_id == agent_id
                    && chairman.session_id == participant.session_id
                    && chairman.kind == kind
            }) && self.chairman_transfer.is_none()
            {
                return Ok(false);
            }
            if self.chairman_transfer.as_ref().is_some_and(|transfer| {
                transfer.candidate == agent_id && transfer.phase != ChairmanTransferPhase::Failed
            }) {
                return Ok(false);
            }
            // PSE имеет собственный typed Chairman executor; существующий
            // Native participant не перезапускается.
            let modes: Vec<(String, DisplayMode)> = if kind == MaterialKind::PowerPoint
                && !matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
            {
                vec![(agent_id.to_string(), DisplayMode::Native)]
            } else {
                Vec::new()
            };
            (
                participant.session_id,
                participant.chairman_ack,
                modes,
                kind
            )
        };
        self.chairman_intent_seq = self.chairman_intent_seq.saturating_add(1).max(1);
        let intent_seq = self.chairman_intent_seq;
        self.chairman_transfer = None;
        // Прежнее право отзывается до любых переключений. На время подготовки
        // управление принадлежит оператору.
        self.revoke_authority("назначен новый председатель");
        self.chairman_appointment = Some(agent_id.to_string());
        for (id, mode) in modes {
            let locally_closed = self
                .active
                .as_ref()
                .and_then(|active| active.participants.get(&id))
                .is_some_and(|participant| participant.locally_closed);
            if locally_closed {
                if let Some(participant) = self
                    .active
                    .as_mut()
                    .and_then(|active| active.participants.get_mut(&id))
                {
                    participant.display_mode = mode;
                    participant.error = None;
                }
                continue;
            }
            if let Err(error) = self.request_display_mode(&id, mode, now) {
                self.abort_chairman_control("не удалось подготовить режимы");
                return Err(error);
            }
        }
        self.chairman_transfer = Some(ChairmanTransfer::new(
            agent_id.to_string(),
            session_id,
            kind,
            intent_seq,
            requires_ack,
            now
        ));
        jlog!(
            "[ShowCoordinator] CHAIRMAN_PREPARE agent={agent_id} session={session_id} intent={intent_seq} ack={requires_ack}"
        );
        Ok(true)
    }

    /// Снять активное назначение или отменить его подготовку. Уже выполненные
    /// переключения режимов не откатываются: устройства продолжают показ.
    pub fn cancel_chairman_transfer(&mut self) -> Result<(), String> {
        if self.chairman_transfer.is_none() && self.chairman.is_none() {
            return Err("председатель не назначен".into());
        }
        self.abort_chairman_control("председатель снят оператором");
        Ok(())
    }

    fn abort_chairman_control(&mut self, reason: &str) {
        let had_transfer = self.chairman_transfer.take().is_some();
        let had_chairman = self.chairman.is_some();
        let had_appointment = self.chairman_appointment.take().is_some();
        if had_transfer || had_chairman || had_appointment {
            self.chairman_intent_seq = self.chairman_intent_seq.saturating_add(1).max(1);
            self.cancel_native_actions(reason, None);
            self.cancel_pending_media("authority_changed", None);
        }
        self.revoke_authority(reason);
    }

    fn revoke_authority(&mut self, reason: &str) -> bool {
        let status_error = self.active.as_ref().and_then(|active| {
            self.chairman.as_ref().and_then(|chairman| {
                active.participants.get(&chairman.agent_id).and_then(|participant| participant.last_status_error.clone())
            })
        });
        let Some(old) = self.chairman.take() else { return false };
        self.chairman_revocation = Some((old.agent_id.clone(), old.session_id));
        self.authority_epoch = self.authority_epoch.saturating_add(1).max(1);
        jlog!(
            "[ShowCoordinator] CHAIRMAN_REVOKE agent={} epoch={} reason={reason} status_error={status_error:?}",
            old.agent_id,
            self.authority_epoch
        );
        true
    }

    pub fn pending_chairman_revocation(&self) -> Option<(String, u64)> {
        self.chairman_revocation.clone()
    }

    pub fn finish_chairman_revocation(&mut self, agent_id: &str, session_id: u64) {
        if self.chairman_revocation.as_ref().is_some_and(|pending| pending.0 == agent_id && pending.1 == session_id) {
            self.chairman_revocation = None;
        }
    }

    fn fail_chairman_transfer(&mut self, reason: &str) {
        if let Some(transfer) = self.chairman_transfer.as_mut() {
            transfer.phase = ChairmanTransferPhase::Failed;
            transfer.delivered = false;
            transfer.error = Some(reason.to_string());
        }
        jlog!("[ShowCoordinator] CHAIRMAN_PREPARE_FAILED reason={reason}");
    }

    /// Проверить готовность и при необходимости выдать новое поколение права.
    /// Возвращённое состояние должно быть доставлено Agent; активация произойдёт
    /// только после подтверждения (или успешной доставки для Agent 7.CHAIR.1).
    pub fn chairman_prepare_tick(
        &mut self,
        now: Instant
    ) -> Result<Option<ChairmanAuthorityState>, String> {
        let Some(mut transfer) = self.chairman_transfer.clone() else { return Ok(None) };
        if transfer.phase == ChairmanTransferPhase::Failed {
            return Ok(None);
        }
        let Some(active) = self.active.as_ref() else {
            self.abort_chairman_control("мероприятие завершено");
            return Err("мероприятие завершено".into());
        };
        if active.closing {
            self.abort_chairman_control("мероприятие завершается");
            return Err("мероприятие завершается".into());
        }
        let active_kind = active
            .kind
            .ok_or_else(|| "формат материала неизвестен".to_string())?;
        if active_kind != transfer.kind
            || !matches!(active_kind, MaterialKind::PowerPoint | MaterialKind::Video)
        {
            self.abort_chairman_control("активный материал больше не поддерживает председателя");
            return Err("активный материал изменился".into());
        }
        let Some(participant) = active.participants.get(&transfer.candidate) else {
            self.abort_chairman_control("кандидат исключён из группы");
            return Err("кандидат исключён из группы".into());
        };
        let supported = if active_kind == MaterialKind::Video {
            participant.chairman_video
        } else {
            participant.chairman_control
        };
        let fatal = if !supported {
            Some("Agent больше не поддерживает председателя".to_string())
        } else if !participant.online {
            Some("кандидат потерял связь".to_string())
        } else if self.authorized.get(&transfer.candidate) != Some(&participant.session_id)
            || participant.session_id != transfer.session_id
        {
            Some("сессия кандидата больше не авторизована".to_string())
        } else if participant.locally_closed {
            Some("кандидат локально закрыл показ".to_string())
        } else if participant.phase == PresentationPhase::Failed
            || participant.last_status_error.is_some()
        {
            Some("runtime кандидата сообщил ошибку".to_string())
        } else if active_kind == MaterialKind::Video {
            if !participant
                .video
                .status
                .as_ref()
                .is_some_and(|video| {
                    !matches!(
                        video.state,
                        presentator_fleet::protocol::VideoPhase::Failed
                            | presentator_fleet::protocol::VideoPhase::Closing
                            | presentator_fleet::protocol::VideoPhase::Closed
                    )
                })
            {
                Some("VideoRuntime кандидата не подтверждён".to_string())
            } else {
                None
            }
        } else if !matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse) {
            Some("кандидат переключён в режим без Chairman executor".to_string())
        } else {
            None
        };
        if let Some(reason) = fatal {
            self.abort_chairman_control(&reason);
            return Err(reason);
        }
        let transition_error = {
            let candidate_error = participant
                .display_transition
                .as_ref()
                .filter(|transition| transition.phase == DisplayTransitionPhase::Failed)
                .and_then(|transition| transition.error.clone())
                .or_else(|| {
                    participant
                        .recovery
                        .as_ref()
                        .filter(|recovery| recovery.phase == RecoveryPhase::Failed)
                        .and_then(|recovery| recovery.error.clone())
                });
            candidate_error.or_else(|| {
                active.participants.values().find_map(|other| {
                    if other.agent_id == transfer.candidate || other.agent_id == LOCAL_TARGET {
                        return None;
                    }
                    other
                        .display_transition
                        .as_ref()
                        .filter(|transition| transition.phase == DisplayTransitionPhase::Failed)
                        .and_then(|transition| transition.error.clone())
                        .or_else(|| {
                            other
                                .recovery
                                .as_ref()
                                .filter(|recovery| recovery.phase == RecoveryPhase::Failed)
                                .and_then(|recovery| recovery.error.clone())
                        })
                })
            })
        };
        if let Some(error) = transition_error {
            let reason = format!("не удалось подготовить режим: {error}");
            self.fail_chairman_transfer(&reason);
            return Err(reason);
        }
        let candidate_ready = self.chairman_candidate_ready(&transfer);
        let others_ready = self.chairman_others_ready(&transfer);
        if let Some(reason) = candidate_ready.err().or(others_ready.err()) {
            transfer.error = Some(reason);
            let timed_out = now >= transfer.deadline;
            self.chairman_transfer = Some(transfer);
            if timed_out {
                let reason = "не удалось подготовить председателя за отведённое время";
                self.fail_chairman_transfer(reason);
                return Err(reason.into());
            }
            return Ok(None);
        }
        let target = if active_kind == MaterialKind::Video {
            None
        } else {
            Some(
                active
                    .target_slide
                    .index()
                    .ok_or("целевая позиция неизвестна")?
            )
        };
        let issue_intent_seq = active.intent_seq;
        let show_id = participant.show_id;
        let material_sha256 = active.material.sha256.clone();
        if transfer.phase == ChairmanTransferPhase::AwaitingAuthority {
            let position_changed = active_kind == MaterialKind::PowerPoint
                && (participant.current_position != target.map(ShowPosition::Indexed)
                    || participant.pending.is_some()
                    || participant.inflight.is_some());
            if position_changed {
                transfer.phase = ChairmanTransferPhase::AwaitingPosition;
                transfer.delivered = false;
                transfer.retry_at = Some(now + CHAIRMAN_RETRY_DELAY);
                transfer.error = Some("позиция изменилась во время согласования".into());
                transfer.deadline = now + CHAIRMAN_PREPARE_TIMEOUT;
                self.chairman_transfer = Some(transfer);
                return Ok(None);
            }
            if transfer.requires_ack {
                if now < transfer.deadline {
                    self.chairman_transfer = Some(transfer);
                    return Ok(None);
                }
                if transfer.authority_attempts >= MAX_CHAIRMAN_ATTEMPTS {
                    let reason = "Agent не подтвердил полномочия председателя";
                    self.fail_chairman_transfer(reason);
                    return Err(reason.into());
                }
                transfer.phase = ChairmanTransferPhase::AwaitingPosition;
                transfer.delivered = false;
                transfer.retry_at = Some(now + CHAIRMAN_RETRY_DELAY);
                transfer.error = Some("нет подтверждения полномочий; повтор".into());
                transfer.deadline = now + CHAIRMAN_PREPARE_TIMEOUT;
                self.chairman_transfer = Some(transfer);
                return Ok(None);
            }
            if transfer.delivered {
                self.activate_chairman(&transfer, 0, ChairmanInputMode::Observation);
                return Ok(None);
            }
            if now < transfer.deadline {
                self.chairman_transfer = Some(transfer);
                return Ok(None);
            }
            let reason = "полномочия не доставлены Agent";
            self.fail_chairman_transfer(reason);
            return Err(reason.into());
        }
        if transfer.retry_at.is_some_and(|retry| now < retry) {
            self.chairman_transfer = Some(transfer);
            return Ok(None);
        }
        if transfer.authority_attempts >= MAX_CHAIRMAN_ATTEMPTS {
            let reason = "исчерпаны попытки выдачи полномочий председателя";
            self.fail_chairman_transfer(reason);
            return Err(reason.into());
        }
        transfer.authority_attempts = transfer.authority_attempts.saturating_add(1);
        self.authority_epoch = self.authority_epoch.saturating_add(1).max(1);
        transfer.phase = ChairmanTransferPhase::AwaitingAuthority;
        transfer.authority_epoch = self.authority_epoch;
        transfer.show_id = show_id;
        transfer.material_sha256 = material_sha256.clone();
        transfer.issued_intent_seq = issue_intent_seq;
        transfer.delivered = false;
        transfer.retry_at = None;
        transfer.deadline = now + CHAIRMAN_AUTHORITY_TIMEOUT;
        transfer.error = None;
        let epoch = transfer.authority_epoch;
        self.chairman_transfer = Some(transfer);
        jlog!(
            "[ShowCoordinator] CHAIRMAN_AUTHORITY agent={} show={show_id} epoch={epoch} intent={}",
            self.chairman_appointment.as_deref().unwrap_or("?"),
            self.chairman_transfer
                .as_ref()
                .map_or(0, |transfer| transfer.intent_seq)
        );
        Ok(Some(ChairmanAuthorityState {
            show_id,
            presentation_sha256: material_sha256,
            authority_epoch: epoch
        }))
    }

    fn chairman_candidate_ready(&self, transfer: &ChairmanTransfer) -> Result<(), String> {
        let active = self.active.as_ref().ok_or("нет активного мероприятия")?;
        let participant = active
            .participants
            .get(&transfer.candidate)
            .ok_or("кандидат исключён из группы")?;
        if participant.display_transition.is_some() {
            return Err("кандидат переключает режим".into());
        }
        if participant.show_id == 0 || participant.actual_show_id != Some(participant.show_id) {
            return Err("runtime кандидата ещё не подтверждён".into());
        }
        if !participant.actual_material.as_ref().is_some_and(|file| {
            file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                && file.size == active.material.size
        }) {
            return Err("фактический материал кандидата не совпадает с активным".into());
        }
        if active.kind == Some(MaterialKind::Video) {
            if participant.recovery.is_some() {
                return Err("кандидат восстанавливает VideoRuntime".into());
            }
            let video = participant
                .video
                .status
                .as_ref()
                .ok_or("VideoRuntime кандидата не подтверждён")?;
            if matches!(
                video.state,
                presentator_fleet::protocol::VideoPhase::Failed
                    | presentator_fleet::protocol::VideoPhase::Closing
                    | presentator_fleet::protocol::VideoPhase::Closed
            ) {
                return Err("VideoRuntime кандидата недоступен".into());
            }
            if video.material_sha256.is_empty()
                || !video
                    .material_sha256
                    .eq_ignore_ascii_case(&active.material.sha256)
            {
                return Err("VideoRuntime кандидата относится к другому материалу".into());
            }
            return Ok(());
        }
        if participant.recovery.is_some() {
            return Err("кандидат восстанавливается".into());
        }
        if participant.pending.is_some() || participant.inflight.is_some() {
            return Err("у кандидата есть незавершённая команда навигации".into());
        }
        if participant.phase != PresentationPhase::Shown {
            return Err("фактический показ кандидата ещё не подтверждён".into());
        }
        if !matches!(participant.actual_display_mode, Some(DisplayMode::Native | DisplayMode::Pse)) {
            return Err("кандидат ещё не показывает Native/PSE".into());
        }
        if participant.current_position != Some(active.target_slide) {
            return Err("кандидат ещё не на актуальной целевой позиции".into());
        }
        Ok(())
    }

    fn chairman_others_ready(&self, transfer: &ChairmanTransfer) -> Result<(), String> {
        // Остальные устройства сохраняют назначенные им движки.
        // Они сохраняют собственные режимы и не блокируют подготовку
        // председателя; их состояние отображается отдельно.
        let _ = transfer;
        Ok(())
    }

    fn activate_chairman(
        &mut self,
        transfer: &ChairmanTransfer,
        last_sequence: u64,
        input_mode: ChairmanInputMode,
    ) {
        self.cancel_native_actions("chairman authority activated", None);
        let (last_click_index, last_click_count) = self
            .active
            .as_ref()
            .and_then(|active| active.participants.get(&transfer.candidate))
            .map(|participant| (participant.current_click, participant.current_click_count))
            .unwrap_or((None, None));
        self.chairman = Some(ChairmanAuthority {
            agent_id: transfer.candidate.clone(),
            session_id: transfer.session_id,
            show_id: transfer.show_id,
            material_sha256: transfer.material_sha256.clone(),
            kind: transfer.kind,
            authority_epoch: transfer.authority_epoch,
            last_sequence,
            input_mode,
            last_explicit_sequence: 0,
            interactive_history: VecDeque::new(),
            started_navigation_sequence: None,
            last_video_sequence: 0,
            last_media_sequence: 0,
            last_click_index,
            last_click_count,
            deferred_navigation: None
        });
        self.chairman_transfer = None;
        jlog!(
            "[ShowCoordinator] CHAIRMAN_ACTIVE agent={} show={} epoch={} seq={last_sequence} input_mode={input_mode:?}",
            transfer.candidate,
            transfer.show_id,
            transfer.authority_epoch
        );
    }

    /// Результат постановки сообщения в очередь сессии Agent. Успех ещё не
    /// означает применение; для Agent 7.CHAIR.1 это единственная доступная
    /// точка подтверждения доставки.
    pub fn on_chairman_authority_delivered(
        &mut self,
        agent_id: &str,
        session_id: u64,
        state: &Option<ChairmanAuthorityState>,
        result: &Result<(), String>,
        now: Instant
    ) {
        let Some(mut transfer) = self.chairman_transfer.clone() else { return };
        if transfer.candidate != agent_id || transfer.session_id != session_id {
            return;
        }
        let Some(state) = state.as_ref() else { return };
        if state.authority_epoch != transfer.authority_epoch {
            return;
        }
        match result {
            Ok(()) => {
                transfer.delivered = true;
                transfer.error = None;
                // Для ack-совместимого Agent окно ожидания начинается после
                // доставки, а не после постановки в очередь Controller.
                transfer.deadline = now + CHAIRMAN_AUTHORITY_TIMEOUT;
                self.chairman_transfer = Some(transfer);
            }
            Err(error) => {
                transfer.delivered = false;
                transfer.delivery_attempts = transfer.delivery_attempts.saturating_add(1);
                transfer.error = Some(error.clone());
                if transfer.delivery_attempts >= MAX_CHAIRMAN_ATTEMPTS {
                    self.chairman_transfer = Some(transfer);
                    self.fail_chairman_transfer("не удалось доставить полномочия Agent");
                } else {
                    transfer.retry_at = Some(now + CHAIRMAN_RETRY_DELAY);
                    transfer.deadline = now + CHAIRMAN_AUTHORITY_TIMEOUT;
                    self.chairman_transfer = Some(transfer);
                }
            }
        }
    }

    /// Agent подтвердил применение/отзыв только после проверки Native/PSE runtime.
    /// Краткая форма для тестов; UI использует `on_chairman_ack_reconciled`,
    /// чтобы принять фактическую позицию председателя и сразу разослать её.
    #[cfg(any(test, debug_assertions))]
    pub fn on_chairman_ack(
        &mut self,
        agent_id: &str,
        session_id: u64,
        ack: &ChairmanAuthorityAck,
        now: Instant
    ) -> Result<bool, String> {
        self.on_chairman_ack_reconciled(agent_id, session_id, ack, now, &mut || 0)
            .map(|(active, _)| active)
    }

    pub fn on_chairman_ack_reconciled(
        &mut self,
        agent_id: &str,
        session_id: u64,
        ack: &ChairmanAuthorityAck,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<(bool, NavigationPlan), String> {
        self.on_chairman_ack_reconciled_with_mode(
            agent_id,
            session_id,
            ack,
            ChairmanInputMode::Observation,
            now,
            next_operation,
        )
    }

    pub fn on_chairman_ack_reconciled_with_mode(
        &mut self,
        agent_id: &str,
        session_id: u64,
        ack: &ChairmanAuthorityAck,
        input_mode: ChairmanInputMode,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<(bool, NavigationPlan), String> {
        let Some(mut transfer) = self.chairman_transfer.clone() else {
            // Поздний ack после активации/отзыва не меняет текущее состояние.
            return Ok((false, NavigationPlan::default()));
        };
        if transfer.candidate != agent_id || transfer.session_id != session_id {
            return Ok((false, NavigationPlan::default()));
        }
        let Some(state) = ack.state.as_ref() else {
            // Подтверждение отзыва не делает оператора председателем.
            return Ok((false, NavigationPlan::default()));
        };
        if state.authority_epoch != transfer.authority_epoch
            || transfer.phase != ChairmanTransferPhase::AwaitingAuthority
        {
            return Ok((false, NavigationPlan::default()));
        }
        if state.show_id != transfer.show_id
            || !state
                .presentation_sha256
                .eq_ignore_ascii_case(&transfer.material_sha256)
        {
            return Err("подтверждение относится к другому runtime".into());
        }
        let target = self
            .active
            .as_ref()
            .and_then(|active| active.target_slide.index());
        {
            let Some(active) = self.active.as_ref() else {
                return Err("мероприятие уже завершено".into());
            };
            if active.closing {
                return Err("мероприятие завершается; полномочия не активируются".into());
            }
            if self.authorized.get(agent_id) != Some(&session_id) {
                return Err("подтверждение пришло из неавторизованной сессии".into());
            }
            let Some(participant) = active.participants.get(agent_id) else {
                return Err("кандидат больше не участвует в мероприятии".into());
            };
            if !participant.online || participant.session_id != session_id {
                return Err("сессия кандидата больше не активна".into());
            }
            if input_mode == ChairmanInputMode::Explicit
                && !(participant.chairman_explicit_input
                    && participant.interactive_next
                    && participant.interactive_previous)
            {
                return Err("Agent заявил explicit input без согласованных capabilities".into());
            }
            if participant.recovery.is_some() || participant.display_transition.is_some() {
                transfer.phase = ChairmanTransferPhase::AwaitingPosition;
                transfer.delivered = false;
                transfer.retry_at = Some(now + CHAIRMAN_RETRY_DELAY);
                transfer.deadline = now + CHAIRMAN_PREPARE_TIMEOUT;
                transfer.error = Some("кандидат восстанавливается или переключает режим".into());
                self.chairman_transfer = Some(transfer);
                return Ok((false, NavigationPlan::default()));
            }
            if transfer.kind == MaterialKind::Video {
                if participant.last_status_error.is_some()
                    || participant.phase == PresentationPhase::Failed
                    || !participant.video.status.as_ref().is_some_and(|video| {
                        !matches!(
                            video.state,
                            presentator_fleet::protocol::VideoPhase::Failed
                                | presentator_fleet::protocol::VideoPhase::Closing
                                | presentator_fleet::protocol::VideoPhase::Closed
                        )
                    })
                {
                    return Err("VideoRuntime кандидата не подтверждён".into());
                }
            } else if participant.phase != PresentationPhase::Shown
                || !matches!(participant.actual_display_mode, Some(DisplayMode::Native | DisplayMode::Pse))
                || participant.last_status_error.is_some()
            {
                return Err("Native/PSE runtime кандидата не подтверждён".into());
            }
        }
        if !ack.applied {
            transfer.delivered = false;
            transfer.authority_attempts = transfer.authority_attempts.saturating_add(1);
            transfer.error = Some(
                ack.error
                    .clone()
                    .unwrap_or_else(|| "Agent не применил полномочия".into())
            );
            if transfer.authority_attempts >= MAX_CHAIRMAN_ATTEMPTS {
                self.chairman_transfer = Some(transfer);
                self.fail_chairman_transfer("Agent не применил полномочия председателя");
                return Err("Agent не применил полномочия председателя".into());
            }
            transfer.phase = ChairmanTransferPhase::AwaitingPosition;
            transfer.retry_at = Some(now + CHAIRMAN_RETRY_DELAY);
            transfer.deadline = now + CHAIRMAN_PREPARE_TIMEOUT;
            self.chairman_transfer = Some(transfer);
            return Ok((false, NavigationPlan::default()));
        }
        if transfer.kind == MaterialKind::Video {
            let active = self.active.as_ref().ok_or("мероприятие уже завершено")?;
            let participant = active
                .participants
                .get(agent_id)
                .ok_or("кандидат больше не участвует в мероприятии")?;
            let video = participant
                .video
                .status
                .as_ref()
                .ok_or("VideoRuntime кандидата не подтверждён")?;
            if matches!(
                video.state,
                presentator_fleet::protocol::VideoPhase::Failed
                    | presentator_fleet::protocol::VideoPhase::Closing
                    | presentator_fleet::protocol::VideoPhase::Closed
            ) {
                return Err("VideoRuntime кандидата недоступен".into());
            }
            if video.material_sha256.is_empty()
                || !video
                    .material_sha256
                    .eq_ignore_ascii_case(&transfer.material_sha256)
                || participant.actual_show_id != Some(transfer.show_id)
            {
                return Err("подтверждение относится к другому видео".into());
            }
            self.activate_chairman(&transfer, 0, ChairmanInputMode::Observation);
            return Ok((true, NavigationPlan::default()));
        }
        let total = self.active.as_ref().and_then(|active| active.total_slides);
        if ack.slide.is_none_or(|slide| slide == 0)
            || total.is_some_and(|total| ack.slide.is_some_and(|slide| slide > total))
        {
            return Err("подтверждённая позиция председателя вне диапазона".into());
        }
        let same_intent = self
            .active
            .as_ref()
            .is_some_and(|active| active.intent_seq == transfer.issued_intent_seq);
        let current_ok = self
            .active
            .as_ref()
            .and_then(|active| active.participants.get(agent_id))
            .is_some_and(|participant| {
                participant.current_position == target.map(ShowPosition::Indexed)
                    && participant.pending.is_none()
                    && participant.inflight.is_none()
            });
        if current_ok && ack.slide == target {
            self.activate_chairman(&transfer, ack.sequence, input_mode);
            return Ok((true, NavigationPlan::default()));
        }
        if same_intent {
            if let Some(slide) = ack.slide {
                // Оператор не менял цель. Фактическая позиция председателя —
                // согласованная исходная точка; первый переход не теряется.
                if let Some(active) = self.active.as_mut() {
                    if let Some(participant) = active.participants.get_mut(agent_id) {
                        participant.current_position = Some(ShowPosition::Indexed(slide));
                        participant.pending = None;
                        participant.inflight = None;
                    }
                }
                self.activate_chairman(&transfer, ack.sequence, input_mode);
                let plan = self.change_target(
                    slide,
                    false,
                    false,
                    now,
                    next_operation,
                    Some(agent_id),
                    TargetOrigin::Chairman,
                )?;
                return Ok((true, plan));
            }
        }
        // Оператор изменил цель во время согласования. Полномочия этого
        // поколения снимаются; после выхода на новую цель будет выдано новое.
        transfer.phase = ChairmanTransferPhase::AwaitingPosition;
        transfer.delivered = false;
        transfer.retry_at = Some(now + CHAIRMAN_RETRY_DELAY);
        transfer.deadline = now + CHAIRMAN_PREPARE_TIMEOUT;
        transfer.error = Some("позиция изменилась до применения полномочий".into());
        self.chairman_transfer = Some(transfer);
        Ok((false, NavigationPlan::default()))
    }

    /// Совместимый административный alias: снять председателя в любом состоянии.
    pub fn capture_control(&mut self) -> Result<(), String> {
        if self.chairman.is_none() && self.chairman_transfer.is_none() {
            return Err("активного председателя нет".into());
        }
        self.abort_chairman_control("председатель снят оператором");
        Ok(())
    }

    /// Проверить, что право всё ещё относится к живому Native/PSE показу.
    pub fn validate_chairman(&mut self) -> Option<String> {
        let reason = self.chairman_invalidation_reason();
        if let Some(reason) = &reason {
            self.abort_chairman_control(reason);
        }
        reason
    }

    fn chairman_invalidation_reason(&self) -> Option<String> {
        let chairman = self.chairman.as_ref()?;
        let Some(active) = self.active.as_ref() else {
            return Some("мероприятие завершено".into());
        };
        if active.closing {
            return Some("мероприятие завершается".into());
        }
        let active_kind = active.kind?;
        if active_kind != chairman.kind {
            return Some("формат материала мероприятия изменился".into());
        }
        if !matches!(active_kind, MaterialKind::PowerPoint | MaterialKind::Video) {
            return Some("активный материал больше не поддерживает председателя".into());
        }
        if !chairman.material_sha256.eq_ignore_ascii_case(&active.material.sha256) {
            return Some("материал мероприятия изменился".into());
        }
        let Some(participant) = active.participants.get(&chairman.agent_id) else {
            return Some("председатель исключён из группы".into());
        };
        if !participant.chairman_control {
            return Some("Agent больше не поддерживает председателя".into());
        }
        if !participant.online {
            return Some("председатель потерял связь".into());
        }
        if self.authorized.get(&chairman.agent_id) != Some(&chairman.session_id)
            || participant.session_id != chairman.session_id
        {
            return Some("сессия председателя больше не авторизована".into());
        }
        if participant.locally_closed {
            return Some("председатель локально закрыл показ".into());
        }
        if participant.recovery.is_some() || participant.display_transition.is_some() {
            return Some("председатель восстанавливается или переключает режим".into());
        }
        if active_kind == MaterialKind::Video {
            let video = participant.video.status.as_ref()?;
            if matches!(
                video.state,
                presentator_fleet::protocol::VideoPhase::Failed
                    | presentator_fleet::protocol::VideoPhase::Closing
                    | presentator_fleet::protocol::VideoPhase::Closed
            ) {
                return Some("VideoRuntime председателя недоступен".into());
            }
            if video.material_sha256.is_empty()
                || !video
                    .material_sha256
                    .eq_ignore_ascii_case(&chairman.material_sha256)
            {
                return Some("VideoRuntime председателя относится к другому материалу".into());
            }
            return None;
        }
        if participant.phase != PresentationPhase::Shown {
            return Some("показ председателя не подтверждён".into());
        }
        if !matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
            || !matches!(participant.actual_display_mode, Some(DisplayMode::Native | DisplayMode::Pse))
        {
            return Some("председатель больше не показывает Native/PSE".into());
        }
        if participant.show_id != chairman.show_id
            || participant.actual_show_id != Some(chairman.show_id)
        {
            return Some("runtime председателя изменился".into());
        }
        if !participant.actual_material.as_ref().is_some_and(|file| {
            file.sha256.eq_ignore_ascii_case(&chairman.material_sha256)
                && file.size == active.material.size
        }) {
            return Some("материал фактического показа председателя изменился".into());
        }
        if participant.last_status_error.as_deref()
            == Some("фактический переход PowerPoint не подтверждён; COM-вызов ещё выполняется")
            && participant.inflight.is_some()
        {
            // Это ещё выполняющаяся абсолютная операция, а не terminal outcome.
            // Успешный terminal снимет warning тем же operation id; власть не
            // отзывается и поэтому не восстанавливается после позднего ответа.
            return None;
        }
        if participant.last_status_error.is_some() {
            return Some("Native runtime председателя сообщил ошибку".into());
        }
        None
    }

    /// Текущая авторизованная сессия Agent из реестра Controller.
    pub fn authorize_session(&mut self, agent_id: &str, session_id: u64) {
        let session_changed = self
            .authorized
            .get(agent_id)
            .is_some_and(|previous| *previous != session_id);
        if session_changed {
            self.cancel_native_actions("session changed", Some(agent_id));
            self.cancel_pending_media("session_changed", Some(agent_id));
            self.invalidate_stale_network_pending(agent_id, session_id);
        }
        self.authorized.insert(agent_id.to_string(), session_id);
        if self.chairman_revocation.as_ref().is_some_and(|pending| pending.0 == agent_id && pending.1 != session_id) {
            self.chairman_revocation = None;
        }
        let authority_changed = self.chairman.as_ref().is_some_and(|chairman| {
            chairman.agent_id == agent_id && chairman.session_id != session_id
        });
        let candidate_changed = self.chairman_transfer.as_ref().is_some_and(|transfer| {
            transfer.candidate == agent_id && transfer.session_id != session_id
        });
        if authority_changed || candidate_changed {
            self.abort_chairman_control("сессия председателя изменилась");
        }
        if let Some(active) = self.active.as_mut() {
            let intent_seq = active.intent_seq;
            let video_active = active.kind == Some(MaterialKind::Video);
            if let Some(participant) = active.participants.get_mut(agent_id) {
                if participant.session_id != session_id {
                    let interrupted_transition = participant.display_transition.take().is_some();
                    let previous_recovery = participant.recovery.take();
                    let previous_video_recovery = participant.video_recovery.take();
                    participant.session_id = session_id;
                    participant.state_seq = 0;
                    participant.observation_confirmed = false;
                    participant.pending = None;
                    participant.pending_media.clear();
                    participant.inflight = None;
                    // Режим и show_id — желаемое состояние Controller. Фактические
                    // данные прежней сессии больше не являются доказательством.
                    participant.actual_display_mode = None;
                    participant.actual_show_id = None;
                    participant.actual_material = None;
                    participant.last_status_error = None;
                    participant.error = previous_recovery
                        .as_ref()
                        .filter(|recovery| recovery.phase == RecoveryPhase::Failed)
                        .and_then(|recovery| recovery.error.clone());
                    // Незавершённый переход старой сессии не считается
                    // подтверждённым. Его операцию Close/Open поглощает recovery,
                    // поэтому второй автомат переключения не создаётся.
                    // Желаемый display_mode сохраняется без подмены Native.
                    participant.online = false;
                    participant.video.status = None;
                    participant.video.muted_pending = None;
                    // Reconnect меняет транспортную authority, но не identity цели
                    // и не выдаёт новый автоматический retry budget.
                    participant.video_recovery = (video_active
                        && !participant.locally_closed)
                        .then(|| {
                            let mut recovery = previous_video_recovery.unwrap_or_else(|| {
                                VideoRecovery::new(session_id, intent_seq, Instant::now())
                            });
                            recovery.session_id = session_id;
                            recovery.intent_seq = intent_seq;
                            if !matches!(recovery.phase, VideoRecoveryPhase::Opening | VideoRecoveryPhase::Failed) {
                                recovery.phase = VideoRecoveryPhase::WaitingStatus;
                            }
                            recovery
                        });
                    participant.recovery = (!video_active && !participant.locally_closed).then(|| {
                        let mut recovery = previous_recovery.unwrap_or_else(|| {
                            RecoveryState::new(session_id, intent_seq)
                        });
                        recovery.session_id = session_id;
                        recovery.intent_seq = intent_seq;
                        recovery.resume_transition |= interrupted_transition;
                        if !matches!(recovery.phase, RecoveryPhase::Opening | RecoveryPhase::Closing | RecoveryPhase::Failed) {
                            recovery.phase = RecoveryPhase::AwaitingStatus;
                            recovery.operation_id = None;
                            recovery.operation_deadline = None;
                        }
                        recovery
                    });
                }
            }
        }
        // Прежний показ, ожидающий подтверждённого закрытия, можно закрыть
        // командой в новую авторизованную сессию: show_id остаётся прежним,
        // а Agent ответит Idle, если такого показа уже нет.
        for retired in self.retired.values_mut() {
            if retired.participant.agent_id == agent_id
                && retired.participant.session_id != session_id
            {
                retired.participant.session_id = session_id;
                retired.participant.online = true;
                retired.participant.state_seq = 0;
            }
        }
    }

    /// Fleet-сервер остановлен: соединения больше не авторизованы, но сведения
    /// о возможных показах сохраняются до подтверждённого состояния.
    pub fn revoke_sessions(&mut self) {
        self.abort_chairman_control("авторизованные сессии отозваны");
        self.chairman_revocation = None;
        self.authorized.clear();
        self.cancel_native_actions("fleet sessions revoked", None);
        self.cancel_pending_media("sessions_revoked", None);
        if let Some(active) = self.active.as_mut() {
            for participant in active.participants.values_mut() {
                if participant.agent_id != LOCAL_TARGET {
                    participant.online = false;
                }
            }
        }
        for retired in self.retired.values_mut() {
            if retired.participant.agent_id != LOCAL_TARGET {
                retired.participant.online = false;
            }
        }
    }

    pub fn set_target_selected(&mut self, agent_id: &str, selected: bool) {
        if selected {
            self.selected_targets.insert(agent_id.into());
        } else {
            self.selected_targets.remove(agent_id);
        }
    }

    pub fn force_reset_participant(&mut self, agent_id: &str) -> StartPlan {
        self.reset_epoch = self.reset_epoch.saturating_add(1).max(1);
        self.exclude_participant(agent_id)
    }

    /// Точечно исключить Agent из активного показа. Использует существующий
    /// scoped Close/retired lifecycle: остальные участники, группа, show_id,
    /// председатель и локальные ресурсы не затрагиваются. Поздний Shown/Open
    /// этого Agent попадёт в retired и будет закрыт повторно, а не вернёт его в
    /// active participants.
    pub fn exclude_participant(&mut self, agent_id: &str) -> StartPlan {
        let mut plan = StartPlan::default();
        self.restore_operations.remove(agent_id);
        self.cancel_native_actions("participant excluded", Some(agent_id));
        let Some(active) = self.active.as_mut() else {
            return plan;
        };
        if active.closing {
            // Во время закрытия группы отдельный Close не требуется: решение
            // политики применится к следующему показу.
            return plan;
        }
        let material = active.material.clone();
        let intent_seq = active.intent_seq;
        let Some(mut participant) = active.participants.remove(agent_id) else {
            return plan;
        };
        let open_in_flight = participant.recovery.as_ref().is_some_and(|recovery| {
            recovery.phase == RecoveryPhase::Opening && recovery.operation_id.is_some()
        });
        participant.pending = None;
        participant.inflight = None;
        participant.display_transition = None;
        participant.recovery = None;
        participant.video_recovery = None;
        participant.error = None;
        if participant.phase == PresentationPhase::Idle && !open_in_flight {
            // Подтверждённый Idle не удерживает физический ресурс и не требует
            // retired Close.
            self.selected_targets.remove(agent_id);
            return plan;
        }
        participant.phase = PresentationPhase::Closing;
        push_close(&mut plan, &participant);
        let close_sent = participant.online;
        let key = (agent_id.to_string(), participant.show_id);
        let session_id = participant.session_id;
        self.retired.insert(
            key.clone(),
            RetiredShow {
                material,
                participant,
            },
        );
        if close_sent {
            self.retired_close_ops.insert(
                key,
                RetiredCloseState {
                    session_id,
                    operation_id: 0,
                    sends: 1,
                    retry_at: None,
                },
            );
        }
        self.selected_targets.remove(agent_id);
        presentator_diagnostics::jlog!(
            "[ShowCoordinator] PARTICIPANT_EXCLUDED agent={agent_id} group={} intent={intent_seq}",
            self.active.as_ref().map_or(0, |active| active.group_id)
        );
        plan
    }

    /// Вернуть Agent в активный показ после явного включения политики.
    /// Open не отправляется здесь: participant получает recovery WaitingMaterial,
    /// и существующий recovery pump применит актуальный материал, SHA-256,
    /// актуальную позицию и Native/PSE mode.
    pub fn include_participant(
        &mut self,
        seed: ParticipantSeed,
        display_mode: DisplayMode,
        now: Instant,
    ) -> Result<(), String> {
        let configured_next = self.next_display_mode(&seed.agent_id);
        let active = self
            .active
            .as_mut()
            .ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается; участие применится к следующему показу".into());
        }
        if active.participants.contains_key(&seed.agent_id) {
            return Ok(());
        }
        let agent_id = seed.agent_id.clone();
        let video = active.kind == Some(MaterialKind::Video);
        active
            .assigned_display_modes
            .insert(seed.agent_id.clone(), display_mode);
        let mut participant = Participant::new(seed, display_mode);
        participant.phase = PresentationPhase::Preparing;
        participant.online = true;
        participant.locally_closed = false;
        participant.actual_display_mode = None;
        participant.actual_show_id = None;
        participant.actual_material = None;
        participant.video.status = None;
        if video {
            participant.video_recovery = Some(VideoRecovery {
                phase: VideoRecoveryPhase::WaitingStatus,
                ..VideoRecovery::new(
                    participant.session_id,
                    active.intent_seq,
                    now,
                )
            });
        } else {
            participant.recovery = Some(RecoveryState {
                phase: RecoveryPhase::WaitingMaterial,
                explicit: true,
                ..RecoveryState::new(participant.session_id, active.intent_seq)
            });
        }
        active.participants.insert(agent_id.clone(), participant);
        presentator_diagnostics::jlog!(
            "[ShowCoordinator] PARTICIPANT_INCLUDED agent={agent_id} group={} intent={} mode={display_mode:?} configured_next={:?}",
            active.group_id,
            active.intent_seq,
            configured_next
        );
        Ok(())
    }

    pub fn select_all(&mut self, agent_ids: impl IntoIterator<Item = String>, selected: bool) {
        for id in agent_ids {
            self.set_target_selected(&id, selected);
        }
    }

    pub fn active(&self) -> Option<&ActiveShow> {
        self.active.as_ref()
    }

    /// Установить независимую XML-оценку шагов активного материала. Пустая
    /// карта не является доказательством отсутствия анимаций. Значения не
    /// передаются Agent как подтверждённая телеметрия и не меняют протокол.
    pub fn set_animation_expectations(&mut self, expectations: BTreeMap<u32, u32>) {
        if let Some(active) = self.active.as_mut() {
            active.animation_expectations = expectations;
        }
    }

    pub fn started_at(&self) -> Option<Instant> {
        self.active.as_ref().and_then(|active| active.started_at)
    }

    /// Полное время мероприятия, включая время отсутствия Controller после
    /// перезапуска. Для обычного показа offset равен нулю.
    pub fn started_elapsed(&self, now: Instant) -> Option<Duration> {
        self.active.as_ref().and_then(|active| {
            active
                .started_at
                .map(|started| now.saturating_duration_since(started) + self.timer_offset)
        })
    }

    pub fn timer_offset(&self) -> Duration {
        self.timer_offset
    }

    pub fn retired(&self) -> impl Iterator<Item = &RetiredShow> {
        self.retired.values()
    }

    #[allow(dead_code)] // удобный Native-вход; UI использует start_with_mode
    pub fn start(&mut self, group_id: u64, material: FileMeta, seeds: Vec<ParticipantSeed>) -> StartPlan {
        self.start_with_mode(group_id, material, seeds, DisplayMode::Native)
    }

    /// Выбранный режим следующего запуска. Не меняется управляемым переходом
    /// активного показа. По умолчанию Native.
    pub fn next_display_mode(&self, agent_id: &str) -> DisplayMode {
        self.next_display_modes.get(agent_id).copied().unwrap_or(DisplayMode::Native)
    }

    pub fn scoped_display_mode(&self, agent_id: &str) -> Option<DisplayMode> {
        self.active
            .as_ref()
            .and_then(|active| active.assigned_display_modes.get(agent_id))
            .copied()
    }

    pub fn forced_display_mode(&self) -> Option<DisplayMode> {
        self.forced_display_mode
    }

    pub fn set_forced_display_mode(&mut self, mode: Option<DisplayMode>) {
        self.forced_display_mode = mode;
    }

    pub fn next_display_mode_for(
        &self,
        agent_id: &str,
        agent_preference: DisplayMode,
    ) -> DisplayMode {
        self.forced_display_mode
            .or_else(|| self.next_display_modes.get(agent_id).copied())
            .unwrap_or(agent_preference)
    }

    pub fn configured_display_modes(&self) -> BTreeMap<String, DisplayMode> {
        self.next_display_modes.clone()
    }

    pub fn set_next_display_mode(&mut self, agent_id: &str, mode: DisplayMode) {
        if mode == DisplayMode::Native {
            self.next_display_modes.remove(agent_id);
        } else {
            self.next_display_modes.insert(agent_id.to_string(), mode);
        }
    }

    pub fn start_with_mode(
        &mut self,
        group_id: u64,
        material: FileMeta,
        seeds: Vec<ParticipantSeed>,
        display_mode: DisplayMode,
    ) -> StartPlan {
        let modes: BTreeMap<String, DisplayMode> = seeds
            .iter()
            .filter(|seed| seed.agent_id != LOCAL_TARGET)
            .map(|seed| (seed.agent_id.clone(), display_mode))
            .collect();
        self.start_with_modes(group_id, material, seeds, &modes)
    }

    /// Запуск смешанной группы: режим задаётся каждому удалённому участнику
    /// отдельно. Локальный Controller всегда Native. Один материал, одна цель,
    /// один таймер и один ShowCoordinator.
    pub fn start_with_modes(
        &mut self,
        group_id: u64,
        material: FileMeta,
        seeds: Vec<ParticipantSeed>,
        modes: &BTreeMap<String, DisplayMode>,
    ) -> StartPlan {
        // Инвариант координатора: Controller никогда не является
        // демонстрационным участником. Старый LOCAL_TARGET отбрасывается даже
        // если попал сюда из сохранённого мероприятия или старого вызова.
        let skipped_local = seeds.iter().any(|seed| seed.agent_id == LOCAL_TARGET);
        let seeds: Vec<ParticipantSeed> = seeds
            .into_iter()
            .filter(|seed| seed.agent_id != LOCAL_TARGET)
            .collect();
        if skipped_local {
            jlog!(
                "[ShowCoordinator] LOCAL_PARTICIPANT_REJECTED group={group_id} reason=not_a_fleet_participant"
            );
        }
        if seeds.is_empty() {
            jlog!(
                "[ShowCoordinator] START_REJECTED group={group_id} reason=no_remote_participants"
            );
            return StartPlan::default();
        }
        let ids: HashSet<String> = seeds.iter().map(|seed| seed.agent_id.clone()).collect();
        let kind = MaterialKind::from_name(&material.name);
        // Штатная замена PPTX сохраняет выбранное устройство, но не старое
        // право: новый материал получает новое поколение после подтверждения.
        let preserve = match kind {
            Some(MaterialKind::PowerPoint) => self.chairman_appointment.clone().filter(|agent_id| {
                seeds
                    .iter()
                    .any(|seed| &seed.agent_id == agent_id && seed.chairman_control)
            }),
            // Для видео информационное назначение сохраняется, но старое
            // право не переносится: epoch будет выдан заново после Ready.
            Some(MaterialKind::Video) => self.chairman_appointment.clone().filter(|agent_id| {
                seeds
                    .iter()
                    .any(|seed| &seed.agent_id == agent_id && seed.agent_id != LOCAL_TARGET)
            }),
            _ => None
        };
        let mut plan = StartPlan::default();
        self.restore_operations.clear();
        self.chairman_transfer = None;
        self.chairman_intent_seq = self.chairman_intent_seq.saturating_add(1).max(1);
        self.timer_offset = Duration::ZERO;
        self.revoke_authority("материал или мероприятие изменены");
        self.chairman_appointment = preserve.clone();
        if let Some(old) = self.active.take() {
            if !old.native_actions.is_empty() {
                presentator_diagnostics::jlog!(
                    "[ShowCoordinator] NATIVE_NAV_ACTION_CANCELLED reason=group_replacement group={} pending={} action_repeated=false",
                    old.group_id,
                    old.native_actions.len()
                );
            }
            for (agent_id, mut participant) in old.participants {
                // Open восстановления уже отправлен, но Agent ещё не подтвердил
                // Shown. При завершении/замене мероприятия его нужно закрыть,
                // иначе поздний Open снова покажет прежний материал.
                let recovery_open_in_flight = participant.recovery.as_ref().is_some_and(|recovery| {
                    recovery.phase == RecoveryPhase::Opening && recovery.operation_id.is_some()
                });
                participant.recovery = None;
                participant.display_transition = None;
                participant.pending = None;
                participant.inflight = None;
                if participant.phase == PresentationPhase::Idle {
                    if !recovery_open_in_flight {
                        continue;
                    }
                    participant.phase = PresentationPhase::Closing;
                }
                let excluded = !ids.contains(&agent_id);
                if excluded || recovery_open_in_flight {
                    push_close(&mut plan, &participant);
                }
                // Если Close уже ушёл в start-плане, recovery-тик не должен
                // дублировать его. Запись в retired_close_ops сохраняется до
                // подтверждённого Idle или смены авторизованной сессии.
                let close_sent = (excluded || recovery_open_in_flight)
                    && participant.online
                    && participant.phase != PresentationPhase::Idle;
                let key = (agent_id, participant.show_id);
                let session_id = participant.session_id;
                self.retired.insert(
                    key.clone(),
                    RetiredShow { material: old.material.clone(), participant }
                );
                if close_sent {
                    self.retired_close_ops.insert(key, RetiredCloseState {
                        session_id,
                        operation_id: 0,
                        sends: 1,
                        retry_at: None
                    });
                }
            }
        }
        let assigned_display_modes = seeds
            .iter()
            .map(|seed| {
                let mode = if kind == Some(MaterialKind::PowerPoint) {
                    modes.get(&seed.agent_id).copied().unwrap_or(DisplayMode::Native)
                } else {
                    DisplayMode::Native
                };
                (seed.agent_id.clone(), mode)
            })
            .collect();
        self.active = Some(ActiveShow {
            group_id,
            material,
            kind,
            assigned_display_modes,
            participants: seeds
                .into_iter()
                .map(|seed| {
                    let mode = if kind != Some(MaterialKind::PowerPoint) {
                        DisplayMode::Native
                    } else {
                        modes.get(&seed.agent_id).copied().unwrap_or(DisplayMode::Native)
                    };
                    let agent_id = seed.agent_id.clone();
                    (agent_id, Participant::new(seed, mode))
                })
                .collect(),
            target_slide: kind.map_or(ShowPosition::NotApplicable, MaterialKind::initial_position),
            target_click: None,
            animation_expectations: BTreeMap::new(),
            target_click_count: None,
            restore_click: None,
            total_slides: None,
            started_at: None,
            closing: false,
            close_deadline: None,
            intent_seq: group_id,
            controller_order: 0,
            target_origin: TargetOrigin::OperatorCommand,
            target_changed_at: None,
            local_engine_generation: EngineGeneration(0),
            local_engine_phase: crate::playback::PlaybackPhase::Idle,
            local_engine_error: None,
            operator_observed: None,
            operator_observed_at: None,
            video_seek: None,
            native_actions: VecDeque::new(),
            native_action_history: VecDeque::new(),
            native_intent_participants: BTreeMap::new(),
            local_navigation: VecDeque::new(),
            semantic_native_intent: None,
            latest_semantic_native_intent: None,
            local_ooxml: false,
            current_navigation: None,
            last_navigation: None,
            navigation_history: VecDeque::new(),
            native_action_outcome: None,
        });
        if let Some(agent_id) = preserve {
            let kind = self
                .active
                .as_ref()
                .and_then(|active| active.kind)
                .unwrap_or(MaterialKind::PowerPoint);
            if let Some(participant) = self
                .active
                .as_ref()
                .and_then(|active| active.participants.get(&agent_id))
            {
                let session_id = participant.session_id;
                let requires_ack = participant.chairman_ack;
                self.chairman_transfer = Some(ChairmanTransfer::new(
                    agent_id.clone(),
                    session_id,
                    kind,
                    self.chairman_intent_seq,
                    requires_ack,
                    Instant::now()
                ));
                jlog!(
                    "[ShowCoordinator] CHAIRMAN_PRESERVE agent={agent_id} session={session_id} intent={}",
                    self.chairman_intent_seq
                );
            }
        }
        plan
    }

    fn video_control_inner(
        &mut self,
        only: Option<&str>,
        control: presentator_fleet::protocol::VideoControl,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.kind != Some(MaterialKind::Video) {
            return Err("активный материал не является видео".into());
        }
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if let presentator_fleet::protocol::VideoControl::Seek(position) = control {
            if !position.is_finite() || position < 0.0 || position > 86_400.0 {
                return Err("некорректная позиция перемотки видео".into());
            }
            let selected: Vec<&Participant> = active
                .participants
                .values()
                .filter(|participant| {
                    participant.online && only.is_none_or(|id| id == participant.agent_id)
                })
                .collect();
            if selected.is_empty() {
                return Err("нет онлайн Agent для перемотки видео".into());
            }
            let unsupported: Vec<&str> = selected
                .iter()
                .filter(|participant| !participant.video_seek)
                .map(|participant| participant.agent_id.as_str())
                .collect();
            if !unsupported.is_empty() {
                return Err(format!(
                    "групповая перемотка недоступна: Agent без поддержки Seek: {}",
                    unsupported.join(", ")
                ));
            }
            let not_ready: Vec<&str> = selected
                .iter()
                .filter(|participant| {
                    participant.phase == PresentationPhase::Idle
                        || participant.video.status.as_ref().is_none_or(|status| {
                            !matches!(
                                status.state,
                                presentator_fleet::protocol::VideoPhase::Ready
                                    | presentator_fleet::protocol::VideoPhase::Playing
                                    | presentator_fleet::protocol::VideoPhase::Paused
                                    | presentator_fleet::protocol::VideoPhase::Stopped
                                    | presentator_fleet::protocol::VideoPhase::Ended
                            ) || (!status.material_sha256.is_empty()
                                && !status
                                    .material_sha256
                                    .eq_ignore_ascii_case(&active.material.sha256))
                        })
                })
                .map(|participant| participant.agent_id.as_str())
                .collect();
            if !not_ready.is_empty() {
                return Err(format!(
                    "групповая перемотка недоступна: видео не готово: {}",
                    not_ready.join(", ")
                ));
            }
            if let Some(too_long) = selected.iter().find(|participant| {
                participant
                    .video
                    .status
                    .as_ref()
                    .and_then(|status| status.duration)
                    .is_some_and(|duration| position > duration + 0.5)
            }) {
                return Err(format!(
                    "позиция перемотки вне длительности видео Agent {}",
                    too_long.agent_id
                ));
            }
        }
        let group_show_id = active.group_id;
        let group_material_sha = active.material.sha256.clone();
        let mut plan = NavigationPlan::default();
        for participant in active.participants.values_mut() {
            if only.is_some_and(|id| id != participant.agent_id) {
                continue;
            }
            let video = participant.video.status.as_ref();
            let video_matches = video.is_none_or(|status| {
                status.material_sha256.is_empty()
                    || status
                        .material_sha256
                        .eq_ignore_ascii_case(&group_material_sha)
            });
            let mute_safe = !participant.video.desired_muted
                || video.is_some_and(|status| status.muted_confirmed == Some(true));
            let eligible = match control {
                presentator_fleet::protocol::VideoControl::Start
                | presentator_fleet::protocol::VideoControl::Resume
                | presentator_fleet::protocol::VideoControl::Restart => {
                    !participant.video.desired_muted
                        || video.is_some_and(|status| status.muted_confirmed == Some(true))
                }
                _ => true,
            } && video.is_some()
                && video_matches
                && participant.phase != PresentationPhase::Idle
                && match control {
                    presentator_fleet::protocol::VideoControl::Start => {
                        video.is_some_and(|status| status.state.is_ready())
                    }
                    presentator_fleet::protocol::VideoControl::Seek(_) => video.is_some_and(|status| {
                        matches!(
                            status.state,
                            presentator_fleet::protocol::VideoPhase::Ready
                                | presentator_fleet::protocol::VideoPhase::Playing
                                | presentator_fleet::protocol::VideoPhase::Paused
                                | presentator_fleet::protocol::VideoPhase::Stopped
                                | presentator_fleet::protocol::VideoPhase::Ended
                        )
                    }),
                    _ => true,
                };
            if !participant.online || !eligible {
                if let presentator_fleet::protocol::VideoControl::SetMuted(value) = control {
                    participant.video.desired_muted = value;
                }
                if !eligible && participant.online {
                    participant.error = Some(if !mute_safe {
                        "ожидается подтверждение отключения звука".into()
                    } else {
                        "видео ещё не готово".into()
                    });
                }
                continue;
            }
            if let presentator_fleet::protocol::VideoControl::SetMuted(value) = control {
                participant.video.desired_muted = value;
                participant.video.muted_pending = Some(value);
            }
            let operation_id = next_operation();
            participant.video.last_operation = operation_id;
            participant.error = None;
            plan.video.push(VideoGroupCommand {
                agent_id: participant.agent_id.clone(),
                session_id: participant.session_id,
                show_id: if participant.show_id != 0 {
                    participant.show_id
                } else {
                    group_show_id
                },
                operation_id,
                control
            });
        }
        if matches!(control, presentator_fleet::protocol::VideoControl::Stop) {
            // Stop завершает актуальное ожидание перемотки: поздний Seek не
            // должен вернуть ползунок или видео в прежнее состояние.
            active.video_seek = None;
        }
        if let presentator_fleet::protocol::VideoControl::Seek(target) = control {
            if plan.video.is_empty() {
                return Err("видео ещё не готово для групповой перемотки".into());
            }
            // Одна и та же абсолютная цель для всех выбранных участников.
            // Подтверждение хранится вместе с operation_id/show_id/generation/
            // сессией каждого получателя и не выводится из позиции одного Agent.
            let now = Instant::now();
            let mut recipients = BTreeMap::new();
            for command in &plan.video {
                let Some(participant) = active.participants.get(&command.agent_id) else {
                    continue;
                };
                recipients.insert(
                    command.agent_id.clone(),
                    VideoSeekRecipient {
                        operation_id: command.operation_id,
                        session_id: command.session_id,
                        show_id: command.show_id,
                        generation: participant
                            .video
                            .status
                            .as_ref()
                            .map_or(0, |status| status.generation),
                        confirmed: false,
                        position: participant
                            .video
                            .status
                            .as_ref()
                            .and_then(|status| status.position),
                        observed_operation: participant
                            .video
                            .status
                            .as_ref()
                            .map(|status| status.seek_operation_id),
                        error: None
                    }
                );
            }
            active.video_seek = Some(VideoSeekState {
                target,
                phase: VideoSeekPhase::Pending,
                deadline: now + VIDEO_SEEK_CONFIRM_TIMEOUT,
                recipients,
                error: None
            });
        }
        Ok(plan)
    }

    #[allow(dead_code)]
    pub fn video_control_all(
        &mut self,
        control: presentator_fleet::protocol::VideoControl,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        self.video_control_inner(None, control, next_operation)
    }

    #[allow(dead_code)]
    pub fn video_control_agent(
        &mut self,
        agent_id: &str,
        control: presentator_fleet::protocol::VideoControl,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        if !self.active.as_ref().is_some_and(|active| active.participants.contains_key(agent_id)) {
            return Err("Agent не участвует в активном мероприятии".into());
        }
        self.video_control_inner(Some(agent_id), control, next_operation)
    }

    #[allow(dead_code)]
    pub fn video_set_muted_all(
        &mut self,
        muted: bool,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        self.video_control_all(presentator_fleet::protocol::VideoControl::SetMuted(muted), next_operation)
    }

    #[allow(dead_code)]
    pub fn video_set_muted_agent(
        &mut self,
        agent_id: &str,
        muted: bool,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        self.video_control_agent(
            agent_id,
            presentator_fleet::protocol::VideoControl::SetMuted(muted),
            next_operation
        )
    }

    #[allow(dead_code)]
    pub fn video_status(&self, agent_id: &str) -> Option<&presentator_fleet::protocol::VideoStatus> {
        self.active
            .as_ref()?
            .participants
            .get(agent_id)?
            .video
            .status
            .as_ref()
    }

    pub fn video_seek_state(&self) -> Option<&VideoSeekState> {
        self.active.as_ref()?.video_seek.as_ref()
    }

    pub fn video_seek_view(&self) -> Option<VideoSeekView> {
        let seek = self.video_seek_state()?;
        Some(VideoSeekView {
            target: seek.target,
            phase: Some(seek.phase),
            confirmed: seek.confirmed_count(),
            required: seek.required_count(),
            diagnostic: seek.diagnostic()
        })
    }

    #[allow(dead_code)]
    pub fn video_desired_muted(&self, agent_id: &str) -> Option<bool> {
        self.active
            .as_ref()?
            .participants
            .get(agent_id)
            .map(|participant| participant.video.desired_muted)
    }

    #[allow(dead_code)]
    pub fn video_command_failed(&mut self, agent_id: &str, error: String) {
        let operation_id = self
            .active
            .as_ref()
            .and_then(|active| active.participants.get(agent_id))
            .map_or(0, |participant| participant.video.last_operation);
        self.video_command_failed_at(agent_id, operation_id, error);
    }

    pub fn video_command_failed_at(
        &mut self,
        agent_id: &str,
        operation_id: u64,
        error: String
    ) {
        let Some(active) = self.active.as_mut() else { return };
        if let Some(participant) = active.participants.get_mut(agent_id) {
            participant.error = Some(error.clone());
            participant.video.muted_pending = None;
        }
        if operation_id != 0 {
            if let Some(seek) = active.video_seek.as_mut() {
                if let Some(recipient) = seek.recipients.get_mut(agent_id) {
                    if recipient.operation_id == operation_id {
                        recipient.error = Some(error.clone());
                        seek.mark_failed(format!("{agent_id}: {error}"));
                    }
                }
            }
        }
        jlog!("[ShowCoordinator] VIDEO_COMMAND_FAILED agent={agent_id} operation={operation_id} reason={error}");
    }

    #[allow(dead_code)]
    pub fn video_command_rejected(&mut self, agent_id: &str, operation_id: u64, error: String) {
        let Some(active) = self.active.as_mut() else { return };
        if let Some(participant) = active.participants.get_mut(agent_id) {
            if participant.video.last_operation == operation_id {
                participant.error = Some(error.clone());
                participant.video.muted_pending = None;
            }
        }
        if let Some(seek) = active.video_seek.as_mut() {
            if let Some(recipient) = seek.recipients.get_mut(agent_id) {
                if recipient.operation_id == operation_id {
                    recipient.error = Some(error.clone());
                    seek.mark_failed(format!("{agent_id}: {error}"));
                }
            }
        }
        jlog!("[ShowCoordinator] VIDEO_COMMAND_REJECTED agent={agent_id} operation={operation_id} reason={error}");
    }

    #[allow(dead_code)]
    pub fn video_ready_count(&self) -> usize {
        self.active
            .as_ref()
            .map(|active| {
                active
                    .participants
                    .values()
                    .filter(|participant| {
                        participant.video.status.as_ref().is_some_and(|status| status.state.is_ready())
                    })
                    .count()
            })
            .unwrap_or(0)
    }

    #[allow(dead_code)]
    pub fn video_participant_count(&self) -> usize {
        self.active.as_ref().map_or(0, |active| active.participants.len())
    }

    fn on_video_status(
        &mut self,
        agent_id: &str,
        status: &PresentationStatus,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let mut plan = NavigationPlan::default();
        let runtime_instance = self.runtime_instance;
        let reset_epoch = self.reset_epoch;
        let trusted = self.authorized.get(agent_id) == Some(&status.session_id);
        self.apply_retired_status(agent_id, status, trusted);
        if let Some(reason) = self.validate_chairman() {
            jlog!("[ShowCoordinator] CHAIRMAN_REVOKED_ON_VIDEO_STATUS reason={reason}");
        }
        let Some(active) = self.active.as_mut() else { return plan };
        if active.kind != Some(MaterialKind::Video) {
            return plan;
        }
        let video_desired = active.participants.get(agent_id).map(|participant| {
            desired_projection(runtime_instance, reset_epoch, active, participant)
        });
        let status_resource_origin = if material_matches(&active.material, status.file.as_ref()) {
            ResourceOrigin::Desired
        } else {
            ResourceOrigin::Unknown
        };
        let Some(participant) = active.participants.get_mut(agent_id) else { return plan };
        if status.show_id != 0 && status.show_id != participant.show_id {
            return plan;
        }
        if status.show_id == 0 && status.phase != PresentationPhase::Idle {
            return plan;
        }
        if status.phase != PresentationPhase::Idle
            && status
                .file
                .as_ref()
                .is_some_and(|file| file.sha256 != active.material.sha256)
        {
            // Статус другого материала не должен подменять текущий видеопоказ.
            return plan;
        }
        if status.phase != PresentationPhase::Idle
            && status.video.as_ref().is_some_and(|video| {
                !video.material_sha256.is_empty()
                    && !video
                        .material_sha256
                        .eq_ignore_ascii_case(&active.material.sha256)
            })
        {
            return plan;
        }
        if participant.session_id != status.session_id && !status.confirmed {
            return plan;
        }
        if status.state_seq != 0 && participant.state_seq > status.state_seq {
            return plan;
        }
        participant.complete_presentation_for(
            status,
            Some((&active.material.sha256, active.material.size)),
        );
        participant.session_id = status.session_id;
        participant.state_seq = participant.state_seq.max(status.state_seq);
        participant.phase = status.phase;
        participant.online = status.confirmed;
        participant.observation_confirmed = status.confirmed;
        participant.actual_show_id = (status.show_id != 0).then_some(status.show_id);
        participant.actual_material = status.file.clone();
        participant.focus = status.focus;
        participant.error = status.error.clone();
        participant.last_status_error = status.error.clone();
        participant.current_position = None;
        participant.total_slides = None;
        if let Some(video) = status.video.clone() {
            participant.video.status = Some(video.clone());
            if let Some(confirmed) = video.muted_confirmed {
                if Some(confirmed) == participant.video.muted_pending
                    || confirmed == participant.video.desired_muted
                {
                    participant.video.muted_pending = None;
                }
            }
        } else if status.phase == PresentationPhase::Idle {
            participant.video.status = None;
        }
        let video_recovery_decision = if status.phase == PresentationPhase::Idle
            && !participant.locally_closed
            && !active.closing
        {
            participant.video_recovery.as_ref().map(|recovery| {
                let desired = video_desired.clone().expect("video participant checked");
                let observed = participant.observed_state(true);
                let context = RecoveryContext {
                    // Существующий Agent Open повторно проверяет локальный кэш;
                    // этот путь не создаёт отдельный FileSync или network poll.
                    material_ready: true,
                    open_requested: true,
                    failed: recovery.phase == VideoRecoveryPhase::Failed,
                    explicit_restore: recovery.explicit,
                    attempts: recovery.attempts,
                    retry_at: recovery.retry_at,
                    pending_operation: recovery.operation_id,
                    resource_origin: status_resource_origin,
                    waiting_for_resource_release: false,
                };
                reconcile(&desired, &observed, &context, now).decision
            })
        } else {
            None
        };
        let mut video_open = None;
        let mut video_prepared = None;
        if let Some(recovery) = participant.video_recovery.as_mut() {
            recovery.session_id = status.session_id;
            recovery.intent_seq = active.intent_seq;
            match status.phase {
                PresentationPhase::Idle if !participant.locally_closed && !active.closing => {
                    match video_recovery_decision {
                        Some(ReconciliationDecision::OpenMaterial) => {
                            let operation_id = next_operation();
                            recovery.attempts = recovery.attempts.saturating_add(1);
                            recovery.phase = VideoRecoveryPhase::Opening;
                            recovery.operation_id = Some(operation_id);
                            recovery.retry_at = Some(now + RECOVERY_RETRY_DELAY);
                            recovery.error = None;
                            recovery.explicit = false;
                            video_open = Some(operation_id);
                            participant.phase = PresentationPhase::Preparing;
                        }
                        Some(ReconciliationDecision::RecoveryFailed) => {
                            recovery.phase = VideoRecoveryPhase::Failed;
                            recovery.error =
                                Some("VideoRuntime не восстановлен после повторных попыток".into());
                            participant.error = recovery.error.clone();
                        }
                        _ => {
                            recovery.phase = VideoRecoveryPhase::WaitingMaterial;
                            recovery.operation_id = None;
                        }
                    }
                }
                PresentationPhase::Preparing | PresentationPhase::Starting => {
                    if recovery.phase != VideoRecoveryPhase::Failed {
                        recovery.phase = VideoRecoveryPhase::Opening;
                        recovery.operation_id = Some(status.operation_id);
                        recovery.operation_deadline.get_or_insert(now + RECOVERY_OPEN_TIMEOUT);
                        recovery.error = None;
                    }
                }
                PresentationPhase::Shown => {
                    video_prepared = status
                        .video
                        .as_ref()
                        .map(|video| video.state);
                    recovery.phase = VideoRecoveryPhase::Ready;
                    recovery.operation_id = None;
                    recovery.error = None;
                }
                PresentationPhase::Failed => {
                    recovery.phase = VideoRecoveryPhase::Failed;
                    recovery.operation_id = None;
                    recovery.operation_deadline = None;
                    recovery.error = status.error.clone();
                }
                PresentationPhase::Closing => {
                    if recovery.phase != VideoRecoveryPhase::Failed {
                        recovery.phase = VideoRecoveryPhase::Opening;
                        recovery.operation_deadline.get_or_insert(now + RECOVERY_OPEN_TIMEOUT);
                    }
                }
                PresentationPhase::Idle => {}
            }
            if recovery.phase == VideoRecoveryPhase::Ready {
                participant.video_recovery = None;
            }
        }
        if status.confirmed && status.phase == PresentationPhase::Shown {
            participant.locally_closed = false;
            active.started_at.get_or_insert(now);
        } else if status.phase == PresentationPhase::Idle && participant.video_recovery.is_none() {
            participant.locally_closed = true;
        }
        if let Some(operation_id) = video_open {
            plan.open.push(OpenCommand {
                agent_id: participant.agent_id.clone(),
                session_id: status.session_id,
                show_id: participant.show_id,
                operation_id,
                intent_seq: active.intent_seq,
                file: active.material.clone(),
                display_mode: DisplayMode::Native,
                slide: None,
                total_slides: None
            });
        }
        if let Some(state) = video_prepared {
            if let Some(operation) = self.restore_operations.get_mut(agent_id) {
                if operation.group_id == active.group_id
                    && operation.material_sha256.eq_ignore_ascii_case(&active.material.sha256)
                    && operation.result.outcome == RestoreOutcome::InProgress
                {
                    operation.result = RestoreResult {
                        outcome: if matches!(
                            state,
                            presentator_fleet::protocol::VideoPhase::Playing
                                | presentator_fleet::protocol::VideoPhase::Paused
                        ) {
                            RestoreOutcome::AlreadyHealthy
                        } else {
                            RestoreOutcome::Restored
                        },
                        detail: match state {
                            presentator_fleet::protocol::VideoPhase::Playing => {
                                "Видео продолжает воспроизводиться; перезапуск не выполнялся".into()
                            }
                            presentator_fleet::protocol::VideoPhase::Paused => {
                                "Пауза сохранена; автоматическое продолжение не выполнялось".into()
                            }
                            presentator_fleet::protocol::VideoPhase::Stopped => {
                                "Видео остановлено; новый запуск выполняет оператор".into()
                            }
                            presentator_fleet::protocol::VideoPhase::Ended => {
                                "Видео завершено; автоматический повтор не выполнялся".into()
                            }
                            _ => "Видео подготовлено и ожидает явного запуска".into()
                        }
                    };
                }
            }
        }
        if active.closing {
            participant.pending = None;
            participant.inflight = None;
            if status.phase == PresentationPhase::Idle {
                participant.recovery = None;
            }
            self.finish_active_if_closed();
            return plan;
        }
        let should_mute = participant.online
            && matches!(
                participant.phase,
                PresentationPhase::Preparing | PresentationPhase::Starting | PresentationPhase::Shown
            )
            && participant.video.muted_pending.is_none()
            && participant
                .video
                .status
                .as_ref()
                .and_then(|video| video.muted_confirmed)
                != Some(participant.video.desired_muted);
        if should_mute {
            let operation_id = next_operation();
            participant.video.muted_pending = Some(participant.video.desired_muted);
            participant.video.last_operation = operation_id;
            plan.video.push(VideoGroupCommand {
                agent_id: participant.agent_id.clone(),
                session_id: participant.session_id,
                show_id: participant.show_id,
                operation_id,
                control: presentator_fleet::protocol::VideoControl::SetMuted(participant.video.desired_muted)
            });
        }
        // 6.6.3: обновление общего результата Seek выполняется после того, как
        // mutable-заимствование участника закончилось. Один подтверждённый
        // участник не завершает групповую перемотку.
        if let Some(seek) = active.video_seek.as_mut() {
            update_video_seek_status(seek, agent_id, status, now);
        }
        self.finish_active_if_closed();
        plan
    }

    /// Восстановить цель, размер и время старта после перезапуска Controller.
    /// `started_at` уже пересчитан из wall-clock; простой не сбрасывает таймер.
    #[cfg(any(test, debug_assertions))]
    pub fn restore_active_state(
        &mut self,
        target: ShowPosition,
        total: Option<u32>,
        started_at: Option<Instant>,
        closing: bool
    ) {
        self.restore_active_state_elapsed(target, total, started_at, None, closing);
    }

    /// Вариант с уже накопленным временем: после перезагрузки компьютера
    /// Instant не может указывать на момент до старта системы, поэтому
    /// сохранённая длительность хранится отдельно.
    #[cfg(any(test, debug_assertions))]
    pub fn restore_active_state_elapsed(
        &mut self,
        target: ShowPosition,
        total: Option<u32>,
        started_at: Option<Instant>,
        elapsed: Option<Duration>,
        closing: bool
    ) {
        self.restore_active_state_elapsed_click(
            target,
            total,
            started_at,
            elapsed,
            closing,
            None,
            None
        );
    }

    /// 6.7.4: сохранённый шаг анимации не применяется автоматически после
    /// перезапуска Controller. Он ждёт явного продолжения оператора, чтобы
    /// GotoClick не запустил встроенное медиа непредсказуемым образом.
    #[allow(clippy::too_many_arguments)]
    pub fn restore_active_state_elapsed_click(
        &mut self,
        target: ShowPosition,
        total: Option<u32>,
        started_at: Option<Instant>,
        elapsed: Option<Duration>,
        closing: bool,
        click: Option<i32>,
        click_count: Option<i32>
    ) {
        if let Some(active) = self.active.as_mut() {
            active.target_slide = target;
            active.total_slides = total;
            active.target_click = None;
            active.target_click_count = click_count;
            active.restore_click = click.filter(|click| *click >= -2);
            if let Some(elapsed) = elapsed {
                active.started_at = Some(Instant::now());
                self.timer_offset = elapsed;
            } else {
                active.started_at = started_at;
                self.timer_offset = Duration::ZERO;
            }
            active.closing = closing;
        }
    }

    /// Перевести сохранённого участника в состояние «фактических данных нет».
    /// Сессия будет получена заново, а recovery согласует существующий runtime.
    pub fn restore_participant(
        &mut self,
        agent_id: &str,
        show_id: u64,
        locally_closed: bool
    ) {
        let Some(active) = self.active.as_mut() else { return };
        let intent_seq = active.intent_seq;
        let video_active = active.kind == Some(MaterialKind::Video);
        let Some(participant) = active.participants.get_mut(agent_id) else { return };
        participant.show_id = show_id;
        participant.locally_closed = locally_closed;
        participant.session_id = 0;
        participant.online = participant.agent_id == LOCAL_TARGET;
        participant.phase = PresentationPhase::Preparing;
        participant.current_position = None;
        participant.total_slides = None;
        participant.focus = PresentationFocus::NotApplicable;
        participant.state_seq = 0;
        participant.observation_confirmed = false;
        participant.pending = None;
        participant.inflight = None;
        participant.actual_show_id = None;
        participant.actual_material = None;
        participant.actual_display_mode = None;
        participant.last_status_error = None;
        participant.error = None;
        participant.display_transition = None;
        participant.recovery = if !video_active
            && participant.agent_id != LOCAL_TARGET
            && !locally_closed
        {
            let mut recovery = RecoveryState::new(0, intent_seq);
            recovery.restored = true;
            Some(recovery)
        } else {
            None
        };
        participant.video_recovery = if video_active
            && participant.agent_id != LOCAL_TARGET
            && !locally_closed
        {
            let mut recovery = VideoRecovery::new(0, intent_seq, Instant::now());
            recovery.phase = VideoRecoveryPhase::WaitingStatus;
            Some(recovery)
        } else {
            None
        };
    }

    /// Восстановить последнее сохранённое желаемое состояние звука. Это не
    /// подтверждение mute; после Open/Ready координатор применит его заново.
    pub fn restore_video_desired_mute(&mut self, agent_id: &str, muted: Option<bool>) {
        let Some(active) = self.active.as_mut() else { return };
        if active.kind != Some(MaterialKind::Video) {
            return;
        }
        let Some(participant) = active.participants.get_mut(agent_id) else { return };
        participant.video.desired_muted = muted.unwrap_or(false);
        participant.video.muted_pending = None;
        if muted.is_none() {
            participant.error =
                Some("настройка звука видео не сохранена; проверьте её вручную".into());
        }
    }

    /// Вернуть сведения о прежнем runtime, который нужно закрыть после
    /// восстановления. Close будет отправлен только известному show_id.
    pub fn restore_retired_show(&mut self, agent_id: &str, show_id: u64, material: FileMeta) {
        if agent_id == LOCAL_TARGET || show_id == 0 {
            return;
        }
        let seed = ParticipantSeed {
            agent_id: agent_id.to_string(),
            session_id: 0,
            show_id,
            slide_sync: true,
            chairman_control: false,
            chairman_ack: false
        };
        let mut participant = Participant::new(seed, DisplayMode::Native);
        participant.online = false;
        participant.phase = PresentationPhase::Preparing;
        participant.actual_show_id = None;
        participant.actual_material = None;
        participant.recovery = None;
        self.retired
            .insert((agent_id.to_string(), show_id), RetiredShow { material, participant });
    }

    /// Обновить capability текущего Agent без изменения выбранного режима.
    /// Нужно после восстановления и повторной авторизации.
    pub fn update_remote_capabilities(
        &mut self,
        agent_id: &str,
        slide_sync: bool,
        chairman_control: bool,
        chairman_ack: bool
    ) {
        if let Some(active) = self.active.as_mut() {
            if let Some(participant) = active.participants.get_mut(agent_id) {
                participant.slide_sync = slide_sync;
                participant.chairman_control = chairman_control;
                participant.chairman_ack = chairman_ack;
            }
        }
        for retired in self.retired.values_mut() {
            if retired.participant.agent_id == agent_id {
                retired.participant.slide_sync = slide_sync;
            }
        }
    }

    pub fn apply_agent_capabilities(&mut self, record: &presentator_fleet::registry::AgentRecord) {
        self.authorize_session(&record.agent_id, record.session_id);
        let mode = self.active.as_ref().and_then(|active| {
            active.participants.get(&record.agent_id).map(|participant| participant.display_mode)
        }).unwrap_or(DisplayMode::Native);
        self.update_remote_capabilities(
            &record.agent_id,
            record.capabilities.slide_sync,
            record.capabilities.supports_chairman_control_for(mode),
            record.capabilities.supports_chairman_ack_for(mode),
        );
        self.update_video_chairman_capability(
            &record.agent_id,
            record.capabilities.supports_video_chairman(),
        );
        self.update_video_seek_capability(
            &record.agent_id,
            record.capabilities.supports_video_seek(),
        );
        self.update_slide_animation_capability(
            &record.agent_id,
            record.capabilities.supports_slide_animations_for(mode),
        );
        self.update_native_action_capability(
            &record.agent_id,
            record.capabilities.supports_native_action_for(mode),
        );
        self.update_interactive_capabilities(&record.agent_id, &record.capabilities);
        self.update_absolute_click_capability(&record.agent_id, record.capabilities.absolute_click);
        self.update_embedded_media_capability(
            &record.agent_id,
            record.capabilities.supports_embedded_media_for(mode),
        );
        self.update_embedded_media_mute_capability(
            &record.agent_id,
            record.capabilities.supports_embedded_media_mute_for(mode),
        );
    }

    /// Отдельное capability председателя видео согласуется независимо от
    /// PowerPoint chairman_control.
    /// 6.7.2: подтверждённая возможность GoToClick/ClickIndex вычисляется
    /// отдельно для Native и PSE по capability Agent.
    pub fn update_slide_animation_capability(&mut self, agent_id: &str, supported: bool) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.animation_sync = supported;
        }
    }

    /// 7.6.4.4: абсолютный GoToClick для коррекции/reconnect. Отдельно от
    /// slide_animations: старый Agent 6.7.2 продолжает работать через fallback.
    pub fn update_absolute_click_capability(&mut self, agent_id: &str, supported: bool) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.absolute_click = supported;
        }
    }

    /// 6.6.4: Agent принимает прямое Native-действие без ClickIndex.
    pub fn update_native_action_capability(&mut self, agent_id: &str, supported: bool) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.native_action = supported;
        }
    }

    pub fn update_interactive_capabilities(
        &mut self,
        agent_id: &str,
        capabilities: &presentator_fleet::protocol::AgentCapabilities,
    ) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            let mode = participant.display_mode;
            participant.interactive_intent = capabilities.supports_interactive_intent();
            participant.chairman_explicit_input = capabilities.supports_chairman_explicit_input_for(mode);
            participant.interactive_next = capabilities
                .supports_interactive_action_for(mode, &InteractiveAction::Next);
            participant.interactive_previous = capabilities
                .supports_interactive_action_for(mode, &InteractiveAction::Previous);
            participant.interactive_go_to_slide = capabilities
                .supports_interactive_action_for(mode, &InteractiveAction::GoToSlide { slide_number: 1 });
            participant.native_trigger = capabilities.native_trigger;
        }
    }

    pub fn update_embedded_media_capability(&mut self, agent_id: &str, supported: bool) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.embedded_media = supported;
        }
    }

    pub fn update_embedded_media_mute_capability(&mut self, agent_id: &str, supported: bool) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.embedded_media_mute = supported;
        }
    }

    pub fn update_video_chairman_capability(&mut self, agent_id: &str, supported: bool) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.chairman_video = supported;
        }
    }

    pub fn update_video_seek_capability(&mut self, agent_id: &str, supported: bool) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.video_seek = supported;
        }
    }

    pub fn request_display_mode(
        &mut self,
        agent_id: &str,
        mode: DisplayMode,
        now: Instant
    ) -> Result<(), String> {
        {
            let active = self.active.as_ref().ok_or("нет активной группы показа")?;
            if active.closing {
                return Err("группа показа закрывается".into());
            }
            if agent_id == LOCAL_TARGET {
                return Err("локальный Controller всегда использует Native".into());
            }
            if !mode.applies_to(active.kind) {
                return Err("выбранный движок не поддерживает этот материал".into());
            }
        }
        if let Some(transfer) = self.chairman_transfer.as_ref() {
            if transfer.phase != ChairmanTransferPhase::Failed
                && transfer.candidate == agent_id
                && mode != DisplayMode::Native
            {
                return Err("кандидат в председатели должен оставаться Native".into());
            }
        }
        // Режим активного показа и режим следующего запуска хранятся отдельно:
        // временное переключение во время мероприятия не меняет конфигурацию
        // следующего запуска.
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        let participant = active
            .participants
            .get_mut(agent_id)
            .ok_or("Agent не участвует в активном мероприятии")?;
        if participant.locally_closed {
            return Err("Локально закрытый показ нужно сначала вернуть; переключение режима недоступно".into());
        }
        active.assigned_display_modes.insert(agent_id.into(), mode);
        participant.display_mode = mode;
        participant.error = None;
        if let Some(recovery) = participant.recovery.as_mut() {
            // Восстановлением владеет RecoveryState. Новый режим применяется
            // следующим recovery Open, а не вторым автоматом переключения.
            participant.display_transition = None;
            participant.pending = None;
            participant.inflight = None;
            recovery.intent_seq = active.intent_seq;
            recovery.error = None;
            if recovery.phase == RecoveryPhase::Failed {
                recovery.phase = RecoveryPhase::WaitingMaterial;
                recovery.open_attempts = 0;
                recovery.operation_id = None;
                recovery.retry_at = None;
                recovery.operation_deadline = None;
                recovery.terminal_conflict = false;
                recovery.error = None;
            }
            return Ok(());
        }
        let actual = participant.actual_display_mode;
        if let Some(transition) = participant.display_transition.as_mut() {
            if transition.phase != DisplayTransitionPhase::Failed {
                if transition.phase == DisplayTransitionPhase::Preparing && actual == Some(mode) {
                    // Close ещё не отправлялся, поэтому подготовку можно отменить.
                    participant.display_transition = None;
                    participant.pending = None;
                    participant.inflight = None;
                    return Ok(());
                }
                if transition.phase == DisplayTransitionPhase::Navigating && actual != Some(mode) {
                    // Текущий runtime уже показан, но оператор выбрал другой
                    // режим. Начинаем следующий управляемый переход от него.
                    transition.phase = DisplayTransitionPhase::Preparing;
                    transition.old_show_id = participant.show_id;
                    transition.new_show_id = 0;
                    transition.open_mode = None;
                    transition.close_operation = 0;
                    transition.open_operation = 0;
                    transition.deadline = now + DISPLAY_PREPARE_TIMEOUT;
                }
                // Сохраняем уже отправленные Close/Open и их operation_id.
                // После подтверждения нового runtime будет выполнена актуальная
                // цель, в том числе если оператор успел выбрать другой режим.
                transition.desired = mode;
                transition.error = None;
                if transition.phase == DisplayTransitionPhase::Preparing {
                    transition.deadline = now + DISPLAY_PREPARE_TIMEOUT;
                }
                return Ok(());
            }
        }
        if actual == Some(mode) {
            participant.display_transition = None;
            participant.pending = None;
            participant.inflight = None;
            return Ok(());
        }
        participant.pending = None;
        participant.inflight = None;
        if !participant.online {
            // Offline Agent сохраняет назначенный режим; recovery при
            // подключении откроет его без второго автомата переключения.
            participant.display_transition = None;
            return Ok(());
        }
        let transition = DisplayTransition::preparing(mode, participant.show_id, now);
        participant.display_transition = Some(transition);
        Ok(())
    }

    /// После подтверждённой готовности нового runtime отправить Close старого.
    pub fn begin_transition_close(
        &mut self,
        agent_id: &str,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<Option<SlideCommand>, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        let participant = active
            .participants
            .get_mut(agent_id)
            .ok_or("Agent не участвует в активном мероприятии")?;
        let Some(transition) = participant.display_transition.as_ref() else { return Ok(None) };
        if transition.phase != DisplayTransitionPhase::Preparing {
            return Ok(None);
        }
        if participant.actual_display_mode == Some(transition.desired) {
            participant.display_mode = transition.desired;
            participant.display_transition = None;
            participant.pending = None;
            participant.inflight = None;
            return Ok(None);
        }
        if !participant.online {
            return Err("Agent не подключён".into());
        }
        if participant.phase != PresentationPhase::Shown {
            return Ok(None);
        }
        if participant.show_id == 0 {
            return Err("прежний показ не имеет идентификатора".into());
        }
        let operation_id = next_operation();
        let show_id = participant.show_id;
        let session_id = participant.session_id;
        let desired = transition.desired;
        let transition = participant.display_transition.as_mut().expect("transition checked");
        transition.phase = DisplayTransitionPhase::ClosingOld;
        transition.old_show_id = show_id;
        transition.close_operation = operation_id;
        transition.deadline = now + DISPLAY_SWITCH_TIMEOUT;
        transition.error = None;
        participant.pending = None;
        participant.inflight = None;
        jlog!(
            "[ShowCoordinator] DISPLAY_CLOSE agent={agent_id} show={show_id} desired={desired:?} operation={operation_id}"
        );
        Ok(Some(SlideCommand {
            agent_id: agent_id.into(),
            session_id,
            show_id,
            operation_id,
            position: ShowPosition::NotApplicable,
            click_index: None,
            absolute_click: false
        }))
    }

    /// Если прежний runtime уже закрыт, повторная попытка не ждёт Close,
    /// а сразу создаёт новый runtime с актуальной целью группы.
    pub fn begin_transition_open(
        &mut self,
        agent_id: &str,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<Option<OpenCommand>, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        let target = active.target_slide.index();
        let total = active.total_slides;
        let material = active.material.clone();
        let intent_seq = active.intent_seq;
        let participant = active
            .participants
            .get_mut(agent_id)
            .ok_or("Agent не участвует в активном мероприятии")?;
        let Some(transition) = participant.display_transition.as_ref() else { return Ok(None) };
        if transition.phase != DisplayTransitionPhase::Preparing
            || participant.phase != PresentationPhase::Idle
            || participant.actual_display_mode.is_some()
            || participant.locally_closed
        {
            return Ok(None);
        }
        let new_show_id = next_operation();
        let open_operation = next_operation();
        participant.show_id = new_show_id;
        participant.semantic_clicks.clear();
        participant.phase = PresentationPhase::Preparing;
        participant.current_position = None;
        participant.actual_display_mode = None;
        participant.pending = None;
        participant.inflight = None;
        participant.error = None;
        let desired = transition.desired;
        let transition = participant.display_transition.as_mut().expect("transition checked");
        transition.phase = DisplayTransitionPhase::OpeningNew;
        transition.new_show_id = new_show_id;
        transition.open_mode = Some(desired);
        transition.open_operation = open_operation;
        transition.error = None;
        transition.deadline = now + DISPLAY_SWITCH_TIMEOUT;
        jlog!(
            "[ShowCoordinator] DISPLAY_OPEN agent={agent_id} new={new_show_id} desired={desired:?} operation={open_operation}"
        );
        Ok(Some(OpenCommand {
            agent_id: agent_id.into(),
            session_id: participant.session_id,
            show_id: new_show_id,
            operation_id: open_operation,
            intent_seq,
            file: material,
            display_mode: desired,
            slide: target.filter(|_| desired == DisplayMode::Pse),
            total_slides: total
        }))
    }

    pub fn transition_close_failed(&mut self, agent_id: &str, error: String) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            if let Some(transition) = participant.display_transition.as_mut() {
                transition.phase = DisplayTransitionPhase::Failed;
                transition.error = Some(error.clone());
                transition.deadline = Instant::now();
            }
            participant.error = Some(error);
        }
    }

    pub fn fail_transition(&mut self, agent_id: &str, error: String) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            if let Some(transition) = participant.display_transition.as_mut() {
                transition.phase = DisplayTransitionPhase::Failed;
                transition.error = Some(error.clone());
                transition.deadline = Instant::now();
            }
            participant.error = Some(error);
        }
    }

    pub fn expire_transitions(&mut self, now: Instant) {
        let Some(active) = self.active.as_mut() else { return };
        for participant in active.participants.values_mut() {
            let Some(transition) = participant.display_transition.as_mut() else { continue };
            if matches!(
                transition.phase,
                DisplayTransitionPhase::Preparing
                    | DisplayTransitionPhase::ClosingOld
                    | DisplayTransitionPhase::OpeningNew
            ) && now >= transition.deadline
            {
                let message = match transition.phase {
                    DisplayTransitionPhase::Preparing => {
                        "Не удалось подготовить новый режим показа; прежний показ сохранён, повторите выбор"
                    }
                    DisplayTransitionPhase::ClosingOld => {
                        "Не подтверждено закрытие прежнего runtime; новый режим не открыт"
                    }
                    _ => "Не подтверждено открытие нового runtime; выберите режим или повторите",
                };
                transition.phase = DisplayTransitionPhase::Failed;
                transition.error = Some(message.into());
                transition.deadline = now;
                participant.pending = None;
                participant.inflight = None;
                participant.error = transition.error.clone();
            }
        }
    }

    /// Восстановить последнюю цель группы для участников, уже показавших
    /// новый runtime. Вызывается из общего tick, поэтому смена слайда во время
    /// перехода не фиксирует устаревшую начальную позицию.
    pub fn sync_transition_targets(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let mut plan = NavigationPlan::default();
        let Some(active) = self.active.as_mut() else { return plan };
        if active.closing {
            return plan;
        }
        let Some(target) = active.target_slide.index() else { return plan };
        for participant in active.participants.values_mut() {
            if participant.agent_id == LOCAL_TARGET {
                continue;
            }
            let Some(transition) = participant.display_transition.as_ref() else { continue };
            if transition.phase != DisplayTransitionPhase::Navigating {
                continue;
            }
            if participant.phase != PresentationPhase::Shown
                || participant.actual_display_mode != Some(transition.desired)
            {
                continue;
            }
            let synchronized = participant.current_position == Some(ShowPosition::Indexed(target))
                && participant.pending.is_none()
                && participant.inflight.is_none();
            if synchronized {
                participant.display_transition = None;
                participant.locally_closed = false;
                participant.error = None;
                continue;
            }
            if participant.current_position == Some(ShowPosition::Indexed(target)) {
                // Запоздалая операция уже не может изменить фактическую цель.
                participant.pending = None;
                participant.inflight = None;
                participant.display_transition = None;
                participant.error = None;
                continue;
            }
            if participant.pending.as_ref().is_some_and(|pending| pending.target_slide == target)
                && participant.inflight.is_none()
            {
                continue;
            }
            participant.pending = None;
            participant.inflight = None;
            let operation_id = next_operation();
            let timeout = SLIDE_CONFIRM_TIMEOUT;
            participant.pending = Some(PendingSlide {
                operation_id,
                target_slide: target,
                target_click: None,
                absolute_click: false,
                sent: false,
                accepted: false,
                deadline: now + timeout,
                error: None,
                force: false
            });
            send_pending(participant, &mut plan);
        }
        plan
    }

    pub fn close_active(&mut self) -> StartPlan {
        let mut plan = StartPlan::default();
        if self.active.is_some() {
            self.reset_epoch = self.reset_epoch.saturating_add(1).max(1);
        }
        self.restore_operations.clear();
        self.abort_chairman_control("мероприятие завершается");
        self.cancel_native_actions("show closing", None);
        self.cancel_pending_media("show_closing", None);
        if let Some(active) = self.active.as_mut() {
            active.closing = true;
            active
                .close_deadline
                .get_or_insert(Instant::now() + CLOSE_CONFIRM_TIMEOUT);
            active.intent_seq = active.intent_seq.saturating_add(1);
            let intent_seq = active.intent_seq;
            for participant in active.participants.values_mut() {
                participant.pending = None;
                participant.inflight = None;
                participant.display_transition = None;
                let open_in_flight = participant.recovery.as_ref().is_some_and(|recovery| {
                    recovery.phase == RecoveryPhase::Opening && recovery.operation_id.is_some()
                });
                if participant.phase == PresentationPhase::Idle && !open_in_flight && participant.locally_closed {
                    // После намеренного локального выхода ожидание кэша не держит
                    // физический ресурс. Обычный reconnect-recovery сохраняет Closing,
                    // чтобы запоздалый Shown всё равно получил подтверждаемый Close.
                    participant.recovery = None;
                } else if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.intent_seq = intent_seq;
                    recovery.phase = RecoveryPhase::Closing;
                    recovery.operation_id = None;
                    recovery.close_operations.clear();
                    recovery.retry_at = None;
                }
                if participant.phase != PresentationPhase::Idle || open_in_flight {
                    participant.phase = PresentationPhase::Closing;
                }
                if participant.online && participant.phase != PresentationPhase::Idle {
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.close_operations.insert(participant.show_id, 0);
                    }
                }
                push_close(&mut plan, participant);
            }
        }
        for retired in self.retired.values() {
            push_close(&mut plan, &retired.participant);
        }
        // Явный Close уже отправляет команду retired-показу; recovery-тик не
        // должен дублировать её, но при ошибке отправки сможет повторить.
        let retired_closes: Vec<((String, u64), u64)> = self
            .retired
            .iter()
            .filter(|((agent_id, _), retired)| {
                agent_id != LOCAL_TARGET
                    && retired.participant.online
                    && retired.participant.phase != PresentationPhase::Idle
            })
            .map(|(key, retired)| (key.clone(), retired.participant.session_id))
            .collect();
        for (key, session_id) in retired_closes {
            self.retired_close_ops.insert(key, RetiredCloseState {
                session_id,
                operation_id: 0,
                sends: 1,
                retry_at: None
            });
        }
        self.finish_active_if_closed();
        plan
    }

    /// 7.6.3: принудительно освободить мероприятие, не дожидаясь зависших
    /// Agent. Активные записи переносятся в `retired`; для них сохраняются
    /// show_id/session_id, поэтому поздний Close старого показа не может
    /// закрыть новую группу. Уже подтверждённые Idle не удерживаются.
    pub fn force_finish_active(&mut self) -> StartPlan {
        let mut plan = StartPlan::default();
        self.restore_operations.clear();
        self.abort_chairman_control("принудительное завершение мероприятия");
        let Some(active) = self.active.take() else {
            return plan;
        };
        self.reset_epoch = self.reset_epoch.saturating_add(1).max(1);
        let material = active.material.clone();
        let intent_seq = active.intent_seq.saturating_add(1).max(1);

        for (agent_id, mut participant) in active.participants {
            participant.pending = None;
            participant.inflight = None;
            participant.display_transition = None;
            let open_in_flight = participant.recovery.as_ref().is_some_and(|recovery| {
                recovery.phase == RecoveryPhase::Opening && recovery.operation_id.is_some()
            });
            if participant.phase == PresentationPhase::Idle && !open_in_flight {
                participant.recovery = None;
                continue;
            }
            if let Some(recovery) = participant.recovery.as_mut() {
                recovery.intent_seq = intent_seq;
                recovery.phase = RecoveryPhase::Closing;
                recovery.operation_id = None;
                recovery.close_operations.clear();
                recovery.retry_at = None;
            }
            if participant.phase != PresentationPhase::Idle || open_in_flight {
                participant.phase = PresentationPhase::Closing;
            }
            push_close(&mut plan, &participant);
            if participant.online && participant.phase != PresentationPhase::Idle {
                self.retired_close_ops.insert(
                    (agent_id.clone(), participant.show_id),
                    RetiredCloseState {
                        session_id: participant.session_id,
                        operation_id: 0,
                        sends: 1,
                        retry_at: None
                    }
                );
            }
            self.retired.insert(
                (agent_id, participant.show_id),
                RetiredShow { material: material.clone(), participant }
            );
        }
        plan
    }

    /// Сводка Closing: подтверждено, ещё закрывается, недоступно, ошибка.
    pub fn close_summary(&self) -> Option<CloseSummary> {
        let active = self.active.as_ref()?;
        let mut summary = CloseSummary {
            total: active.participants.len(),
            ..CloseSummary::default()
        };
        for participant in active.participants.values() {
            if participant.phase == PresentationPhase::Idle {
                summary.confirmed += 1;
            } else if !participant.online {
                summary.offline += 1;
            } else if participant.phase == PresentationPhase::Failed
                || participant.error.is_some()
            {
                summary.failed += 1;
            } else {
                summary.closing += 1;
            }
        }
        Some(summary)
    }

    pub fn request_return(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        intent_seq: u64
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("активное мероприятие завершено")?;
        if active.closing || active.intent_seq != intent_seq {
            return Err("запрос возврата устарел".into());
        }
        let participant = active.participants.get_mut(agent_id).ok_or("Agent не участвует в активном мероприятии")?;
        if participant.agent_id == LOCAL_TARGET
            || participant.session_id != session_id
            || participant.show_id != show_id
        {
            return Err("запрос возврата не соответствует активной сессии или показу".into());
        }
        if !participant.online {
            return Err("Agent не подключён".into());
        }
        if !participant.locally_closed {
            return Err("локальный показ Agent не закрыт".into());
        }
        if participant.display_transition.is_some() {
            return Err("Переключение режима ещё не завершено".into());
        }
        // Возврат использует тот же RecoveryState и назначенный display_mode.
        begin_return(participant, intent_seq);
        if let Some(recovery) = participant.recovery.as_mut() {
            recovery.explicit = true;
        }
        Ok(NavigationPlan::default())
    }

    /// Прежний программный вход 7.RETURN сохранён для вызывающего кода.
    #[allow(dead_code)]
    pub fn restore_agent(&mut self, agent_id: &str) -> Result<NavigationPlan, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        let participant = active.participants.get(agent_id).ok_or("Agent не участвует в активном мероприятии")?;
        self.request_return(agent_id, participant.session_id, participant.show_id, active.intent_seq)
    }

    pub fn restore_agent_at(
        &mut self,
        agent_id: &str,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        if !self.active.as_ref().is_some_and(|active| active.participants.contains_key(agent_id)) {
            return Err("Agent не участвует в активном мероприятии".into());
        }
        self.restore_selected(&HashSet::from([agent_id.to_string()]), now, next_operation)
    }

    pub fn restore_all(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        let ids = active.participants.keys().cloned().collect();
        self.restore_selected(&ids, now, next_operation)
    }

    fn restore_selected(
        &mut self,
        ids: &HashSet<String>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        // Restore — явное действие оператора: сохранённый шаг можно применить,
        // но обычный восстановительный тик остаётся консервативным.
        // OOXML semantic step не является подтверждением Native ClickIndex.
        if self.active.as_ref().is_some_and(|active| !active.local_ooxml) {
            if let Some((_, click, count, _)) = self.consume_restore_click() {
                if let Some(active) = self.active.as_mut() {
                    active.target_click = Some(click);
                    active.target_click_count = count;
                }
            }
        } else if let Some(active) = self.active.as_mut() {
            active.restore_click = None;
            active.target_click = None;
            active.target_click_count = None;
        }
        let (group_id, material_sha256, kind, closing) = self
            .active
            .as_ref()
            .map(|active| (active.group_id, active.material.sha256.clone(), active.kind, active.closing))
            .ok_or("нет активной группы показа")?;
        if closing {
            return Err("группа показа закрывается".into());
        }
        if kind == Some(MaterialKind::Video) {
            return self.restore_video_selected(ids, now, next_operation);
        }
        let mut started = Vec::new();
        for agent_id in ids {
            if !self.active.as_ref().is_some_and(|active| active.participants.contains_key(agent_id)) {
                continue;
            }
            if self.restore_operations.get(agent_id).is_some_and(|operation| {
                operation.group_id == group_id
                    && operation.material_sha256 == material_sha256
                    && operation.result.outcome == RestoreOutcome::InProgress
            }) {
                continue;
            }
            self.restore_operations.insert(
                agent_id.clone(),
                RestoreOperation::new(group_id, material_sha256.clone(), now)
            );
            started.push(agent_id.clone());
        }
        let mut navigation = HashSet::new();
        for agent_id in started {
            let needs_action = {
                let active = self.active.as_mut().expect("active checked");
                let position_confirmed = restore_position_confirmed(
                    active,
                    active.participants.get(&agent_id).expect("participant checked"),
                );
                let participant = active.participants.get_mut(&agent_id).expect("participant checked");
                if !participant.online {
                    continue;
                }
                if agent_id == LOCAL_TARGET {
                    participant.phase != PresentationPhase::Shown
                        || !position_confirmed
                        || participant.last_status_error.is_some()
                } else if let Some(recovery) = participant.recovery.as_mut() {
                    if recovery.phase == RecoveryPhase::Failed {
                        let reclose_known_resource = !recovery.close_operations.is_empty();
                        *recovery = RecoveryState::new(participant.session_id, active.intent_seq);
                        recovery.phase = if reclose_known_resource {
                            RecoveryPhase::AwaitingStatus
                        } else {
                            RecoveryPhase::WaitingMaterial
                        };
                        participant.pending = None;
                        participant.inflight = None;
                        participant.error = None;
                    }
                    recovery.explicit = true;
                    true
                } else if participant.display_transition.is_some() {
                    true
                } else {
                    let material_ok = participant.actual_material.as_ref().is_some_and(|file| {
                        file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                            && file.size == active.material.size
                    });
                    let wrong_runtime = participant.locally_closed
                        || matches!(participant.phase, PresentationPhase::Idle | PresentationPhase::Failed)
                        || (participant.phase == PresentationPhase::Shown
                            && (participant.actual_show_id != Some(participant.show_id) || !material_ok));
                    if wrong_runtime {
                        begin_return(participant, active.intent_seq);
                        if let Some(recovery) = participant.recovery.as_mut() {
                            recovery.explicit = true;
                        }
                        true
                    } else if participant.phase == PresentationPhase::Shown
                        && participant.actual_display_mode != Some(participant.display_mode)
                    {
                        participant.display_transition = Some(DisplayTransition::preparing(
                            participant.display_mode,
                            participant.show_id,
                            now
                        ));
                        true
                    } else {
                        !position_confirmed
                            || participant.pending.is_some()
                            || participant.inflight.is_some()
                            || participant.last_status_error.is_some()
                            || (active.local_ooxml
                                && participant.display_mode == DisplayMode::Native
                                && (participant.native_navigation.requires_reconciliation
                                    || participant.native_navigation.visual_phase_unknown))
                            || !matches!(
                                participant.focus,
                                PresentationFocus::Confirmed | PresentationFocus::NotApplicable
                            )
                    }
                }
            };
            if !needs_action {
                continue;
            }
            if let Some(active) = self.active.as_mut() {
                if let Some(participant) = active.participants.get_mut(&agent_id) {
                    if active.local_ooxml
                        && active.kind == Some(MaterialKind::PowerPoint)
                        && participant.display_mode == DisplayMode::Native
                    {
                        participant.native_navigation.visual_phase_unknown = true;
                        participant.native_navigation.last_outcome = Some(
                            "slide_observed_animation_unknown".into(),
                        );
                    }
                }
            }
            if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                operation.action_required = true;
                operation.result.detail = if kind == Some(MaterialKind::Video) {
                    "Проверка окна без seek и без перезапуска воспроизведения".into()
                } else if kind == Some(MaterialKind::PowerPoint) {
                    "Слайд проверен; анимации и встроенное медиа подтверждаются отдельно".into()
                } else {
                    "Восстановление использует актуальное целевое состояние".into()
                };
            }
            if kind.is_some_and(MaterialKind::supports_navigation) {
                navigation.insert(agent_id);
            }
        }
        for agent_id in ids {
            if !self.active.as_ref().is_some_and(|active| {
                active.participants.get(agent_id).is_some_and(|participant| participant.online)
            }) {
                if let Some(operation) = self.restore_operations.get_mut(agent_id) {
                    if operation.group_id == group_id && operation.material_sha256 == material_sha256 {
                        operation.result = RestoreResult {
                            outcome: RestoreOutcome::Unavailable,
                            detail: "Устройство недоступно; команда не поставлена в очередь".into()
                        };
                    }
                }
            }
        }
        let mut plan = if navigation.is_empty() {
            NavigationPlan::default()
        } else {
            let (target, click, click_count) = self
                .active
                .as_ref()
                .map(|active| (active.target_slide.index(), active.target_click, active.target_click_count))
                .and_then(|(target, click, count)| target.map(|target| (target, click, count)))
                .ok_or("целевая позиция неизвестна")?;
            self.change_target_inner(
                target,
                click,
                click_count,
                true,
                true,
                true,
                now,
                next_operation,
                None,
                Some(&navigation),
                TargetOrigin::Recovery,
            )?
        };
        if let Some(active) = self.active.as_mut().filter(|active| active.local_ooxml) {
            for command in &mut plan.commands {
                let Some(click) = active.participants.get(&command.agent_id)
                    .filter(|participant| participant.display_mode == DisplayMode::Native)
                    .and_then(|participant| ooxml_recovery_click(active, participant))
                else { continue };
                let participant = active.participants.get_mut(&command.agent_id).expect("participant checked");
                command.click_index = Some(click);
                command.absolute_click = participant.absolute_click;
                if participant.pending.as_ref().is_some_and(|pending| pending.operation_id == command.operation_id) {
                    if let Some(pending) = participant.pending.as_mut() {
                        pending.target_click = Some(click);
                        pending.absolute_click = command.absolute_click;
                    }
                    participant.inflight_click = Some(click);
                }
            }
        }
        self.restore_tick(now);
        Ok(plan)
    }

    fn restore_video_selected(
        &mut self,
        ids: &HashSet<String>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        let (group_id, material_sha256, closing) = self
            .active
            .as_ref()
            .map(|active| (active.group_id, active.material.sha256.clone(), active.closing))
            .ok_or("нет активной группы показа")?;
        if closing {
            return Err("группа показа закрывается".into());
        }
        let mut plan = NavigationPlan::default();
        for agent_id in ids {
            if !self
                .active
                .as_ref()
                .is_some_and(|active| active.participants.contains_key(agent_id))
            {
                continue;
            }
            if self.restore_operations.get(agent_id).is_some_and(|operation| {
                operation.group_id == group_id
                    && operation.material_sha256 == material_sha256
                    && operation.result.outcome == RestoreOutcome::InProgress
            }) {
                continue;
            }
            self.restore_operations.insert(
                agent_id.clone(),
                RestoreOperation::new(group_id, material_sha256.clone(), now)
            );
            let local = agent_id == LOCAL_TARGET;
            let (healthy, state, session_id, online, recovery_failed, recovery_opening) = {
                let active = self.active.as_ref().expect("active checked");
                let participant = active.participants.get(agent_id).expect("participant checked");
                (
                    video_participant_healthy(active, participant),
                    participant.video.status.as_ref().map(|video| video.state),
                    participant.session_id,
                    participant.online,
                    participant
                        .video_recovery
                        .as_ref()
                        .is_some_and(|recovery| recovery.phase == VideoRecoveryPhase::Failed),
                    participant.video_recovery.as_ref().is_some_and(|recovery| {
                        recovery.phase == VideoRecoveryPhase::Opening
                            && recovery.operation_id.is_some()
                    })
                )
            };
            if !online {
                if let Some(operation) = self.restore_operations.get_mut(agent_id) {
                    operation.result = RestoreResult {
                        outcome: RestoreOutcome::Unavailable,
                        detail: "Устройство недоступно; команда не поставлена в очередь".into()
                    };
                }
                continue;
            }
            if healthy {
                let detail = video_restore_detail(state, local);
                if let Some(operation) = self.restore_operations.get_mut(agent_id) {
                    operation.result = RestoreResult {
                        outcome: RestoreOutcome::AlreadyHealthy,
                        detail
                    };
                }
                continue;
            }
            if recovery_failed {
                let active = self.active.as_mut().expect("active checked");
                let participant = active.participants.get_mut(agent_id).expect("participant checked");
                participant.video_recovery = Some(VideoRecovery {
                    phase: VideoRecoveryPhase::WaitingMaterial,
                    explicit: true,
                    ..VideoRecovery::new(session_id, active.intent_seq, now)
                });
                participant.error = None;
            }
            if recovery_opening {
                if let Some(operation) = self.restore_operations.get_mut(agent_id) {
                    operation.action_required = true;
                    operation.result.detail =
                        "Повторный Open не отправляется: VideoRuntime уже подготавливается".into();
                }
                continue;
            }
            if local {
                let active = self.active.as_mut().expect("active checked");
                let participant = active.participants.get_mut(agent_id).expect("participant checked");
                participant.phase = PresentationPhase::Preparing;
                participant.video_recovery = Some(VideoRecovery {
                    phase: VideoRecoveryPhase::WaitingMaterial,
                    ..VideoRecovery::new(participant.session_id, active.intent_seq, now)
                });
                if let Some(operation) = self.restore_operations.get_mut(agent_id) {
                    operation.action_required = true;
                    operation.result.detail =
                        "Локальный проигрыватель будет подготовлен без запуска".into();
                }
                continue;
            }
            let operation_id = next_operation();
            let file;
            {
                let active = self.active.as_mut().expect("active checked");
                let participant = active.participants.get_mut(agent_id).expect("participant checked");
                if participant.show_id == 0 {
                    participant.show_id = next_operation();
                }
                participant.phase = PresentationPhase::Preparing;
                participant.locally_closed = false;
                participant.video.status = None;
                participant.video_recovery = Some(VideoRecovery {
                    session_id,
                    intent_seq: active.intent_seq,
                    phase: VideoRecoveryPhase::Opening,
                    operation_id: Some(operation_id),
                    attempts: 1,
                    retry_at: Some(now + RECOVERY_RETRY_DELAY),
                    operation_deadline: Some(now + RECOVERY_OPEN_TIMEOUT),
                    error: None,
                    explicit: false
                });
                file = active.material.clone();
                let show_id = participant.show_id;
                plan.open.push(OpenCommand {
                    agent_id: agent_id.clone(),
                    session_id,
                    show_id,
                    operation_id,
                    intent_seq: active.intent_seq,
                    file,
                    display_mode: DisplayMode::Native,
                    slide: None,
                    total_slides: None
                });
            }
            if let Some(operation) = self.restore_operations.get_mut(agent_id) {
                operation.action_required = true;
                operation.result.detail =
                    "Видео будет подготовлено заново и останется в Ready без запуска".into();
            }
        }
        self.restore_video_tick(now);
        Ok(plan)
    }

    fn restore_video_tick(&mut self, now: Instant) {
        let Some(active) = self.active.as_ref() else {
            self.restore_operations.clear();
            return;
        };
        if active.kind != Some(MaterialKind::Video) {
            return;
        }
        self.restore_operations.retain(|_, operation| {
            operation.group_id == active.group_id
                && operation.material_sha256.eq_ignore_ascii_case(&active.material.sha256)
        });
        for (agent_id, operation) in &mut self.restore_operations {
            if operation.result.outcome != RestoreOutcome::InProgress {
                continue;
            }
            let Some(participant) = active.participants.get(agent_id) else { continue };
            let update = if !participant.online {
                Some((
                    RestoreOutcome::Unavailable,
                    "Устройство недоступно; команда не поставлена в очередь".into()
                ))
            } else if participant
                .video_recovery
                .as_ref()
                .is_some_and(|recovery| recovery.phase == VideoRecoveryPhase::Failed)
            {
                Some((
                    RestoreOutcome::Impossible,
                    participant
                        .video_recovery
                        .as_ref()
                        .and_then(|recovery| recovery.error.clone())
                        .unwrap_or_else(|| "VideoRuntime не восстановлен".into())
                ))
            } else if video_participant_healthy(active, participant) {
                let state = participant.video.status.as_ref().map(|video| video.state);
                Some((
                    if operation.action_required {
                        RestoreOutcome::Restored
                    } else {
                        RestoreOutcome::AlreadyHealthy
                    },
                    video_restore_detail(state, *agent_id == LOCAL_TARGET)
                ))
            } else if now >= operation.deadline {
                Some((
                    RestoreOutcome::Unconfirmed,
                    "Время восстановления видео истекло; подтверждённый Ready не получен".into()
                ))
            } else {
                None
            };
            if let Some((outcome, detail)) = update {
                operation.result = RestoreResult { outcome, detail };
            }
        }
    }

    pub fn restore_result(&self, agent_id: &str) -> Option<RestoreResult> {
        let active = self.active.as_ref()?;
        let operation = self.restore_operations.get(agent_id)?;
        (operation.group_id == active.group_id
            && operation.material_sha256 == active.material.sha256)
            .then(|| operation.result.clone())
    }

    pub fn restore_running(&self) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.participants.keys().any(|agent_id| {
                self.restore_result(agent_id).is_some_and(|result| result.outcome == RestoreOutcome::InProgress)
            })
        })
    }

    pub fn restore_tick(&mut self, now: Instant) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.kind == Some(MaterialKind::Video))
        {
            self.restore_video_tick(now);
            return;
        }
        let active_ids: Vec<String> = self.restore_operations.iter()
            .filter(|(_, operation)| operation.result.outcome == RestoreOutcome::InProgress)
            .map(|(agent_id, _)| agent_id.clone())
            .collect();
        for agent_id in active_ids {
            if agent_id == LOCAL_TARGET {
                continue;
            }
            let Some(active) = self.active.as_mut() else { break };
            let Some(participant) = active.participants.get_mut(&agent_id) else { continue };
            if !participant.online || participant.recovery.is_some() || participant.display_transition.is_some() {
                continue;
            }
            let material_ok = participant.actual_material.as_ref().is_some_and(|file| {
                file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                    && file.size == active.material.size
            });
            let wrong_runtime = participant.locally_closed
                || matches!(participant.phase, PresentationPhase::Idle | PresentationPhase::Failed)
                || (participant.phase == PresentationPhase::Shown
                    && (participant.actual_show_id != Some(participant.show_id) || !material_ok));
            if wrong_runtime {
                begin_return(participant, active.intent_seq);
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.explicit = true;
                }
                if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                    operation.action_required = true;
                }
            } else if participant.phase == PresentationPhase::Shown
                && participant.actual_display_mode != Some(participant.display_mode)
            {
                participant.display_transition = Some(DisplayTransition::preparing(
                    participant.display_mode,
                    participant.show_id,
                    now
                ));
                if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                    operation.action_required = true;
                }
            }
        }
        let Some(active) = self.active.as_ref() else {
            self.restore_operations.clear();
            return;
        };
        self.restore_operations.retain(|_, operation| {
            operation.group_id == active.group_id && operation.material_sha256 == active.material.sha256
        });
        for (agent_id, operation) in &mut self.restore_operations {
            if operation.result.outcome != RestoreOutcome::InProgress {
                continue;
            }
            let Some(participant) = active.participants.get(agent_id) else { continue };
            let update = if !participant.online {
                Some((RestoreOutcome::Unavailable, "Устройство недоступно; команда не поставлена в очередь".into()))
            } else if let Some(error) = participant.pending.as_ref().and_then(|pending| pending.error.clone()) {
                Some((RestoreOutcome::Unconfirmed, error))
            } else if let Some(recovery) = participant.recovery.as_ref().filter(|recovery| recovery.phase == RecoveryPhase::Failed) {
                let detail = recovery.error.clone().or_else(|| participant.error.clone())
                    .unwrap_or_else(|| "существующий механизм восстановления завершился ошибкой".into());
                Some((RestoreOutcome::Impossible, detail))
            } else if let Some(transition) = participant.display_transition.as_ref().filter(|transition| transition.phase == DisplayTransitionPhase::Failed) {
                let detail = transition.error.clone().or_else(|| participant.error.clone())
                    .unwrap_or_else(|| "не удалось восстановить назначенный режим Native/PSE".into());
                Some((RestoreOutcome::Unconfirmed, detail))
            } else if operation.ooxml_sync && operation.intent_seq != active.intent_seq {
                Some((
                    RestoreOutcome::Unconfirmed,
                    "Recovery устарело после новой навигации; новый показ не изменён".into(),
                ))
            } else if operation.ooxml_sync
                && ooxml_sync_participant_ready(active, participant, operation.target_click)
            {
                let native = participant.display_mode == DisplayMode::Native;
                let exact = !native
                    || (operation.target_click.is_some()
                        && !participant.native_navigation.requires_reconciliation
                        && !participant.native_navigation.visual_phase_unknown
                        && operation.animation_running != Some(true));
                if exact {
                    Some((
                        if operation.action_required { RestoreOutcome::Restored } else { RestoreOutcome::AlreadyHealthy },
                        "Слайд и поддерживаемая animation phase подтверждены фактическим readback".into(),
                    ))
                } else {
                    Some((
                        RestoreOutcome::Unconfirmed,
                        if native && operation.target_click.is_none() {
                            "UNKNOWN: слайд подтверждён; точный OOXML→Native animation mapping отсутствует".into()
                        } else {
                            "LIMITED: слайд/ClickIndex подтверждены; промежуточная automatic phase не заявляется".into()
                        },
                    ))
                }
            } else if restore_participant_ready(active, participant) {
                let animation_unknown = active.local_ooxml
                    && active.kind == Some(MaterialKind::PowerPoint)
                    && participant.display_mode == DisplayMode::Native
                    && participant.native_navigation.visual_phase_unknown;
                match participant.focus {
                    PresentationFocus::Unconfirmed => Some((
                        RestoreOutcome::Unconfirmed,
                        "Показ и позиция подтверждены, но клавиатурный фокус не подтверждён".into()
                    )),
                    PresentationFocus::Unknown if now < operation.deadline => None,
                    PresentationFocus::Unknown => Some((
                        RestoreOutcome::Unconfirmed,
                        "Показ подтверждён, но состояние клавиатурного фокуса неизвестно".into()
                    )),
                    _ if animation_unknown => Some((
                        RestoreOutcome::Unconfirmed,
                        "Слайд восстановлен; подтверждённое соответствие фазы анимации неизвестно".into()
                    )),
                    _ => Some((
                        if operation.action_required { RestoreOutcome::Restored } else { RestoreOutcome::AlreadyHealthy },
                        if operation.action_required {
                            "Актуальные материал, режим и позиция подтверждены".into()
                        } else {
                            "Перезапуск и дополнительные команды не потребовались".into()
                        }
                    ))
                }
            } else if participant.phase == PresentationPhase::Failed
                && participant.recovery.is_none()
                && participant.display_transition.is_none()
            {
                Some((
                    RestoreOutcome::Impossible,
                    participant.error.clone().unwrap_or_else(|| "runtime показа завершился ошибкой".into())
                ))
            } else if now >= operation.deadline {
                Some((
                    RestoreOutcome::Unconfirmed,
                    "Срок подтверждения истёк; timeout не считается закрытием или восстановлением runtime".into()
                ))
            } else {
                None
            };
            if let Some((outcome, detail)) = update {
                operation.result = RestoreResult { outcome, detail: detail.clone() };
                jlog!(
                    "[ShowCoordinator] RESTORE_88 agent={agent_id} result={outcome:?} elapsed_ms={} detail={detail}",
                    now.saturating_duration_since(operation.started_at).as_millis()
                );
            }
        }
    }

    pub fn return_state(&self, agent_id: &str) -> Option<ShowReturnState> {
        let active = self.active.as_ref()?;
        if active.closing {
            return None;
        }
        let participant = active.participants.get(agent_id)?;
        if participant.agent_id == LOCAL_TARGET || !participant.online || !participant.locally_closed {
            return None;
        }
        if participant.display_transition.is_some() {
            return None;
        }
        let (phase, error) = match &participant.recovery {
            Some(recovery) if recovery.phase == RecoveryPhase::WaitingMaterial => {
                (ShowReturnPhase::WaitingMaterial, recovery.error.clone())
            }
            Some(recovery) if recovery.phase == RecoveryPhase::Failed => {
                (ShowReturnPhase::Failed, recovery.error.clone().or_else(|| participant.error.clone()))
            }
            Some(recovery) => (ShowReturnPhase::Restoring, recovery.error.clone()),
            None => (ShowReturnPhase::Ready, None)
        };
        Some(ShowReturnState {
            show_id: participant.show_id,
            intent_seq: active.intent_seq,
            file: active.material.clone(),
            position: active.target_slide.index(),
            total: active.total_slides,
            display_mode: participant.display_mode,
            phase,
            error
        })
    }

    /// Достоверная общая позиция обычных анимаций Native PowerPoint.
    /// Возвращается только если все онлайн-Native участники поддерживают
    /// GoToClick и согласованы между собой. PSE имеет отдельную semantic позицию.
    /// 6.7.4: согласованное состояние шага анимации для операторской
    /// навигации. Целевой шаг важнее временного отставания подтверждений:
    /// быстрые Next/Previous не должны превращаться в переход по слайду.
    fn animation_step_state(&self) -> AnimationStepState {
        let Some(active) = self.active.as_ref() else { return AnimationStepState::Unsupported };
        if active.kind != Some(MaterialKind::PowerPoint) {
            return AnimationStepState::Unsupported;
        }
        let target_slide = active.target_slide.index().unwrap_or(1);
        let mut capable = 0usize;
        let mut waiting = false;
        let mut confirmed = Vec::new();
        for participant in active.participants.values() {
            if !participant.online || participant.locally_closed {
                continue;
            }
            if participant.display_mode != DisplayMode::Native
                || !participant.animation_sync
            {
                continue;
            }
            capable += 1;
            if participant.phase != PresentationPhase::Shown {
                waiting = true;
                continue;
            }
            let Some(click) = participant.current_click else {
                waiting = true;
                continue;
            };
            if click < 0 {
                waiting = true;
                continue;
            }
            let Some(slide) = participant.current_position.and_then(ShowPosition::index) else {
                waiting = true;
                continue;
            };
            confirmed.push((slide, click, participant.current_click_count));
        }
        if capable == 0 {
            return AnimationStepState::Unsupported;
        }
        let known_counts: std::collections::BTreeSet<i32> = confirmed
            .iter()
            .filter(|(slide, _, _)| *slide == target_slide)
            .filter_map(|(_, _, count)| *count)
            .collect();
        if known_counts.len() > 1 {
            // Разные Native Agent сообщают разный ClickCount для одного
            // слайда. Не выбираем максимум произвольно и не отправляем шаг,
            // который может быть недопустим для части участников.
            return AnimationStepState::Waiting;
        }
        // Явная цель предыдущей команды не сбрасывается расхождением
        // подтверждений: иначе второй быстрый Next уйдёт на следующий слайд.
        if let Some(click) = active.target_click {
            let count = active
                .target_click_count
                .or_else(|| known_counts.iter().next().copied());
            return AnimationStepState::Step {
                slide: target_slide,
                click: normalize_animation_click(Some(click), count).unwrap_or(click),
                count
            };
        }
        if confirmed.is_empty() {
            return AnimationStepState::Waiting;
        }
        // Если все подтверждают один фактический слайд, шагаем от него даже
        // при временно устаревшей целевой позиции группы.
        let slide = if confirmed.iter().all(|(slide, _, _)| *slide == confirmed[0].0) {
            confirmed[0].0
        } else {
            target_slide
        };
        let on_slide: Vec<(i32, Option<i32>)> = confirmed
            .iter()
            .filter(|(confirmed_slide, _, _)| *confirmed_slide == slide)
            .map(|(_, click, count)| (*click, *count))
            .collect();
        if on_slide.is_empty() {
            return AnimationStepState::Waiting;
        }
        // Без явной цели выбираем минимальный подтверждённый шаг: это не
        // пропускает анимации у отстающего устройства.
        let click = on_slide.iter().map(|(click, _)| *click).min().unwrap_or(0);
        let count = on_slide.iter().filter_map(|(_, count)| *count).next();
        if waiting && on_slide.len() < capable && count.is_none() {
            return AnimationStepState::Waiting;
        }
        AnimationStepState::Step {
            slide,
            click,
            count
        }
    }

    /// Компактное отображаемое состояние шага: недопустимый target_click
    /// (например, 1 при ClickCount=0) не должен попадать в GUI.
    pub fn display_animation_step(&self) -> (Option<i32>, Option<i32>) {
        let Some(active) = self.active.as_ref() else {
            return (None, None);
        };
        let count = active.target_click_count.or_else(|| {
            let slide = active.target_slide;
            let counts: Vec<i32> = active
                .participants
                .values()
                .filter(|participant| {
                    participant.online
                        && participant.display_mode == DisplayMode::Native
                        && participant.animation_sync
                        && participant.current_position == Some(slide)
                })
                .filter_map(|participant| participant.current_click_count)
                .collect();
            match counts.first() {
                Some(first) if counts.iter().all(|count| count == first) => Some(*first),
                _ => None,
            }
        });
        (
            normalize_animation_click(active.target_click, count),
            count,
        )
    }

    fn pending_restore_click(&self) -> Option<(u32, i32, Option<i32>, bool)> {
        let active = self.active.as_ref()?;
        if active.kind != Some(MaterialKind::PowerPoint) {
            return None;
        }
        let slide = active.target_slide.index()?;
        let click = active.restore_click?;
        let mut capable = 0usize;
        let mut matching = 0usize;
        for participant in active.participants.values() {
            if !participant.online
                || participant.locally_closed
                || participant.display_mode != DisplayMode::Native
                || !participant.animation_sync
                || participant.phase != PresentationPhase::Shown
            {
                continue;
            }
            capable += 1;
            if participant.current_position == Some(ShowPosition::Indexed(slide))
                && participant.current_click == Some(click)
            {
                matching += 1;
            }
        }
        Some((
            slide,
            click,
            active.target_click_count,
            capable > 0 && matching == capable
        ))
    }

    fn consume_restore_click(&mut self) -> Option<(u32, i32, Option<i32>, bool)> {
        let pending = self.pending_restore_click()?;
        if let Some(active) = self.active.as_mut() {
            active.restore_click = None;
        }
        Some(pending)
    }

    fn confirm_observed_restore_click(&mut self) {
        if self
            .pending_restore_click()
            .is_some_and(|(_, _, _, already)| already)
        {
            if let Some(active) = self.active.as_mut() {
                active.restore_click = None;
            }
        }
    }

    /// Ограничения отдельных Native-участников, которые получают только
    /// номер слайда. Возвращает понятное дополнение к notice.
    fn animation_limit_notice(&self) -> Option<String> {
        let active = self.active.as_ref()?;
        if active.kind != Some(MaterialKind::PowerPoint) {
            return None;
        }
        let limited: Vec<&str> = active
            .participants
            .values()
            .filter(|participant| {
                participant.online
                    && !participant.locally_closed
                    && participant.display_mode == DisplayMode::Native
                    && !participant.animation_sync
            })
            .map(|participant| participant.agent_id.as_str())
            .collect();
        if limited.is_empty() {
            None
        } else {
            Some(format!(
                "Шаги анимации недоступны для: {}; они получают только номер слайда",
                limited.join(", ")
            ))
        }
    }

    fn append_animation_limit(&self, plan: &mut NavigationPlan) {
        if let Some(limit) = self.animation_limit_notice() {
            plan.notice = Some(match plan.notice.take() {
                Some(notice) => format!("{notice}. {limit}"),
                None => limit
            });
        }
    }

    /// Доступность ◀/▶ для активной группы по тому же состоянию, которое
    /// используют `next`/`prev`. Native PowerPoint учитывает шаг анимации;
    /// PSE и PDF сохраняют обычные границы слайдов. Целевой шаг важнее
    /// временного отставания подтверждений, поэтому быстрые нажатия не
    /// пропускают анимации. Назначенный председатель не блокирует оператора;
    /// закрытие по-прежнему блокирует новые навигационные намерения.
    pub fn navigation_availability(&self) -> NavigationAvailability {
        let Some(active) = self.active.as_ref() else {
            return NavigationAvailability::default();
        };
        if active.closing {
            return NavigationAvailability::default();
        }
        let Some(target) = active.target_slide.index() else {
            return NavigationAvailability::default();
        };
        // Сохранённый шаг восстановления применится первым явным действием,
        // поэтому обе кнопки должны оставаться доступными.
        if active.kind == Some(MaterialKind::PowerPoint) && active.restore_click.is_some() {
            return NavigationAvailability { prev: true, next: true };
        }
        // 6.6.4: при прямом Native-управлении ClickIndex не является условием
        // доступности. Последний слайд защищает сам COM-worker, а не блокировка
        // новой пользовательской команды.
        if active.kind == Some(MaterialKind::PowerPoint)
            && active.participants.values().any(|participant| {
                participant.online
                    && participant.display_mode == DisplayMode::Native
                    && participant.slide_sync
                    && participant.native_action
                    && participant.phase == PresentationPhase::Shown
            })
        {
            return NavigationAvailability { prev: true, next: true };
        }
        let (slide, step) = match active.kind {
            Some(MaterialKind::PowerPoint) => match self.animation_step_state() {
                // `next`/`prev` используют фактический слайд подтверждения,
                // если все участники временно на нём: доступность повторяет
                // это поведение и не пропускает шаги.
                AnimationStepState::Step { slide, click, count } => {
                    (slide, NavStep::At { index: click, count })
                }
                // Шаг ещё не подтверждён: не считаем его нулевым и не
                // блокируем потенциально допустимый переход по номеру слайда.
                AnimationStepState::Waiting => (target, NavStep::Unknown),
                AnimationStepState::Unsupported => (target, NavStep::Unsupported)
            },
            _ => (target, NavStep::Unsupported)
        };
        navigation_availability(active.kind, slide, active.total_slides, step)
    }

    pub fn next(&mut self, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        if let Some((slide, click, count, already)) = self.consume_restore_click() {
            if !already {
                let mut plan = self.step_to(slide, click, count, now, next_operation)?;
                self.append_animation_limit(&mut plan);
                plan.notice = Some(format!(
                    "Восстановлен сохранённый шаг анимации {click}; нажмите Next для следующего"
                ));
                return Ok(plan);
            }
        }
        let (kind, target, total) = {
            let active = self.active.as_ref().ok_or("нет активной группы показа")?;
            (
                active.kind,
                active
                    .target_slide
                    .index()
                    .ok_or("материал не поддерживает навигацию по позициям")?,
                active.total_slides
            )
        };
        if kind == Some(MaterialKind::PowerPoint) {
            match self.animation_step_state() {
                AnimationStepState::Step { slide, click, count } => {
                    if click < 0 && count.is_none() {
                        return Err(
                            "Количество шагов анимации ещё не подтверждено PowerPoint; повторите после обновления состояния"
                                .into(),
                        );
                    }
                    let effective = if click == -2 {
                        count.unwrap_or(0)
                    } else {
                        click
                    };
                    if count.is_some_and(|count| effective < count) {
                        let mut plan = self.step_to(
                            slide,
                            effective.saturating_add(1),
                            count,
                            now,
                            next_operation
                        )?;
                        self.append_animation_limit(&mut plan);
                        return Ok(plan);
                    }
                    if count.is_none() && click >= 0 {
                        // Фактическое количество шагов не получено. XML-оценка
                        // позволяет выполнить только следующий шаг и не даёт
                        // права перескакивать слайд или выдавать оценку за COM.
                        let expected = self
                            .active
                            .as_ref()
                            .and_then(|active| active.animation_expectations.get(&slide))
                            .copied()
                            .map(|steps| steps as i32);
                        if expected.is_some_and(|expected| click < expected) {
                            let mut plan = self.step_to(
                                slide,
                                click.saturating_add(1),
                                expected,
                                now,
                                next_operation,
                            )?;
                            self.append_animation_limit(&mut plan);
                            return Ok(plan);
                        }
                        if expected.is_none_or(|expected| click < expected) {
                            return Err(
                                "Количество шагов анимации ещё не подтверждено PowerPoint; повторите после обновления состояния"
                                    .into(),
                            );
                        }
                    }
                    if total.is_some_and(|total| slide >= total) {
                        return Err("достигнут последний слайд".into());
                    }
                    // Следующий слайд всегда начинается с начального состояния
                    // анимаций (ClickIndex=0), как подтверждено COM.
                    let mut plan = self.step_to(
                        slide.saturating_add(1),
                        0,
                        None,
                        now,
                        next_operation
                    )?;
                    self.append_animation_limit(&mut plan);
                    return Ok(plan);
                }
                AnimationStepState::Waiting => {
                    return Err(
                        "Шаг анимации ещё не подтверждён PowerPoint; повторите после обновления состояния"
                            .into()
                    );
                }
                AnimationStepState::Unsupported => {}
            }
        }
        if total.is_some_and(|total| target >= total) {
            return Err(if kind == Some(MaterialKind::Pdf) {
                "достигнута последняя страница".into()
            } else {
                "достигнут последний слайд".into()
            });
        }
        let mut plan = self.go_to(target.saturating_add(1), now, next_operation)?;
        if kind == Some(MaterialKind::PowerPoint) {
            plan.notice = Some(
                "Шаг анимации не подтверждён; выполнен переход по слайду".into()
            );
        }
        Ok(plan)
    }

    pub fn prev(&mut self, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        if let Some((slide, click, count, already)) = self.consume_restore_click() {
            if !already {
                let mut plan = self.step_to(slide, click, count, now, next_operation)?;
                self.append_animation_limit(&mut plan);
                plan.notice = Some(format!(
                    "Восстановлен сохранённый шаг анимации {click}; нажмите Previous для предыдущего"
                ));
                return Ok(plan);
            }
        }
        let (kind, target) = {
            let active = self.active.as_ref().ok_or("нет активной группы показа")?;
            (
                active.kind,
                active
                    .target_slide
                    .index()
                    .ok_or("материал не поддерживает навигацию по позициям")?
            )
        };
        if kind == Some(MaterialKind::PowerPoint) {
            match self.animation_step_state() {
                AnimationStepState::Step { slide, click, count } => {
                    if click < 0 && count.is_none() {
                        return Err(
                            "Количество шагов анимации ещё не подтверждено PowerPoint; повторите после обновления состояния"
                                .into(),
                        );
                    }
                    let effective = if click == -2 {
                        count.unwrap_or(0)
                    } else {
                        click
                    };
                    if effective > 0 {
                        let mut plan = self.step_to(
                            slide,
                            effective - 1,
                            count,
                            now,
                            next_operation
                        )?;
                        self.append_animation_limit(&mut plan);
                        return Ok(plan);
                    }
                    if slide <= 1 {
                        return Err("достигнут первый слайд".into());
                    }
                    // PowerPoint Previous с начала слайда возвращает предыдущий
                    // слайд в состояние после всех анимаций. -2 — служебное
                    // MsoClickState, а не шаг для UI.
                    let mut plan = self.step_to(slide - 1, -2, None, now, next_operation)?;
                    self.append_animation_limit(&mut plan);
                    return Ok(plan);
                }
                AnimationStepState::Waiting => {
                    return Err(
                        "Шаг анимации ещё не подтверждён PowerPoint; повторите после обновления состояния"
                            .into()
                    );
                }
                AnimationStepState::Unsupported => {}
            }
        }
        if target <= 1 {
            return Err(if kind == Some(MaterialKind::Pdf) {
                "достигнута первая страница".into()
            } else {
                "достигнут первый слайд".into()
            });
        }
        let mut plan = self.go_to(target - 1, now, next_operation)?;
        if kind == Some(MaterialKind::PowerPoint) {
            plan.notice = Some(
                "Шаг анимации не подтверждён; выполнен переход по слайду".into()
            );
        }
        Ok(plan)
    }

    fn step_to(
        &mut self,
        number: u32,
        click: i32,
        click_count: Option<i32>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if active.kind != Some(MaterialKind::PowerPoint) {
            return Err("пошаговая навигация доступна только Native PowerPoint".into());
        }
        if number == 0
            || active
                .total_slides
                .is_some_and(|total| number > total)
            || click < -2
            || (click >= 0 && click_count.is_some_and(|count| count >= 0 && click > count))
        {
            return Err("целевая позиция анимации вне допустимого диапазона".into());
        }
        self.change_target_click(
            number,
            click,
            click_count,
            false,
            false,
            false,
            now,
            next_operation,
            None,
            TargetOrigin::OperatorCommand,
        )
    }

    pub fn go_to(&mut self, number: u32, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if !active.kind.is_some_and(MaterialKind::supports_navigation) {
            return Err("материал не поддерживает навигацию по позициям".into());
        }
        if number == 0 || active.total_slides.is_some_and(|total| number > total) {
            return Err(format!("номер {} вне допустимого диапазона", if active.kind == Some(MaterialKind::Pdf) { "страницы" } else { "слайда" }));
        }
        self.change_target(
            number,
            false,
            false,
            now,
            next_operation,
            None,
            TargetOrigin::OperatorCommand,
        )
    }

    pub fn begin_local_navigation(
        &mut self,
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        engine_generation: u64,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        self.begin_local_navigation_inner(
            effect_id,
            action,
            engine_generation,
            LocalNavigationSource::Operator,
            now,
            next_operation,
        )
    }

    pub fn begin_operator_hyperlink(
        &mut self,
        effect_id: u64,
        interaction_id: String,
        region: presentator_core::interactive::InteractiveRegionId,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
        target_slide: u32,
        last_viewed: bool,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        let show_matches = if active.participants.is_empty() {
            show_id == 0
        } else {
            active.participants.values().any(|participant| participant.show_id == show_id)
        };
        if active.closing
            || active.group_id != group_id
            || active.local_engine_generation.0 != engine_generation
            || self.authority_epoch != authority_epoch
            || !show_matches
            || !active.material.sha256.eq_ignore_ascii_case(&region.presentation_sha256)
            || region.slide_number != source_slide
            || active.operator_observed.and_then(|position| position.slide) != Some(source_slide)
            || target_slide == 0
            || active.total_slides.is_some_and(|total| target_slide > total)
        {
            return Err("hyperlink activation не соответствует актуальному show/material/slide".into());
        }
        let operation = self.begin_local_navigation_inner(
            effect_id,
            if last_viewed {
                crate::playback::PlaybackNavAction::GoToLastViewed(target_slide)
            } else {
                crate::playback::PlaybackNavAction::GoTo(target_slide)
            },
            engine_generation,
            LocalNavigationSource::OperatorHyperlink {
                interaction_id: interaction_id.clone(),
                region: region.clone(),
            },
            now,
            next_operation,
        )?;
        jlog!(
            "[ShowCoordinator] OOXML_HYPERLINK_INTENT operation={operation} effect={effect_id} interaction={interaction_id} source={source_slide} target={target_slide} slide_id={} shape={}",
            region.slide_id,
            region.shape_id
        );
        Ok(operation)
    }

    pub fn begin_operator_trigger(
        &mut self,
        effect_id: u64,
        interaction_id: String,
        trigger: presentator_core::interactive::TriggerIdentity,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        let show_matches = if active.participants.is_empty() {
            show_id == 0
        } else {
            active.participants.values().any(|participant| participant.show_id == show_id)
        };
        if active.closing
            || active.group_id != group_id
            || active.local_engine_generation.0 != engine_generation
            || self.authority_epoch != authority_epoch
            || !show_matches
            || !trigger.is_valid()
            || !active.material.sha256.eq_ignore_ascii_case(&trigger.presentation_sha256)
            || trigger.slide_number != source_slide
            || active.operator_observed.and_then(|position| position.slide) != Some(source_slide)
        {
            return Err("trigger activation не соответствует актуальному show/material/slide".into());
        }
        let operation = self.begin_local_navigation_inner(
            effect_id,
            crate::playback::PlaybackNavAction::ActivateTrigger,
            engine_generation,
            LocalNavigationSource::OperatorTrigger {
                interaction_id: interaction_id.clone(),
                trigger: trigger.clone(),
            },
            now,
            next_operation,
        )?;
        jlog!(
            "[ShowCoordinator] OOXML_TRIGGER_INTENT operation={operation} effect={effect_id} interaction={interaction_id} source={source_slide} slide_id={} shape={} sequence={} group={}",
            trigger.slide_id,
            trigger.shape_id,
            trigger.sequence_id,
            trigger.group_index
        );
        Ok(operation)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_operator_media(
        &mut self,
        effect_id: u64,
        interaction_id: String,
        media: presentator_core::interactive::MediaIdentity,
        control: MediaControl,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        let show_matches = if active.participants.is_empty() {
            show_id == 0
        } else {
            active.participants.values().any(|participant| participant.show_id == show_id)
        };
        if active.closing
            || active.group_id != group_id
            || active.local_engine_generation.0 != engine_generation
            || self.authority_epoch != authority_epoch
            || !show_matches
            || !media.is_valid()
            || !active.material.sha256.eq_ignore_ascii_case(&media.presentation_sha256)
            || media.slide_number != source_slide
            || active.operator_observed.and_then(|position| position.slide) != Some(source_slide)
        {
            return Err("media activation не соответствует актуальному show/material/slide".into());
        }
        let operation = self.begin_local_navigation_inner(
            effect_id,
            crate::playback::PlaybackNavAction::MediaControl(control),
            engine_generation,
            LocalNavigationSource::OperatorMedia {
                interaction_id: interaction_id.clone(),
                media: media.clone(),
                control,
            },
            now,
            next_operation,
        )?;
        jlog!(
            "[ShowCoordinator] OOXML_MEDIA_INTENT operation={operation} effect={effect_id} interaction={interaction_id} source={source_slide} slide_id={} shape={} relationship={} control={control:?}",
            media.slide_id,
            media.shape_id,
            media.relationship_id
        );
        Ok(operation)
    }

    pub fn begin_chairman_navigation(
        &mut self,
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        engine_generation: u64,
        outcome: &ChairmanNavigationOutcome,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        let chairman = self.chairman.as_ref().ok_or("председатель не назначен")?;
        if chairman.started_navigation_sequence == Some(outcome.sequence) {
            return Err("Chairman outcome уже запущен; повторное действие запрещено".into());
        }
        let valid_disposition = outcome.disposition == ChairmanNavigationDisposition::Accepted
            || (outcome.disposition == ChairmanNavigationDisposition::RequiresReconciliation
                && matches!(action, crate::playback::PlaybackNavAction::GoTo(_) | crate::playback::PlaybackNavAction::GoToLastViewed(_)));
        if !valid_disposition
            || outcome.ooxml_action != Some(action)
            || chairman.agent_id != outcome.agent_id
            || chairman.session_id != outcome.session_id
            || chairman.show_id != outcome.show_id
            || chairman.authority_epoch != outcome.authority_epoch
            || chairman.last_sequence != outcome.sequence
            || !chairman.material_sha256.eq_ignore_ascii_case(&outcome.material_sha256)
        {
            return Err("Chairman correction не соответствует принятому authority outcome".into());
        }
        let operation = self.begin_local_navigation_inner(
            effect_id,
            action,
            engine_generation,
            LocalNavigationSource::Chairman {
                agent_id: outcome.agent_id.clone(),
                session_id: outcome.session_id,
                authority_epoch: outcome.authority_epoch,
                sequence: outcome.sequence,
            },
            now,
            next_operation,
        )?;
        if let Some(chairman) = self.chairman.as_mut() {
            chairman.started_navigation_sequence = Some(outcome.sequence);
        }
        Ok(operation)
    }

    fn remember_interactive_intent(&mut self, intent: &InteractiveIntent, ack: InteractiveIntentAck) {
        let Some(chairman) = self.chairman.as_mut() else { return };
        chairman.last_explicit_sequence = chairman.last_explicit_sequence.max(intent.source_sequence);
        chairman.interactive_history.push_back(InteractiveIntentRecord {
            intent: intent.clone(),
            ack,
        });
        while chairman.interactive_history.len() > MAX_INTERACTIVE_INTENT_HISTORY {
            chairman.interactive_history.pop_front();
        }
    }

    pub fn begin_explicit_chairman_navigation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        intent: &InteractiveIntent,
        effect_id: u64,
        engine_generation: u64,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> InteractiveIntentDecision {
        let decision = |ack, action| InteractiveIntentDecision { ack, action, effect_id };
        if let Some(record) = self.chairman.as_ref().and_then(|chairman| {
            chairman.interactive_history.iter().find(|record| {
                record.intent.intent_id == intent.intent_id
            })
        }) {
            if &record.intent != intent {
                return decision(
                    interactive_intent_ack(
                        intent,
                        InteractiveIntentOutcome::Rejected,
                        Some("IntentId уже использован для другого действия".into()),
                    ),
                    None,
                );
            }
            let mut ack = record.ack.clone();
            if ack.outcome == InteractiveIntentOutcome::Accepted {
                ack.outcome = InteractiveIntentOutcome::Duplicate;
                ack.reason = Some("повторная доставка; операция не повторена".into());
            }
            return decision(ack, None);
        }
        let valid_identity = self.authorized.get(agent_id) == Some(&session_id)
            && self.chairman.as_ref().is_some_and(|chairman| {
                chairman.agent_id == agent_id
                    && chairman.session_id == session_id
                    && chairman.input_mode == ChairmanInputMode::Explicit
                    && chairman.show_id == intent.show_id
                    && chairman.authority_epoch == intent.authority_epoch
                    && chairman.material_sha256.eq_ignore_ascii_case(&intent.presentation_sha256)
            })
            && self.active.as_ref().is_some_and(|active| {
                !active.closing
                    && active.kind == Some(MaterialKind::PowerPoint)
                    && active.material.sha256.eq_ignore_ascii_case(&intent.presentation_sha256)
                    && active.participants.get(agent_id).is_some_and(|participant| {
                        participant.online
                            && participant.session_id == session_id
                            && participant.show_id == intent.show_id
                            && participant.phase == PresentationPhase::Shown
                    })
            });
        if !valid_identity || intent.session_id != session_id {
            return decision(
                interactive_intent_ack(
                    intent,
                    InteractiveIntentOutcome::Stale,
                    Some("intent не соответствует активной session/show/material/authority".into()),
                ),
                None,
            );
        }
        if intent.intent_id == 0 || intent.source_sequence == 0 {
            return decision(
                interactive_intent_ack(
                    intent,
                    InteractiveIntentOutcome::Rejected,
                    Some("IntentId и source sequence должны быть ненулевыми".into()),
                ),
                None,
            );
        }
        let last_sequence = self.chairman.as_ref().map_or(0, |chairman| {
            chairman.last_explicit_sequence
        });
        if intent.source_sequence < last_sequence {
            let ack = interactive_intent_ack(
                intent,
                InteractiveIntentOutcome::Stale,
                Some("source sequence устарела".into()),
            );
            self.remember_interactive_intent(intent, ack.clone());
            return decision(ack, None);
        }
        if intent.source_sequence == last_sequence {
            let ack = interactive_intent_ack(
                intent,
                InteractiveIntentOutcome::Duplicate,
                Some("source sequence уже обработана".into()),
            );
            self.remember_interactive_intent(intent, ack.clone());
            return decision(ack, None);
        }
        let action = match &intent.action {
            InteractiveAction::Next => crate::playback::PlaybackNavAction::Next,
            InteractiveAction::Previous => crate::playback::PlaybackNavAction::Previous,
            InteractiveAction::GoToSlide { slide_number } => {
                crate::playback::PlaybackNavAction::GoTo(*slide_number)
            }
            InteractiveAction::ActivateHyperlink { .. } => {
                let ack = interactive_intent_ack(
                    intent,
                    InteractiveIntentOutcome::Unsupported,
                    Some("explicit Native hyperlink input не реализован; используется observation".into()),
                );
                self.remember_interactive_intent(intent, ack.clone());
                return decision(ack, None);
            }
            InteractiveAction::ActivateTrigger { .. } => {
                let ack = interactive_intent_ack(
                    intent,
                    InteractiveIntentOutcome::Unsupported,
                    Some("explicit Native Chairman trigger input не реализован; Shape/action observation недоступно".into()),
                );
                self.remember_interactive_intent(intent, ack.clone());
                return decision(ack, None);
            }
        };
        let supported = self.active.as_ref().and_then(|active| {
            active.participants.get(agent_id)
        }).is_some_and(|participant| {
            participant.interactive_intent
                && participant.chairman_explicit_input
                && match &intent.action {
                    InteractiveAction::Next => participant.interactive_next,
                    InteractiveAction::Previous => participant.interactive_previous,
                    InteractiveAction::GoToSlide { slide_number } => {
                        participant.interactive_go_to_slide
                            && *slide_number > 0
                            && self.active.as_ref().is_some_and(|active| {
                                active.total_slides.is_none_or(|total| *slide_number <= total)
                            })
                    }
                    InteractiveAction::ActivateHyperlink { .. } => false,
                    InteractiveAction::ActivateTrigger { .. } => false,
                }
        });
        if !supported {
            let ack = interactive_intent_ack(
                intent,
                InteractiveIntentOutcome::Unsupported,
                Some("действие не подтверждено capability или номер слайда вне диапазона".into()),
            );
            self.remember_interactive_intent(intent, ack.clone());
            return decision(ack, None);
        }
        let source = LocalNavigationSource::ChairmanExplicit {
            agent_id: agent_id.to_string(),
            session_id,
            authority_epoch: intent.authority_epoch,
            intent_id: intent.intent_id,
            source_sequence: intent.source_sequence,
        };
        let operation = match self.begin_local_navigation_inner(
            effect_id,
            action,
            engine_generation,
            source,
            now,
            next_operation,
        ) {
            Ok(operation) => operation,
            Err(error) => {
                let outcome = if error.contains("очередь") {
                    InteractiveIntentOutcome::Busy
                } else {
                    InteractiveIntentOutcome::Unsupported
                };
                let ack = interactive_intent_ack(intent, outcome, Some(error));
                self.remember_interactive_intent(intent, ack.clone());
                return decision(ack, None);
            }
        };
        let (controller_sequence, target_revision) = self.active.as_ref().and_then(|active| {
            active.local_navigation.iter().find(|current| current.operation_id == operation)
        }).map_or((0, 0), |current| {
            (current.controller_sequence, current.target_revision)
        });
        let ack = InteractiveIntentAck {
            operation_id: Some(operation),
            controller_sequence,
            target_revision,
            ..interactive_intent_ack(intent, InteractiveIntentOutcome::Accepted, None)
        };
        self.remember_interactive_intent(intent, ack.clone());
        jlog!(
            "[ShowCoordinator] INTERACTIVE_INTENT_ACCEPTED agent={agent_id} session={session_id} intent={} source_seq={} controller_seq={controller_sequence} target_revision={target_revision} operation={operation} action={action:?}",
            intent.intent_id,
            intent.source_sequence
        );
        decision(ack, Some(action))
    }

    pub fn fail_explicit_chairman_navigation(
        &mut self,
        intent_id: u64,
        outcome: InteractiveIntentOutcome,
        reason: String,
    ) {
        if let Some(record) = self.chairman.as_mut().and_then(|chairman| {
            chairman.interactive_history.iter_mut().find(|record| {
                record.intent.intent_id == intent_id
            })
        }) {
            record.ack.outcome = outcome;
            record.ack.reason = Some(reason);
        }
    }

    fn begin_local_navigation_inner(
        &mut self,
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        engine_generation: u64,
        source: LocalNavigationSource,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if active.kind != Some(MaterialKind::PowerPoint)
            || active.local_engine_phase != crate::playback::PlaybackPhase::Active
            || active.local_engine_generation.0 != engine_generation
        {
            return Err("локальный OOXML engine не активен для navigation intent".into());
        }
        if let Some(existing) = active
            .local_navigation
            .iter()
            .find(|intent| intent.effect_id == effect_id)
        {
            return Ok(existing.operation_id);
        }
        if active.local_navigation.len() >= MAX_LOCAL_NAVIGATION_INTENTS {
            return Err("очередь semantic navigation intents заполнена".into());
        }
        let operation_id = next_operation();
        let before = active.operator_observed.map_or_else(
            || crate::playback::NavigationPosition {
                slide: active.target_slide.index(),
                ..crate::playback::NavigationPosition::default()
            },
            |position| crate::playback::NavigationPosition {
                slide: position.slide,
                step: position.click,
                step_count: position.click_count,
                animation_running: None,
            },
        );
        let user_intent = !matches!(&source, LocalNavigationSource::Chairman { .. });
        let snapshot_source = navigation_intent_source(&source);
        if user_intent {
            active.controller_order = active.controller_order.saturating_add(1).max(1);
            active.intent_seq = active.intent_seq.saturating_add(1);
            active.target_origin = if matches!(&source, LocalNavigationSource::ChairmanExplicit { .. }) {
                TargetOrigin::Chairman
            } else {
                TargetOrigin::OperatorCommand
            };
            active.target_changed_at = Some(now);
        }
        let controller_sequence = user_intent.then_some(active.controller_order).unwrap_or(0);
        let target_revision = active.intent_seq;
        active.local_navigation.push_back(LocalNavigationIntent {
            operation_id,
            effect_id,
            engine_generation,
            controller_sequence,
            target_revision,
            action,
            source,
            before,
            requested_at: now,
            deadline: now + LOCAL_NAVIGATION_CONFIRM_TIMEOUT,
            terminal: None,
        });
        if user_intent {
            active.current_navigation = Some(NavigationIntentSnapshot {
                operation_id,
                effect_id,
                engine_generation,
                outcome: NavigationOutcome::Unconfirmed,
                before,
                after: before,
                native_action_count: 0,
                synchronization: NavigationSynchronization::Pending,
                source: snapshot_source,
                controller_sequence,
                target_revision,
            });
        }
        Ok(operation_id)
    }

    pub fn cancel_local_navigation(&mut self, effect_id: u64, outcome: NavigationOutcome) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(intent) = active
            .local_navigation
            .iter_mut()
            .find(|intent| intent.effect_id == effect_id)
        else {
            return;
        };
        if intent.terminal.is_some() {
            return;
        }
        let observation = crate::playback::NavigationObservation {
            outcome,
            before: intent.before,
            after: intent.before,
            execution_ms: None,
        };
        intent.terminal = Some(LocalNavigationOutcome {
            effect_id,
            engine_generation: intent.engine_generation,
            group_id: active.group_id,
            material_sha256: active.material.sha256.clone(),
            authority_epoch: self.authority_epoch,
            action: intent.action,
            observation,
        });
        if active.local_navigation.front().is_some_and(|front| front.effect_id == effect_id) {
            let intent = active.local_navigation.pop_front().expect("front checked");
            if !matches!(&intent.source, LocalNavigationSource::Chairman { .. }) {
                record_navigation(active, NavigationIntentSnapshot {
                    operation_id: intent.operation_id,
                    effect_id,
                    engine_generation: intent.engine_generation,
                    outcome,
                    before: intent.before,
                    after: intent.before,
                    native_action_count: 0,
                    synchronization: NavigationSynchronization::Unconfirmed,
                    source: navigation_intent_source(&intent.source),
                    controller_sequence: intent.controller_sequence,
                    target_revision: intent.target_revision,
                });
            }
        }
    }

    pub fn complete_local_navigation(
        &mut self,
        outcome: LocalNavigationOutcome,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        if outcome.authority_epoch != self.authority_epoch {
            return Ok(NavigationPlan::default());
        }
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.group_id != outcome.group_id
            || !active
                .material
                .sha256
                .eq_ignore_ascii_case(&outcome.material_sha256)
            || active.local_engine_generation.0 != outcome.engine_generation
            || active.local_engine_phase != crate::playback::PlaybackPhase::Active
        {
            return Ok(NavigationPlan::default());
        }
        let Some(intent) = active
            .local_navigation
            .iter_mut()
            .find(|intent| {
                intent.effect_id == outcome.effect_id
                    && intent.engine_generation == outcome.engine_generation
            })
        else {
            return Ok(NavigationPlan::default());
        };
        if intent.action != outcome.action || intent.terminal.is_some() {
            return Ok(NavigationPlan::default());
        }
        // Frontend исполняет operations последовательно, но Runtime не полагается
        // на этот порядок: ранний callback более позднего intent остаётся в той же
        // bounded FIFO и будет применён только после всех предшественников.
        intent.terminal = Some(outcome);
        self.drain_local_navigation(now, next_operation)
    }

    pub fn local_navigation_ready(&self) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active
                .local_navigation
                .front()
                .is_some_and(|intent| intent.terminal.is_some())
        })
    }

    pub fn drain_local_navigation(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        let Some(active) = self.active.as_mut() else {
            return Ok(NavigationPlan::default());
        };
        if active
            .local_navigation
            .front()
            .is_none_or(|intent| intent.terminal.is_none())
        {
            return Ok(NavigationPlan::default());
        }
        let intent = active.local_navigation.pop_front().expect("front checked");
        let outcome = intent.terminal.clone().expect("terminal checked");
        // Один intent — один NavigationPlan/dispatch turn. Объединять планы нельзя:
        // transport группирует команды по типам и мог бы поставить Next следующего
        // intent перед абсолютным GoTo предыдущего.
        self.apply_local_navigation_intent(intent, outcome, now, next_operation)
    }

    fn apply_local_navigation_intent(
        &mut self,
        intent: LocalNavigationIntent,
        outcome: LocalNavigationOutcome,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        let semantic = outcome.observation.outcome;
        if let LocalNavigationSource::Chairman {
            agent_id,
            session_id,
            authority_epoch,
            sequence,
        } = &intent.source
        {
            jlog!(
                "[ShowCoordinator] OOXML_CHAIRMAN_OUTCOME agent={agent_id} session={session_id} epoch={authority_epoch} seq={sequence} intent={} effect={} action={:?} outcome={:?} after={:?}/{:?} elapsed_ms={} dispatch=none",
                intent.operation_id,
                intent.effect_id,
                intent.action,
                semantic,
                outcome.observation.after.slide,
                outcome.observation.after.step,
                now.saturating_duration_since(intent.requested_at).as_millis()
            );
            if semantic.is_confirmed_action() {
                if let Some(slide) = outcome.observation.after.slide.filter(|slide| *slide > 0) {
                    self.observe_ooxml_correction(
                        slide,
                        outcome.observation.after.step,
                        outcome.observation.after.step_count,
                        now,
                    )?;
                }
            }
            return Ok(NavigationPlan::default());
        }
        let snapshot = NavigationIntentSnapshot {
            operation_id: intent.operation_id,
            effect_id: intent.effect_id,
            engine_generation: intent.engine_generation,
            outcome: semantic,
            before: outcome.observation.before,
            after: outcome.observation.after,
            native_action_count: 0,
            synchronization: if semantic.is_confirmed_action() {
                NavigationSynchronization::Pending
            } else if semantic == NavigationOutcome::Failed
                || semantic == NavigationOutcome::Unsupported
            {
                NavigationSynchronization::Failed
            } else {
                NavigationSynchronization::Unconfirmed
            },
            source: navigation_intent_source(&intent.source),
            controller_sequence: intent.controller_sequence,
            target_revision: intent.target_revision,
        };
        record_navigation(active, snapshot);
        jlog!(
            "[ShowCoordinator] OOXML_NAV_OUTCOME intent={} effect={} action={:?} outcome={:?} before={:?}/{:?}/{:?} after={:?}/{:?}/{:?} elapsed_ms={}",
            intent.operation_id,
            intent.effect_id,
            intent.action,
            semantic,
            outcome.observation.before.slide,
            outcome.observation.before.step,
            outcome.observation.before.animation_running,
            outcome.observation.after.slide,
            outcome.observation.after.step,
            outcome.observation.after.animation_running,
            now.saturating_duration_since(intent.requested_at).as_millis()
        );
        if !semantic.is_confirmed_action() {
            return Ok(NavigationPlan::default());
        }
        let Some(slide) = outcome.observation.after.slide.filter(|slide| *slide > 0) else {
            if let Some(last) = active.last_navigation.as_mut() {
                last.synchronization = NavigationSynchronization::Unconfirmed;
            }
            return Ok(NavigationPlan {
                notice: Some("OOXML outcome не содержит подтверждённый слайд; Native действие не отправлено".into()),
                ..NavigationPlan::default()
            });
        };
        let click = outcome.observation.after.step;
        let count = outcome.observation.after.step_count;
        let mut plan = self.observe_ooxml_position(
            slide,
            click,
            count,
            now,
            next_operation,
        )?;
        match semantic {
            NavigationOutcome::TriggerStarted => {
                let trigger = match intent.source {
                    LocalNavigationSource::OperatorTrigger { trigger, .. } => trigger,
                    _ => {
                        return Err("trigger outcome без OperatorTrigger identity".into());
                    }
                };
                if let Some(active) = self.active.as_mut() {
                    active.semantic_native_intent = Some(intent.operation_id);
                }
                match self.native_action(
                    presentator_fleet::protocol::NativeAction::ActivateTrigger { trigger },
                    now,
                    next_operation,
                ) {
                    Ok(native_plan) => {
                        let count = self.active.as_ref().map_or(0, |active| {
                            active.native_actions.iter().filter(|tracking| {
                                tracking.navigation_intent_id == Some(intent.operation_id)
                            }).count()
                        });
                        plan.native_actions.extend(native_plan.native_actions);
                        plan.notice = native_plan.notice;
                        if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                            last.native_action_count = count;
                            last.synchronization = if count > 0 {
                                NavigationSynchronization::ActionSent
                            } else {
                                NavigationSynchronization::NotRequired
                            };
                        }
                    }
                    Err(error) => {
                        if let Some(active) = self.active.as_mut() {
                            if let Some(last) = active.last_navigation.as_mut() {
                                last.synchronization = NavigationSynchronization::Unconfirmed;
                            }
                            active.native_action_outcome = Some(error.clone());
                        }
                        plan.notice = Some(error);
                    }
                }
            }
            NavigationOutcome::MediaActionApplied => {
                let (media, control) = match intent.source {
                    LocalNavigationSource::OperatorMedia { media, control, .. } => (media, control),
                    _ => {
                        return Err("media outcome без OperatorMedia identity".into());
                    }
                };
                let shape_id = i32::try_from(media.shape_id)
                    .map_err(|_| "media Shape.Id вне Native диапазона".to_string())?;
                let has_native = self.active.as_ref().is_some_and(|active| {
                    active.participants.values().any(|participant| {
                        participant.agent_id != LOCAL_TARGET
                            && matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
                    })
                });
                if has_native {
                    match self.media_control_inner(slide, shape_id, control, None, Some(media), now, next_operation) {
                        Ok(native_plan) => {
                            let count = native_plan.media.len();
                            plan.media_pending = native_plan.media_pending;
                            plan.media.extend(native_plan.media);
                            plan.notice = native_plan.notice;
                            if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                                last.native_action_count = count;
                                if count > 0 || !plan.commands.is_empty() {
                                    last.synchronization = NavigationSynchronization::ActionSent;
                                }
                            }
                        }
                        Err(error) => {
                            if let Some(active) = self.active.as_mut() {
                                if let Some(last) = active.last_navigation.as_mut() {
                                    last.synchronization = NavigationSynchronization::Unconfirmed;
                                }
                                active.native_action_outcome = Some(error.clone());
                            }
                            plan.notice = Some(error);
                        }
                    }
                } else if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                    last.synchronization = NavigationSynchronization::NotRequired;
                }
            }
            NavigationOutcome::AnimationStarted | NavigationOutcome::PreviousStep => {
                let has_direct_native = self.active.as_ref().is_some_and(|active| {
                    active.participants.values().any(|participant| {
                        participant.agent_id != LOCAL_TARGET
                            && participant.online
                            && matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
                            && participant.slide_sync
                            && participant.native_action
                    })
                });
                if !has_direct_native {
                    if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                        last.synchronization = NavigationSynchronization::Unconfirmed;
                    }
                    plan.notice = Some(
                        "Нет Native Agent с NativeAction capability; animation step не передавался как смена слайда".into(),
                    );
                } else {
                    let action = if semantic == NavigationOutcome::AnimationStarted {
                        presentator_fleet::protocol::NativeAction::Next
                    } else {
                        presentator_fleet::protocol::NativeAction::Previous
                    };
                    if let Some(active) = self.active.as_mut() {
                        active.semantic_native_intent = Some(intent.operation_id);
                    }
                    let guard = (semantic == NavigationOutcome::PreviousStep).then_some(
                        SemanticNativeGuard::PreviousStep {
                            slide: outcome.observation.before.slide.unwrap_or(slide),
                        },
                    );
                    match self.native_action_inner(action, guard, now, next_operation) {
                        Ok(native_plan) => {
                            let count = self.active.as_ref().map_or(0, |active| {
                                active.native_actions.iter().filter(|tracking| {
                                    tracking.navigation_intent_id == Some(intent.operation_id)
                                }).count()
                            });
                            plan.commands.extend(native_plan.commands);
                            plan.native_actions.extend(native_plan.native_actions);
                            if native_plan.notice.is_some() {
                                plan.notice = native_plan.notice;
                            }
                            if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                                last.native_action_count = count;
                                if count > 0 || !plan.commands.is_empty() {
                                    last.synchronization = NavigationSynchronization::ActionSent;
                                }
                            }
                        }
                        Err(error) => {
                            if let Some(active) = self.active.as_mut() {
                                if let Some(last) = active.last_navigation.as_mut() {
                                    last.synchronization = NavigationSynchronization::Unconfirmed;
                                }
                                active.native_action_outcome = Some(error.clone());
                            }
                            plan.notice = Some(error);
                        }
                    }
                }
            }
            NavigationOutcome::AnimationCompleted
                if intent.action == crate::playback::PlaybackNavAction::Next
                    && outcome.observation.before.animation_running == Some(true)
                    && outcome.observation.before.slide == outcome.observation.after.slide
                    && outcome.observation.before.step == outcome.observation.after.step =>
            {
                let has_direct_native = self.active.as_ref().is_some_and(|active| {
                    active.participants.values().any(|participant| {
                        participant.agent_id != LOCAL_TARGET
                            && participant.online
                            && matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
                            && participant.slide_sync
                            && participant.native_action
                    })
                });
                if !has_direct_native {
                    if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                        last.synchronization = NavigationSynchronization::Unconfirmed;
                    }
                    plan.notice = Some(
                        "Нет Native Agent с NativeAction capability; досрочное завершение автоматической анимации не подтверждено.".into(),
                    );
                } else {
                    if let Some(active) = self.active.as_mut() {
                        active.semantic_native_intent = Some(intent.operation_id);
                    }
                    match self.native_action_inner(
                        presentator_fleet::protocol::NativeAction::Next,
                        Some(SemanticNativeGuard::AnimationCompletion {
                            slide: outcome.observation.before.slide.unwrap_or(slide),
                        }),
                        now,
                        next_operation,
                    ) {
                        Ok(native_plan) => {
                            let count = self.active.as_ref().map_or(0, |active| {
                                active.native_actions.iter().filter(|tracking| {
                                    tracking.navigation_intent_id == Some(intent.operation_id)
                                }).count()
                            });
                            plan.commands.extend(native_plan.commands);
                            plan.native_actions.extend(native_plan.native_actions);
                            if native_plan.notice.is_some() {
                                plan.notice = native_plan.notice;
                            }
                            if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                                last.native_action_count = count;
                                if count > 0 || !plan.commands.is_empty() {
                                    last.synchronization = NavigationSynchronization::ActionSent;
                                }
                            }
                        }
                        Err(error) => {
                            if let Some(active) = self.active.as_mut() {
                                if let Some(last) = active.last_navigation.as_mut() {
                                    last.synchronization = NavigationSynchronization::VisualPhaseUnknown;
                                }
                                active.native_action_outcome = Some(error.clone());
                            }
                            plan.notice = Some(error);
                        }
                    }
                }
            }
            NavigationOutcome::SlideChanged | NavigationOutcome::Held
                if semantic == NavigationOutcome::SlideChanged
                    || matches!(intent.action, crate::playback::PlaybackNavAction::GoTo(_) | crate::playback::PlaybackNavAction::GoToLastViewed(_)) =>
            {
                self.supersede_native_animation_actions(now);
                let native_ids: HashSet<String> = self
                    .active
                    .as_ref()
                    .map(|active| {
                        active
                            .participants
                            .values()
                            .filter(|participant| {
                                participant.agent_id != LOCAL_TARGET
                                    && matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
                            })
                            .map(|participant| participant.agent_id.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                let force = matches!(intent.action, crate::playback::PlaybackNavAction::GoTo(_) | crate::playback::PlaybackNavAction::GoToLastViewed(_));
                let initial_click = (outcome.observation.after.step == Some(0)).then_some(0);
                let mut native_plan = NavigationPlan::default();
                let mut fallback_ids = HashSet::new();
                for agent_id in native_ids {
                    let Some(active) = self.active.as_mut() else { break };
                    let target_click = active.participants.get(&agent_id)
                        .and_then(|participant| ooxml_recovery_click(active, participant));
                    let Some(target_click) = target_click else {
                        fallback_ids.insert(agent_id);
                        continue;
                    };
                    let needs_absolute = active.participants.get(&agent_id).is_some_and(|participant| {
                        !participant.position_matches(slide, Some(target_click))
                            || participant.pending.is_some()
                            || participant.inflight.is_some()
                            || participant.native_navigation.inflight.is_some()
                            || active.native_actions.iter().any(|tracking| {
                                tracking.authority_agent == participant.agent_id
                            })
                    });
                    if needs_absolute {
                        let actual = active.participants.get(&agent_id)
                            .and_then(|participant| participant.current_position.and_then(ShowPosition::index))
                            .unwrap_or(0);
                        if let Some(command) = queue_absolute_slide_recovery(
                            active,
                            &agent_id,
                            actual,
                            now,
                            next_operation,
                        ) {
                            native_plan.commands.push(command);
                        }
                    }
                }
                if !fallback_ids.is_empty() {
                    let fallback = self.change_target_inner(
                        slide,
                        initial_click,
                        None,
                        false,
                        force,
                        initial_click.is_some(),
                        now,
                        next_operation,
                        None,
                        Some(&fallback_ids),
                        TargetOrigin::LocalObservation,
                    )?;
                    native_plan.commands.extend(fallback.commands);
                }
                let count = native_plan.commands.len();
                plan.commands.extend(native_plan.commands);
                if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                    last.native_action_count = count;
                    last.synchronization = if count > 0 || !plan.commands.is_empty() {
                        NavigationSynchronization::ActionSent
                    } else {
                        NavigationSynchronization::NotRequired
                    };
                }
            }
            _ => {
                if let Some(last) = self.active.as_mut().and_then(|active| active.last_navigation.as_mut()) {
                    last.synchronization = if plan.commands.is_empty() {
                        NavigationSynchronization::NotRequired
                    } else {
                        NavigationSynchronization::ActionSent
                    };
                }
            }
        }
        if let Some(active) = self.active.as_mut() {
            if active.current_navigation.as_ref().is_some_and(|current| {
                current.operation_id == intent.operation_id
            }) {
                active.current_navigation = active.last_navigation.clone();
            }
        }
        Ok(plan)
    }

    /// 6.6.4: прямое последовательное действие Native PowerPoint. Цель по
    /// ClickIndex не вычисляется; каждый Agent получает собственную bounded FIFO
    /// и не более одного отправленного действия.
    pub fn native_action(
        &mut self,
        action: presentator_fleet::protocol::NativeAction,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        self.native_action_inner(action, None, now, next_operation)
    }

    fn native_action_inner(
        &mut self,
        action: presentator_fleet::protocol::NativeAction,
        guard: Option<SemanticNativeGuard>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if active.kind != Some(MaterialKind::PowerPoint) {
            return Err("прямое Native-действие доступно только PowerPoint".into());
        }
        if active.native_actions.len() >= MAX_NATIVE_ACTIONS {
            return Err(format!(
                "очередь прямых Native-действий заполнена ({MAX_NATIVE_ACTIONS}); дождитесь подтверждения"
            ));
        }
        let online_native: Vec<&Participant> = active
            .participants
            .values()
            .filter(|participant| {
                participant.agent_id != LOCAL_TARGET
                    && participant.online
                    && matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
                    && participant.slide_sync
            })
            .collect();
        if online_native.is_empty()
            || online_native
                .iter()
                .all(|participant| !participant.native_action)
        {
            if guard.is_some() {
                return Err("нет Native Agent с подтверждённым sequential animation route".into());
            }
            return match action {
                presentator_fleet::protocol::NativeAction::Next => self.next(now, next_operation),
                presentator_fleet::protocol::NativeAction::Previous => self.prev(now, next_operation),
                presentator_fleet::protocol::NativeAction::ActivateTrigger { .. } => {
                    return Err("нет Native Agent с trigger executor capability".into());
                }
            };
        }

        let material_sha = active.material.sha256.clone();
        let group_id = active.group_id;
        let authority_epoch = self.authority_epoch;
        let navigation_intent_id = active.semantic_native_intent.take();
        if let Some(intent) = navigation_intent_id {
            active.latest_semantic_native_intent = Some(intent);
            supersede_stale_corrections(active, intent, now);
        }
        active.intent_seq = active.intent_seq.saturating_add(1);
        let intent_seq = active.intent_seq;
        if let Some(intent) = navigation_intent_id {
            let participants = active.native_intent_participants.entry(intent).or_default();
            for participant in active.participants.values() {
                let required = participant.agent_id != LOCAL_TARGET
                    && matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
                    && participant.slide_sync;
                participants.insert(
                    participant.agent_id.clone(),
                    if required {
                        NativeIntentParticipantState::Pending(0)
                    } else {
                        NativeIntentParticipantState::NotRequired
                    },
                );
            }
        }
        let semantic_targets: BTreeMap<String, i32> = if navigation_intent_id.is_some()
            && active.local_ooxml
            && !matches!(action, presentator_fleet::protocol::NativeAction::ActivateTrigger { .. })
        {
            active
                .participants
                .values()
                .filter_map(|participant| {
                    ooxml_recovery_click(active, participant)
                        .map(|click| (participant.agent_id.clone(), click))
                })
                .collect()
        } else {
            BTreeMap::new()
        };
        let semantic_slide = current_ooxml_step(active).map(|(slide, _)| slide);
        let semantic_running = current_ooxml_animation_running(active);
        let phase_limited = semantic_running == Some(true)
            || active.last_navigation.as_ref().is_some_and(|navigation| {
                navigation.outcome == NavigationOutcome::AnimationCompleted
            });
        let semantic_before = navigation_intent_id.and_then(|intent| {
            active.navigation_history.iter().rev().find(|navigation| {
                navigation.operation_id == intent
            }).map(|navigation| navigation.before)
        });
        let semantic_after = navigation_intent_id.and_then(|intent| {
            active.navigation_history.iter().rev().find(|navigation| {
                navigation.operation_id == intent
            }).map(|navigation| navigation.after)
        });
        let mut recipients = Vec::new();
        let mut recovery_requests = Vec::new();
        let mut guarded_recovery = Vec::new();
        let mut absolute_targets = 0usize;
        let mut satisfied = 0usize;
        let mut skipped = 0usize;
        for participant in active.participants.values_mut() {
            if participant.agent_id == LOCAL_TARGET
                || !matches!(participant.display_mode, DisplayMode::Native | DisplayMode::Pse)
                || !participant.slide_sync
            {
                continue;
            }
            if !participant.online {
                skipped += 1;
                if let Some(intent) = navigation_intent_id {
                    active.native_intent_participants
                        .get_mut(&intent)
                        .expect("navigation participants initialized")
                        .insert(participant.agent_id.clone(), NativeIntentParticipantState::Skipped);
                }
                continue;
            }
            if !participant.native_action
                || (matches!(action, presentator_fleet::protocol::NativeAction::ActivateTrigger { .. })
                    && !participant.native_trigger
                    && participant.display_mode != DisplayMode::Pse)
            {
                skipped += 1;
                continue;
            }
            if participant.phase != PresentationPhase::Shown
                || participant.locally_closed
                || participant.actual_show_id != Some(participant.show_id)
                || participant
                    .actual_material
                    .as_ref()
                    .is_none_or(|file| !file.sha256.eq_ignore_ascii_case(&material_sha))
            {
                skipped += 1;
                continue;
            }
            if participant.display_mode == DisplayMode::Pse {
                if let Some(after) = semantic_after {
                    let pending_work = participant.pending.is_some()
                        || participant.inflight.is_some()
                        || participant.native_navigation.inflight.is_some()
                        || active.native_actions.iter().any(|tracking| {
                            tracking.authority_agent == participant.agent_id
                        });
                    let position_matches = after.slide.is_some_and(|slide| {
                        participant.current_position == Some(ShowPosition::Indexed(slide))
                    }) && after.step == participant.current_semantic_step;
                    let running_matches = after.animation_running.is_none_or(|running| {
                        participant.current_semantic_animation_running == Some(running)
                    });
                    if position_matches
                        && running_matches
                        && !pending_work
                        && !matches!(action, presentator_fleet::protocol::NativeAction::ActivateTrigger { .. })
                    {
                        satisfied += 1;
                        participant.native_navigation.requires_reconciliation = false;
                        participant.native_navigation.visual_phase_unknown = false;
                        participant.native_navigation.last_outcome =
                            Some("pse_semantic_target_already_observed".into());
                        if let Some(intent) = navigation_intent_id {
                            active.native_intent_participants
                                .get_mut(&intent)
                                .expect("navigation participants initialized")
                                .insert(
                                    participant.agent_id.clone(),
                                    NativeIntentParticipantState::Terminal(
                                        NativeActionResult::AnimationStepObserved,
                                    ),
                                );
                        }
                        continue;
                    }
                    let before_mismatch = semantic_before.is_some_and(|before| {
                        before.step != participant.current_semantic_step
                            || before.slide != participant.current_position.and_then(ShowPosition::index)
                    });
                    if !pending_work
                        && before_mismatch
                        && after.slide.is_some()
                        && after.step.is_some()
                    {
                        recovery_requests.push((
                            participant.agent_id.clone(),
                            participant.current_position.and_then(ShowPosition::index).unwrap_or(0),
                        ));
                        continue;
                    }
                }
            }
            if let (Some(target_slide), Some(target_click)) = (
                semantic_slide,
                semantic_targets.get(&participant.agent_id).copied(),
            ) {
                let pending_work = participant.pending.is_some()
                    || participant.inflight.is_some()
                    || participant.native_navigation.inflight.is_some()
                    || active.native_actions.iter().any(|tracking| {
                        tracking.authority_agent == participant.agent_id
                    });
                if let Some(intent) = navigation_intent_id {
                    active.native_intent_participants
                        .get_mut(&intent)
                        .expect("navigation participants initialized")
                        .insert(
                            participant.agent_id.clone(),
                            if participant.position_matches(target_slide, Some(target_click))
                                && !pending_work
                            {
                                NativeIntentParticipantState::Terminal(
                                    if phase_limited {
                                        NativeActionResult::VisualPhaseUnknown
                                    } else {
                                        NativeActionResult::AnimationStepObserved
                                    },
                                )
                            } else {
                                NativeIntentParticipantState::NotRequired
                            },
                        );
                }
                if participant.position_matches(target_slide, Some(target_click)) && !pending_work {
                    satisfied += 1;
                    participant.native_navigation.requires_reconciliation = phase_limited;
                    participant.native_navigation.visual_phase_unknown = phase_limited;
                    participant.native_navigation.last_outcome = Some(
                        if phase_limited {
                            "semantic_target_click_confirmed_phase_limited"
                        } else {
                            "semantic_target_already_observed"
                        }
                        .into(),
                    );
                } else {
                    absolute_targets += 1;
                    recovery_requests.push((
                        participant.agent_id.clone(),
                        participant.current_position.and_then(ShowPosition::index).unwrap_or(0),
                    ));
                }
                // Доказанный mapping обслуживается абсолютным состоянием;
                // дополнительный relative Next/Previous не отправляется.
                continue;
            }
            let guard_allows = match guard {
                None => true,
                Some(SemanticNativeGuard::AnimationCompletion { slide }) => {
                    participant.current_position.and_then(ShowPosition::index) == Some(slide)
                }
                Some(SemanticNativeGuard::PreviousStep { slide }) => {
                    participant.current_position.and_then(ShowPosition::index) == Some(slide)
                        && confirmed_animation_step(participant).is_some_and(|click| click > 0)
                }
            };
            if !guard_allows {
                skipped += 1;
                participant.native_navigation.visual_phase_unknown = true;
                participant.native_navigation.requires_reconciliation = true;
                participant.native_navigation.last_outcome = Some(match guard {
                    Some(SemanticNativeGuard::AnimationCompletion { .. }) => {
                        "completion_baseline_slide_mismatch".into()
                    }
                    Some(SemanticNativeGuard::PreviousStep { .. }) => {
                        "previous_step_native_boundary".into()
                    }
                    None => unreachable!("guard checked"),
                });
                if let Some(intent) = navigation_intent_id {
                    active.native_intent_participants
                        .get_mut(&intent)
                        .expect("navigation participants initialized")
                        .insert(participant.agent_id.clone(), NativeIntentParticipantState::Skipped);
                }
                let expected_slide = match guard {
                    Some(SemanticNativeGuard::AnimationCompletion { slide }
                    | SemanticNativeGuard::PreviousStep { slide }) => Some(slide),
                    None => None,
                };
                let actual_slide = participant.current_position.and_then(ShowPosition::index);
                if actual_slide != expected_slide {
                    recovery_requests.push((
                        participant.agent_id.clone(),
                        actual_slide.unwrap_or(0),
                    ));
                }
                continue;
            }
            let agent_queue = active
                .native_actions
                .iter()
                .filter(|tracking| tracking.authority_agent == participant.agent_id)
                .count();
            if agent_queue >= MAX_NATIVE_ACTIONS_PER_AGENT
                || active.native_actions.len() >= MAX_NATIVE_ACTIONS
            {
                skipped += 1;
                participant.native_navigation.requires_reconciliation = true;
                participant.native_navigation.last_outcome = Some(format!(
                    "Busy: per-Agent navigation queue заполнена ({MAX_NATIVE_ACTIONS_PER_AGENT})"
                ));
                continue;
            }
            if navigation_intent_id.is_some() {
                participant.native_navigation.correction_attempts = 0;
            }
            let operation_id = next_operation();
            if let Some(intent) = navigation_intent_id {
                active.native_intent_participants
                    .get_mut(&intent)
                    .expect("navigation participants initialized")
                    .insert(
                        participant.agent_id.clone(),
                        NativeIntentParticipantState::Pending(operation_id),
                    );
            }
            participant.error = None;
            active.native_actions.push_back(NativeActionTracking {
                action: action.clone(),
                operation_id,
                navigation_intent_id,
                authority_agent: participant.agent_id.clone(),
                session_id: participant.session_id,
                show_id: participant.show_id,
                group_id,
                material_sha256: material_sha.clone(),
                authority_epoch,
                send_state: NativeActionSendState::Queued,
                baseline_slide: participant.current_position.and_then(ShowPosition::index),
                baseline_click: participant.current_click,
                observed_slide: None,
                observed_click: None,
                since: now,
                sent_at: None,
                deadline: now + LOCAL_NAVIGATION_CONFIRM_TIMEOUT,
                intent_seq,
                correction: false,
                superseded: false,
            });
            recipients.push(participant.agent_id.clone());
        }
        for (agent_id, actual_slide) in recovery_requests {
            if let Some(command) = queue_absolute_slide_recovery(
                active,
                &agent_id,
                actual_slide,
                now,
                next_operation,
            ) {
                guarded_recovery.push(command);
            }
        }
        if let Some(intent) = navigation_intent_id {
            let participants = active.native_intent_participants.get_mut(&intent).expect("navigation participants initialized");
            for (agent, state) in participants.iter_mut() {
                if matches!(*state, NativeIntentParticipantState::Pending(_)) && !recipients.contains(agent) {
                    *state = NativeIntentParticipantState::Skipped;
                }
                if matches!(*state, NativeIntentParticipantState::Skipped) {
                    if let Some(participant) = active.participants.get_mut(agent) {
                        participant.native_navigation.requires_reconciliation = true;
                        if guard.is_none() {
                            participant.native_navigation.last_outcome = Some("skipped".into());
                        }
                    }
                }
            }
            refresh_navigation_synchronization(active, intent);
            if absolute_targets > 0 {
                if let Some(last) = active.last_navigation.as_mut().filter(|last| {
                    last.operation_id == intent
                }) {
                    last.synchronization = NavigationSynchronization::ActionSent;
                }
                if let Some(current) = active.current_navigation.as_mut().filter(|current| {
                    current.operation_id == intent
                }) {
                    current.synchronization = NavigationSynchronization::ActionSent;
                }
            }
        }
        if recipients.is_empty()
            && guarded_recovery.is_empty()
            && absolute_targets == 0
            && satisfied == 0
        {
            return Err(if matches!(action, presentator_fleet::protocol::NativeAction::ActivateTrigger { .. }) {
                "нет готовых Native Agent с trigger executor capability".into()
            } else {
                "нет готовых Native Agent для прямого действия".into()
            });
        }
        active.native_action_outcome = None;
        let mut plan = self.pump_native_actions(None, now);
        plan.commands.extend(guarded_recovery);
        if skipped > 0 {
            plan.notice = Some(format!(
                "Прямое Native-действие пропущено для {skipped} участников без готовности, capability или свободной per-Agent queue"
            ));
        }
        Ok(plan)
    }

    fn supersede_native_animation_actions(&mut self, now: Instant) {
        let Some(active) = self.active.as_mut() else { return };
        active.latest_semantic_native_intent = None;
        cancel_queued_native_actions(active, None, now);
        for tracking in &mut active.native_actions {
            if tracking.navigation_intent_id.is_some() {
                tracking.superseded = true;
            }
        }
        for participant in active.participants.values_mut() {
            participant.native_navigation.correction_attempts = 0;
        }
    }

    pub fn native_action_dispatch_result(
        &mut self,
        agent_id: &str,
        operation_id: u64,
        result: Result<(), String>,
        now: Instant,
    ) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(index) = active.native_actions.iter().position(|tracking| {
            tracking.authority_agent == agent_id
                && tracking.operation_id == operation_id
                && matches!(tracking.send_state, NativeActionSendState::Planned | NativeActionSendState::Sent)
        }) else {
            return;
        };
        match result {
            Ok(()) => {
                if active.native_actions[index].send_state != NativeActionSendState::Planned {
                    return;
                }
                let tracking = &mut active.native_actions[index];
                tracking.send_state = NativeActionSendState::Sent;
                tracking.sent_at = Some(now);
                tracking.deadline = now + NATIVE_ACTION_CONFIRM_TIMEOUT;
                jlog!(
                    "[ShowCoordinator] NATIVE_ACTION_SENT agent={agent_id} operation={operation_id} intent={:?}",
                    tracking.navigation_intent_id
                );
            }
            Err(error) => {
                if let Some(participant) = active.participants.get_mut(agent_id) {
                    participant.native_navigation.requires_reconciliation = true;
                    participant.native_navigation.last_outcome = Some(error.clone());
                }
                finish_native_action(active, index, NativeActionResult::Failed, now);
                cancel_queued_native_actions(active, Some(agent_id), now);
                active.native_action_outcome = Some(format!(
                    "NativeAction operation={operation_id} agent={agent_id} не отправлено: {error}"
                ));
            }
        }
    }

    pub fn pump_native_actions(
        &mut self,
        agent_id: Option<&str>,
        now: Instant,
    ) -> NavigationPlan {
        let mut plan = NavigationPlan::default();
        let Some(active) = self.active.as_mut() else { return plan };
        if active.closing {
            return plan;
        }
        let agents: Vec<String> = active
            .participants
            .keys()
            .filter(|id| agent_id.is_none_or(|agent| agent == id.as_str()))
            .cloned()
            .collect();
        for agent in agents {
            pump_native_action(active, &agent, now, &mut plan);
            if active
                .participants
                .get(&agent)
                .is_some_and(|participant| participant.native_navigation.inflight.is_none())
            {
                if let Some(participant) = active.participants.get_mut(&agent) {
                    send_pending(participant, &mut plan);
                }
            }
        }
        plan
    }

    /// Явное локальное действие в операторском PowerPoint, достоверно
    /// наблюдённое по фактическому SlideIndex/ClickIndex. Как и обычный шаг
    /// оператора, оно распространяется последовательным Native-путём
    /// (`Next`/`Previous`), чтобы Agent визуально воспроизвёл те же эффекты.
    /// Абсолютный `GotoClick` здесь не используется: он оставлен для
    /// синхронизации, recovery и восстановления после рассинхронизации.
    /// Полномочия председателя имеют приоритет.
    pub fn local_operator_click(
        &mut self,
        number: u32,
        click: i32,
        click_count: Option<i32>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if active.kind != Some(MaterialKind::PowerPoint) {
            return Err("пошаговое локальное действие доступно только PowerPoint".into());
        }
        if number == 0
            || active
                .total_slides
                .is_some_and(|total| number > total)
            || click < 0
            || click_count.is_some_and(|count| count >= 0 && click > count)
        {
            return Err("позиция локального действия вне допустимого диапазона".into());
        }
        // Наблюдённая локальная позиция важнее сохранённого restore_click:
        // иначе следующий расчёт цели снова вернёт старый шаг.
        if let Some(active) = self.active.as_mut() {
            active.restore_click = None;
            active.operator_observed = Some(PlaybackPosition {
                slide: Some(number),
                click: Some(click),
                click_count,
            });
            active.operator_observed_at = Some(now);
        }
        self.change_target_click(
            number,
            click,
            click_count,
            false,
            true,
            false,
            now,
            next_operation,
            None,
            TargetOrigin::LocalObservation,
        )
    }

    /// Ручная синхронизация может повторить восстановление или согласование
    /// режима после явной ошибки. Автоматически этот метод не вызывается.
    fn reconcile_manual_modes(&mut self, now: Instant) {
        let Some(active) = self.active.as_mut() else { return };
        for participant in active.participants.values_mut() {
            if !participant.online || participant.locally_closed {
                continue;
            }
            if let Some(recovery) = participant.recovery.as_mut() {
                if recovery.phase == RecoveryPhase::WaitingMaterial {
                    recovery.retry_at = None;
                    recovery.error = None;
                    participant.error = None;
                }
                if recovery.phase == RecoveryPhase::Failed
                    || (recovery.phase == RecoveryPhase::Opening && recovery.error.is_some())
                {
                    // Явная ручная попытка: повторный Open безопасен, Agent
                    // подтвердит уже существующий runtime как Existing.
                    recovery.phase = RecoveryPhase::WaitingMaterial;
                    recovery.open_attempts = 0;
                    recovery.operation_id = None;
                    recovery.retry_at = None;
                    recovery.operation_deadline = None;
                    recovery.terminal_conflict = false;
                    recovery.error = None;
                            participant.pending = None;
                    participant.inflight = None;
                    participant.error = None;
                }
                continue;
            }
            if let Some(transition) = participant.display_transition.as_mut() {
                if transition.phase == DisplayTransitionPhase::Failed {
                    if participant.actual_display_mode == Some(participant.display_mode) {
                        participant.display_transition = None;
                    } else {
                        *transition = DisplayTransition::preparing(
                            participant.display_mode,
                            participant.show_id,
                            now
                        );
                    }
                }
                continue;
            }
            if participant.phase == PresentationPhase::Shown
                && participant
                    .actual_display_mode
                    .is_some_and(|actual| actual != participant.display_mode)
            {
                participant.display_transition = Some(DisplayTransition::preparing(
                    participant.display_mode,
                    participant.show_id,
                    now
                ));
            }
        }
    }

    fn synchronize_ooxml(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        let (slide, step) = current_ooxml_step(active)
            .ok_or("OOXML Player ещё не подтвердил текущий semantic step")?;
        if active.target_slide.index() != Some(slide) {
            return Err("OOXML target и accepted snapshot различаются; дождитесь текущей навигации".into());
        }
        let animation_running = current_ooxml_animation_running(active);
        if self.restore_operations.values().any(|operation| {
            operation.group_id == active.group_id
                && operation.material_sha256 == active.material.sha256
                && operation.intent_seq == active.intent_seq
                && operation.ooxml_sync
                && operation.result.outcome == RestoreOutcome::InProgress
        }) {
            return Ok(NavigationPlan {
                notice: Some("Синхронизация PPTX уже выполняется; повторная recovery не создана".into()),
                ..NavigationPlan::default()
            });
        }
        for operation in self.restore_operations.values_mut().filter(|operation| {
            operation.ooxml_sync && operation.result.outcome == RestoreOutcome::InProgress
        }) {
            operation.result = RestoreResult {
                outcome: RestoreOutcome::Unconfirmed,
                detail: "Прежняя ручная синхронизация устарела после нового intent".into(),
            };
        }
        active.intent_seq = active.intent_seq.saturating_add(1);
        let intent_seq = active.intent_seq;
        let group_id = active.group_id;
        let material_sha256 = active.material.sha256.clone();
        let material_size = active.material.size;
        active.target_origin = TargetOrigin::Synchronization;
        active.target_changed_at = Some(now);
        let ids: Vec<String> = active.participants.keys().cloned().collect();
        let mut started = Vec::new();
        for agent_id in ids {
            if agent_id == LOCAL_TARGET {
                continue;
            }
            let duplicate = self.restore_operations.get(&agent_id).is_some_and(|operation| {
                operation.group_id == group_id
                    && operation.material_sha256 == material_sha256
                    && operation.intent_seq == intent_seq
                    && operation.ooxml_sync
                    && operation.result.outcome == RestoreOutcome::InProgress
            });
            if duplicate {
                continue;
            }
            let mut operation = RestoreOperation::new(group_id, material_sha256.clone(), now);
            operation.intent_seq = intent_seq;
            operation.ooxml_sync = true;
            operation.animation_running = animation_running;
            operation.result.detail = "Проверка accepted OOXML position и фактических Agent states".into();
            self.restore_operations.insert(agent_id.clone(), operation);
            started.push(agent_id);
        }
        let mut plan = NavigationPlan::default();
        let mut queued = 0usize;
        for agent_id in started {
            let Some(active) = self.active.as_mut() else { break };
            let target_click = active.participants.get(&agent_id)
                .and_then(|participant| ooxml_recovery_click(active, participant));
            if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                operation.target_click = target_click;
            }
            let offline = active.participants.get(&agent_id).is_none_or(|participant| !participant.online);
            if offline {
                if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                    operation.result = RestoreResult {
                        outcome: RestoreOutcome::Unavailable,
                        detail: "Устройство недоступно; команда не поставлена в очередь".into(),
                    };
                }
                continue;
            }
            let participant = active.participants.get_mut(&agent_id).expect("participant checked");
            let runtime_pending = participant.recovery.is_some()
                || participant.display_transition.is_some()
                || participant.locally_closed
                || participant.phase != PresentationPhase::Shown
                || participant.actual_show_id != Some(participant.show_id)
                || participant.actual_material.as_ref().is_none_or(|file| {
                    !file.sha256.eq_ignore_ascii_case(&material_sha256)
                        || file.size != material_size
                });
            if runtime_pending {
                if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                    operation.action_required = true;
                    operation.result.detail = "Ожидание существующего runtime recovery; второй Open не создан".into();
                }
                continue;
            }
            let native_backlog = participant.native_navigation.inflight.is_some()
                || active.native_actions.iter().any(|tracking| tracking.authority_agent == agent_id);
            let slide_ok = participant.current_position == Some(ShowPosition::Indexed(slide));
            let click_ok = target_click.is_none_or(|click| participant.current_click == Some(click));
            let confirmed = slide_ok
                && click_ok
                && !native_backlog
                && participant.pending.is_none()
                && participant.inflight.is_none()
                && !participant.native_navigation.requires_reconciliation
                && !participant.native_navigation.visual_phase_unknown;
            let already_confirmed = confirmed && target_click.is_some();
            if already_confirmed {
                let limited = animation_running == Some(true)
                    && participant.display_mode == DisplayMode::Native;
                if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                    operation.result = RestoreResult {
                        outcome: if limited { RestoreOutcome::Unconfirmed } else { RestoreOutcome::AlreadyHealthy },
                        detail: if limited {
                            "LIMITED: ClickIndex подтверждён; промежуточный кадр автоматической анимации не подтверждён".into()
                        } else {
                            "Подтверждённые слайд и animation phase уже совпадают; команда не отправлена".into()
                        },
                    };
                }
                continue;
            }
            if slide_ok && target_click.is_none() && participant.display_mode == DisplayMode::Native {
                if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                    operation.result = RestoreResult {
                        outcome: RestoreOutcome::Unconfirmed,
                        detail: "UNKNOWN: нет подтверждённого OOXML→Native ClickIndex mapping; относительный Next не отправлен".into(),
                    };
                }
                participant.native_navigation.requires_reconciliation = true;
                participant.native_navigation.visual_phase_unknown = true;
                continue;
            }
            let actual_slide = participant.current_position.and_then(ShowPosition::index).unwrap_or(0);
            let command = queue_absolute_slide_recovery(
                active,
                &agent_id,
                actual_slide,
                now,
                next_operation,
            )
            .is_some_and(|command| {
                plan.commands.push(command);
                true
            }) || active.participants.get(&agent_id).is_some_and(|participant| {
                participant.pending.as_ref().is_some_and(|pending| {
                    pending.target_slide == slide && pending.target_click == target_click
                })
            });
            if command {
                queued += 1;
            }
            if let Some(participant) = active.participants.get_mut(&agent_id) {
                participant.native_navigation.last_outcome = Some("manual_absolute_sync_queued".into());
            }
            if let Some(operation) = self.restore_operations.get_mut(&agent_id) {
                operation.action_required = true;
                operation.result.detail = if target_click.is_some() {
                    "Absolute slide+ClickIndex recovery поставлен после текущей Native operation".into()
                } else {
                    "LIMITED: восстанавливается слайд; animation mapping неизвестен".into()
                };
            }
            let operation_id = active.participants.get(&agent_id)
                .and_then(|participant| participant.pending.as_ref())
                .map_or(0, |pending| pending.operation_id);
            jlog!(
                "[ShowCoordinator] OOXML_MANUAL_SYNC agent={} operation={} intent_seq={} slide={} semantic_step={} click={:?} running={:?}",
                agent_id,
                operation_id,
                intent_seq,
                slide,
                step,
                target_click,
                animation_running
            );
        }
        plan.notice = Some(if queued == 0 {
            "Синхронизация PPTX: дополнительные команды не потребовались; смотрите результат по устройствам".into()
        } else {
            format!("Синхронизация PPTX: подготовлено absolute recovery для {queued} участников")
        });
        self.restore_tick(now);
        Ok(plan)
    }

    /// 7.6.4.4.1: ручная синхронизация проверяет всех участников, но
    /// отправляет команды только тем, у кого подтверждена рассинхронизация.
    /// Целевая позиция группы и сохранённый шаг не сбрасываются. Исправный
    /// runtime не переоткрывается; отсутствующий runtime — задача Restore 8.8.
    pub fn synchronize(&mut self, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        {
            let active = self.active.as_ref().ok_or("нет активной группы показа")?;
            if active.closing {
                return Err("группа показа закрывается".into());
            }
        }
        if self.active.as_ref().is_some_and(|active| {
            active.local_ooxml && active.kind == Some(MaterialKind::PowerPoint)
        }) {
            return self.synchronize_ooxml(now, next_operation);
        }
        // Явная синхронизация — разрешённая ручная повторная попытка после
        // ошибки recovery/переключения. Самопроизвольного цикла здесь нет.
        self.reconcile_manual_modes(now);
        let restore = self.pending_restore_click();
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.kind == Some(MaterialKind::Image) {
            // Изображение не имеет шаговой позиции; отсутствующий runtime
            // восстанавливает Restore, а не Sync.
            return Ok(NavigationPlan::default());
        }
        if !active.kind.is_some_and(MaterialKind::supports_navigation) {
            return Err("материал не поддерживает синхронизацию позиции".into());
        }
        let mut plan = NavigationPlan::default();
        active.target_origin = TargetOrigin::Synchronization;
        active.target_changed_at = Some(now);
        if let Some((slide, click, count, _)) = restore {
            active.target_slide = ShowPosition::Indexed(slide);
            active.target_click = Some(click);
            active.target_click_count = count;
            active.restore_click = None;
            plan.notice = Some(format!(
                "Применён сохранённый шаг анимации {click} после восстановления"
            ));
        }
        let target = active.target_slide;
        let number = target.index().ok_or("целевая позиция неизвестна")?;
        let target_click = active.target_click;
        let material = active.material.clone();
        active.intent_seq = active.intent_seq.saturating_add(1);
        let mut corrected = false;
        for participant in active.participants.values_mut() {
            let Some(click) = participant.sync_correction(target, &material, target_click) else {
                continue;
            };
            let operation_id = next_operation();
            let timeout = SLIDE_CONFIRM_TIMEOUT;
            participant.pending = Some(PendingSlide {
                operation_id,
                target_slide: number,
                target_click: click,
                absolute_click: click.is_some() && participant.absolute_click,
                sent: false,
                accepted: false,
                deadline: now + timeout,
                error: None,
                force: true
            });
            mark_inflight(participant);
            plan.commands.push(SlideCommand {
                agent_id: participant.agent_id.clone(),
                session_id: participant.session_id,
                show_id: participant.show_id,
                operation_id,
                position: ShowPosition::Indexed(number),
                click_index: click,
                absolute_click: click.is_some() && participant.absolute_click
            });
            corrected = true;
        }
        if !corrected && plan.notice.is_none() {
            plan.notice = Some("Все доступные участники уже на целевой позиции".into());
        }
        Ok(plan)
    }

    /// Сколько участников требуют именно доступной коррекции позиции.
    /// Offline, чужой материал и незавершённые переходы сюда не входят.
    pub fn sync_correction_count(&self) -> usize {
        let Some(active) = self.active.as_ref() else { return 0 };
        if active.closing {
            return 0;
        }
        let target = active.target_slide;
        let target_click = active.restore_click.or(active.target_click);
        active
            .participants
            .values()
            .filter(|participant| {
                participant
                    .sync_correction(target, &active.material, target_click)
                    .is_some()
            })
            .count()
    }

    fn change_target(
        &mut self,
        number: u32,
        only_out_of_sync: bool,
        force: bool,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
        exclude_agent: Option<&str>,
        origin: TargetOrigin,
    ) -> Result<NavigationPlan, String> {
        self.change_target_inner(
            number,
            None,
            None,
            only_out_of_sync,
            force,
            false,
            now,
            next_operation,
            exclude_agent,
            None,
            origin,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn change_target_click(
        &mut self,
        number: u32,
        click: i32,
        click_count: Option<i32>,
        only_out_of_sync: bool,
        force: bool,
        absolute: bool,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
        exclude_agent: Option<&str>,
        origin: TargetOrigin,
    ) -> Result<NavigationPlan, String> {
        self.change_target_inner(
            number,
            Some(click),
            click_count,
            only_out_of_sync,
            force,
            absolute,
            now,
            next_operation,
            exclude_agent,
            None,
            origin,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn change_target_inner(
        &mut self,
        number: u32,
        click: Option<i32>,
        click_count: Option<i32>,
        only_out_of_sync: bool,
        force: bool,
        absolute: bool,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
        exclude_agent: Option<&str>,
        include_agents: Option<&HashSet<String>>,
        origin: TargetOrigin,
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if active.kind == Some(MaterialKind::Video) {
            return Err("видео не поддерживает навигацию по слайдам".into());
        }
        if active.target_slide.index() != Some(number) {
            active.restore_click = None;
        }
        active.target_slide = ShowPosition::Indexed(number);
        active.target_click = click;
        active.target_click_count = click_count;
        active.target_origin = origin;
        active.target_changed_at = Some(now);
        active.intent_seq = active.intent_seq.saturating_add(1);
        let intent_seq = active.intent_seq;
        let material_sha = active.material.sha256.clone();
        let mut plan = NavigationPlan::default();
        for participant in active.participants.values_mut() {
            if include_agents.is_some_and(|ids| !ids.contains(&participant.agent_id)) {
                continue;
            }
            if exclude_agent == Some(participant.agent_id.as_str()) {
                // Председатель уже показал эту позицию сам; обратный GoTo ему
                // не отправляется даже при совпадении номера.
                continue;
            }
            if force
                && participant.online
                && participant.agent_id != LOCAL_TARGET
                && participant.locally_closed
                && participant.display_transition.is_none()
            {
                begin_return(participant, intent_seq);
            }
            // Shown старого материала не делает ожидание/Open нового материала
            // навигацией. Сверяем фактический show_id и SHA-256, иначе GoTo уйдёт
            // чужому показу и отменит ещё не выполненное восстановление.
            let awaiting_actual = participant.recovery.is_some()
                && participant.agent_id != LOCAL_TARGET
                && !(participant.actual_show_id == Some(participant.show_id)
                    && participant
                        .actual_material
                        .as_ref()
                        .is_some_and(|file| file.sha256.eq_ignore_ascii_case(&material_sha)));
            if let Some(recovery) = participant.recovery.as_mut() {
                recovery.intent_seq = intent_seq;
                if !awaiting_actual && participant.phase == PresentationPhase::Shown {
                    recovery.phase = RecoveryPhase::Navigating;
                    recovery.error = None;
                    recovery.retry_at = None;
                }
            }
            if awaiting_actual {
                // Последняя цель уже сохранена в active.target_slide. Она будет
                // применена после подтверждённого Shown актуального материала.
                participant.pending = None;
                participant.inflight = None;
                continue;
            }
            if !participant.online || !participant.slide_sync {
                continue;
            }
            // Переключение режима само восстановит последнюю цель после Shown
            // нового runtime. GoTo в старый runtime во время перехода не шлём.
            if participant.display_transition.is_some() {
                continue;
            }
            let participant_click =
                click.filter(|_| participant.animation_sync && participant.display_mode == DisplayMode::Native);
            if !force && only_out_of_sync && !participant.needs_sync(number, participant_click) {
                continue;
            }
            // Совпадение последней известной позиции не завершает операцию, если
            // ранее отправленный переход в другую позицию ещё может её изменить.
            // Для ручной синхронизации совпадение номера не считается
            // доказательством нормального отображения.
            if !force
                && participant.pending.is_none()
                && participant.position_matches(number, participant_click)
                && !participant.conflicting_inflight(number, participant_click)
            {
                continue;
            }
            if !force
                && participant.pending.as_ref().is_some_and(|pending| {
                    pending.target_slide == number
                        && pending.target_click == participant_click
                        && pending.error.is_none()
                        && !participant.conflicting_inflight(number, participant_click)
                })
            {
                continue;
            }
            let operation_id = next_operation();
            let timeout = SLIDE_CONFIRM_TIMEOUT;
            participant.pending = Some(PendingSlide {
                operation_id,
                target_slide: number,
                target_click: participant_click,
                absolute_click: absolute && participant_click.is_some() && participant.absolute_click,
                sent: false,
                accepted: false,
                deadline: now + timeout,
                error: None,
                force
            });
            if participant.phase == PresentationPhase::Shown {
                send_pending(participant, &mut plan);
            }
        }
        Ok(plan)
    }

    /// Самостоятельная навигация председателя. Событие принимается только по
    /// точной идентичности права и runtime; цель меняется через существующий
    /// `change_target`, но самому председателю GoTo не отправляется.
    /// Команда председателя для активного видео. Controller проверяет
    /// авторизованную сессию, show/SHA/epoch/sequence и применяет ту же
    /// абсолютную групповую операцию, что и оператор. Звук, материал, состав
    /// группы и Close этим путём недоступны.
    pub fn on_chairman_video_command(
        &mut self,
        agent_id: &str,
        session_id: u64,
        command: &presentator_fleet::protocol::ChairmanVideoCommand,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        if let Some(reason) = self.validate_chairman() {
            return Err(reason);
        }
        let active = self.active.as_ref().ok_or("мероприятие завершено")?;
        if active.kind != Some(MaterialKind::Video) || active.closing {
            return Err("активное видео недоступно для председателя".into());
        }
        let Some(chairman) = self.chairman.as_ref() else {
            return Err("председатель не назначен".into());
        };
        if chairman.kind != MaterialKind::Video
            || chairman.agent_id != agent_id
            || chairman.session_id != session_id
            || chairman.show_id != command.show_id
            || chairman.authority_epoch != command.authority_epoch
            || !chairman
                .material_sha256
                .eq_ignore_ascii_case(&command.presentation_sha256)
        {
            return Err("команда председателя не соответствует текущему видео".into());
        }
        if command.sequence <= chairman.last_video_sequence {
            return Ok(NavigationPlan::default());
        }
        let control = match command.control {
            presentator_fleet::protocol::ChairmanVideoControl::Start => {
                presentator_fleet::protocol::VideoControl::Start
            }
            presentator_fleet::protocol::ChairmanVideoControl::Pause => {
                presentator_fleet::protocol::VideoControl::Pause
            }
            presentator_fleet::protocol::ChairmanVideoControl::Resume => {
                presentator_fleet::protocol::VideoControl::Resume
            }
            presentator_fleet::protocol::ChairmanVideoControl::Stop => {
                presentator_fleet::protocol::VideoControl::Stop
            }
            presentator_fleet::protocol::ChairmanVideoControl::Restart => {
                presentator_fleet::protocol::VideoControl::Restart
            }
        };
        let plan = self.video_control_all(control, next_operation)?;
        if let Some(chairman) = self.chairman.as_mut() {
            chairman.last_video_sequence = command.sequence;
        }
        Ok(plan)
    }

    /// 6.7.4: явная команда председателя встроенному медиа. Проверяется
    /// актуальный show/SHA/slide/Shape.Id/epoch; самому председателю команда
    /// обратно не отправляется.
    pub fn on_chairman_media_command(
        &mut self,
        agent_id: &str,
        session_id: u64,
        command: &presentator_fleet::protocol::ChairmanMediaCommand,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        if let Some(reason) = self.validate_chairman() {
            return Err(reason);
        }
        let (target_slide, actual_slide, media_known) = {
            let active = self.active.as_ref().ok_or("мероприятие завершено")?;
            if active.kind != Some(MaterialKind::PowerPoint) || active.closing {
                return Err("активный PowerPoint недоступен для медиа".into());
            }
            let Some(chairman) = self.chairman.as_ref() else {
                return Err("председатель не назначен".into());
            };
            if chairman.kind != MaterialKind::PowerPoint
                || chairman.agent_id != agent_id
                || chairman.session_id != session_id
                || chairman.show_id != command.show_id
                || chairman.authority_epoch != command.authority_epoch
                || !chairman
                    .material_sha256
                    .eq_ignore_ascii_case(&command.presentation_sha256)
            {
                return Err("команда медиа не соответствует текущей власти".into());
            }
            let participant = active
                .participants
                .get(agent_id)
                .ok_or("председатель не участвует в показе")?;
            let media_known = participant.current_media.as_ref().is_some_and(|media| {
                media.iter().any(|item| item.shape_id == command.shape_id)
            });
            (
                active.target_slide.index(),
                participant.current_position.and_then(ShowPosition::index),
                media_known
            )
        };
        if target_slide != Some(command.slide) || actual_slide != Some(command.slide) {
            return Err("медиа относится не к текущему слайду председателя".into());
        }
        if !media_known {
            return Err("медиаобъект не подтверждён на текущем слайде".into());
        }
        if self
            .chairman
            .as_ref()
            .is_some_and(|chairman| command.sequence <= chairman.last_media_sequence)
        {
            return Ok(NavigationPlan::default());
        }
        let plan = self.media_control_inner(
            command.slide,
            command.shape_id,
            command.control,
            None,
            None,
            Instant::now(),
            next_operation
        )?;
        if let Some(chairman) = self.chairman.as_mut() {
            chairman.last_media_sequence = command.sequence;
        }
        jlog!(
            "[ShowCoordinator] CHAIRMAN_MEDIA agent={agent_id} slide={} shape={} control={:?} seq={}",
            command.slide,
            command.shape_id,
            command.control,
            command.sequence
        );
        Ok(plan)
    }

    pub fn on_chairman_navigation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        event: &ChairmanNavigationEvent,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        if let Some(reason) = self.validate_chairman() {
            return Err(reason);
        }
        let Some(active) = self.active.as_ref() else {
            return Err("мероприятие завершено".into());
        };
        let Some(chairman) = self.chairman.as_ref() else {
            return Err("управление принадлежит оператору".into());
        };
        if chairman.agent_id != agent_id
            || chairman.session_id != session_id
            || chairman.show_id != event.show_id
            || chairman.authority_epoch != event.authority_epoch
            || !chairman.material_sha256.eq_ignore_ascii_case(&event.presentation_sha256)
            || !event.presentation_sha256.eq_ignore_ascii_case(&active.material.sha256)
        {
            return Err("событие председателя не соответствует текущей власти".into());
        }
        if event.slide == 0 || active.total_slides.is_some_and(|total| event.slide > total) {
            return Err("позиция председателя вне диапазона".into());
        }
        if event.click_index.is_some_and(|click| click < 0)
            || event.click_count.is_some_and(|count| count < 0)
            || event
                .click_index
                .zip(event.click_count)
                .is_some_and(|(click, count)| click > count)
        {
            return Err("шаг анимации председателя вне диапазона".into());
        }
        let outcome = |disposition, ooxml_action| NavigationPlan {
            chairman_navigation: Some(ChairmanNavigationOutcome::new(
                agent_id,
                session_id,
                event,
                disposition,
                ooxml_action,
            )),
            ..NavigationPlan::default()
        };
        if event.sequence < chairman.last_sequence
            || chairman
                .deferred_navigation
                .as_ref()
                .is_some_and(|deferred| event.sequence < deferred.event.sequence)
        {
            return Ok(outcome(ChairmanNavigationDisposition::Stale, None));
        }
        if event.sequence == chairman.last_sequence
            || chairman
                .deferred_navigation
                .as_ref()
                .is_some_and(|deferred| event.sequence == deferred.event.sequence)
        {
            return Ok(outcome(ChairmanNavigationDisposition::Duplicate, None));
        }
        let sequence = event.sequence;
        let slide = event.slide;
        let target_slide = active.target_slide;
        let target_click = active.target_click;
        let target_click_count = active.target_click_count;
        let chairman_click = chairman.last_click_index;
        let chairman_click_count = chairman.last_click_count;
        let effective_target_click = chairman_click.or(target_click);
        let effective_target_click_count = chairman_click_count.or(target_click_count);
        let local_ooxml = active.local_ooxml;
        let operator_observed = active.operator_observed;
        let pending_op = active.participants.get(agent_id).and_then(|participant| {
            participant
                .pending
                .as_ref()
                .map(|pending| pending.operation_id)
                .or_else(|| participant.inflight.map(|(operation_id, _)| operation_id))
        });
        let native_action_pending = active
            .native_actions
            .iter()
            .any(|action| action.authority_agent == agent_id);
        let local_navigation_pending = !active.local_navigation.is_empty();
        if local_navigation_pending
            || native_action_pending
            || pending_op.is_some_and(|operation_id| event.goto_operation_id != operation_id)
        {
            if let Some(chairman) = self.chairman.as_mut() {
                chairman.deferred_navigation = Some(DeferredChairmanNavigation {
                    event: event.clone(),
                    pending_operation: pending_op.filter(|operation_id| {
                        event.goto_operation_id != *operation_id
                    }),
                    local_intent_seq: local_navigation_pending.then_some(active.intent_seq),
                });
            }
            jlog!(
                "[ShowCoordinator] CHAIRMAN_NAV_DEFERRED agent={agent_id} slide={slide} seq={sequence} pending_op={pending_op:?} event_op={} native_pending={native_action_pending} local_pending={local_navigation_pending}",
                event.goto_operation_id
            );
            return Ok(outcome(ChairmanNavigationDisposition::Deferred, None));
        }
        if let Some(operation_id) = pending_op {
            // Agent подтвердил, что событие наблюдено уже после завершения
            // команды Controller. Это самостоятельный переход, а не её эхо.
            if let Some(active) = self.active.as_mut() {
                if let Some(participant) = active.participants.get_mut(agent_id) {
                    participant.pending = None;
                    participant.inflight = None;
                }
            }
            jlog!(
                "[ShowCoordinator] CHAIRMAN_NAV_AFTER_GOTO agent={agent_id} slide={slide} seq={sequence} operation={operation_id}"
            );
        }
        let same_position = target_slide == ShowPosition::Indexed(slide)
            && match event.click_index {
                None => true,
                Some(click) => {
                    effective_target_click == Some(click)
                        && effective_target_click_count
                            .zip(event.click_count)
                            .is_none_or(|(current, observed)| current == observed)
                }
            };
        if same_position {
            if let Some(chairman) = self.chairman.as_mut() {
                chairman.last_sequence = sequence;
                chairman.last_click_index = event.click_index.or(chairman.last_click_index);
                chairman.last_click_count = event.click_count.or(chairman.last_click_count);
                chairman.deferred_navigation = None;
            }
            return Ok(outcome(ChairmanNavigationDisposition::SamePosition, None));
        }
        let ooxml_already_applied = local_ooxml
            && target_slide == ShowPosition::Indexed(slide)
            && operator_observed.is_some_and(|observed| {
                observed.slide == Some(slide) && observed.click == event.click_index
            });
        let cross_slide_unknown = local_ooxml
            && target_slide != ShowPosition::Indexed(slide)
            && event.click_index.is_some_and(|click| click > 0);
        let ooxml_action = if local_ooxml {
            if target_slide != ShowPosition::Indexed(slide) {
                Some(crate::playback::PlaybackNavAction::GoTo(slide))
            } else if let Some(click) = event.click_index {
                let previous = effective_target_click.filter(|click| *click >= 0);
                let already_observed = operator_observed.is_some_and(|observed| {
                    observed.slide == Some(slide) && observed.click == Some(click)
                });
                let operator_matches = operator_observed.is_some_and(|observed| {
                    observed.slide == Some(slide) && observed.click == previous
                });
                let count_matches = operator_observed
                    .and_then(|observed| observed.click_count)
                    .zip(event.click_count)
                    .is_none_or(|(current, observed)| current == observed);
                if already_observed {
                    None
                } else {
                    previous.and_then(|previous| {
                        (operator_matches && count_matches)
                            .then_some(())
                            .and_then(|()| {
                                if click == previous.saturating_add(1) {
                                    Some(crate::playback::PlaybackNavAction::Next)
                                } else if click.saturating_add(1) == previous {
                                    Some(crate::playback::PlaybackNavAction::Previous)
                                } else {
                                    None
                                }
                            })
                    })
                }
            } else {
                None
            }
        } else {
            None
        };
        let disposition = if cross_slide_unknown
            || (local_ooxml && ooxml_action.is_none() && !ooxml_already_applied)
        {
            ChairmanNavigationDisposition::RequiresReconciliation
        } else {
            ChairmanNavigationDisposition::Accepted
        };
        if let Some(chairman) = self.chairman.as_mut() {
            chairman.last_sequence = sequence;
            chairman.last_click_index = event.click_index;
            chairman.last_click_count = event.click_count;
            chairman.deferred_navigation = None;
        }
        if let Some(active) = self.active.as_mut() {
            if let Some(participant) = active.participants.get_mut(agent_id) {
                participant.current_position = Some(ShowPosition::Indexed(slide));
                participant.current_click = event.click_index;
                participant.current_click_count = event.click_count;
                participant.native_navigation.requires_reconciliation =
                    disposition == ChairmanNavigationDisposition::RequiresReconciliation;
                participant.native_navigation.visual_phase_unknown =
                    disposition == ChairmanNavigationDisposition::RequiresReconciliation;
            }
        }
        jlog!(
            "[ShowCoordinator] CHAIRMAN_NAV agent={agent_id} slide={slide} click={:?} count={:?} epoch={} seq={sequence} disposition={disposition:?} ooxml_action={ooxml_action:?}",
            event.click_index,
            event.click_count,
            event.authority_epoch
        );
        let mut plan = if cross_slide_unknown {
            self.change_target(
                slide,
                false,
                false,
                now,
                next_operation,
                Some(agent_id),
                TargetOrigin::Chairman,
            )?
        } else if let Some(click) = event.click_index {
            self.change_target_click(
                slide,
                click,
                event.click_count,
                false,
                false,
                false,
                now,
                next_operation,
                Some(agent_id),
                TargetOrigin::Chairman,
            )?
        } else {
            self.change_target(
                slide,
                false,
                false,
                now,
                next_operation,
                Some(agent_id),
                TargetOrigin::Chairman,
            )?
        };
        self.append_animation_limit(&mut plan);
        plan.chairman_navigation = Some(ChairmanNavigationOutcome::new(
            agent_id,
            session_id,
            event,
            disposition,
            ooxml_action,
        ));
        Ok(plan)
    }

    pub fn drain_deferred_chairman_navigation(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        let Some((agent_id, session_id, deferred)) = self.chairman.as_ref().and_then(|chairman| {
            chairman.deferred_navigation.clone().map(|deferred| {
                (chairman.agent_id.clone(), chairman.session_id, deferred)
            })
        }) else {
            return Ok(NavigationPlan::default());
        };
        let event = deferred.event;
        let active = self.active.as_ref().ok_or("мероприятие завершено")?;
        let pending_matches = active.participants.get(&agent_id).is_some_and(|participant| {
            participant
                .pending
                .as_ref()
                .map(|pending| pending.operation_id)
                .or_else(|| participant.inflight.map(|(operation_id, _)| operation_id))
                == deferred.pending_operation
        });
        let stale = deferred
            .local_intent_seq
            .is_some_and(|intent_seq| active.intent_seq != intent_seq)
            || (deferred.pending_operation.is_some() && !pending_matches);
        if stale {
            if let Some(chairman) = self.chairman.as_mut() {
                chairman.deferred_navigation = None;
                chairman.last_sequence = chairman.last_sequence.max(event.sequence);
            }
            jlog!(
                "[ShowCoordinator] CHAIRMAN_NAV_DEFERRED_STALE agent={agent_id} slide={} seq={} intent_seq={:?} current_intent={}",
                event.slide,
                event.sequence,
                deferred.local_intent_seq,
                active.intent_seq
            );
            return Ok(NavigationPlan {
                chairman_navigation: Some(ChairmanNavigationOutcome::new(
                    &agent_id,
                    session_id,
                    &event,
                    ChairmanNavigationDisposition::Stale,
                    None,
                )),
                ..NavigationPlan::default()
            });
        }
        if let Some(chairman) = self.chairman.as_mut() {
            chairman.deferred_navigation = None;
        }
        self.on_chairman_navigation(
            &agent_id,
            session_id,
            &event,
            now,
            next_operation,
        )
    }

    #[cfg(any(test, debug_assertions))]
    pub fn on_status(&mut self, agent_id: &str, status: &PresentationStatus, now: Instant) -> NavigationPlan {
        self.on_status_reconciled(agent_id, status, now, &mut || 0)
    }

    /// 6.6.4: телеметрия локального операторского PowerPoint после явного
    /// действия обновляет цель группы без обратной команды Native-участникам.
    pub fn observe_local_native_position(
        &mut self,
        slide: u32,
        click: Option<i32>,
        click_count: Option<i32>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        self.observe_local_position_inner(slide, click, click_count, true, now, next_operation)
    }

    fn observe_ooxml_position(
        &mut self,
        slide: u32,
        step: Option<i32>,
        step_count: Option<i32>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.observe_local_position_inner(slide, step, step_count, false, now, next_operation)
    }

    fn observe_ooxml_correction(
        &mut self,
        slide: u32,
        step: Option<i32>,
        step_count: Option<i32>,
        now: Instant,
    ) -> Result<(), String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.closing || active.kind != Some(MaterialKind::PowerPoint) {
            return Err("Chairman correction относится к завершённому или другому показу".into());
        }
        active.operator_observed = Some(PlaybackPosition {
            slide: Some(slide),
            click: step,
            click_count: step_count,
        });
        active.operator_observed_at = Some(now);
        active.local_ooxml = true;
        Ok(())
    }

    fn sync_pse_after_native_observation(
        active: &mut ActiveShow,
        slide: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Vec<SlideCommand> {
        let mut commands = Vec::new();
        let material_sha = active.material.sha256.clone();
        for participant in active.participants.values_mut() {
            if !participant.online
                || participant.display_mode != DisplayMode::Pse
                || participant.phase != PresentationPhase::Shown
                || participant.actual_show_id != Some(participant.show_id)
                || participant.locally_closed
                || participant.current_position == Some(ShowPosition::Indexed(slide))
                || participant.pending.as_ref().is_some_and(|pending| {
                    pending.target_slide == slide && pending.error.is_none()
                })
                || participant.actual_material.as_ref().is_some_and(|file| {
                    !file.sha256.eq_ignore_ascii_case(&material_sha)
                })
            {
                continue;
            }
            let operation_id = next_operation();
            participant.pending = Some(PendingSlide {
                operation_id,
                target_slide: slide,
                target_click: None,
                absolute_click: false,
                sent: false,
                accepted: false,
                deadline: now + SLIDE_CONFIRM_TIMEOUT,
                error: None,
                force: false,
            });
            mark_inflight(participant);
            commands.push(SlideCommand {
                agent_id: participant.agent_id.clone(),
                session_id: participant.session_id,
                show_id: participant.show_id,
                operation_id,
                position: ShowPosition::Indexed(slide),
                click_index: None,
                absolute_click: false,
            });
            jlog!(
                "[ShowCoordinator] NATIVE_NAV_RECOVERY pse={} slide={slide} operation={operation_id}",
                participant.agent_id
            );
        }
        commands
    }

    fn observe_local_position_inner(
        &mut self,
        slide: u32,
        click: Option<i32>,
        click_count: Option<i32>,
        native_click: bool,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if active.kind != Some(MaterialKind::PowerPoint) {
            return Err("локальная телеметрия относится не к PowerPoint".into());
        }
        active.operator_observed = Some(PlaybackPosition {
            slide: Some(slide),
            click,
            click_count,
        });
        active.operator_observed_at = Some(now);
        active.local_ooxml = !native_click;
        active.target_origin = TargetOrigin::LocalObservation;
        active.target_changed_at = Some(now);
        let old_slide = active.target_slide.index();
        let slide_changed = old_slide != Some(slide);
        let changed = slide_changed || (native_click && active.target_click != click);
        active.target_slide = ShowPosition::Indexed(slide);
        if native_click {
            active.target_click = click;
            active.target_click_count = click_count;
        } else if slide_changed {
            // OOXML step — отдельная semantic position. Native target_click не
            // заполняется из него; SlideChanged использует абсолютный GoToSlide.
            active.target_click = None;
            active.target_click_count = None;
        }
        active.restore_click = None;
        if changed {
            active.intent_seq = active.intent_seq.saturating_add(1);
        }
        let mut plan = NavigationPlan::default();
        plan.commands.extend(Self::sync_pse_after_native_observation(
            active,
            slide,
            now,
            next_operation,
        ));
        Ok(plan)
    }

    /// Каждое подтверждение сопоставляется с фактическим получателем и его
    /// operation identity. Телеметрия одного Agent не завершает операцию другого.
    fn native_action_status(
        &mut self,
        agent_id: &str,
        status: &PresentationStatus,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let mut plan = NavigationPlan::default();
        if self.authorized.get(agent_id).is_some_and(|authorized| *authorized != status.session_id) {
            return plan;
        }
        let Some(active) = self.active.as_mut() else { return plan };
        if active.kind != Some(MaterialKind::PowerPoint) || active.closing {
            return plan;
        }
        let Some(tracking_index) = active.native_actions.iter().position(|tracking| {
            tracking.authority_agent == agent_id
                && tracking.operation_id != 0
                && status.operation_id == tracking.operation_id
        }) else {
            return plan;
        };
        if active.native_actions[tracking_index].send_state == NativeActionSendState::Queued {
            return plan;
        }
        let mut tracking = active.native_actions[tracking_index].clone();
        if tracking.session_id != status.session_id
            || tracking.show_id != status.show_id
            || tracking.group_id != active.group_id
            || tracking.authority_epoch != self.authority_epoch
            || !tracking.material_sha256.eq_ignore_ascii_case(&active.material.sha256)
        {
            return plan;
        }
        if now >= tracking.deadline {
            unconfirm_native_action(active, tracking_index, now);
            return plan;
        }
        let Some(participant) = active.participants.get(agent_id) else { return plan };
        if participant.session_id != status.session_id
            || status.show_id != participant.show_id
        {
            return plan;
        }
        let stale_position = status.state_seq != 0 && participant.state_seq > status.state_seq;
        let current_state_seq = participant.state_seq;
        if stale_position {
            finish_native_action(active, tracking_index, NativeActionResult::ActionCompleted, now);
            if let Some(intent) = tracking.navigation_intent_id {
                refresh_navigation_synchronization(active, intent);
            }
            jlog!(
                "[ShowCoordinator] NATIVE_ACTION_STALE_POSITION_IGNORED agent={agent_id} operation={} state_seq={} current_seq={}",
                tracking.operation_id,
                status.state_seq,
                current_state_seq
            );
            return plan;
        }
        if status.file.as_ref().is_some_and(|file| {
            !file.sha256.eq_ignore_ascii_case(&active.material.sha256)
        }) {
            return plan;
        }
        if !status.confirmed {
            return plan;
        }
        let execution_error = status.error.as_ref().filter(|_| {
            status.focus != PresentationFocus::Unconfirmed
        });
        if status.phase != PresentationPhase::Shown || execution_error.is_some() {
            finish_native_action(active, tracking_index, NativeActionResult::Failed, now);
            cancel_queued_native_actions(active, Some(agent_id), now);
            active.native_action_outcome = Some(format!(
                "NativeAction {:?} operation={} agent={agent_id} failed: {}",
                tracking.action,
                tracking.operation_id,
                execution_error.map(String::as_str).unwrap_or("показ не находится в Shown")
            ));
            if let Some(intent) = tracking.navigation_intent_id {
                refresh_navigation_synchronization(active, intent);
            }
            return plan;
        }
        let Some(slide) = status.current_slide else {
            finish_native_action(active, tracking_index, NativeActionResult::VisualPhaseUnknown, now);
            if let Some(intent) = tracking.navigation_intent_id {
                refresh_navigation_synchronization(active, intent);
            }
            return plan;
        };
        let click = status.click_index;
        tracking.observed_slide = Some(slide);
        tracking.observed_click = click;
        active.native_actions[tracking_index].observed_slide = Some(slide);
        active.native_actions[tracking_index].observed_click = click;
        let semantic = active.navigation_history.iter().rev().find(|navigation| {
            tracking.navigation_intent_id == Some(navigation.operation_id)
        }).map(|navigation| (navigation.outcome, navigation.after.slide));
        let pse_result = active.navigation_history.iter().rev().find(|navigation| {
            tracking.navigation_intent_id == Some(navigation.operation_id)
        }).and_then(|navigation| {
            let after = navigation.after;
            let matches = status.display_mode == DisplayMode::Pse
                && after.slide == Some(slide)
                && after.step == status.semantic_step
                && after.animation_running.is_none_or(|running| {
                    status.semantic_animation_running == Some(running)
                });
            matches.then_some(match navigation.outcome {
                NavigationOutcome::SlideChanged => NativeActionResult::SlideObserved,
                NavigationOutcome::TriggerStarted => NativeActionResult::TriggerObserved,
                _ => NativeActionResult::AnimationStepObserved,
            })
        });
        let result = if let Some(result) = pse_result {
            result
        } else {
            match semantic.map(|(outcome, _)| outcome) {
            Some(NavigationOutcome::SlideChanged) if semantic.and_then(|(_, slide)| slide) == Some(slide) => {
                NativeActionResult::SlideObserved
            }
            Some(NavigationOutcome::AnimationStarted)
                if tracking.baseline_slide == Some(slide)
                    && click.zip(tracking.baseline_click).is_some_and(|(after, before)| after > before) =>
            {
                NativeActionResult::AnimationStepObserved
            }
            Some(NavigationOutcome::AnimationCompleted)
                if tracking.baseline_slide == Some(slide)
                    && click.zip(tracking.baseline_click).is_some_and(|(after, before)| after > before) =>
            {
                NativeActionResult::AnimationStepObserved
            }
            Some(NavigationOutcome::PreviousStep)
                if tracking.baseline_slide == Some(slide)
                    && click.zip(tracking.baseline_click).is_some_and(|(after, before)| after < before) =>
            {
                NativeActionResult::AnimationStepObserved
            }
            Some(NavigationOutcome::TriggerStarted)
                if tracking.baseline_slide == Some(slide)
                    && matches!(&tracking.action, presentator_fleet::protocol::NativeAction::ActivateTrigger { trigger }
                        if status.trigger.as_ref().is_some_and(|observation| {
                            observation.visual_change && observation.trigger == *trigger
                        })) =>
            {
                NativeActionResult::TriggerObserved
            }
            Some(_) => NativeActionResult::VisualPhaseUnknown,
            None if active.target_slide == ShowPosition::Indexed(slide) => {
                NativeActionResult::SlideObserved
            }
                None => NativeActionResult::ActionCompleted,
            }
        };
        if result == NativeActionResult::AnimationStepObserved && !tracking.superseded {
            if let Some(step) = active.navigation_history.iter().rev().find(|navigation| {
                Some(navigation.operation_id) == tracking.navigation_intent_id
                    && navigation.after.slide == Some(slide)
            }).and_then(|navigation| navigation.after.step) {
                if let Some(participant) = active.participants.get_mut(agent_id).filter(|participant| {
                    participant.display_mode == DisplayMode::Native
                }) {
                    remember_semantic_click(participant, slide, step, click.unwrap_or(-1));
                }
            }
        }
        if pse_result.is_some() && tracking.intent_seq == active.intent_seq && !tracking.superseded {
            if let Some(participant) = active.participants.get_mut(agent_id) {
                participant.native_navigation.requires_reconciliation = false;
                participant.native_navigation.visual_phase_unknown = false;
            }
        }
        if self.chairman.as_ref().is_some_and(|chairman| {
            chairman.agent_id == agent_id
                && chairman.session_id == status.session_id
                && chairman.show_id == status.show_id
                && chairman.authority_epoch == tracking.authority_epoch
        }) {
            if let Some(chairman) = self.chairman.as_mut() {
                chairman.last_click_index = click;
                chairman.last_click_count = status.click_count;
            }
        }
        finish_native_action(active, tracking_index, result, now);
        let unexpected_slide = matches!(
            semantic.map(|(outcome, _)| outcome),
            Some(NavigationOutcome::AnimationStarted | NavigationOutcome::AnimationCompleted | NavigationOutcome::PreviousStep | NavigationOutcome::TriggerStarted)
        ) && tracking.baseline_slide != Some(slide);
        if unexpected_slide {
            cancel_queued_native_actions(active, Some(agent_id), now);
            if let Some(participant) = active.participants.get_mut(agent_id) {
                participant.native_navigation.requires_reconciliation = true;
            }
            if let Some(command) = queue_absolute_slide_recovery(active, agent_id, slide, now, next_operation) {
                plan.commands.push(command);
            }
        }
        let correction_queued = if result == NativeActionResult::VisualPhaseUnknown && !unexpected_slide {
            queue_native_correction(active, &tracking, status, now, next_operation)
        } else {
            false
        };
        if result == NativeActionResult::VisualPhaseUnknown
            && !correction_queued
            && !active.native_actions.iter().any(|pending| pending.authority_agent == agent_id)
        {
            if let Some(participant) = active.participants.get_mut(agent_id) {
                participant.native_navigation.requires_reconciliation = true;
            }
        }
        if let Some(intent) = tracking.navigation_intent_id {
            refresh_navigation_synchronization(active, intent);
        }

        let latest = tracking.intent_seq == active.intent_seq && !tracking.superseded;
        let operator_local_authority = self.chairman.is_none()
            && active.operator_observed.is_some()
            && active.local_engine_phase == crate::playback::PlaybackPhase::Active
            && matches!(
                active.target_origin,
                TargetOrigin::OperatorCommand | TargetOrigin::LocalObservation | TargetOrigin::AgentTelemetry
            );
        let may_update_target = latest
            && tracking.navigation_intent_id.is_none()
            && !operator_local_authority;
        let target_changed = active.target_slide != ShowPosition::Indexed(slide)
            || active.target_click != click;
        if target_changed {
            if may_update_target {
                active.target_slide = ShowPosition::Indexed(slide);
                active.target_click = click;
                active.target_click_count = status.click_count;
                active.restore_click = None;
                active.target_origin = TargetOrigin::AgentTelemetry;
                active.target_changed_at = Some(now);
                active.intent_seq = active.intent_seq.saturating_add(1);
            } else {
                jlog!(
                    "[ShowCoordinator] NATIVE_NAV_TELEMETRY_IGNORED agent={agent_id} action={:?} actual={slide}/{click:?} reason={}",
                    tracking.action,
                    if latest { "operator-local-authority" } else { "stale-intent" }
                );
            }
        }
        if active.target_slide == ShowPosition::Indexed(slide) {
            plan.commands.extend(Self::sync_pse_after_native_observation(
                active,
                slide,
                now,
                next_operation,
            ));
        }
        plan
    }

    pub fn on_status_reconciled(
        &mut self,
        agent_id: &str,
        status: &PresentationStatus,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let mut plan = self.native_action_status(agent_id, status, now, next_operation);
        // Статус принимается только от текущей авторизованной сессии. Это
        // отсекает запоздавшие сообщения прежнего соединения.
        if let Some(authorized) = self.authorized.get(agent_id) {
            if *authorized != status.session_id {
                return plan;
            }
        }
        let trusted_session = self.authorized.get(agent_id) == Some(&status.session_id);
        // Свежий процесс Agent начинает с подтверждённого Idle без show_id и
        // FileMeta. Это доказывает отсутствие любых его показов, поэтому retired-
        // записи именно этого Agent больше не могут быть живыми ресурсами.
        let initial_idle = status.confirmed
            && status.phase == PresentationPhase::Idle
            && status.show_id == 0
            && status.file.is_none();
        if initial_idle {
            let trusted = trusted_session || self.retired.iter().all(|((id, _), retired)| {
                id != agent_id || !retired.participant.online
            });
            if trusted {
                self.retired.retain(|(id, _), _| id != agent_id);
                self.retired_close_ops.retain(|(id, _), _| id != agent_id);
            }
        }
        if self.active.as_ref().is_some_and(|active| active.kind == Some(MaterialKind::Video)) {
            return self.on_video_status(agent_id, status, now, next_operation);
        }
        let recovering = self.active.as_ref().is_some_and(|active| {
            active.participants.get(agent_id).is_some_and(|participant| participant.recovery.is_some())
        });
        if recovering {
            // Владелец операции восстановления однозначен. Остаточный
            // DisplayTransition старой сессии не должен перехватывать статус.
            if let Some(active) = self.active.as_mut() {
                if let Some(participant) = active.participants.get_mut(agent_id) {
                    participant.display_transition = None;
                }
            }
            return self.on_recovery_status(agent_id, status, now, trusted_session, next_operation);
        }
        if let Some(plan) = self.on_display_transition_status(agent_id, status, now, trusted_session, next_operation) {
            return plan;
        }

        // Корректный Idle без FileMeta допустим там, где show_id и сессия уже
        // подтверждают, какой показ освобождён. Произвольный Idle другого show_id
        // не освобождает чужой материал.
        let idle_without_file = status.phase == PresentationPhase::Idle && status.file.is_none() && status.confirmed;
        let active_matches = self.active.as_ref().is_some_and(|active| {
            active.participants.get(agent_id).is_some_and(|participant| {
                (participant.show_id == status.show_id
                    && (same_material(&active.material, status.file.as_ref()) || idle_without_file))
                    || (participant.locally_closed && initial_idle)
            })
        });
        if active_matches {
            let active = self.active.as_mut().expect("active checked");
            let confirmed_ooxml_click = active.participants.get(agent_id).and_then(|participant| {
                let pending = participant.pending.as_ref()?;
                let target_click = pending.target_click?;
                let (operator_slide, operator_step) = current_ooxml_step(active)?;
                let current_target_click = ooxml_recovery_click(active, participant)?;
                (active.local_ooxml
                    && current_target_click == target_click
                    && pending.operation_id == status.operation_id
                    && status.confirmed
                    && status.phase == PresentationPhase::Shown
                    && status.current_slide == Some(pending.target_slide)
                    && status.click_index == Some(target_click)
                    && operator_slide == pending.target_slide)
                .then_some((pending.target_slide, operator_step, target_click))
            });
            let closing = active.closing;
            let participant = active.participants.get_mut(agent_id).expect("participant checked");
            if !session_matches(participant, status, trusted_session)
                || !apply_status(
                    participant,
                    status,
                    active.kind,
                    Some((&active.material.sha256, active.material.size)),
                )
            {
                return plan;
            }
            if let Some((slide, step, click)) = confirmed_ooxml_click {
                remember_semantic_click(participant, slide, step, click);
                participant.native_navigation.requires_reconciliation = false;
                participant.native_navigation.visual_phase_unknown = false;
                participant.native_navigation.last_outcome = Some("absolute_animation_observed".into());
            }
            if status.confirmed && status.phase == PresentationPhase::Shown {
                participant.locally_closed = false;
                active.started_at.get_or_insert(now);
            } else if status.confirmed && status.phase == PresentationPhase::Idle && !closing {
                participant.locally_closed = true;
            }
            update_total(&mut active.total_slides, active.kind, participant, status);
            if participant.phase == PresentationPhase::Shown {
                if participant.pending.is_some() {
                    send_pending(participant, &mut plan);
                }
            } else if matches!(participant.phase, PresentationPhase::Idle | PresentationPhase::Closing) {
                participant.pending = None;
                participant.inflight = None;
            }
            self.finish_active_if_closed();
            self.validate_chairman();
            let mut media = self.pump_pending_media(now);
            plan.media.append(&mut media.media);
            plan.media_pending = media.media_pending;
            return plan;
        }

        self.apply_retired_status(agent_id, status, trusted_session);
        self.finish_active_if_closed();
        self.validate_chairman();
        plan
    }

    fn on_display_transition_status(
        &mut self,
        agent_id: &str,
        status: &PresentationStatus,
        now: Instant,
        _trusted_session: bool,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Option<NavigationPlan> {
        let (kind, transition, session_ok) = {
            let active = self.active.as_ref()?;
            let participant = active.participants.get(agent_id)?;
            let transition = participant.display_transition.clone()?;
            let relevant = status.show_id == transition.old_show_id
                || (transition.new_show_id != 0 && status.show_id == transition.new_show_id);
            if !relevant {
                return None;
            }
            let material_ok = same_material(&active.material, status.file.as_ref())
                || (status.phase == PresentationPhase::Idle && status.file.is_none());
            if !material_ok {
                return None;
            }
            let session_ok = participant.session_id == status.session_id;
            (active.kind, transition, session_ok)
        };
        if !session_ok {
            // Сессия сменилась: статус старого перехода не применяется.
            // Новую сессию ведёт recovery с сохранённым display_mode.
            return Some(NavigationPlan::default());
        }
        if transition.new_show_id != 0
            && status.show_id == transition.old_show_id
            && matches!(
                transition.phase,
                DisplayTransitionPhase::OpeningNew | DisplayTransitionPhase::Navigating
            )
        {
            // Запоздалый статус прежнего runtime не относится к новому показу.
            return Some(NavigationPlan::default());
        }
        let controlled_close = status.confirmed
            && !(status.error.is_some() && status.focus != PresentationFocus::Unconfirmed)
            && matches!(transition.phase, DisplayTransitionPhase::ClosingOld)
            && status.phase == PresentationPhase::Idle
            && status.show_id == transition.old_show_id
            && status.operation_id == transition.close_operation;
        let new_ids = controlled_close.then(|| (next_operation(), next_operation()));
        let mut plan = NavigationPlan::default();
        let active = self.active.as_mut()?;
        let expected_material = (active.material.sha256.as_str(), active.material.size);
        let participant = active.participants.get_mut(agent_id)?;
        if !apply_status(participant, status, kind, Some(expected_material)) {
            return Some(plan);
        }
        if !status.confirmed {
            // Неподтверждённое состояние не завершает Close/Open и не
            // переводит переход в Navigating.
            return Some(plan);
        }
        if status.phase != PresentationPhase::Idle {
            update_total(&mut active.total_slides, kind, participant, status);
        }
        let target = active.target_slide.index();
        let total = active.total_slides;
        let material = active.material.clone();
        let intent_seq = active.intent_seq;
        let transition = participant.display_transition.as_mut().expect("transition checked");
        if transition.phase == DisplayTransitionPhase::Failed {
            return Some(plan);
        }
        if let Some((new_show_id, open_operation)) = new_ids {
            participant.show_id = new_show_id;
            participant.phase = PresentationPhase::Preparing;
            participant.current_position = None;
            participant.actual_display_mode = None;
            participant.locally_closed = false;
            participant.pending = None;
            participant.inflight = None;
            participant.error = None;
            transition.phase = DisplayTransitionPhase::OpeningNew;
            transition.new_show_id = new_show_id;
            transition.open_mode = Some(transition.desired);
            transition.open_operation = open_operation;
            transition.error = None;
            transition.deadline = now + DISPLAY_SWITCH_TIMEOUT;
            plan.transition_open.push(OpenCommand {
                agent_id: agent_id.into(),
                session_id: participant.session_id,
                show_id: new_show_id,
                operation_id: open_operation,
                intent_seq,
                file: material,
                display_mode: transition.desired,
                slide: target.filter(|_| transition.desired == DisplayMode::Pse),
                total_slides: total
            });
            jlog!(
                "[ShowCoordinator] DISPLAY_OPEN agent={agent_id} old={} new={new_show_id} desired={:?} operation={open_operation}",
                transition.old_show_id,
                transition.desired
            );
            return Some(plan);
        }
        if status.phase == PresentationPhase::Idle
            && status.show_id == transition.old_show_id
            && matches!(
                transition.phase,
                DisplayTransitionPhase::Preparing | DisplayTransitionPhase::ClosingOld
            )
        {
            participant.locally_closed = true;
            participant.actual_display_mode = None;
            participant.pending = None;
            participant.inflight = None;
            participant.error = Some(
                "Локальный выход Agent во время переключения; новый режим не открыт".into()
            );
            transition.phase = DisplayTransitionPhase::Failed;
            transition.error = participant.error.clone();
            transition.deadline = now;
            jlog!("[ShowCoordinator] DISPLAY_LOCAL_EXIT agent={agent_id}");
            return Some(plan);
        }
        if status.phase == PresentationPhase::Failed {
            transition.phase = DisplayTransitionPhase::Failed;
            transition.error = Some(
                status
                    .error
                    .clone()
                    .unwrap_or_else(|| "переключение режима завершилось ошибкой".into())
            );
            transition.deadline = now;
            participant.error = transition.error.clone();
            return Some(plan);
        }
        if status.phase == PresentationPhase::Idle && status.show_id == transition.new_show_id {
            participant.locally_closed = true;
            participant.pending = None;
            participant.inflight = None;
            participant.error = Some("Новый runtime закрыт до подтверждения режима".into());
            transition.phase = DisplayTransitionPhase::Failed;
            transition.error = participant.error.clone();
            transition.deadline = now;
            return Some(plan);
        }
        if status.phase == PresentationPhase::Shown
            && status.error.is_some()
            && status.focus != PresentationFocus::Unconfirmed
        {
            let error = status
                .error
                .clone()
                .unwrap_or_else(|| "показ нового runtime завершился ошибкой".into());
            transition.phase = DisplayTransitionPhase::Failed;
            transition.error = Some(error.clone());
            transition.deadline = now;
            participant.error = Some(error);
            return Some(plan);
        }
        if status.phase == PresentationPhase::Shown && status.show_id == transition.new_show_id {
            let opened_as = transition.open_mode.unwrap_or(transition.desired);
            if status.display_mode != opened_as {
                // Agent действительно подменил запрошенный режим. Не запускаем
                // автоматический цикл повторных Open/Close.
                transition.phase = DisplayTransitionPhase::Failed;
                transition.error = Some(format!(
                    "Agent показал материал способом «{}» вместо запрошенного «{}»",
                    status.display_mode.label(),
                    opened_as.label()
                ));
                transition.deadline = now;
                participant.error = transition.error.clone();
                return Some(plan);
            }
            if transition.desired != opened_as {
                // Оператор успел выбрать другой режим, пока новый runtime
                // открывался. Не считаем это ошибкой: начинаем следующий
                // управляемый переход от только что открытого runtime.
                transition.phase = DisplayTransitionPhase::Preparing;
                transition.old_show_id = participant.show_id;
                transition.new_show_id = 0;
                transition.open_mode = None;
                transition.close_operation = 0;
                transition.open_operation = 0;
                transition.error = Some(
                    "Режим изменён во время открытия; выполняется повторное переключение".into()
                );
                transition.deadline = now + DISPLAY_PREPARE_TIMEOUT;
                participant.pending = None;
                participant.inflight = None;
                return Some(plan);
            }
            if transition.phase == DisplayTransitionPhase::OpeningNew {
                transition.phase = DisplayTransitionPhase::Navigating;
                transition.error = None;
                participant.error = None;
            }
            let synchronized = participant.current_position == target.map(ShowPosition::Indexed)
                && participant.pending.is_none()
                && participant.inflight.is_none();
            if transition.phase == DisplayTransitionPhase::Navigating && synchronized {
                participant.display_transition = None;
                participant.locally_closed = false;
                participant.error = None;
                jlog!("[ShowCoordinator] DISPLAY_SWITCHED agent={agent_id} mode={:?}", status.display_mode);
            }
        }
        Some(plan)
    }

    fn on_recovery_status(
        &mut self,
        agent_id: &str,
        status: &PresentationStatus,
        now: Instant,
        trusted_session: bool,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let mut plan = NavigationPlan::default();
        // Один статус может подтвердить освобождение retired A и одновременно
        // дать фактическое состояние для восстановления активной группы B.
        let retired_key = (agent_id.to_string(), status.show_id);
        let retired_observation = self.retired.contains_key(&retired_key).then(|| {
            self.apply_retired_status(agent_id, status, trusted_session)
        });
        let retired_release = retired_observation == Some(RetiredObservation::AcceptedRelease);
        let retired_known = retired_observation == Some(RetiredObservation::AcceptedNonTerminal);
        let runtime_instance = self.runtime_instance;
        let reset_epoch = self.reset_epoch;
        let recovery_click = self.active.as_ref().and_then(|active| {
            active.participants.get(agent_id).and_then(|participant| {
                if active.kind != Some(MaterialKind::PowerPoint) {
                    return None;
                }
                if active.local_ooxml {
                    ooxml_recovery_click(active, participant)
                } else {
                    active.target_click.filter(|_| {
                        participant.animation_sync
                            && participant.display_mode == DisplayMode::Native
                    })
                }
            })
        });
        let Some(active) = self.active.as_mut() else { return plan };
        let desired_before_status = active.participants.get(agent_id).map(|participant| {
            desired_projection(runtime_instance, reset_epoch, active, participant)
        });
        let Some(participant) = active.participants.get_mut(agent_id) else { return plan };
        if !session_matches(participant, status, trusted_session) {
            return plan;
        }
        let retired_status = participant.show_id != status.show_id && retired_observation.is_some();
        if retired_status && retired_observation == Some(RetiredObservation::Ignored) {
            return plan;
        }
        if retired_status && retired_observation == Some(RetiredObservation::AcceptedFailed) && !active.closing {
            let error = status.error.clone().unwrap_or_else(|| {
                "Recovery Close прежнего player завершился ошибкой; release не подтверждён".into()
            });
            participant.phase = PresentationPhase::Failed;
            participant.actual_show_id = Some(status.show_id);
            participant.actual_material = status.file.clone();
            participant.actual_display_mode = Some(status.display_mode);
            participant.current_position = None;
            participant.observation_confirmed = true;
            participant.error = Some(error.clone());
            if let Some(recovery) = participant.recovery.as_mut() {
                recovery.phase = RecoveryPhase::Failed;
                recovery.operation_id = None;
                recovery.operation_deadline = None;
                recovery.retry_at = None;
                recovery.error = Some(error);
            }
            return plan;
        }
        if retired_release && participant.show_id != status.show_id && !active.closing {
            // Освобождение A не доказывает отсутствие B и не отменяет Open B.
            // Recovery B получает текущий intent даже если другой Agent уже начал
            // следующий Restore: прежний intent не должен навсегда блокировать pump.
            if let Some(recovery) = participant.recovery.as_mut() {
                if recovery.intent_seq != active.intent_seq {
                    jlog!(
                        "[ShowCoordinator] RECOVERY_INTENT_ADVANCED agent={agent_id} old={} new={} source=retired_release",
                        recovery.intent_seq,
                        active.intent_seq
                    );
                }
                recovery.session_id = status.session_id;
                recovery.intent_seq = active.intent_seq;
                recovery.close_operations.remove(&status.show_id);
                participant.phase = PresentationPhase::Idle;
                participant.actual_show_id = None;
                participant.actual_material = None;
                participant.actual_display_mode = None;
                participant.current_position = None;
                participant.observation_confirmed = true;
                recovery.phase = RecoveryPhase::WaitingMaterial;
                recovery.operation_id = None;
                recovery.operation_deadline = None;
                recovery.retry_at = None;
                recovery.error = None;
                participant.error = None;
            }
            self.finish_active_if_closed();
            return plan;
        }
        if retired_status && participant.recovery.as_ref().is_some_and(|recovery| recovery.phase == RecoveryPhase::Failed) {
            return plan;
        }
        if participant.show_id != status.show_id
            && status.phase == PresentationPhase::Idle
            && status.show_id != 0
            && !retired_status
            && !active.closing
            && !participant.recovery.as_ref().is_some_and(|recovery| recovery.restored)
        {
            return plan;
        }
        let actual_kind = status.file.as_ref().and_then(|file| MaterialKind::from_name(&file.name)).or(active.kind);
        let expected_material = (active.material.sha256.as_str(), active.material.size);
        let recovery_open_conflict = status.confirmed
            && status.phase != PresentationPhase::Idle
            && !material_matches(&active.material, status.file.as_ref())
            && participant.show_id == status.show_id
            && participant.recovery.as_ref().is_some_and(|recovery| {
                recovery.phase == RecoveryPhase::Opening
                    && recovery.operation_id == Some(status.operation_id)
            });
        if !apply_status(participant, status, actual_kind, Some(expected_material)) {
            return plan;
        }
        if !status.confirmed {
            return plan;
        }
        if recovery_open_conflict {
            participant.error = Some(
                "Agent подтвердил другой материал для recovery OperationId; желаемый Open не выполнен".into(),
            );
            participant.cancel_presentation(status.session_id, status.show_id, status.operation_id);
            if let Some(recovery) = participant.recovery.as_mut() {
                recovery.phase = RecoveryPhase::Failed;
                recovery.operation_id = None;
                recovery.retry_at = None;
                recovery.operation_deadline = None;
                recovery.terminal_conflict = true;
                recovery.error = participant.error.clone();
            }
            jlog!(
                "[ShowCoordinator] RECOVERY_MATERIAL_CONFLICT agent={agent_id} show={} operation={}",
                status.show_id,
                status.operation_id
            );
            return plan;
        }
        if retired_known && !active.closing && status.phase != PresentationPhase::Idle && participant.show_id != status.show_id {
            let recovery = participant.recovery.as_mut().expect("recovery status checked");
            if !recovery.close_operations.contains_key(&status.show_id) {
                let operation_id = next_operation();
                recovery.close_operations.insert(status.show_id, operation_id);
                recovery.operation_id = Some(operation_id);
                recovery.operation_deadline = Some(now + CLOSE_CONFIRM_TIMEOUT);
                plan.close.push(SlideCommand {
                    agent_id: participant.agent_id.clone(),
                    session_id: participant.session_id,
                    show_id: status.show_id,
                    operation_id,
                    position: ShowPosition::NotApplicable,
                    click_index: None,
                    absolute_click: false,
                });
            }
            recovery.phase = RecoveryPhase::Closing;
            recovery.error = Some("ожидается закрытие прежнего показа".into());
            participant.error = recovery.error.clone();
            return plan;
        }
        let restored = participant
            .recovery
            .as_ref()
            .is_some_and(|recovery| recovery.restored);
        if restored {
            let same = status
                .file
                .as_ref()
                .is_some_and(|file| same_material(&active.material, Some(file)));
            let foreign = status.phase != PresentationPhase::Idle
                && status.file.is_some()
                && !same;
            if foreign {
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.phase = RecoveryPhase::Failed;
                    recovery.error =
                        Some("на устройстве другой показ; требуется ручная синхронизация".into());
                }
                participant.error =
                    Some("на устройстве другой показ; требуется ручная синхронизация".into());
                jlog!(
                    "[ShowCoordinator] RESTORE_CONFLICT agent={agent_id} show={} file={}",
                    status.show_id,
                    status.file.as_ref().map_or("?", |file| file.name.as_str())
                );
                return plan;
            }
            if same && status.show_id != 0 {
                // Тот же материал уже работает: принимаем существующий runtime,
                // в том числе если его show_id отличается от сохранённого.
                participant.show_id = status.show_id;
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.restored = false;
                }
            } else if status.phase == PresentationPhase::Idle {
                // Runtime отсутствует. Новый runtime не должен выглядеть как
                // старый: выдаём новое поколение идентификатора.
                participant.show_id = next_operation();
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.restored = false;
                }
            }
        }
        let idle_without_file = status.phase == PresentationPhase::Idle && status.file.is_none();
        let desired = participant.show_id == status.show_id
            && (same_material(&active.material, status.file.as_ref()) || idle_without_file);
        if desired {
            update_total(&mut active.total_slides, active.kind, participant, status);
        }
        let target = active.target_slide;
        let intent_seq = active.intent_seq;
        let closing = active.closing;
        if let Some(recovery) = participant.recovery.as_mut() {
            recovery.session_id = status.session_id;
            recovery.intent_seq = intent_seq;
        }

        if closing {
            participant.pending = None;
            participant.inflight = None;
            if status.phase == PresentationPhase::Idle && (desired || status.show_id == 0) {
                participant.recovery = None;
            } else {
                let mut shows = vec![participant.show_id];
                if status.show_id != 0 && status.phase != PresentationPhase::Idle && !shows.contains(&status.show_id) {
                    shows.push(status.show_id);
                }
                for show_id in shows {
                    let already_sent = participant.recovery.as_ref().is_some_and(|recovery| {
                        recovery.close_operations.contains_key(&show_id)
                    });
                    if already_sent {
                        continue;
                    }
                    let operation_id = next_operation();
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Closing;
                        recovery.operation_id = Some(operation_id);
                        recovery.close_operations.insert(show_id, operation_id);
                    }
                    plan.close.push(SlideCommand {
                        agent_id: participant.agent_id.clone(),
                        session_id: participant.session_id,
                        show_id,
                        operation_id,
                        position: ShowPosition::NotApplicable,
                        click_index: None,
                        absolute_click: false
                    });
                }
            }
            self.finish_active_if_closed();
            return plan;
        }

        let resume_transition = participant
            .recovery
            .as_ref()
            .is_some_and(|recovery| recovery.resume_transition);

        if desired && status.phase == PresentationPhase::Idle {
            if resume_transition {
                // Связь потеряна во время Close/Open переключения режима.
                // Idle здесь означает отсутствующий runtime, а не Escape:
                // восстанавливаем последний желаемый режим и позицию.
                participant.locally_closed = false;
                participant.pending = None;
                participant.inflight = None;
                participant.error = None;
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.phase = RecoveryPhase::WaitingMaterial;
                    recovery.operation_id = None;
                    recovery.retry_at = None;
                    recovery.error = None;
                        }
                jlog!("[ShowCoordinator] RECOVERY_RESUME_AFTER_IDLE agent={agent_id}");
                return plan;
            }
            // Подтверждённый локальный Escape во время Open/навигации отменяет
            // именно recovery: Agent не открывается автоматически.
            participant.locally_closed = true;
            participant.pending = None;
            participant.inflight = None;
            participant.recovery = None;
            self.finish_active_if_closed();
            return plan;
        }

        if participant.recovery.as_ref().is_some_and(|recovery| recovery.terminal_conflict) {
            participant.error = participant.recovery.as_ref().and_then(|recovery| recovery.error.clone());
            return plan;
        }

        if desired && status.phase == PresentationPhase::Shown {
            participant.locally_closed = false;
            active.started_at.get_or_insert(now);
            let decision = desired_before_status.as_ref().map(|desired| {
                let mut observed = participant.observed_state(true);
                let completed_operation = participant.recovery.as_ref().and_then(|recovery| {
                    (matches!(recovery.phase, RecoveryPhase::Opening | RecoveryPhase::Navigating)
                        && recovery.operation_id == Some(status.operation_id))
                        .then_some(recovery.operation_id)
                        .flatten()
                });
                observed.active_operations.retain(|operation| Some(*operation) != completed_operation);
                let recovery = participant.recovery.as_ref();
                let context = RecoveryContext {
                    material_ready: true,
                    open_requested: false,
                    failed: recovery.is_some_and(|recovery| recovery.phase == RecoveryPhase::Failed),
                    explicit_restore: recovery.is_some_and(|recovery| recovery.explicit),
                    attempts: recovery.map_or(0, |recovery| recovery.open_attempts),
                    retry_at: None,
                    pending_operation: None,
                    resource_origin: ResourceOrigin::Desired,
                    waiting_for_resource_release: false,
                };
                reconcile(desired, &observed, &context, now).decision
            });
            if let Some(recovery) = participant.recovery.as_mut() {
                recovery.operation_deadline = None;
            }
            if status.error.is_none()
                && participant.actual_display_mode != Some(participant.display_mode)
            {
                if decision != Some(ReconciliationDecision::RestoreDisplay) {
                    participant.error = Some("DisplayMode recovery не подтверждён общей policy".into());
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Failed;
                        recovery.error = participant.error.clone();
                    }
                    return plan;
                }
                // Runtime продолжает работать в другом режиме. Передаём
                // управление существующему DisplayTransition, а не открываем
                // второй runtime параллельно с recovery.
                participant.recovery = None;
                participant.pending = None;
                participant.inflight = None;
                participant.error = None;
                participant.last_status_error = None;
                participant.display_transition = Some(DisplayTransition::preparing(
                    participant.display_mode,
                    participant.show_id,
                    now
                ));
                jlog!(
                    "[ShowCoordinator] RECOVERY_DISPLAY_MODE agent={agent_id} actual={:?} desired={:?}",
                    participant.actual_display_mode,
                    participant.display_mode
                );
                return plan;
            }
            match decision {
                Some(ReconciliationDecision::AlreadySynchronized) => {
                    participant.pending = None;
                    participant.inflight = None;
                    participant.recovery = None;
                }
                Some(ReconciliationDecision::CorrectAbsolutePosition) => {
                    if let ShowPosition::Indexed(number) = target {
                        let operation_id = next_operation();
                        participant.pending = Some(PendingSlide {
                            operation_id,
                            target_slide: number,
                            target_click: recovery_click,
                            absolute_click: recovery_click.is_some() && participant.absolute_click,
                            sent: false,
                            accepted: false,
                            deadline: now + SLIDE_CONFIRM_TIMEOUT,
                            error: None,
                            force: false,
                        });
                        if let Some(recovery) = participant.recovery.as_mut() {
                            recovery.phase = RecoveryPhase::Navigating;
                            recovery.operation_id = Some(operation_id);
                        }
                        send_pending(participant, &mut plan);
                    }
                }
                Some(ReconciliationDecision::WaitForPendingOperation) => {
                    let operation_id = participant
                        .pending
                        .as_ref()
                        .map(|pending| pending.operation_id)
                        .or_else(|| participant.inflight.map(|inflight| inflight.0));
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Navigating;
                        recovery.operation_id = operation_id;
                    }
                    send_pending(participant, &mut plan);
                }
                Some(ReconciliationDecision::Unconfirmed)
                    if desired_before_status.as_ref().is_some_and(|desired| {
                        desired.animation == AnimationGoal::Unknown
                    }) && status.error.is_none() =>
                {
                    // Слайд подтверждён, но OOXML→Native animation mapping неизвестен.
                    // Recovery завершается без заявки Synced; visual_phase_unknown сохраняется.
                    participant.pending = None;
                    participant.inflight = None;
                    participant.recovery = None;
                }
                Some(
                    ReconciliationDecision::Limited
                    | ReconciliationDecision::Unconfirmed
                    | ReconciliationDecision::ManualRecoveryRequired
                    | ReconciliationDecision::RecoveryFailed,
                ) => {
                    let reason = match decision {
                        Some(ReconciliationDecision::Limited) => "Agent не поддерживает требуемую абсолютную коррекцию",
                        Some(ReconciliationDecision::Unconfirmed) => "позиция или animation phase не подтверждены",
                        Some(ReconciliationDecision::ManualRecoveryRequired) => "требуется ручное восстановление",
                        _ => "автоматическое восстановление остановлено до явного Restore",
                    };
                    let error = participant
                        .recovery
                        .as_ref()
                        .and_then(|recovery| recovery.error.clone())
                        .or_else(|| status.error.clone())
                        .unwrap_or_else(|| reason.into());
                    participant.error = Some(error.clone());
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Failed;
                        recovery.operation_id = None;
                        recovery.error = Some(error);
                    }
                }
                _ => {
                    participant.error = Some("Общая policy не разрешила автоматическое действие для Shown".into());
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Failed;
                        recovery.operation_id = None;
                        recovery.error = participant.error.clone();
                    }
                }
            }
        } else if desired && matches!(status.phase, PresentationPhase::Preparing | PresentationPhase::Starting | PresentationPhase::Closing) {
            // Agent продолжил исходный Open через reconnect: второй Open не нужен.
            let status_error = if status.focus == PresentationFocus::Unconfirmed {
                None
            } else {
                status.error.clone()
            };
            if let Some(error) = &status_error {
                participant.error = Some(error.clone());
            }
            if let Some(recovery) = participant.recovery.as_mut() {
                if recovery.phase != RecoveryPhase::Failed {
                    recovery.phase = RecoveryPhase::Opening;
                    recovery.operation_id = Some(status.operation_id);
                    recovery.operation_deadline.get_or_insert(now + RECOVERY_OPEN_TIMEOUT);
                    if status_error.is_some() {
                        recovery.error = status_error;
                    }
                }
            }
        } else {
            let open_in_flight = participant.recovery.as_ref().is_some_and(|recovery| {
                recovery.phase == RecoveryPhase::Opening
                    && recovery.operation_id.is_some()
                    && matches!(status.phase, PresentationPhase::Preparing | PresentationPhase::Starting | PresentationPhase::Shown)
            });
            if !open_in_flight {
                participant.pending = None;
                participant.inflight = None;
                if let Some(recovery) = participant.recovery.as_mut() {
                    if recovery.phase != RecoveryPhase::Failed {
                        recovery.phase = RecoveryPhase::WaitingMaterial;
                        recovery.operation_id = None;
                        recovery.operation_deadline = None;
                        if status.phase == PresentationPhase::Failed {
                            recovery.retry_at = Some(now + RECOVERY_RETRY_DELAY);
                        }
                        recovery.error = status.error.clone();
                    }
                }
            }
        }
        if participant.recovery.is_none()
            && active.local_ooxml
            && active.kind == Some(MaterialKind::PowerPoint)
            && participant.display_mode == DisplayMode::Native
        {
            participant.native_navigation.visual_phase_unknown = true;
            participant.native_navigation.last_outcome =
                Some("slide_observed_animation_unknown".into());
        }
        self.confirm_observed_restore_click();
        self.finish_active_if_closed();
        plan
    }

    fn apply_retired_status(
        &mut self,
        agent_id: &str,
        status: &PresentationStatus,
        trusted_session: bool,
    ) -> RetiredObservation {
        if !status.confirmed {
            return RetiredObservation::Ignored;
        }
        let key = (agent_id.to_string(), status.show_id);
        let Some(retired) = self.retired.get_mut(&key) else { return RetiredObservation::Ignored };
        let idle_without_file = status.phase == PresentationPhase::Idle && status.file.is_none();
        if !material_matches(&retired.material, status.file.as_ref()) && !idle_without_file {
            return RetiredObservation::Ignored;
        }
        let expected_material = (retired.material.sha256.as_str(), retired.material.size);
        if !session_matches(&mut retired.participant, status, trusted_session)
            || !apply_status(
                &mut retired.participant,
                status,
                MaterialKind::from_name(&retired.material.name),
                Some(expected_material),
            )
        {
            return RetiredObservation::Ignored;
        }
        match status.phase {
            PresentationPhase::Idle => {
                self.retired.remove(&key);
                self.retired_close_ops.remove(&key);
                RetiredObservation::AcceptedRelease
            }
            PresentationPhase::Failed => RetiredObservation::AcceptedFailed,
            _ => RetiredObservation::AcceptedNonTerminal,
        }
    }

    /// Автоматическое закрытие retired-показов Agent, исключённого из активной
    /// группы. Работает и во время закрытия активной группы: исключённый Agent
    /// мог переподключиться уже после отправки общего Close. Повтор в той же
    /// сессии допускается только после ограниченного числа неудачных отправок.
    pub fn retired_close_requests(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Vec<SlideCommand> {
        let active_ids: HashSet<String> = self
            .active
            .as_ref()
            .map(|active| active.participants.keys().cloned().collect())
            .unwrap_or_default();
        let mut pending = Vec::new();
        for ((agent_id, show_id), retired) in &self.retired {
            if retired.participant.agent_id == LOCAL_TARGET
                || active_ids.contains(agent_id)
                || !retired.participant.online
                || retired.participant.phase == PresentationPhase::Idle
            {
                continue;
            }
            let session_id = retired.participant.session_id;
            let key = (agent_id.clone(), *show_id);
            let sends = match self.retired_close_ops.get(&key) {
                Some(state) if state.session_id == session_id => {
                    if state.sends >= MAX_RETIRED_CLOSE_SENDS
                        || !state.retry_at.is_some_and(|deadline| now >= deadline)
                    {
                        continue;
                    }
                    state.sends.saturating_add(1)
                }
                _ => 1
            };
            pending.push((key, session_id, sends));
        }
        let mut commands = Vec::with_capacity(pending.len());
        for ((agent_id, show_id), session_id, sends) in pending {
            let operation_id = next_operation();
            let key = (agent_id.clone(), show_id);
            self.retired_close_ops.insert(key.clone(), RetiredCloseState {
                session_id,
                operation_id,
                sends,
                retry_at: None
            });
            if let Some(retired) = self.retired.get_mut(&key) {
                retired.participant.error = None;
            }
            commands.push(SlideCommand {
                agent_id,
                session_id,
                show_id,
                operation_id,
                position: ShowPosition::NotApplicable,
                click_index: None,
                absolute_click: false
            });
        }
        commands
    }

    /// Синхронная или асинхронная отправка Close retired-показу отклонена:
    /// разрешаем ограниченный повтор. После исчерпания попыток ошибка остаётся видимой,
    /// а повтор возможен явной командой закрытия.
    pub fn on_retired_close_failed(&mut self, command: &SlideCommand, now: Instant) {
        let key = (command.agent_id.clone(), command.show_id);
        let Some(state) = self.retired_close_ops.get_mut(&key) else { return };
        if state.session_id != command.session_id {
            return;
        }
        if command.operation_id != 0
            && state.operation_id != 0
            && state.operation_id != command.operation_id
        {
            return;
        }
        if state.sends >= MAX_RETIRED_CLOSE_SENDS {
            state.retry_at = None;
            if let Some(retired) = self.retired.get_mut(&key) {
                retired.participant.error.get_or_insert_with(|| {
                    "не удалось отправить Close; повторите закрытие вручную".into()
                });
            }
            if let Some(retired) = self.retired.get_mut(&key) {
                retired.participant.online = false;
                retired.participant.phase = PresentationPhase::Failed;
            }
        } else {
            state.retry_at = Some(now + RECOVERY_RETRY_DELAY);
        }
        self.finish_active_if_closed();
    }

    pub fn recovery_requests(&self) -> Vec<OpenCommand> {
        let Some(active) = self.active.as_ref() else { return Vec::new() };
        if active.closing {
            return Vec::new();
        }
        let target = active.target_slide.index();
        active.participants.values().filter(|participant| {
            participant.online
                && if active.kind == Some(MaterialKind::Video) {
                    participant.video_recovery.as_ref().is_some_and(|recovery| {
                        matches!(recovery.phase, VideoRecoveryPhase::WaitingStatus | VideoRecoveryPhase::WaitingMaterial)
                    })
                } else {
                    participant.recovery.as_ref().is_some_and(|recovery| recovery.phase == RecoveryPhase::WaitingMaterial)
                }
        }).map(|participant| OpenCommand {
            agent_id: participant.agent_id.clone(),
            session_id: participant.session_id,
            show_id: participant.show_id,
            operation_id: 0,
            intent_seq: active.intent_seq,
            file: active.material.clone(),
            display_mode: participant.display_mode,
            slide: target.filter(|_| participant.display_mode == DisplayMode::Pse),
            total_slides: active.total_slides
        }).collect()
    }

    /// Показать причину ожидания материала, не запуская второй Open.
    pub fn recovery_note_error(&mut self, agent_id: &str, error: String) {
        let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        else {
            return;
        };
        participant.error = Some(error.clone());
        if let Some(recovery) = participant.recovery.as_mut() {
            recovery.error = Some(error);
        }
    }

    pub fn recover_open(
        &mut self,
        request: &OpenCommand,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let mut plan = NavigationPlan::default();
        let Some(reconciliation) = self.reconciliation_plan(&request.agent_id, true, now) else {
            return plan;
        };
        let current = self.desired_state(&request.agent_id).is_some_and(|desired| {
            self.active.as_ref().and_then(|active| active.participants.get(&request.agent_id)).is_some_and(|participant| {
                let session_authority = self
                    .authorized
                    .get(&request.agent_id)
                    .is_none_or(|session_id| *session_id == participant.session_id);
                reconciliation.is_current(&desired, &participant.observed_state(session_authority))
            })
        });
        if !current
            || !reconciliation.permits_open(
                &request.agent_id,
                request.session_id,
                request.show_id,
                request.intent_seq,
                &request.file,
            )
        {
            if matches!(
                reconciliation.decision,
                ReconciliationDecision::ManualRecoveryRequired | ReconciliationDecision::RecoveryFailed
            ) {
                if let Some(participant) = self
                    .active
                    .as_mut()
                    .and_then(|active| active.participants.get_mut(&request.agent_id))
                {
                    participant.error = Some(reconciliation.reason.into());
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Failed;
                        recovery.operation_id = None;
                        recovery.retry_at = None;
                        recovery.operation_deadline = None;
                        recovery.error = Some(reconciliation.reason.into());
                    }
                    if let Some(recovery) = participant.video_recovery.as_mut() {
                        recovery.phase = VideoRecoveryPhase::Failed;
                        recovery.operation_id = None;
                        recovery.retry_at = None;
                        recovery.operation_deadline = None;
                        recovery.error = Some(reconciliation.reason.into());
                    }
                }
            }
            return plan;
        }
        let Some(active) = self.active.as_mut() else { return plan };
        if active.closing
            || active.intent_seq != request.intent_seq
            || !material_matches(&active.material, Some(&request.file))
        {
            return plan;
        }
        let target = active.target_slide.index();
        let total = active.total_slides;
        let Some(participant) = active.participants.get_mut(&request.agent_id) else { return plan };
        if !participant.online
            || participant.session_id != request.session_id
            || participant.show_id != request.show_id
            || participant.display_mode != request.display_mode
        {
            return plan;
        }
        let operation_id = next_operation();
        if active.kind == Some(MaterialKind::Video) {
            let Some(recovery) = participant.video_recovery.as_mut() else { return plan };
            if !matches!(recovery.phase, VideoRecoveryPhase::WaitingStatus | VideoRecoveryPhase::WaitingMaterial)
                || recovery.intent_seq != request.intent_seq
            {
                return plan;
            }
            recovery.phase = VideoRecoveryPhase::Opening;
            recovery.operation_id = Some(operation_id);
            recovery.attempts = recovery.attempts.saturating_add(1);
            recovery.retry_at = Some(now + RECOVERY_RETRY_DELAY);
            recovery.operation_deadline = Some(now + RECOVERY_OPEN_TIMEOUT);
            recovery.error = None;
            recovery.explicit = false;
        } else {
            let Some(recovery) = participant.recovery.as_mut() else { return plan };
            if recovery.phase != RecoveryPhase::WaitingMaterial || recovery.intent_seq != request.intent_seq {
                return plan;
            }
            recovery.phase = RecoveryPhase::Opening;
            recovery.operation_id = Some(operation_id);
            recovery.open_attempts = recovery.open_attempts.saturating_add(1);
            recovery.retry_at = None;
            recovery.operation_deadline = Some(now + RECOVERY_OPEN_TIMEOUT);
            recovery.error = None;
            recovery.explicit = false;
        }
        let mut command = request.clone();
        command.operation_id = operation_id;
        command.slide = target.filter(|_| request.display_mode == DisplayMode::Pse);
        command.total_slides = total;
        plan.open.push(command);
        plan
    }

    pub fn recovery_action_current(&self, command: &OpenCommand) -> bool {
        self.active.as_ref().is_some_and(|active| {
            !active.closing
                && active.intent_seq == command.intent_seq
                && active.material.sha256 == command.file.sha256
                && active.participants.get(&command.agent_id).is_some_and(|participant| {
                    participant.online
                        && participant.session_id == command.session_id
                        && participant.show_id == command.show_id
                        && if active.kind == Some(MaterialKind::Video) {
                            participant.video_recovery.as_ref().is_some_and(|recovery| {
                                recovery.phase == VideoRecoveryPhase::Opening
                                    && recovery.operation_id == Some(command.operation_id)
                            })
                        } else {
                            participant.recovery.as_ref().is_some_and(|recovery| {
                                recovery.phase == RecoveryPhase::Opening && recovery.operation_id == Some(command.operation_id)
                            })
                        }
                })
        })
    }

    pub fn recovery_open_matches(&self, agent_id: &str, session_id: u64, show_id: u64, operation_id: u64) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.participants.get(agent_id).is_some_and(|participant| {
                participant.session_id == session_id
                    && participant.show_id == show_id
                    && if active.kind == Some(MaterialKind::Video) {
                        participant.video_recovery.as_ref().is_some_and(|recovery| {
                            recovery.phase == VideoRecoveryPhase::Opening
                                && recovery.operation_id == Some(operation_id)
                        })
                    } else {
                        participant.recovery.as_ref().is_some_and(|recovery| {
                            recovery.phase == RecoveryPhase::Opening && recovery.operation_id == Some(operation_id)
                        })
                    }
            })
        })
    }

    /// Наблюдение интерактивной навигации локального Native PowerPoint.
    /// Текущий показ сначала обновляет фактическую позицию участника; новая
    /// цель группы создаётся только для самостоятельного изменения после
    /// установки базовой позиции, без обратного Goto локальному Controller.

    fn finish_active_if_closed(&mut self) {
        let Some(active) = self.active.as_mut() else { return };
        if !active.closing {
            return;
        }
        let material = active.material.clone();
        let unconfirmed: Vec<String> = active
            .participants
            .values()
            .filter(|participant| {
                participant.phase != PresentationPhase::Idle
                    && participant.phase == PresentationPhase::Failed
            })
            .map(|participant| participant.agent_id.clone())
            .collect();
        for agent_id in unconfirmed {
            let Some(mut participant) = active.participants.remove(&agent_id) else { continue };
            participant.online = false;
            participant.pending = None;
            participant.inflight = None;
            participant.display_transition = None;
            participant.recovery = None;
            participant.video_recovery = None;
            participant.error.get_or_insert_with(|| {
                "закрытие показа не подтверждено Agent".into()
            });
            let key = (agent_id, participant.show_id);
            self.retired_close_ops.remove(&key);
            self.retired.insert(
                key,
                RetiredShow {
                    material: material.clone(),
                    participant,
                },
            );
        }
        // Локальный Idle не является намерением оператора завершить группу.
        // Активное мероприятие снимается только после явного Close либо замены.
        // Unconfirmed ресурсы остаются в retired и не блокируют следующий Start.
        let retired_pending = self.retired.values().any(|retired| {
            retired.participant.online
                && retired.participant.phase != PresentationPhase::Idle
        });
        if !retired_pending
            && active.participants.values().all(|participant| {
                participant.phase == PresentationPhase::Idle && participant.recovery.is_none()
            })
        {
            self.active = None;
        }
    }

    pub fn on_close_timeout(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        error: String,
    ) {
        let Some(active) = self.active.as_mut() else { return };
        if !active.closing {
            return;
        }
        let Some(participant) = active.participants.get_mut(agent_id) else { return };
        if participant.session_id != session_id || participant.show_id != show_id {
            return;
        }
        participant.phase = PresentationPhase::Failed;
        participant.online = false;
        participant.error = Some(error);
        presentator_diagnostics::jlog!(
            "[ShowCoordinator] CLOSE_UNCONFIRMED agent={agent_id} show={show_id} group={}",
            active.group_id
        );
        self.finish_active_if_closed();
    }

    pub fn on_open_error(&mut self, agent_id: &str, session_id: u64, show_id: u64, error: String) {
        self.apply_open_error(agent_id, session_id, show_id, None, error);
    }

    pub fn on_recovery_open_error(&mut self, agent_id: &str, session_id: u64, show_id: u64, operation_id: u64, error: String) {
        self.apply_open_error(agent_id, session_id, show_id, Some(operation_id), error);
    }

    fn apply_open_error(&mut self, agent_id: &str, session_id: u64, show_id: u64, operation_id: Option<u64>, error: String) {
        let Some(active) = self.active.as_mut() else { return;
        };
        let video = active.kind == Some(MaterialKind::Video);
        let Some(participant) = active.participants.get_mut(agent_id) else { return;
        };
        if participant.session_id != session_id || participant.show_id != show_id {
            return;
        }
        if participant.recovery.as_ref().is_some_and(|recovery| {
            recovery.terminal_conflict || (recovery.phase == RecoveryPhase::Failed && operation_id.is_none())
        }) {
            return;
        }
        if participant.recovery.as_ref().is_some_and(|recovery| {
            operation_id.is_some_and(|operation_id| recovery.operation_id != Some(operation_id))
        }) {
            return;
        }
        if video {
            if let Some(recovery) = participant.video_recovery.as_mut() {
                if operation_id.is_some_and(|operation_id| {
                    recovery.operation_id.is_some_and(|current| current != operation_id)
                }) {
                    return;
                }
                recovery.phase = VideoRecoveryPhase::Failed;
                recovery.operation_id = None;
                recovery.operation_deadline = None;
                recovery.error = Some(error.clone());
            }
        }
        participant.phase = PresentationPhase::Failed;
        participant.pending = None;
        participant.inflight = None;
        participant.focus = PresentationFocus::NotApplicable;
        participant.error = Some(error.clone());
        if let Some(recovery) = participant.recovery.as_mut() {
            recovery.operation_id = None;
            recovery.operation_deadline = None;
            recovery.error = Some(error);
            if recovery.open_attempts < MAX_RECOVERY_OPENS {
                recovery.phase = RecoveryPhase::WaitingMaterial;
                recovery.retry_at = Some(Instant::now() + RECOVERY_RETRY_DELAY);
            } else {
                recovery.phase = RecoveryPhase::Failed;
                recovery.retry_at = None;
            }
        }
    }

    pub fn on_reject(&mut self, agent_id: &str, session_id: u64, operation_id: u64, error: String) {
        let Some(active) = self.active.as_mut() else { return;
        };
        let Some(participant) = active.participants.get_mut(agent_id) else { return;
        };
        if participant.session_id != session_id {
            return;
        }
        if let Some(pending) = participant.pending.as_mut() {
            if pending.operation_id == operation_id {
                if pending.absolute_click {
                    participant.semantic_clicks.clear();
                }
                pending.error = Some(error.clone());
                if participant.inflight.is_some_and(|(id, _)| id == operation_id) {
                    participant.inflight = None;
                }
                if participant.recovery.as_ref().is_some_and(|recovery| {
                    recovery.phase == RecoveryPhase::Navigating && recovery.operation_id == Some(operation_id)
                }) {
                    participant.recovery.as_mut().expect("checked").phase = RecoveryPhase::Failed;
                    participant.recovery.as_mut().expect("checked").error = Some(error);
                }
            }
        }
    }

    pub fn remove_agent(&mut self, agent_id: &str) {
        if self.chairman.as_ref().is_some_and(|chairman| chairman.agent_id == agent_id)
            || self
                .chairman_transfer
                .as_ref()
                .is_some_and(|transfer| transfer.candidate == agent_id)
        {
            self.abort_chairman_control("председатель удалён из участников");
        }
        self.authorized.remove(agent_id);
        self.cancel_native_actions("agent removed", Some(agent_id));
        self.selected_targets.remove(agent_id);
        self.restore_operations.remove(agent_id);
        if let Some(active) = self.active.as_mut() {
            active.participants.remove(agent_id);
            if active.participants.is_empty() {
                self.active = None;
            }
        }
        self.retired.retain(|(id, _), _| id != agent_id);
        self.retired_close_ops.retain(|(id, _), _| id != agent_id);
    }

    pub fn on_offline(&mut self, agent_id: &str, session_id: u64) {
        // Поздний Offline старой сессии не должен отменять операции нового
        // подключения. Для активной группы приоритет имеет participant.session_id.
        let offline_is_current = self
            .active
            .as_ref()
            .and_then(|active| active.participants.get(agent_id))
            .map_or_else(
                || self.authorized.get(agent_id) == Some(&session_id),
                |participant| participant.session_id == session_id,
            );
        if offline_is_current {
            self.cancel_native_actions("agent offline", Some(agent_id));
            self.cancel_pending_media("agent_offline", Some(agent_id));
        }
        let authority = self.chairman.as_ref().is_some_and(|chairman| {
            chairman.agent_id == agent_id && chairman.session_id == session_id
        });
        let candidate = self.chairman_transfer.as_ref().is_some_and(|transfer| {
            transfer.candidate == agent_id && transfer.session_id == session_id
        });
        if authority || candidate {
            self.abort_chairman_control("председатель потерял связь");
        }
        if self.chairman_revocation.as_ref().is_some_and(|pending| pending.0 == agent_id && pending.1 == session_id) {
            self.chairman_revocation = None;
        }
        if let Some(active) = self.active.as_mut() {
            if let Some(participant) = active.participants.get_mut(agent_id) {
                if participant.session_id == session_id {
                    participant.online = false;
                    participant.pending_media.clear();
                    if let Some(pending) = participant.pending.as_mut() {
                        pending.error = Some("соединение прервано до подтверждения перехода".into());
                    }
                }
            }
            // 6.6.3: уход обязательного получателя делает групповой Seek
            // недоказуемым сразу, не дожидаясь общего timeout.
            if let Some(seek) = active.video_seek.as_mut() {
                if let Some(recipient) = seek.recipients.get(agent_id) {
                    if recipient.session_id == session_id && !recipient.confirmed {
                        seek.mark_failed(format!(
                            "{agent_id}: соединение прервано до подтверждения перемотки"
                        ));
                    }
                }
            }
        }
        for retired in self.retired.values_mut() {
            if retired.participant.agent_id == agent_id && retired.participant.session_id == session_id {
                retired.participant.online = false;
            }
        }
    }

    pub fn expire(&mut self, now: Instant) {
        let Some(active) = self.active.as_mut() else { return;
        };
        for participant in active.participants.values_mut() {
            if let Some(pending) = participant.pending.as_mut() {
                if now >= pending.deadline && pending.error.is_none() {
                    if pending.absolute_click {
                        participant.semantic_clicks.clear();
                    }
                    pending.error = Some(if pending.accepted {
                        "фактическая позиция не подтверждена вовремя".into()
                    } else {
                        "Agent не подтвердил приём перехода".into()
                    });
                    if participant.recovery.as_ref().is_some_and(|recovery| {
                        recovery.phase == RecoveryPhase::Navigating && recovery.operation_id == Some(pending.operation_id)
                    }) {
                        let recovery = participant.recovery.as_mut().expect("checked");
                        recovery.phase = RecoveryPhase::Failed;
                        recovery.error = pending.error.clone();
                    }
                }
            }
            let recovery_expired = participant.recovery.as_ref().is_some_and(|recovery| {
                matches!(recovery.phase, RecoveryPhase::Opening | RecoveryPhase::Closing)
                    && recovery.operation_deadline.is_some_and(|deadline| now >= deadline)
            });
            if recovery_expired {
                let closing = participant.recovery.as_ref().is_some_and(|recovery| recovery.phase == RecoveryPhase::Closing);
                let error = if closing {
                    "Recovery Close прежнего player не подтверждён за 45 с; новый Open не отправлен".to_string()
                } else {
                    "Recovery Opening не завершился за 120 с; повторный Open не отправлен".to_string()
                };
                participant.phase = PresentationPhase::Failed;
                participant.pending = None;
                participant.inflight = None;
                participant.error = Some(error.clone());
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.phase = RecoveryPhase::Failed;
                    recovery.operation_id = None;
                    recovery.operation_deadline = None;
                    recovery.retry_at = None;
                    recovery.error = Some(error);
                }
            }
            let video_expired = participant.video_recovery.as_ref().is_some_and(|recovery| {
                recovery.phase == VideoRecoveryPhase::Opening
                    && recovery.operation_deadline.is_some_and(|deadline| now >= deadline)
            });
            if video_expired {
                let error = "VideoRecovery Opening не завершился за 120 с; повторный Open не отправлен".to_string();
                participant.phase = PresentationPhase::Failed;
                participant.error = Some(error.clone());
                if let Some(recovery) = participant.video_recovery.as_mut() {
                    recovery.phase = VideoRecoveryPhase::Failed;
                    recovery.operation_id = None;
                    recovery.operation_deadline = None;
                    recovery.retry_at = None;
                    recovery.error = Some(error);
                }
            }
        }
        if let Some(seek) = active.video_seek.as_mut() {
            seek.expire(now);
        }
        let close_expired = active.closing
            && active
                .close_deadline
                .is_some_and(|deadline| now >= deadline);
        let expired: Vec<(String, u64, u64)> = if close_expired {
            active
                .participants
                .values()
                .filter(|participant| participant.phase != PresentationPhase::Idle)
                .map(|participant| {
                    (
                        participant.agent_id.clone(),
                        participant.session_id,
                        participant.show_id,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        for (agent_id, session_id, show_id) in expired {
            self.on_close_timeout(
                &agent_id,
                session_id,
                show_id,
                "закрытие показа не подтверждено Agent за 45 с".into(),
            );
        }
        self.finish_active_if_closed();
        self.expire_native_actions(now);
        let expired: Vec<u64> = self.active.as_ref().map_or_else(Vec::new, |active| {
            active
                .local_navigation
                .iter()
                .filter(|intent| now >= intent.deadline)
                .map(|intent| intent.effect_id)
                .collect()
        });
        for effect_id in expired {
            self.cancel_local_navigation(effect_id, NavigationOutcome::Unconfirmed);
        }
    }

    fn expire_native_actions(&mut self, now: Instant) {
        loop {
            let Some(active) = self.active.as_mut() else { return };
            let Some(index) = active
                .native_actions
                .iter()
                .position(|tracking| now >= tracking.deadline)
            else {
                return;
            };
            let tracking = active.native_actions[index].clone();
            unconfirm_native_action(active, index, now);
            jlog!(
                "[ShowCoordinator] NATIVE_NAV_ACTION_EXPIRED action={:?} operation={} agent={} result=unknown action_repeated=false",
                tracking.action,
                tracking.operation_id,
                tracking.authority_agent
            );
        }
    }

    /// Отменить ожидания, которые больше не могут быть подтверждены
    /// (offline/reconnect/authority change). Само действие не повторяется.
    fn cancel_native_actions(&mut self, reason: &str, agent_id: Option<&str>) {
        loop {
            let Some(active) = self.active.as_mut() else { return };
            let Some(index) = active.native_actions.iter().position(|tracking| {
                agent_id.is_none_or(|id| tracking.authority_agent == id)
            }) else {
                return;
            };
            let tracking = active.native_actions[index].clone();
            finish_native_action(active, index, NativeActionResult::Cancelled, Instant::now());
            active.native_action_outcome = Some(format!(
                "NativeAction {:?} operation={} agent={} отменено: {reason}",
                tracking.action, tracking.operation_id, tracking.authority_agent
            ));
            if let Some(intent) = tracking.navigation_intent_id {
                refresh_navigation_synchronization(active, intent);
            }
            jlog!(
                "[ShowCoordinator] NATIVE_NAV_ACTION_CANCELLED action={:?} operation={} agent={} reason={reason}",
                tracking.action,
                tracking.operation_id,
                tracking.authority_agent
            );
        }
    }

    pub fn sync_summary(&self) -> Option<(usize, usize)> {
        let active = self.active.as_ref()?;
        let total = active.participants.len();
        let synced = active
            .participants
            .values()
            .filter(|participant| {
                participant.state_in_group(active) == SlideSyncState::Synchronized
            })
            .count();
        Some((synced, total))
    }

    /// 8.9.9: одна компактная строка состояния группы вместо перечисления
    /// всех Agent. Подробности остаются в таблице устройств и диагностике.
    pub fn compact_group_status(&self) -> Option<String> {
        let active = self.active.as_ref()?;
        let total = active.participants.len();
        if total == 0 {
            return None;
        }
        if active.closing {
            let confirmed = active
                .participants
                .values()
                .filter(|participant| participant.phase == PresentationPhase::Idle)
                .count();
            return Some(format!("Завершение: {confirmed}/{total}"));
        }
        let mut shown = 0usize;
        let mut preparing = 0usize;
        let mut failed = 0usize;
        let mut offline = 0usize;
        let mut errors = 0usize;
        for participant in active.participants.values() {
            if !participant.online {
                offline += 1;
                continue;
            }
            match participant.phase {
                PresentationPhase::Shown => shown += 1,
                PresentationPhase::Preparing | PresentationPhase::Starting => preparing += 1,
                PresentationPhase::Failed => failed += 1,
                PresentationPhase::Closing | PresentationPhase::Idle => {}
            }
            if participant.error.is_some() || participant.last_status_error.is_some() {
                errors += 1;
            }
        }
        errors = errors.max(failed);
        let mut text = if preparing > 0 {
            format!("Подготовка: {shown}/{total}")
        } else if shown == total && errors == 0 && offline == 0 {
            format!("Показ открыт: {total}/{total}")
        } else {
            format!("Открыто: {shown}/{total}")
        };
        if errors > 0 {
            text.push_str(&format!(" · Ошибок: {errors}"));
        }
        if offline > 0 {
            text.push_str(&format!(" · Недоступно: {offline}"));
        }
        Some(text)
    }
}

fn update_video_seek_status(
    seek: &mut VideoSeekState,
    agent_id: &str,
    status: &PresentationStatus,
    now: Instant
) {
    if seek.phase != VideoSeekPhase::Pending {
        return;
    }
    if now >= seek.deadline {
        seek.expire(now);
        return;
    }
    let target = seek.target;
    let fail = {
        let Some(recipient) = seek.recipients.get_mut(agent_id) else {
            return;
        };
        if status.session_id != recipient.session_id || status.show_id != recipient.show_id {
            let error = "сессия или show_id изменились до подтверждения перемотки".to_string();
            recipient.error = Some(error.clone());
            Some(error)
        } else if matches!(
            status.phase,
            PresentationPhase::Failed | PresentationPhase::Closing | PresentationPhase::Idle
        ) {
            let error = status.error.clone().unwrap_or_else(|| {
                format!("показ видео перешёл в {:?} до подтверждения перемотки", status.phase)
            });
            recipient.error = Some(error.clone());
            Some(error)
        } else if let Some(video) = status.video.as_ref() {
            if video.show_id != 0 && video.show_id != recipient.show_id {
                let error = format!(
                    "show_id видео изменился: {} -> {}",
                    recipient.show_id, video.show_id
                );
                recipient.error = Some(error.clone());
                Some(error)
            } else if video.generation != recipient.generation {
                let error = format!(
                    "поколение VideoRuntime изменилось: {} -> {}",
                    recipient.generation, video.generation
                );
                recipient.error = Some(error.clone());
                Some(error)
            } else if status.operation_id == recipient.operation_id
                && video.seek_operation_id != recipient.operation_id
                && status.error.is_some()
            {
                let error = status.error.clone().unwrap_or_default();
                recipient.error = Some(error.clone());
                Some(error)
            } else {
                recipient.observed_operation = Some(video.seek_operation_id);
                if video.seek_operation_id > recipient.operation_id {
                    let error = format!(
                        "перемотка {} заменена более новой командой {}",
                        recipient.operation_id, video.seek_operation_id
                    );
                    recipient.error = Some(error.clone());
                    Some(error)
                } else {
                    if video.seek_operation_id == recipient.operation_id {
                        if let Some(position) =
                            video.position.filter(|position| position.is_finite())
                        {
                            recipient.position = Some(position);
                            if (position - target).abs() <= VIDEO_SEEK_POSITION_TOLERANCE {
                                recipient.confirmed = true;
                            }
                        }
                    }
                    None
                }
            }
        } else {
            None
        }
    };
    if let Some(error) = fail {
        seek.mark_failed(error);
    } else if seek.recipients.values().all(|recipient| recipient.confirmed) {
        seek.phase = VideoSeekPhase::Confirmed;
        seek.error = None;
        jlog!(
            "[ShowCoordinator] VIDEO_SEEK_CONFIRMED target={:.3} recipients={}",
            seek.target,
            seek.recipients.len()
        );
    } else if now >= seek.deadline {
        seek.expire(now);
    }
}

fn video_participant_healthy(active: &ActiveShow, participant: &Participant) -> bool {
    participant.online
        && !participant.locally_closed
        && participant.phase == PresentationPhase::Shown
        && participant.actual_show_id == Some(participant.show_id)
        && participant.actual_material.as_ref().is_some_and(|file| {
            file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                && file.size == active.material.size
        })
        && participant.video.status.as_ref().is_some_and(|video| {
            !matches!(
                video.state,
                presentator_fleet::protocol::VideoPhase::Preparing
                    | presentator_fleet::protocol::VideoPhase::Failed
                    | presentator_fleet::protocol::VideoPhase::Closing
                    | presentator_fleet::protocol::VideoPhase::Closed
            ) && (video.material_sha256.is_empty()
                || video
                    .material_sha256
                    .eq_ignore_ascii_case(&active.material.sha256))
        })
}

fn video_restore_detail(
    state: Option<presentator_fleet::protocol::VideoPhase>,
    local: bool
) -> String {
    use presentator_fleet::protocol::VideoPhase;
    match state {
        Some(VideoPhase::Playing) => {
            "Исправное видео продолжает воспроизводиться; перезапуск не выполнялся".into()
        }
        Some(VideoPhase::Paused) => {
            "Пауза сохранена; автоматическое продолжение не выполнялось".into()
        }
        Some(VideoPhase::Stopped) => {
            "Видео остановлено; ожидается явный запуск оператора".into()
        }
        Some(VideoPhase::Ended) => {
            "Видео завершено; автоматический повтор не выполнялся".into()
        }
        Some(VideoPhase::Ready) | Some(VideoPhase::Preparing) | None => {
            if local {
                "Локальный видеопроигрыватель подготовлен и ожидает запуска".into()
            } else {
                "Видео подготовлено и ожидает явного запуска".into()
            }
        }
        Some(other) => format!("Состояние видео: {}", other.label())
    }
}

fn ooxml_sync_participant_ready(
    active: &ActiveShow,
    participant: &Participant,
    target_click: Option<i32>,
) -> bool {
    participant.online
        && participant.phase == PresentationPhase::Shown
        && participant.actual_show_id == Some(participant.show_id)
        && participant.actual_display_mode == Some(participant.display_mode)
        && participant.actual_material.as_ref().is_some_and(|file| {
            file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                && file.size == active.material.size
        })
        && active.target_slide.index().is_some_and(|slide| {
            participant.current_position == Some(ShowPosition::Indexed(slide))
        })
        && target_click.is_none_or(|click| participant.current_click == Some(click))
        && participant.pending.is_none()
        && participant.inflight.is_none()
        && participant.native_navigation.inflight.is_none()
        && !active.native_actions.iter().any(|tracking| tracking.authority_agent == participant.agent_id)
        && participant.recovery.is_none()
        && participant.display_transition.is_none()
        && participant.last_status_error.is_none()
}

fn restore_position_confirmed(active: &ActiveShow, participant: &Participant) -> bool {
    match active.target_slide {
        ShowPosition::Indexed(slide) => {
            let click = if participant.animation_sync
                && participant.display_mode == DisplayMode::Native
            {
                if active.local_ooxml {
                    ooxml_recovery_click(active, participant)
                } else {
                    active.target_click
                }
            } else {
                None
            };
            participant.position_matches(slide, click)
        }
        ShowPosition::Single => participant.current_position == Some(ShowPosition::Single),
        ShowPosition::NotApplicable => false,
    }
}

fn restore_participant_ready(active: &ActiveShow, participant: &Participant) -> bool {
    participant.online
        && participant.phase == PresentationPhase::Shown
        && participant.actual_show_id == Some(participant.show_id)
        && participant.actual_display_mode == Some(participant.display_mode)
        && participant.actual_material.as_ref().is_some_and(|file| {
            file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                && file.size == active.material.size
        })
        && restore_position_confirmed(active, participant)
        && participant.pending.is_none()
        && participant.inflight.is_none()
        && participant.recovery.is_none()
        && participant.display_transition.is_none()
        && participant.last_status_error.is_none()
}

fn desired_projection(
    runtime_instance: u64,
    reset_epoch: u64,
    active: &ActiveShow,
    participant: &AgentSession,
) -> DesiredShowState {
    let animation = if active.kind != Some(MaterialKind::PowerPoint) {
        AnimationGoal::NotApplicable
    } else if active.local_ooxml && participant.display_mode == DisplayMode::Native {
        ooxml_recovery_click(active, participant)
            .map(AnimationGoal::NativeClick)
            .unwrap_or(AnimationGoal::Unknown)
    } else if participant.display_mode == DisplayMode::Native {
        active
            .target_click
            .filter(|_| participant.animation_sync)
            .map(AnimationGoal::NativeClick)
            .unwrap_or(AnimationGoal::SlideOnly)
    } else {
        // PSE semantic step не восстанавливается автоматическим replay.
        AnimationGoal::SlideOnly
    };
    DesiredShowState {
        runtime_instance,
        agent_id: participant.agent_id.clone(),
        group_id: active.group_id,
        show_id: participant.show_id,
        material: active.material.clone(),
        material_kind: active.kind,
        position: active.target_slide,
        semantic_step: (participant.display_mode == DisplayMode::Pse)
            .then_some(active.target_click)
            .flatten(),
        animation,
        display_mode: participant.display_mode,
        participates: true,
        intent: if active.closing { ShowIntent::Close } else { ShowIntent::Open },
        recovery: if participant.locally_closed && participant.recovery.is_none() {
            RecoveryPermission::ExplicitOnly
        } else {
            RecoveryPermission::Automatic
        },
        intent_revision: active.intent_seq,
        reset_epoch,
    }
}

fn begin_return(participant: &mut Participant, intent_seq: u64) {
    if participant.recovery.as_ref().is_some_and(|recovery| recovery.phase != RecoveryPhase::Failed) {
        return;
    }
    let mut recovery = RecoveryState::new(participant.session_id, intent_seq);
    recovery.phase = RecoveryPhase::WaitingMaterial;
    participant.recovery = Some(recovery);
    participant.pending = None;
    participant.inflight = None;
    participant.error = None;
}

impl ShowCoordinator {
    fn presentation_session_mut(
        &mut self,
        agent_id: &str,
        show_id: u64,
    ) -> Option<&mut AgentSession> {
        if let Some(retired) = self.retired.get_mut(&(agent_id.to_string(), show_id)) {
            return Some(&mut retired.participant);
        }
        self.active
            .as_mut()?
            .participants
            .get_mut(agent_id)
    }

    pub(crate) fn track_presentation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
        kind: crate::agent_session::PendingPresentationKind,
        result_deadline: Instant,
    ) -> Result<(), String> {
        self.presentation_session_mut(agent_id, show_id)
            .ok_or_else(|| format!("Agent {agent_id} не участвует в показе {show_id}"))?
            .track_presentation(session_id, show_id, operation_id, kind, result_deadline)
    }

    pub(crate) fn cancel_presentation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> bool {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
            .filter(|participant| {
                participant.matches_presentation(session_id, show_id, operation_id)
            })
        {
            return participant.cancel_presentation(session_id, show_id, operation_id);
        }
        self.retired
            .values_mut()
            .find(|retired| {
                retired.participant.agent_id == agent_id
                    && retired.participant.matches_presentation(
                        session_id,
                        show_id,
                        operation_id,
                    )
            })
            .is_some_and(|retired| {
                retired
                    .participant
                    .cancel_presentation(session_id, show_id, operation_id)
            })
    }

    #[cfg(test)]
    pub(crate) fn complete_presentation(&mut self, status: &PresentationStatus, agent_id: &str) -> bool {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
            .filter(|participant| {
                participant.matches_presentation(
                    status.session_id,
                    status.show_id,
                    status.operation_id,
                )
            })
        {
            return participant.complete_presentation(status);
        }
        self.retired
            .values_mut()
            .find(|retired| {
                retired.participant.agent_id == agent_id
                    && retired.participant.matches_presentation(
                        status.session_id,
                        status.show_id,
                        status.operation_id,
                    )
            })
            .is_some_and(|retired| retired.participant.complete_presentation(status))
    }

    pub(crate) fn reject_presentation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
        error: String,
        now: Instant,
    ) -> bool {
        let kind = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
            .and_then(|participant| {
                participant.reject_presentation(session_id, show_id, operation_id)
            })
            .or_else(|| {
                self.retired
                    .values_mut()
                    .filter(|retired| retired.participant.agent_id == agent_id)
                    .find_map(|retired| {
                        retired
                            .participant
                            .reject_presentation(session_id, show_id, operation_id)
                    })
            });
        let Some(kind) = kind else { return false };
        match kind {
            PendingPresentationKind::Open => {
                let transition_open = self.active.as_ref().is_some_and(|active| {
                    active.participants.get(agent_id).is_some_and(|participant| {
                        participant.display_transition.as_ref().is_some_and(|transition| {
                            transition.phase == DisplayTransitionPhase::OpeningNew
                                && transition.new_show_id == show_id
                                && transition.open_operation == operation_id
                        })
                    })
                });
                if transition_open {
                    self.fail_transition(agent_id, error);
                } else if self.recovery_open_matches(agent_id, session_id, show_id, operation_id) {
                    self.on_recovery_open_error(
                        agent_id,
                        session_id,
                        show_id,
                        operation_id,
                        error,
                    );
                } else {
                    self.apply_open_error(
                        agent_id,
                        session_id,
                        show_id,
                        Some(operation_id),
                        error,
                    );
                }
            }
            PendingPresentationKind::Close => {
                let transition_close = self.active.as_ref().is_some_and(|active| {
                    active.participants.get(agent_id).is_some_and(|participant| {
                        participant.display_transition.as_ref().is_some_and(|transition| {
                            transition.phase == DisplayTransitionPhase::ClosingOld
                                && transition.old_show_id == show_id
                                && transition.close_operation == operation_id
                        })
                    })
                });
                if transition_close {
                    self.transition_close_failed(agent_id, error);
                } else {
                    let command = SlideCommand {
                        agent_id: agent_id.to_string(),
                        session_id,
                        show_id,
                        operation_id,
                        position: ShowPosition::NotApplicable,
                        click_index: None,
                        absolute_click: false,
                    };
                    self.on_retired_close_failed(&command, now);
                    self.on_close_timeout(
                        agent_id,
                        session_id,
                        show_id,
                        format!("Close отклонён; освобождение ресурса не подтверждено: {error}"),
                    );
                }
            }
        }
        true
    }

    pub(crate) fn expire_pending_presentations(
        &mut self,
        now: Instant,
    ) -> Vec<crate::agent_session::ExpiredPresentation> {
        let mut expired = self.active.as_mut().map_or_else(Vec::new, |active| {
            active
                .participants
                .values_mut()
                .flat_map(|participant| participant.expire_presentations(now))
                .collect()
        });
        expired.extend(
            self.retired
                .values_mut()
                .flat_map(|retired| retired.participant.expire_presentations(now)),
        );
        expired
    }

    pub(crate) fn pending_presentation_count(&self) -> usize {
        self.active
            .as_ref()
            .map(|active| {
                active
                    .participants
                    .values()
                    .map(AgentSession::pending_presentation_count)
                    .sum::<usize>()
            })
            .unwrap_or(0)
            + self
                .retired
                .values()
                .map(|retired| retired.participant.pending_presentation_count())
                .sum::<usize>()
    }

    pub(crate) fn clear_pending_presentations(&mut self) {
        if let Some(active) = self.active.as_mut() {
            for participant in active.participants.values_mut() {
                participant.clear_presentations();
            }
        }
        for retired in self.retired.values_mut() {
            retired.participant.clear_presentations();
        }
    }

    fn invalidate_stale_network_pending(&mut self, agent_id: &str, session_id: u64) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.invalidate_stale_network_pending(session_id);
        }
        for retired in self
            .retired
            .values_mut()
            .filter(|retired| retired.participant.agent_id == agent_id)
        {
            retired
                .participant
                .invalidate_stale_network_pending(session_id);
        }
    }

    pub(crate) fn open_dispatch_failed(&mut self, command: &OpenCommand, error: String) {
        let transition = self.active.as_ref().is_some_and(|active| {
            active.participants.get(&command.agent_id).is_some_and(|participant| {
                participant.display_transition.as_ref().is_some_and(|transition| {
                    transition.open_operation == command.operation_id
                })
            })
        });
        if transition {
            self.fail_transition(&command.agent_id, error);
        } else if self.recovery_open_matches(
            &command.agent_id,
            command.session_id,
            command.show_id,
            command.operation_id,
        ) {
            self.on_recovery_open_error(
                &command.agent_id,
                command.session_id,
                command.show_id,
                command.operation_id,
                error,
            );
        } else {
            self.apply_open_error(
                &command.agent_id,
                command.session_id,
                command.show_id,
                Some(command.operation_id),
                error,
            );
        }
    }
}

pub(crate) fn same_material(material: &FileMeta, status_file: Option<&FileMeta>) -> bool {
    status_file.is_some_and(|file| material.sha256.eq_ignore_ascii_case(&file.sha256))
}

fn session_matches(participant: &mut Participant, status: &PresentationStatus, trusted_session: bool) -> bool {
    if participant.session_id == status.session_id {
        return true;
    }
    if !status.confirmed {
        return false;
    }
    if !trusted_session && participant.online {
        return false;
    }
    participant.session_id = status.session_id;
    participant.state_seq = 0;
    participant.observation_confirmed = false;
    participant.semantic_clicks.clear();
    participant.pending = None;
    participant.pending_media.clear();
    participant.inflight = None;
    participant.error = None;
    true
}

fn update_total(group_total: &mut Option<u32>, kind: Option<MaterialKind>, participant: &mut Participant, status: &PresentationStatus) {
    // Video/Image не имеют группы слайдов; даже если старый Agent прислал
    // total для совместимости, он не становится desired slide state.
    if !matches!(kind, Some(MaterialKind::PowerPoint | MaterialKind::Pdf)) {
        return;
    }
    let Some(total) = status.total_slides else { return };
    if group_total.is_some_and(|current| current != total) {
        participant.error = Some(if kind == Some(MaterialKind::Pdf) {
            "количество страниц на устройствах не совпадает".into()
        } else {
            "количество слайдов на устройствах не совпадает".into()
        });
    } else {
        *group_total = Some(total);
    }
}

fn apply_status(
    participant: &mut Participant,
    status: &PresentationStatus,
    kind: Option<MaterialKind>,
    expected_material: Option<(&str, u64)>,
) -> bool {
    if status.state_seq != 0 && participant.state_seq > status.state_seq {
        return false;
    }
    // Изображение — одиночный материал. Его Shown подтверждает Single, а не
    // выдуманный индекс 1; отсутствие номера слайда не делает показ рассинхронным.
    let current_position = if kind == Some(MaterialKind::Image) {
        (status.phase == PresentationPhase::Shown && status.confirmed).then_some(ShowPosition::Single)
    } else {
        status.current_slide.map(ShowPosition::Indexed)
    };
    participant.state_seq = status.state_seq.max(participant.state_seq);
    participant.phase = status.phase;
    participant.actual_display_mode =
        (status.phase != PresentationPhase::Idle).then_some(status.display_mode);
    participant.online = status.confirmed;
    participant.observation_confirmed = status.confirmed;
    let previous_position = participant.current_position;
    participant.current_position = current_position;
    if previous_position != current_position {
        participant.current_media = None;
        participant.pending_media.clear();
    }
    if kind == Some(MaterialKind::PowerPoint) && status.display_mode == DisplayMode::Native {
        participant.current_click = status.click_index;
        participant.current_click_count = status.click_count;
        participant.current_media = status.media.clone();
        participant.current_semantic_step = None;
        participant.current_semantic_step_count = None;
        participant.current_semantic_animation_running = None;
    } else {
        participant.current_click = None;
        participant.current_click_count = None;
        participant.current_media = (status.display_mode == DisplayMode::Pse)
            .then_some(status.media.clone())
            .flatten();
        participant.current_semantic_step = (status.display_mode == DisplayMode::Pse)
            .then_some(status.semantic_step)
            .flatten();
        participant.current_semantic_step_count = (status.display_mode == DisplayMode::Pse)
            .then_some(status.semantic_step_count)
            .flatten();
        participant.current_semantic_animation_running = (status.display_mode == DisplayMode::Pse)
            .then_some(status.semantic_animation_running)
            .flatten();
    }
    participant.total_slides = status.total_slides;
    participant.focus = status.focus;
    participant.actual_show_id = (status.show_id != 0).then_some(status.show_id);
    participant.actual_material = status.file.clone();
    // Предупреждение о клавиатурном фокусе не является ошибкой показа.
    participant.last_status_error = if status.focus == PresentationFocus::Unconfirmed {
        None
    } else {
        status.error.clone()
    };
    participant.error = status.error.clone();
    if status.phase == PresentationPhase::Shown && status.display_mode != participant.display_mode {
        participant.error.get_or_insert_with(|| {
            format!(
                "Agent показывает материал способом «{}» вместо выбранного «{}»",
                status.display_mode.label(),
                participant.display_mode.label()
            )
        });
    }
    let success = status.confirmed && status.error.is_none();
    if let Some(pending) = participant.pending.as_mut() {
        if pending.operation_id == status.operation_id && status.confirmed {
            pending.accepted = true;
            let target_click = pending.target_click;
            let click_ok = match target_click {
                None => true,
                Some(-2) => {
                    participant.current_click.is_some()
                        && participant.current_click == participant.current_click_count
                }
                Some(click) if participant.display_mode == DisplayMode::Pse => {
                participant.current_semantic_step == Some(click)
            }
            Some(click) => participant.current_click == Some(click)
            };
            if success
                && current_position == Some(ShowPosition::Indexed(pending.target_slide))
                && click_ok
            {
                participant.pending = None;
                participant.inflight = None;
            }
        }
    }
    if status.phase == PresentationPhase::Failed
        && participant.pending.as_ref().is_some_and(|pending| pending.operation_id == status.operation_id)
    {
        // Ошибка завершает операцию, но не является успешным переходом.
        participant.pending = None;
    }
    if let Some((operation_id, target_slide)) = participant.inflight {
        let target_click = participant.inflight_click;
        let click_ok = match target_click {
            None => true,
            Some(-2) => {
                participant.current_click.is_some()
                    && participant.current_click == participant.current_click_count
            }
            Some(click) if participant.display_mode == DisplayMode::Pse => {
                participant.current_semantic_step == Some(click)
            }
            Some(click) => participant.current_click == Some(click)
        };
        if operation_id == status.operation_id
            && status.confirmed
            && (success
                && current_position == Some(ShowPosition::Indexed(target_slide))
                && click_ok
                || matches!(status.phase, PresentationPhase::Idle | PresentationPhase::Failed))
        {
            // Подтверждён именно результат этой операции, а не совпадение
            // позиции с более новой целью. Неподтверждённый статус не
            // освобождает inflight.
            participant.inflight = None;
        }
    }
    participant.complete_presentation_for(status, expected_material);
    true
}

fn push_close(plan: &mut StartPlan, participant: &Participant) {
    if participant.phase == PresentationPhase::Idle {
        return;
    }
    if participant.agent_id == LOCAL_TARGET {
        plan.close_local = true;
    } else if participant.online {
        plan.close.push(SlideCommand {
            agent_id: participant.agent_id.clone(),
            session_id: participant.session_id,
            show_id: participant.show_id,
            operation_id: 0,
            position: ShowPosition::NotApplicable,
            click_index: None,
            absolute_click: false
        });
    }
}

fn mark_inflight(participant: &mut Participant) {
    let Some(pending) = participant.pending.as_mut() else { return;
    };
    pending.sent = true;
    pending.accepted = false;
    participant.inflight = Some((pending.operation_id, pending.target_slide));
    participant.inflight_click = pending.target_click;
}

fn send_pending(participant: &mut Participant, plan: &mut NavigationPlan) {
    let Some(pending) = participant.pending.as_ref() else { return;
    };
    if pending.sent
        || participant.phase != PresentationPhase::Shown
        || !participant.online
        || participant.native_navigation.inflight.is_some()
        || (participant.inflight.is_some() && pending.force)
    {
        return;
    }
    if !pending.force
        && participant.position_matches(pending.target_slide, pending.target_click)
        && !participant.conflicting_inflight(pending.target_slide, pending.target_click)
    {
        participant.pending = None;
        participant.inflight = None;
        return;
    }
    let command = SlideCommand {
        agent_id: participant.agent_id.clone(),
        session_id: participant.session_id,
        show_id: participant.show_id,
        operation_id: pending.operation_id,
        position: ShowPosition::Indexed(pending.target_slide),
        click_index: pending.target_click,
        absolute_click: pending.absolute_click
    };
    mark_inflight(participant);
    plan.commands.push(command);
}

#[cfg(test)]
mod tests;

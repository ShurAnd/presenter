use crate::jlog;
use crate::fleet::protocol::{
    ChairmanAuthorityAck, ChairmanAuthorityState, ChairmanNavigationEvent, FileMeta,
    MediaControl, MediaObjectStatus, PresentationFocus, PresentationPhase, PresentationStatus,
    ShowReturnPhase, ShowReturnState
};
use crate::material::{
    DisplayMode, MaterialKind, NavStep, NavigationAvailability, ShowPosition,
    navigation_availability
};
use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

pub const LOCAL_TARGET: &str = "controller-local";
/// 8.10 FIX: идентификатор исключения для операторского runtime, который
/// намеренно не входит в participants.
const OPERATOR_RUNTIME_ID: &str = "controller-operator-runtime";
const SLIDE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);
/// Операторская команда ждёт GotoCompleted не бесконечно; timeout только
/// диагностируется и не продвигает очередь.
#[allow(dead_code)]
const OPERATOR_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
/// После GotoCompleted запоздавший Pos на пути команды не считается вводом.
const OPERATOR_COMPLETED_GRACE: Duration = Duration::from_millis(1_000);
/// Передача PNG может занимать больше времени, чем COM-переход. Ожидание не
/// считается завершённым переходом и завершается ошибкой только по тайм-ауту.
const RASTER_CONFIRM_TIMEOUT: Duration = Duration::from_secs(30);
/// Подготовка PNG до управляемого переключения режима.
const DISPLAY_PREPARE_TIMEOUT: Duration = Duration::from_secs(60);
/// Закрытие/открытие runtime при переключении режима.
const DISPLAY_SWITCH_TIMEOUT: Duration = Duration::from_secs(30);
const RECOVERY_RETRY_DELAY: Duration = Duration::from_secs(1);
const MAX_RECOVERY_OPENS: u8 = 3;
const MAX_RETIRED_CLOSE_SENDS: u8 = 3;
/// Подготовка режимов и позиции перед выдачей полномочий.
const CHAIRMAN_PREPARE_TIMEOUT: Duration = Duration::from_secs(60);
/// Ожидание подтверждения применения полномочий Agent.
const CHAIRMAN_AUTHORITY_TIMEOUT: Duration = Duration::from_secs(5);
const CHAIRMAN_RETRY_DELAY: Duration = Duration::from_millis(500);
const MAX_CHAIRMAN_ATTEMPTS: u8 = 3;
const RESTORE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(150);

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
    deadline: Instant,
    action_required: bool,
    result: RestoreResult
}

impl RestoreOperation {
    fn new(group_id: u64, material_sha256: String, now: Instant) -> Self {
        Self {
            group_id,
            material_sha256,
            deadline: now + RESTORE_CONFIRM_TIMEOUT,
            action_required: false,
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
pub struct ChairmanAuthority {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub material_sha256: String,
    pub kind: MaterialKind,
    pub authority_epoch: u64,
    /// Последняя последовательность навигации PowerPoint.
    pub last_sequence: u64,
    /// Отдельная последовательность команд видео.
    pub last_video_sequence: u64,
    /// Отдельная последовательность команд встроенному медиа PowerPoint.
    pub last_media_sequence: u64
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
    pub error: Option<String>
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
            error: None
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
    pub error: Option<String>,
    /// Потеря связи произошла во время управляемого переключения режима.
    /// Idle с тем же show_id после такой потери означает отсутствующий runtime,
    /// а не намеренный локальный Escape.
    pub resume_transition: bool,
    /// Для Raster перед первым Open выполняется одна проверка фактического PNG
    /// на Agent через существующий Fleet Transfer.
    pub asset_rechecked: bool,
    /// Состояние восстановлено после перезапуска Controller. Позволяет один раз
    /// согласовать неизвестный runtime или выдать новому runtime новый show_id.
    pub restored: bool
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
            error: None,
            resume_transition: false,
            asset_rechecked: false,
            restored: false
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
    /// Agent поддерживает удалённый RasterRuntime.
    pub raster_show: bool,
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

#[derive(Clone, Debug)]
pub struct Participant {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub slide_sync: bool,
    /// Agent поддерживает право самостоятельной навигации председателя.
    pub chairman_control: bool,
    /// Agent поддерживает удалённый RasterRuntime.
    pub raster_show: bool,
    /// Agent подтверждает применение полномочий.
    pub chairman_ack: bool,
    /// Agent поддерживает полномочия председателя для группового видео.
    pub chairman_video: bool,
    /// Способ показа, выбранный для этого участника. У локального Controller
    /// всегда Native; удалённые участники могут использовать Raster.
    pub display_mode: DisplayMode,
    /// Фактический способ из последнего подтверждённого статуса Agent.
    pub actual_display_mode: Option<DisplayMode>,
    /// Управляемый переход Native ↔ Raster конкретного участника.
    pub display_transition: Option<DisplayTransition>,
    pub online: bool,
    pub phase: PresentationPhase,
    pub current_position: Option<ShowPosition>,
    /// 6.7.2: фактический шаг обычных анимаций Native PowerPoint.
    pub current_click: Option<i32>,
    pub current_click_count: Option<i32>,
    /// Agent поддерживает GoToClick/ClickIndex. Raster и старые Agent — false.
    pub animation_sync: bool,
    /// 7.6.4.4: Agent понимает абсолютный `GoToClick` без последовательных
    /// Next/Previous. Старые Agent получают безопасный последовательный fallback.
    pub absolute_click: bool,
    /// 6.7.3: поддерживает управление встроенным медиа Native PowerPoint.
    pub embedded_media: bool,
    /// Подтверждённый список медиа текущего слайда; None — недоступен.
    pub current_media: Option<Vec<MediaObjectStatus>>,
    pub total_slides: Option<u32>,
    /// Клавиатурный фокус Agent — отдельное от синхронизации позиции состояние.
    pub focus: PresentationFocus,
    pub state_seq: u64,
    pub pending: Option<PendingSlide>,
    /// Последний реально отправленный переход: может ещё изменить позицию.
    pub inflight: Option<(u64, u32)>,
    /// Шаг последней отправленной команды; читается только при inflight.
    pub inflight_click: Option<i32>,
    /// Подтверждённое фактическое состояние может относиться к старому показу;
    /// `show_id` выше остаётся идентификатором желаемого показа.
    pub actual_show_id: Option<u64>,
    pub actual_material: Option<FileMeta>,
    /// Подтверждённый локальный выход не отменяет желаемый показ Controller.
    pub locally_closed: bool,
    pub recovery: Option<RecoveryState>,
    /// Отдельное восстановление VideoRuntime без слайдовой навигации.
    pub video_recovery: Option<VideoRecovery>,
    /// Типизированное состояние видео 6.4.2; для остальных форматов пусто.
    pub video: VideoParticipantState,
    /// Ошибка из последнего подтверждённого статуса показа. Отделена от
    /// предупреждений UI: Shown с такой ошибкой не считается синхронизированным.
    pub last_status_error: Option<String>,
    pub error: Option<String>
}

impl Participant {
    fn new(seed: ParticipantSeed, display_mode: DisplayMode) -> Self {
        let local = seed.agent_id == LOCAL_TARGET;
        Self {
            agent_id: seed.agent_id,
            session_id: seed.session_id,
            show_id: seed.show_id,
            slide_sync: seed.slide_sync,
            chairman_control: seed.chairman_control,
            chairman_video: false,
            raster_show: seed.raster_show,
            chairman_ack: seed.chairman_ack,
            display_mode,
            actual_display_mode: None,
            display_transition: None,
            online: true,
            phase: PresentationPhase::Preparing,
            current_position: None,
            current_click: None,
            current_click_count: None,
            animation_sync: local,
            absolute_click: local,
            embedded_media: local,
            current_media: None,
            total_slides: None,
            focus: PresentationFocus::NotApplicable,
            state_seq: 0,
            pending: None,
            inflight: None,
            inflight_click: None,
            actual_show_id: None,
            actual_material: None,
            locally_closed: false,
            recovery: None,
            video_recovery: None,
            video: VideoParticipantState::default(),
            last_status_error: None,
            error: None
        }
    }

    pub fn state(&self, target: impl Into<ShowPosition>) -> SlideSyncState {
        let target = target.into();
        if !self.online {
            return SlideSyncState::Offline;
        }
        if let Some(transition) = &self.display_transition {
            return match transition.phase {
                DisplayTransitionPhase::Failed => SlideSyncState::OutOfSync,
                _ => SlideSyncState::Pending
            };
        }
        if let Some(recovery) = &self.recovery {
            match recovery.phase {
                RecoveryPhase::WaitingMaterial => return SlideSyncState::WaitingMaterial,
                RecoveryPhase::Failed => return SlideSyncState::RecoveryFailed,
                RecoveryPhase::Closing => {},
                _ => return SlideSyncState::Recovering,
            }
        }
        if self.phase == PresentationPhase::Shown
            && self
                .actual_display_mode
                .is_some_and(|actual| actual != self.display_mode)
        {
            return SlideSyncState::OutOfSync;
        }
        if self.phase == PresentationPhase::Shown && self.last_status_error.is_some() {
            return SlideSyncState::OutOfSync;
        }
        if target == ShowPosition::Single {
            return match self.phase {
                PresentationPhase::Preparing
                | PresentationPhase::Starting
                | PresentationPhase::Closing => SlideSyncState::Pending,
                PresentationPhase::Shown => match self.current_position {
                    Some(ShowPosition::Single) => SlideSyncState::Synchronized,
                    Some(_) => SlideSyncState::OutOfSync,
                    None => SlideSyncState::Unknown,
                },
                PresentationPhase::Idle | PresentationPhase::Failed => SlideSyncState::Unknown,
            };
        }
        if !self.slide_sync || target == ShowPosition::NotApplicable {
            return SlideSyncState::Unsupported;
        }

        match self.phase {
            PresentationPhase::Preparing
            | PresentationPhase::Starting
            | PresentationPhase::Closing => SlideSyncState::Pending,
            PresentationPhase::Shown => {
                if self.pending.as_ref().is_some_and(|pending| pending.error.is_some()) {
                    return SlideSyncState::OutOfSync;
                }
                if self.pending.is_some() || self.inflight.is_some() {
                    return SlideSyncState::Pending;
                }
                match self.current_position {
                    Some(current) if current == target => SlideSyncState::Synchronized,
                    Some(_) => SlideSyncState::OutOfSync,
                    None => SlideSyncState::Unknown
                }
            }
            PresentationPhase::Idle | PresentationPhase::Failed => SlideSyncState::Unknown
        }
    }

    /// Синхронизация участника с учётом идентичности активного мероприятия.
    /// Один номер слайда и режим не доказывают, что показан именно этот материал.
    pub fn state_in_group(&self, active: &ActiveShow) -> SlideSyncState {
        if self.phase == PresentationPhase::Shown {
            let material_ok = self.actual_material.as_ref().is_some_and(|file| {
                file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                    && file.size == active.material.size
            });
            if self.actual_show_id != Some(self.show_id) || !material_ok {
                return SlideSyncState::OutOfSync;
            }
        }
        let state = self.state(active.target_slide);
        if state == SlideSyncState::Synchronized
            && active.target_click.is_some()
            && self.animation_sync
            && self.display_mode == DisplayMode::Native
        {
            if let Some(slide) = active.target_slide.index() {
                if !self.position_matches(slide, active.target_click) {
                    return SlideSyncState::OutOfSync;
                }
            }
        }
        state
    }

    fn position_matches(&self, target_slide: u32, target_click: Option<i32>) -> bool {
        if self.current_position != Some(ShowPosition::Indexed(target_slide)) {
            return false;
        }
        match target_click {
            None => true,
            Some(-2) => {
                self.current_click.is_some()
                    && self.current_click == self.current_click_count
            }
            Some(click) => self.current_click == Some(click)
        }
    }

    fn needs_sync(&self, target_slide: u32, target_click: Option<i32>) -> bool {
        self.online
            && self.slide_sync
            && (!self.position_matches(target_slide, target_click)
                || self.inflight.is_some()
                || self.error.is_some()
                || self.pending.as_ref().is_some_and(|p| p.error.is_some()))
    }

    /// 7.6.4.4.1: нужна ли этому участнику именно доступная коррекция позиции.
    /// `None` — команда не нужна или runtime нельзя безопасно корректировать
    /// (Offline, не Shown, чужой материал, переключение режима). Неизвестная
    /// позиция не считается синхронизированной и требует абсолютной коррекции.
    fn sync_correction(
        &self,
        target: ShowPosition,
        material: &FileMeta,
        target_click: Option<i32>
    ) -> Option<Option<i32>> {
        if !self.online
            || !self.slide_sync
            || self.phase != PresentationPhase::Shown
            || self.display_transition.is_some()
            || self.actual_show_id != Some(self.show_id)
            || !same_material(material, self.actual_material.as_ref())
        {
            return None;
        }
        let slide = target.index()?;
        let click_target = target_click.filter(|_| {
            self.animation_sync
                && self.display_mode == DisplayMode::Native
                && self.actual_display_mode != Some(DisplayMode::Raster)
        });
        let slide_ok = self.current_position == Some(ShowPosition::Indexed(slide));
        let click_ok = match click_target {
            None => true,
            Some(-2) => {
                self.current_click.is_some()
                    && self.current_click == self.current_click_count
            }
            Some(click) => self.current_click == Some(click)
        };
        if slide_ok && click_ok {
            return None;
        }
        let pending_correct = self.pending.as_ref().is_some_and(|pending| {
            pending.target_slide == slide
                && pending.target_click == click_target
                && pending.error.is_none()
        });
        let pending_failed = self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.error.is_some());
        let inflight_correct = self.inflight.is_some_and(|(_, target_slide)| {
            target_slide == slide
                && (click_target.is_none() || self.inflight_click == click_target)
        });
        if pending_correct || (inflight_correct && !pending_failed) {
            return None;
        }
        Some(click_target)
    }

    /// Отправленный переход в другую позицию ещё может изменить слайд.
    fn conflicting_inflight(&self, target_slide: u32, target_click: Option<i32>) -> bool {
        self.inflight.is_some_and(|(_, target)| {
            target != target_slide
                || (target_click.is_some() && self.inflight_click != target_click)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShowCommand {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    /// NotApplicable - Close; Indexed - абсолютный переход PowerPoint/PDF.
    pub position: ShowPosition,
    /// 6.7.2: абсолютный шаг анимации Native PowerPoint. `None` — обычный
    /// GoToSlide (Raster, старый Agent, PDF или шаг неизвестен).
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
    /// Начальная позиция Raster-команды; для Native задаётся последующим GoTo.
    pub slide: Option<u32>,
    pub total_slides: Option<u32>
}

#[derive(Clone, Debug)]
pub struct VideoGroupCommand {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    pub control: crate::fleet::protocol::VideoControl
}

#[derive(Clone, Debug, Default)]
pub struct VideoParticipantState {
    pub status: Option<crate::fleet::protocol::VideoStatus>,
    /// Последнее намерение оператора; сохраняется при offline/reconnect.
    pub desired_muted: bool,
    pub muted_pending: Option<bool>,
    pub last_operation: u64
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
    pub control: MediaControl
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

#[derive(Clone, Debug, Default)]
pub struct NavigationPlan {
    pub commands: Vec<SlideCommand>,
    /// 6.7.3: команды встроенному медиа Native-участников.
    pub media: Vec<MediaGroupCommand>,
    pub open: Vec<OpenCommand>,
    /// Open, созданный управляемым переключением режима, а не recovery.
    pub transition_open: Vec<OpenCommand>,
    pub close: Vec<SlideCommand>,
    /// Абсолютные команды видео для Agent.
    pub video: Vec<VideoGroupCommand>,
    /// Команда для локального Controller; сеть её не отправляет.
    pub local_video: Option<crate::fleet::protocol::VideoControl>,
    pub local_target: Option<u32>,
    /// Шаг анимации для локального Controller, если задан.
    pub local_click: Option<i32>,
    /// 7.6.4.4: локальная коррекция шага выполняется абсолютно.
    pub local_absolute_click: bool,
    /// 6.7.3: команда медиа локальному Controller: operation, слайд, Shape.Id, действие.
    pub local_media: Option<(u64, u32, i32, MediaControl)>,
    /// 8.10 FIX: команда медиа операторскому runtime без участия Controller.
    pub operator_media: Option<(u64, u32, i32, MediaControl)>,
    /// 8.10 FIX: единая команда операторскому runtime (не participant).
    pub operator: Option<OperatorCommand>,
    /// Явное ограничение навигации, которое оператор должен увидеть.
    pub notice: Option<String>
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalNavigationEvent {
    pub show_id: u64,
    pub presentation_sha256: String,
    pub slide: u32,
    pub click_index: Option<i32>,
    pub click_count: Option<i32>,
    pub authority_epoch: u64
}

#[derive(Clone, Debug)]
pub struct ActiveShow {
    pub group_id: u64,
    pub material: FileMeta,
    pub kind: Option<MaterialKind>,
    pub participants: BTreeMap<String, Participant>,
    /// 8.10 FIX: локальный PowerPoint оператора, не входящий в participants.
    /// Он связан с active group/SHA/show_id, но не влияет на счётчики Agent.
    pub operator_runtime: Option<OperatorRuntime>,
    /// Прежнее имя поля сохранено для компактной миграции; тип описывает
    /// слайд, страницу, одиночный материал или отсутствие позиции.
    pub target_slide: ShowPosition,
    /// 6.7.2: целевой шаг анимации на target_slide. None — навигация только
    /// по слайду. -2 означает «после всех анимаций» для Previous.
    pub target_click: Option<i32>,
    /// Количество шагов на целевом слайде, если было известно при переходе.
    pub target_click_count: Option<i32>,
    /// 6.7.4: сохранённый шаг из recovery, который не применяется
    /// автоматически. Первое явное действие оператора восстанавливает его.
    pub restore_click: Option<i32>,
    pub total_slides: Option<u32>,
    /// Первый подтверждённый Shown участник этой группы.
    pub started_at: Option<Instant>,
    pub closing: bool,
    /// Поколение последнего намерения оператора, а не фактического статуса Agent.
    pub intent_seq: u64
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorCommand {
    pub operation_id: u64,
    pub slide: u32,
    pub click: Option<i32>,
    /// Коррекция (Sync/Restore/Recovery) выполняется абсолютно.
    pub absolute: bool,
}

/// Служебные отрицательные MsoClickState (-1/-2) не сравниваются буквально
/// с фактическим неотрицательным ClickIndex. Для них достаточно подтверждения
/// слайда: конкретный шаг проверяется по ClickIndex/ClickCount и GotoCompleted.
fn operator_click_matches(
    expected: Option<i32>,
    observed: Option<i32>,
    _count: Option<i32>,
) -> bool {
    match expected {
        None => true,
        Some(click) if click < 0 => observed.is_some_and(|actual| actual >= 0),
        Some(click) => observed == Some(click),
    }
}

fn operator_target_matches(
    slide: Option<u32>,
    click: Option<i32>,
    count: Option<i32>,
    command: &OperatorCommand,
) -> bool {
    slide == Some(command.slide)
        && operator_click_matches(command.click, click, count)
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
#[allow(dead_code)] // модель операторского runtime сохранена для FIX №6.4; Controller её не создаёт
pub struct OperatorRuntime {
    pub group_id: u64,
    pub show_id: u64,
    pub material: FileMeta,
    pub phase: PresentationPhase,
    pub current_slide: Option<u32>,
    pub current_click: Option<i32>,
    pub current_click_count: Option<i32>,
    pub total_slides: Option<u32>,
    /// Последняя запланированная команда, ещё не отправленная/не подтверждённая.
    pub pending: Option<OperatorCommand>,
    /// Команда отправлена; запоздавшее старое наблюдение не является навигацией.
    pub expected: Option<OperatorCommand>,
    /// Когда отправлена expected-команда. Это не тайм-аут продвижения очереди:
    /// следующая команда не отправляется, пока COM не сообщит GotoCompleted.
    pub expected_at: Option<Instant>,
    /// Когда текущая pending-цель была поставлена оператором.
    pub pending_at: Option<Instant>,
    /// Последняя успешно завершённая COM-команда: её Pos не является вводом.
    pub last_completed: Option<(OperatorCommand, Instant)>,
    /// Тайм-аут уже отмечен в журнале; ожидание GotoCompleted продолжается.
    pub timeout_reported: bool,
    /// Последняя позиция, для которой уже записано диагностическое событие
    /// ожидания COM. Одинаковые кадры не создают повторяющуюся строку.
    position_log: Option<(Option<u32>, Option<i32>)>,
    /// Подтверждённо недопустимая цель (slide, click, фактический ClickCount).
    /// Не повторяется, пока фактическое состояние не изменится или оператор не
    /// задаст новое намерение.
    suppressed: Option<(u32, Option<i32>, Option<i32>)>,
    /// Фактическая позиция в момент постановки expected; нужна, чтобы отличить
    /// полезный последовательный шаг от повторного отсутствия прогресса.
    actual_at_send: Option<(Option<u32>, Option<i32>, Option<i32>)>,
    mismatch_attempts: u8,
}

#[derive(Clone, Debug)]
pub struct RetiredShow {
    pub material: FileMeta,
    pub participant: Participant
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
    /// Монотонное поколение права управления; не связано с intent_seq позиции.
    authority_epoch: u64,
    /// Дополнительное время мероприятия до перезапуска Controller. Таймер
    /// складывает его с текущим Instant и не зависит от uptime компьютера.
    timer_offset: Duration,
    /// Выбранный оператором режим для следующего запуска. Не является режимом
    /// активной группы и не подменяет желаемые режимы участников.
    next_display_modes: BTreeMap<String, DisplayMode>,
    /// Явные операции 8.8. Ключ — участник активной группы; результаты не
    /// переносятся на другой group_id или материал.
    restore_operations: BTreeMap<String, RestoreOperation>
}

impl ShowCoordinator {
    pub fn selected_targets(&self) -> &HashSet<String> {
        &self.selected_targets
    }

    pub fn control_source(&self) -> ControlSource {
        match &self.chairman {
            Some(chairman) => ControlSource::Chairman(chairman.agent_id.clone()),
            None => ControlSource::Operator
        }
    }

    pub fn authority_epoch(&self) -> u64 {
        self.authority_epoch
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
    /// быть в Raster: режимы переключаются существующими переходами 7.IMG.4.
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
                            crate::fleet::protocol::VideoPhase::Failed
                                | crate::fleet::protocol::VideoPhase::Closing
                                | crate::fleet::protocol::VideoPhase::Closed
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
            // Председатель PowerPoint всегда Native. Остальные участники
            // сохраняют назначенные оператором режимы Native/Raster.
            let modes: Vec<(String, DisplayMode)> = if kind == MaterialKind::PowerPoint
                && participant.display_mode != DisplayMode::Native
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

    /// Отменить только подготовку. Уже выполненные переключения режимов не
    /// откатываются: устройства продолжают показ в фактическом режиме.
    pub fn cancel_chairman_transfer(&mut self) -> Result<(), String> {
        if self.chairman_transfer.is_none() {
            return Err("нет подготовки председателя".into());
        }
        self.abort_chairman_control("назначение председателя отменено");
        Ok(())
    }

    fn abort_chairman_control(&mut self, reason: &str) {
        let had_transfer = self.chairman_transfer.take().is_some();
        let had_chairman = self.chairman.is_some();
        let had_appointment = self.chairman_appointment.take().is_some();
        if had_transfer || had_chairman || had_appointment {
            self.chairman_intent_seq = self.chairman_intent_seq.saturating_add(1).max(1);
        }
        self.revoke_authority(reason);
    }

    fn revoke_authority(&mut self, reason: &str) -> bool {
        let Some(old) = self.chairman.take() else { return false };
        self.authority_epoch = self.authority_epoch.saturating_add(1).max(1);
        jlog!(
            "[ShowCoordinator] CHAIRMAN_REVOKE agent={} epoch={} reason={reason}",
            old.agent_id,
            self.authority_epoch
        );
        true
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
                        crate::fleet::protocol::VideoPhase::Failed
                            | crate::fleet::protocol::VideoPhase::Closing
                            | crate::fleet::protocol::VideoPhase::Closed
                    )
                })
            {
                Some("VideoRuntime кандидата не подтверждён".to_string())
            } else {
                None
            }
        } else if participant.display_mode != DisplayMode::Native {
            Some("кандидат переключён из Native".to_string())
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
                self.activate_chairman(&transfer, 0);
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
                crate::fleet::protocol::VideoPhase::Failed
                    | crate::fleet::protocol::VideoPhase::Closing
                    | crate::fleet::protocol::VideoPhase::Closed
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
        if participant.actual_display_mode != Some(DisplayMode::Native) {
            return Err("кандидат ещё не показывает Native".into());
        }
        if participant.current_position != Some(active.target_slide) {
            return Err("кандидат ещё не на актуальной целевой позиции".into());
        }
        Ok(())
    }

    fn chairman_others_ready(&self, transfer: &ChairmanTransfer) -> Result<(), String> {
        // Остальные устройства больше не обязаны переходить в Raster.
        // Они сохраняют собственные режимы и не блокируют подготовку
        // председателя; их состояние отображается отдельно.
        let _ = transfer;
        Ok(())
    }

    fn activate_chairman(&mut self, transfer: &ChairmanTransfer, last_sequence: u64) {
        self.chairman = Some(ChairmanAuthority {
            agent_id: transfer.candidate.clone(),
            session_id: transfer.session_id,
            show_id: transfer.show_id,
            material_sha256: transfer.material_sha256.clone(),
            kind: transfer.kind,
            authority_epoch: transfer.authority_epoch,
            last_sequence,
            last_video_sequence: 0,
            last_media_sequence: 0
        });
        self.chairman_transfer = None;
        jlog!(
            "[ShowCoordinator] CHAIRMAN_ACTIVE agent={} show={} epoch={} seq={last_sequence}",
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

    /// Agent подтвердил применение/отзыв только после проверки Native runtime.
    /// Краткая форма для тестов; UI использует `on_chairman_ack_reconciled`,
    /// чтобы принять фактическую позицию председателя и сразу разослать её.
    #[cfg(test)]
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
                            crate::fleet::protocol::VideoPhase::Failed
                                | crate::fleet::protocol::VideoPhase::Closing
                                | crate::fleet::protocol::VideoPhase::Closed
                        )
                    })
                {
                    return Err("VideoRuntime кандидата не подтверждён".into());
                }
            } else if participant.phase != PresentationPhase::Shown
                || participant.actual_display_mode != Some(DisplayMode::Native)
                || participant.last_status_error.is_some()
            {
                return Err("Native runtime кандидата не подтверждён".into());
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
                crate::fleet::protocol::VideoPhase::Failed
                    | crate::fleet::protocol::VideoPhase::Closing
                    | crate::fleet::protocol::VideoPhase::Closed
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
            self.activate_chairman(&transfer, 0);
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
            self.activate_chairman(&transfer, ack.sequence);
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
                self.activate_chairman(&transfer, ack.sequence);
                let plan = self.change_target(
                    slide,
                    false,
                    false,
                    now,
                    next_operation,
                    Some(agent_id)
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

    /// Оператор немедленно забирает управление в любом состоянии подготовки.
    pub fn capture_control(&mut self) -> Result<(), String> {
        if self.chairman.is_none() && self.chairman_transfer.is_none() {
            return Err("активного председателя нет".into());
        }
        self.abort_chairman_control("управление перехвачено оператором");
        Ok(())
    }

    /// Проверить, что право всё ещё относится к живому Native-показу.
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
                crate::fleet::protocol::VideoPhase::Failed
                    | crate::fleet::protocol::VideoPhase::Closing
                    | crate::fleet::protocol::VideoPhase::Closed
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
        if participant.display_mode != DisplayMode::Native
            || participant.actual_display_mode != Some(DisplayMode::Native)
        {
            return Some("председатель больше не показывает Native".into());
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
        if participant.last_status_error.is_some() {
            return Some("Native runtime председателя сообщил ошибку".into());
        }
        None
    }

    /// Текущая авторизованная сессия Agent из реестра Controller.
    pub fn authorize_session(&mut self, agent_id: &str, session_id: u64) {
        self.authorized.insert(agent_id.to_string(), session_id);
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
                    let previous_resume = participant
                        .recovery
                        .as_ref()
                        .is_some_and(|recovery| recovery.resume_transition);
                    let previous_restored = participant
                        .recovery
                        .as_ref()
                        .is_some_and(|recovery| recovery.restored);
                    participant.session_id = session_id;
                    participant.state_seq = 0;
                    participant.pending = None;
                    participant.inflight = None;
                    // Режим и show_id — желаемое состояние Controller. Фактические
                    // данные прежней сессии больше не являются доказательством.
                    participant.actual_display_mode = None;
                    participant.actual_show_id = None;
                    participant.actual_material = None;
                    participant.last_status_error = None;
                    participant.error = None;
                    // Незавершённый переход старой сессии не считается
                    // подтверждённым. Его операцию Close/Open поглощает recovery,
                    // поэтому второй автомат переключения не создаётся.
                    // Желаемый display_mode сохраняется без подмены Native.
                    participant.online = false;
                    participant.video.status = None;
                    participant.video.muted_pending = None;
                    // Видео восстанавливается отдельным VideoRecovery: без
                    // позиции слайда и без автоматического Start.
                    participant.video_recovery = (video_active
                        && !participant.locally_closed)
                        .then(|| {
                            let mut recovery = VideoRecovery::new(
                                session_id,
                                intent_seq,
                                Instant::now()
                            );
                            recovery.phase = VideoRecoveryPhase::WaitingStatus;
                            recovery
                        });
                    participant.recovery = (!video_active && !participant.locally_closed).then(|| {
                        let mut recovery = RecoveryState::new(session_id, intent_seq);
                        recovery.resume_transition = interrupted_transition || previous_resume;
                        recovery.restored = previous_restored;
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
        self.authorized.clear();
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

    pub fn select_all(&mut self, agent_ids: impl IntoIterator<Item = String>, selected: bool) {
        for id in agent_ids {
            self.set_target_selected(&id, selected);
        }
    }

    pub fn active(&self) -> Option<&ActiveShow> {
        self.active.as_ref()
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

    /// Есть ли среди прежних показов локальный показ с этим show_id.
    pub fn has_retired_local(&self, show_id: u64) -> bool {
        self.retired
            .keys()
            .any(|(agent_id, retired_show)| agent_id == LOCAL_TARGET && *retired_show == show_id)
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
        self.active = Some(ActiveShow {
            group_id,
            material,
            kind,
            participants: seeds
                .into_iter()
                .map(|seed| {
                    let mode = if seed.agent_id == LOCAL_TARGET || kind != Some(MaterialKind::PowerPoint) {
                        DisplayMode::Native
                    } else if preserve.as_deref() == Some(seed.agent_id.as_str()) {
                        DisplayMode::Native
                    } else {
                        modes.get(&seed.agent_id).copied().unwrap_or(DisplayMode::Native)
                    };
                    (seed.agent_id.clone(), Participant::new(seed, mode))
                })
                .collect(),
            operator_runtime: None,
            target_slide: kind.map_or(ShowPosition::NotApplicable, MaterialKind::initial_position),
            target_click: None,
            target_click_count: None,
            restore_click: None,
            total_slides: None,
            started_at: None,
            closing: false,
            intent_seq: group_id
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
        control: crate::fleet::protocol::VideoControl,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_mut().ok_or("нет активной группы показа")?;
        if active.kind != Some(MaterialKind::Video) {
            return Err("активный материал не является видео".into());
        }
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        let group_show_id = active.group_id;
        let mut plan = NavigationPlan::default();
        for participant in active.participants.values_mut() {
            if only.is_some_and(|id| id != participant.agent_id) {
                continue;
            }
            let video = participant.video.status.as_ref();
            let mute_safe = !participant.video.desired_muted
                || video.is_some_and(|status| status.muted_confirmed == Some(true));
            if participant.agent_id == LOCAL_TARGET {
                if let crate::fleet::protocol::VideoControl::SetMuted(value) = control {
                    participant.video.desired_muted = value;
                }
                let play_command = matches!(
                    control,
                    crate::fleet::protocol::VideoControl::Start
                        | crate::fleet::protocol::VideoControl::Resume
                        | crate::fleet::protocol::VideoControl::Restart
                );
                if play_command && !mute_safe {
                    // Не запускаем звук вопреки выбранному mute: ждём
                    // подтверждения движка, оператор увидит причину.
                    participant.error =
                        Some("ожидается подтверждение отключения звука".into());
                    continue;
                }
                participant.error = None;
                plan.local_video = Some(control);
                continue;
            }
            let eligible = match control {
                crate::fleet::protocol::VideoControl::Start
                | crate::fleet::protocol::VideoControl::Resume
                | crate::fleet::protocol::VideoControl::Restart => {
                    !participant.video.desired_muted
                        || video.is_some_and(|status| status.muted_confirmed == Some(true))
                }
                _ => true,
            } && video.is_some()
                && participant.phase != PresentationPhase::Idle
                && match control {
                    crate::fleet::protocol::VideoControl::Start => {
                        video.is_some_and(|status| status.state.is_ready())
                    }
                    _ => true,
                };
            if !participant.online || !eligible {
                if let crate::fleet::protocol::VideoControl::SetMuted(value) = control {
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
            if let crate::fleet::protocol::VideoControl::SetMuted(value) = control {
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
        Ok(plan)
    }

    #[allow(dead_code)]
    pub fn video_control_all(
        &mut self,
        control: crate::fleet::protocol::VideoControl,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        self.video_control_inner(None, control, next_operation)
    }

    #[allow(dead_code)]
    pub fn video_control_agent(
        &mut self,
        agent_id: &str,
        control: crate::fleet::protocol::VideoControl,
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
        self.video_control_all(crate::fleet::protocol::VideoControl::SetMuted(muted), next_operation)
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
            crate::fleet::protocol::VideoControl::SetMuted(muted),
            next_operation
        )
    }

    #[allow(dead_code)]
    pub fn video_status(&self, agent_id: &str) -> Option<&crate::fleet::protocol::VideoStatus> {
        self.active
            .as_ref()?
            .participants
            .get(agent_id)?
            .video
            .status
            .as_ref()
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
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.error = Some(error.clone());
            participant.video.muted_pending = None;
            jlog!("[ShowCoordinator] VIDEO_COMMAND_FAILED agent={agent_id} reason={error}");
        }
    }

    #[allow(dead_code)]
    pub fn video_command_rejected(&mut self, agent_id: &str, operation_id: u64, error: String) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            if participant.video.last_operation == operation_id {
                participant.error = Some(error.clone());
                participant.video.muted_pending = None;
                jlog!("[ShowCoordinator] VIDEO_COMMAND_REJECTED agent={agent_id} operation={operation_id} reason={error}");
            }
        }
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
        let trusted = self.authorized.get(agent_id) == Some(&status.session_id);
        self.apply_retired_status(agent_id, status, trusted);
        if let Some(reason) = self.validate_chairman() {
            jlog!("[ShowCoordinator] CHAIRMAN_REVOKED_ON_VIDEO_STATUS reason={reason}");
        }
        let Some(active) = self.active.as_mut() else { return plan };
        if active.kind != Some(MaterialKind::Video) {
            return plan;
        }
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
        participant.session_id = status.session_id;
        participant.state_seq = participant.state_seq.max(status.state_seq);
        participant.phase = status.phase;
        participant.online = status.confirmed;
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
        let mut video_open = None;
        let mut video_prepared = None;
        if let Some(recovery) = participant.video_recovery.as_mut() {
            recovery.session_id = status.session_id;
            recovery.intent_seq = active.intent_seq;
            match status.phase {
                PresentationPhase::Idle if !participant.locally_closed && !active.closing => {
                    let retry_due = recovery.retry_at.is_none_or(|at| now >= at);
                    if recovery.attempts < MAX_RECOVERY_OPENS && retry_due {
                        let operation_id = next_operation();
                        recovery.attempts = recovery.attempts.saturating_add(1);
                        recovery.phase = VideoRecoveryPhase::Opening;
                        recovery.operation_id = Some(operation_id);
                        recovery.retry_at = Some(now + RECOVERY_RETRY_DELAY);
                        recovery.error = None;
                        video_open = Some(operation_id);
                        participant.phase = PresentationPhase::Preparing;
                    } else if recovery.attempts >= MAX_RECOVERY_OPENS && retry_due {
                        recovery.phase = VideoRecoveryPhase::Failed;
                        recovery.error =
                            Some("VideoRuntime не восстановлен после повторных попыток".into());
                        participant.error = recovery.error.clone();
                    }
                }
                PresentationPhase::Preparing | PresentationPhase::Starting => {
                    recovery.phase = VideoRecoveryPhase::Opening;
                    recovery.operation_id = Some(status.operation_id);
                    recovery.error = None;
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
                    recovery.error = status.error.clone();
                }
                PresentationPhase::Closing => {
                    recovery.phase = VideoRecoveryPhase::Opening;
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
                            crate::fleet::protocol::VideoPhase::Playing
                                | crate::fleet::protocol::VideoPhase::Paused
                        ) {
                            RestoreOutcome::AlreadyHealthy
                        } else {
                            RestoreOutcome::Restored
                        },
                        detail: match state {
                            crate::fleet::protocol::VideoPhase::Playing => {
                                "Видео продолжает воспроизводиться; перезапуск не выполнялся".into()
                            }
                            crate::fleet::protocol::VideoPhase::Paused => {
                                "Пауза сохранена; автоматическое продолжение не выполнялось".into()
                            }
                            crate::fleet::protocol::VideoPhase::Stopped => {
                                "Видео остановлено; новый запуск выполняет оператор".into()
                            }
                            crate::fleet::protocol::VideoPhase::Ended => {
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
                control: crate::fleet::protocol::VideoControl::SetMuted(participant.video.desired_muted)
            });
        }
        self.finish_active_if_closed();
        plan
    }

    /// Восстановить цель, размер и время старта после перезапуска Controller.
    /// `started_at` уже пересчитан из wall-clock; простой не сбрасывает таймер.
    #[cfg(test)]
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
    #[cfg(test)]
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
            raster_show: false,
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
        raster_show: bool,
        chairman_ack: bool
    ) {
        if let Some(active) = self.active.as_mut() {
            if let Some(participant) = active.participants.get_mut(agent_id) {
                participant.slide_sync = slide_sync;
                participant.chairman_control = chairman_control;
                participant.raster_show = raster_show;
                participant.chairman_ack = chairman_ack;
            }
        }
        for retired in self.retired.values_mut() {
            if retired.participant.agent_id == agent_id {
                retired.participant.slide_sync = slide_sync;
            }
        }
    }

    /// Отдельное capability председателя видео согласуется независимо от
    /// PowerPoint chairman_control.
    /// 6.7.2: подтверждённая возможность GoToClick/ClickIndex. Raster не
    /// получает её даже при наличии capability у Agent.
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

    pub fn update_embedded_media_capability(&mut self, agent_id: &str, supported: bool) {
        if let Some(participant) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(agent_id))
        {
            participant.embedded_media = supported;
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
            if mode == DisplayMode::Raster && active.kind != Some(MaterialKind::PowerPoint) {
                return Err("Raster доступен только для PowerPoint".into());
            }
            let participant = active
                .participants
                .get(agent_id)
                .ok_or("Agent не участвует в активном мероприятии")?;
            if mode == DisplayMode::Raster && !participant.slide_sync {
                return Err("Agent не поддерживает абсолютную навигацию Raster".into());
            }
            if mode == DisplayMode::Raster && !participant.raster_show {
                return Err("Agent не поддерживает RasterRuntime".into());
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
        if mode == DisplayMode::Raster
            && self
                .chairman
                .as_ref()
                .is_some_and(|chairman| chairman.agent_id == agent_id)
        {
            return Err(
                "председатель PowerPoint всегда работает в Native; сначала отзовите полномочия"
                    .into()
            );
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
        participant.display_mode = mode;
        participant.error = None;
        if let Some(recovery) = participant.recovery.as_mut() {
            // Восстановлением владеет RecoveryState. Новый режим применяется
            // следующим recovery Open, а не вторым автоматом переключения.
            participant.display_transition = None;
            participant.pending = None;
            participant.inflight = None;
            recovery.intent_seq = active.intent_seq;
            recovery.asset_rechecked = false;
            recovery.error = None;
            if recovery.phase == RecoveryPhase::Failed {
                recovery.phase = RecoveryPhase::WaitingMaterial;
                recovery.open_attempts = 0;
                recovery.operation_id = None;
                recovery.retry_at = None;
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
            slide: (desired == DisplayMode::Raster).then_some(target.unwrap_or(1)),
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
            let timeout = if transition.desired == DisplayMode::Raster {
                RASTER_CONFIRM_TIMEOUT
            } else {
                SLIDE_CONFIRM_TIMEOUT
            };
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
        self.restore_operations.clear();
        self.abort_chairman_control("мероприятие завершается");
        if let Some(active) = self.active.as_mut() {
            active.closing = true;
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
        // Возврат использует тот же RecoveryState и назначенный display_mode:
        // для Raster UI отправит OpenRaster, Native остаётся Native.
        begin_return(participant, intent_seq);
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
        if let Some((_, click, count, _)) = self.consume_restore_click() {
            if let Some(active) = self.active.as_mut() {
                active.target_click = Some(click);
                active.target_click_count = count;
            }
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
                let participant = active.participants.get_mut(&agent_id).expect("participant checked");
                if !participant.online {
                    continue;
                }
                if agent_id == LOCAL_TARGET {
                    let step = if participant.animation_sync
                        && participant.display_mode == DisplayMode::Native
                    {
                        active.target_click
                    } else {
                        None
                    };
                    participant.phase != PresentationPhase::Shown
                        || !active
                            .target_slide
                            .index()
                            .is_some_and(|slide| participant.position_matches(slide, step))
                        || participant.last_status_error.is_some()
                } else if let Some(recovery) = participant.recovery.as_mut() {
                    if recovery.phase == RecoveryPhase::Failed {
                        *recovery = RecoveryState::new(participant.session_id, active.intent_seq);
                        recovery.phase = RecoveryPhase::WaitingMaterial;
                        participant.pending = None;
                        participant.inflight = None;
                        participant.error = None;
                    }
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
                        let step = if participant.animation_sync
                            && participant.display_mode == DisplayMode::Native
                        {
                            active.target_click
                        } else {
                            None
                        };
                        !active
                            .target_slide
                            .index()
                            .is_some_and(|slide| participant.position_matches(slide, step))
                            || participant.pending.is_some()
                            || participant.inflight.is_some()
                            || participant.last_status_error.is_some()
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
                now,
                next_operation,
                None,
                Some(&navigation)
            )?
        };
        if plan.operator.is_none() {
            let mut queued = None;
            if let Some(active) = self.active.as_mut() {
                if let Some(runtime) = active.operator_runtime.as_mut() {
                    if let Some(number) = active.target_slide.index() {
                        let target_click = active.target_click;
                        let matches = runtime.current_slide == Some(number)
                            && operator_click_matches(
                                target_click,
                                runtime.current_click,
                                runtime.current_click_count,
                            );
                        if !matches {
                            let command = OperatorCommand {
                                operation_id: next_operation(),
                                slide: number,
                                click: target_click,
                                absolute: true,
                            };
                            runtime.pending = Some(command.clone());
                            runtime.pending_at = Some(now);
                            queued = Some(command);
                        }
                    }
                }
            }
            plan.operator = queued;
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
                if let Some(operation) = self.restore_operations.get_mut(agent_id) {
                    operation.result = RestoreResult {
                        outcome: RestoreOutcome::Impossible,
                        detail: "VideoRuntime не удалось восстановить; требуется повторная проверка".into()
                    };
                }
                continue;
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
                    error: None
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

    pub fn fail_restore(&mut self, agent_id: &str, outcome: RestoreOutcome, detail: String) {
        if matches!(outcome, RestoreOutcome::AlreadyHealthy | RestoreOutcome::Restored | RestoreOutcome::InProgress) {
            return;
        }
        if let Some(operation) = self.restore_operations.get_mut(agent_id) {
            operation.result = RestoreResult { outcome, detail: detail.clone() };
            jlog!("[ShowCoordinator] RESTORE_88 agent={agent_id} result={outcome:?} detail={detail}");
        }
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
                    .unwrap_or_else(|| "не удалось восстановить назначенный режим Native/Raster".into());
                Some((RestoreOutcome::Unconfirmed, detail))
            } else if restore_participant_ready(active, participant) {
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
                jlog!("[ShowCoordinator] RESTORE_88 agent={agent_id} result={outcome:?} detail={detail}");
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
    /// GoToClick и согласованы между собой. Raster не участвует.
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
                || participant.actual_display_mode == Some(DisplayMode::Raster)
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
        // Явная цель предыдущей команды не сбрасывается расхождением
        // подтверждений: иначе второй быстрый Next уйдёт на следующий слайд.
        if let Some(click) = active.target_click {
            let count = active.target_click_count.or_else(|| {
                confirmed
                    .iter()
                    .filter(|(slide, _, _)| *slide == target_slide)
                    .filter_map(|(_, _, count)| *count)
                    .max()
            });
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
        let count = on_slide.iter().filter_map(|(_, count)| *count).max();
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
            active
                .participants
                .values()
                .filter(|participant| {
                    participant.online
                        && participant.display_mode == DisplayMode::Native
                        && participant.animation_sync
                        && participant.current_position == Some(slide)
                })
                .filter_map(|participant| participant.current_click_count)
                .max()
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
    /// Raster и PDF сохраняют обычные границы слайдов. Целевой шаг важнее
    /// временного отставания подтверждений, поэтому быстрые нажатия не
    /// пропускают анимации. Председатель и закрытие блокируют кнопки.
    pub fn navigation_availability(&self) -> NavigationAvailability {
        let Some(active) = self.active.as_ref() else {
            return NavigationAvailability::default();
        };
        if active.closing || self.chairman.is_some() {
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
        if self.chairman.is_some() {
            return Err("управление у председателя; перехватите управление".into());
        }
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
                        // Неизвестное количество шагов не считается нулём:
                        // сначала ждём подтверждённый ClickCount, иначе Next
                        // мог бы уйти на следующий слайд и откатить цель.
                        return Err(
                            "Количество шагов анимации ещё не подтверждено PowerPoint; повторите после обновления состояния"
                                .into(),
                        );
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
        if self.chairman.is_some() {
            return Err("управление у председателя; перехватите управление".into());
        }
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
        if self.chairman.is_some() {
            return Err("управление у председателя; перехватите управление".into());
        }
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
            now,
            next_operation,
            None
        )
    }

    pub fn go_to(&mut self, number: u32, now: Instant, next_operation: &mut dyn FnMut() -> u64) -> Result<NavigationPlan, String> {
        if self.chairman.is_some() {
            return Err("управление у председателя; перехватите управление".into());
        }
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
        self.change_target(number, false, false, now, next_operation, None)
    }

    /// 6.7.3: управление одним встроенным медиаобъектом текущего слайда на
    /// всех подходящих Native-участниках. Raster и старые Agent пропускаются.
    /// Операторское управление медиа: недоступно при действующем председателе.
    pub fn media_control(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        if self.chairman.is_some() {
            return Err("управление у председателя; перехватите управление".into());
        }
        self.media_control_inner(slide, shape_id, control, next_operation)
    }

    fn media_control_inner(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        next_operation: &mut dyn FnMut() -> u64
    ) -> Result<NavigationPlan, String> {
        let active = self.active.as_ref().ok_or("нет активной группы показа")?;
        if active.kind != Some(MaterialKind::PowerPoint) {
            return Err("встроенное медиа доступно только для Native PowerPoint".into());
        }
        if active.closing {
            return Err("группа показа закрывается".into());
        }
        if active.target_slide.index() != Some(slide) {
            return Err("медиа относится не к текущему слайду".into());
        }
        let material_sha = active.material.sha256.clone();
        let mut plan = NavigationPlan::default();
        let mut skipped = 0usize;
        for participant in active.participants.values() {
            if !participant.online || participant.display_mode != DisplayMode::Native {
                skipped += 1;
                continue;
            }
            if participant.phase != PresentationPhase::Shown
                || participant.locally_closed
                || participant.actual_show_id != Some(participant.show_id)
                || participant.current_position != Some(ShowPosition::Indexed(slide))
                || !participant.actual_material.as_ref().is_some_and(|file| {
                    file.sha256.eq_ignore_ascii_case(&material_sha)
                        && file.size == active.material.size
                })
            {
                skipped += 1;
                continue;
            }
            let local = participant.agent_id == LOCAL_TARGET;
            let media_present = participant
                .current_media
                .as_ref()
                .is_some_and(|media| media.iter().any(|item| item.shape_id == shape_id));
            if !local && !media_present {
                skipped += 1;
                continue;
            }
            let operation_id = next_operation();
            if local {
                plan.local_media = Some((operation_id, slide, shape_id, control));
                continue;
            }
            if !participant.embedded_media {
                skipped += 1;
                continue;
            }
            plan.media.push(MediaGroupCommand {
                agent_id: participant.agent_id.clone(),
                session_id: participant.session_id,
                show_id: participant.show_id,
                operation_id,
                presentation_sha256: material_sha.clone(),
                slide_number: slide,
                shape_id,
                control
            });
        }
        if let Some(runtime) = active.operator_runtime.as_ref() {
            if runtime.phase == PresentationPhase::Shown
                && runtime.current_slide == Some(slide)
                && runtime
                    .material
                    .sha256
                    .eq_ignore_ascii_case(&active.material.sha256)
                && runtime.material.size == active.material.size
            {
                plan.operator_media = Some((next_operation(), slide, shape_id, control));
            } else {
                skipped += 1;
            }
        }
        if plan.media.is_empty() && plan.local_media.is_none() && plan.operator_media.is_none() {
            return Err(if skipped > 0 {
                "нет Native-участников с подтверждённым медиаобъектом".into()
            } else {
                "медиаобъект не найден на текущем слайде".into()
            });
        }
        if skipped > 0 {
            plan.notice = Some(format!(
                "Управление медиа применено не ко всем участникам: пропущено {skipped}"
            ));
        }
        Ok(plan)
    }

    /// Ручная синхронизация может повторить восстановление или согласование
    /// режима после явной ошибки. Автоматически этот метод не вызывается.
    fn reconcile_manual_modes(&mut self, now: Instant) {
        let Some(active) = self.active.as_mut() else { return };
        for participant in active.participants.values_mut() {
            if participant.agent_id == LOCAL_TARGET
                || !participant.online
                || participant.locally_closed
            {
                continue;
            }
            if let Some(recovery) = participant.recovery.as_mut() {
                if participant.display_mode == DisplayMode::Raster
                    && recovery.phase == RecoveryPhase::WaitingMaterial
                {
                    // Ручная синхронизация повторно проверяет PNG через Transfer.
                    recovery.asset_rechecked = false;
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
                    recovery.error = None;
                    recovery.asset_rechecked = false;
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
        if let Some(runtime) = active.operator_runtime.as_mut() {
            let matches = runtime.current_slide == Some(number)
                && operator_click_matches(
                    target_click,
                    runtime.current_click,
                    runtime.current_click_count,
                );
            if !matches {
                let command = OperatorCommand {
                    operation_id: next_operation(),
                    slide: number,
                    click: target_click,
                    absolute: true,
                };
                runtime.pending = Some(command.clone());
                runtime.pending_at = Some(now);
                plan.operator = Some(command);
            }
        }
        let mut corrected = false;
        for participant in active.participants.values_mut() {
            let Some(click) = participant.sync_correction(target, &material, target_click) else {
                continue;
            };
            let operation_id = next_operation();
            let timeout = if participant.display_mode == DisplayMode::Raster {
                RASTER_CONFIRM_TIMEOUT
            } else {
                SLIDE_CONFIRM_TIMEOUT
            };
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
            if participant.agent_id == LOCAL_TARGET {
                plan.local_target = Some(number);
                plan.local_click = click;
                plan.local_absolute_click = click.is_some() && participant.absolute_click;
            } else {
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
            }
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
        exclude_agent: Option<&str>
    ) -> Result<NavigationPlan, String> {
        self.change_target_inner(
            number,
            None,
            None,
            only_out_of_sync,
            force,
            now,
            next_operation,
            exclude_agent,
            None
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
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
        exclude_agent: Option<&str>
    ) -> Result<NavigationPlan, String> {
        self.change_target_inner(
            number,
            Some(click),
            click_count,
            only_out_of_sync,
            force,
            now,
            next_operation,
            exclude_agent,
            None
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
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
        exclude_agent: Option<&str>,
        include_agents: Option<&HashSet<String>>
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
        active.intent_seq = active.intent_seq.saturating_add(1);
        let intent_seq = active.intent_seq;
        let material_sha = active.material.sha256.clone();
        let mut plan = NavigationPlan::default();
        if exclude_agent != Some(OPERATOR_RUNTIME_ID) {
            if let Some(runtime) = active.operator_runtime.as_mut() {
                runtime.suppressed = None;
                runtime.mismatch_attempts = 0;
                let command = OperatorCommand {
                    operation_id: next_operation(),
                    slide: number,
                    click,
                    absolute: force,
                };
                // Последняя цель заменяет ожидающую, но не отправляется поверх
                // ещё выполняемой COM-команды.
                if let Some(previous) = runtime.pending.replace(command.clone()) {
                    if previous.operation_id != command.operation_id {
                        jlog!(
                            "[ShowCoordinator] OPERATOR_NAV_PENDING_REPLACED show={} old={} new={} slide={} click={:?}",
                            runtime.show_id,
                            previous.operation_id,
                            command.operation_id,
                            command.slide,
                            command.click
                        );
                    }
                }
                runtime.pending_at = Some(now);
                jlog!(
                    "[ShowCoordinator] OPERATOR_NAV_QUEUED show={} operation={} slide={} click={:?} absolute={}",
                    runtime.show_id,
                    command.operation_id,
                    command.slide,
                    command.click,
                    command.absolute
                );
                if runtime.expected.is_none() {
                    plan.operator = Some(command);
                }
            }
        }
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
            let local = participant.agent_id == LOCAL_TARGET;
            // Raster и Native Agent без capability синхронизируются только по
            // номеру слайда; шаг анимации им не отправляется.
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
            let timeout = if participant.display_mode == DisplayMode::Raster {
                RASTER_CONFIRM_TIMEOUT
            } else {
                SLIDE_CONFIRM_TIMEOUT
            };
            participant.pending = Some(PendingSlide {
                operation_id,
                target_slide: number,
                target_click: participant_click,
                absolute_click: force && participant_click.is_some() && participant.absolute_click,
                sent: false,
                accepted: false,
                deadline: now + timeout,
                error: None,
                force
            });
            if participant.phase == PresentationPhase::Shown {
                if local {
                    // Локальный переход отправит Controller после проверки
                    // занятости COM; операция ещё не считается отправленной.
                    plan.local_target = Some(number);
                    plan.local_click = participant_click;
                    plan.local_absolute_click = force
                        && participant_click.is_some()
                        && participant.absolute_click;
                } else if force {
                    mark_inflight(participant);
                    plan.commands.push(SlideCommand {
                        agent_id: participant.agent_id.clone(),
                        session_id: participant.session_id,
                        show_id: participant.show_id,
                        operation_id,
                        position: ShowPosition::Indexed(number),
                        click_index: participant_click,
                        absolute_click: force
                            && participant_click.is_some()
                            && participant.absolute_click,
                    });
                } else {
                    send_pending(participant, &mut plan);
                }
            }
            if local && plan.local_target.is_none() {
                plan.local_target = Some(number);
                plan.local_click = participant_click;
                plan.local_absolute_click = force
                    && participant_click.is_some()
                    && participant.absolute_click;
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
        command: &crate::fleet::protocol::ChairmanVideoCommand,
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
            crate::fleet::protocol::ChairmanVideoControl::Start => {
                crate::fleet::protocol::VideoControl::Start
            }
            crate::fleet::protocol::ChairmanVideoControl::Pause => {
                crate::fleet::protocol::VideoControl::Pause
            }
            crate::fleet::protocol::ChairmanVideoControl::Resume => {
                crate::fleet::protocol::VideoControl::Resume
            }
            crate::fleet::protocol::ChairmanVideoControl::Stop => {
                crate::fleet::protocol::VideoControl::Stop
            }
            crate::fleet::protocol::ChairmanVideoControl::Restart => {
                crate::fleet::protocol::VideoControl::Restart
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
        command: &crate::fleet::protocol::ChairmanMediaCommand,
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
        if event.sequence <= chairman.last_sequence {
            // Повтор или запоздавшее событие прежнего наблюдения.
            return Ok(NavigationPlan::default());
        }
        let sequence = event.sequence;
        let slide = event.slide;
        let target_slide = active.target_slide;
        let target_click = active.target_click;
        let target_click_count = active.target_click_count;
        let pending_op = active.participants.get(agent_id).and_then(|participant| {
            participant
                .pending
                .as_ref()
                .map(|pending| pending.operation_id)
                .or_else(|| participant.inflight.map(|(operation_id, _)| operation_id))
        });
        if let Some(operation_id) = pending_op {
            if event.goto_operation_id != operation_id {
                // Событие могло быть создано до прихода GoTo Controller.
                // Принять его как новую цель нельзя: команда ещё может
                // изменить фактический слайд.
                if let Some(chairman) = self.chairman.as_mut() {
                    chairman.last_sequence = sequence;
                }
                jlog!(
                    "[ShowCoordinator] CHAIRMAN_NAV_DEFERRED agent={agent_id} slide={slide} seq={sequence} pending_op={operation_id} event_op={}",
                    event.goto_operation_id
                );
                return Ok(NavigationPlan::default());
            }
            // Agent подтвердил, что событие наблюдено уже после завершения
            // команды Controller. Это самостоятельный переход, а не её эхо.
            if let Some(active) = self.active.as_mut() {
                if let Some(participant) = active.participants.get_mut(agent_id) {
                    participant.pending = None;
                    participant.inflight = None;
                }
            }
        }
        let same_position = target_slide == ShowPosition::Indexed(slide)
            && match event.click_index {
                None => true,
                Some(click) => {
                    target_click == Some(click)
                        && target_click_count
                            .zip(event.click_count)
                            .is_none_or(|(current, observed)| current == observed)
                }
            };
        if same_position {
            if let Some(chairman) = self.chairman.as_mut() {
                chairman.last_sequence = sequence;
            }
            return Ok(NavigationPlan::default());
        }
        if let Some(chairman) = self.chairman.as_mut() {
            chairman.last_sequence = sequence;
        }
        if let Some(active) = self.active.as_mut() {
            if let Some(participant) = active.participants.get_mut(agent_id) {
                participant.current_position = Some(ShowPosition::Indexed(slide));
                participant.current_click = event.click_index;
                participant.current_click_count = event.click_count;
            }
        }
        jlog!(
            "[ShowCoordinator] CHAIRMAN_NAV agent={agent_id} slide={slide} click={:?} count={:?} epoch={} seq={sequence}",
            event.click_index,
            event.click_count,
            event.authority_epoch
        );
        if let Some(click) = event.click_index {
            let mut plan = self.change_target_click(
                slide,
                click,
                event.click_count,
                false,
                false,
                now,
                next_operation,
                Some(agent_id)
            )?;
            self.append_animation_limit(&mut plan);
            Ok(plan)
        } else {
            let mut plan =
                self.change_target(slide, false, false, now, next_operation, Some(agent_id))?;
            self.append_animation_limit(&mut plan);
            Ok(plan)
        }
    }

    #[cfg(test)]
    pub fn on_status(&mut self, agent_id: &str, status: &PresentationStatus, now: Instant) -> NavigationPlan {
        self.on_status_reconciled(agent_id, status, now, &mut || 0)
    }

    pub fn on_status_reconciled(
        &mut self,
        agent_id: &str,
        status: &PresentationStatus,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let mut plan = NavigationPlan::default();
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
            let closing = active.closing;
            let participant = active.participants.get_mut(agent_id).expect("participant checked");
            if !session_matches(participant, status, trusted_session)
                || !apply_status(participant, status, active.kind)
            {
                return plan;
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
        let participant = active.participants.get_mut(agent_id)?;
        if !apply_status(participant, status, kind) {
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
                slide: (transition.desired == DisplayMode::Raster)
                    .then_some(target.unwrap_or(1)),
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
        let retired_release = matches!(status.phase, PresentationPhase::Idle | PresentationPhase::Failed)
            && self.retired.contains_key(&(agent_id.to_string(), status.show_id));
        let retired_known = self
            .retired
            .get(&(agent_id.to_string(), status.show_id))
            .is_some_and(|retired| {
                status
                    .file
                    .as_ref()
                    .is_none_or(|file| same_material(&retired.material, Some(file)))
            });
        self.apply_retired_status(agent_id, status, trusted_session);
        let recovery_click = self.active.as_ref().and_then(|active| {
            active
                .participants
                .get(agent_id)
                .filter(|_| active.kind == Some(MaterialKind::PowerPoint))
                .and_then(|participant| {
                    active.target_click.filter(|_| {
                        participant.animation_sync
                            && participant.display_mode == DisplayMode::Native
                    })
                })
        });
        let Some(active) = self.active.as_mut() else { return plan };
        let Some(participant) = active.participants.get_mut(agent_id) else { return plan };
        if !session_matches(participant, status, trusted_session) {
            return plan;
        }
        if retired_release && participant.show_id != status.show_id && !active.closing {
            // Освобождение A не доказывает отсутствие B и не отменяет Open B.
            self.finish_active_if_closed();
            return plan;
        }
        let actual_kind = status.file.as_ref().and_then(|file| MaterialKind::from_name(&file.name)).or(active.kind);
        if !apply_status(participant, status, actual_kind) {
            return plan;
        }
        if !status.confirmed {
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
                if retired_known {
                    // Это известный прежний runtime: сначала закрываем его,
                    // активный показ не открываем поверх.
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::WaitingMaterial;
                        recovery.error = Some("ожидается закрытие прежнего показа".into());
                    }
                } else {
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
                }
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
                    recovery.asset_rechecked = false;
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

        if desired && status.phase == PresentationPhase::Shown {
            participant.locally_closed = false;
            active.started_at.get_or_insert(now);
            if status.error.is_none()
                && participant.actual_display_mode != Some(participant.display_mode)
            {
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
            let fatal_error = if status.focus == PresentationFocus::Unconfirmed {
                None
            } else {
                status.error.clone()
            };
            if let Some(error) = fatal_error {
                participant.error = Some(error.clone());
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.phase = RecoveryPhase::Navigating;
                    recovery.error = Some(error);
                }
                if let ShowPosition::Indexed(number) = target {
                    if participant.current_position != Some(target)
                        && participant.pending.is_none()
                    {
                        let operation_id = next_operation();
                        let timeout = if participant.display_mode == DisplayMode::Raster {
                            RASTER_CONFIRM_TIMEOUT
                        } else {
                            SLIDE_CONFIRM_TIMEOUT
                        };
                        participant.pending = Some(PendingSlide {
                            operation_id,
                            target_slide: number,
                            target_click: recovery_click,
                            absolute_click: recovery_click.is_some()
                                && participant.absolute_click,
                            sent: false,
                            accepted: false,
                            deadline: now + timeout,
                            error: None,
                            force: false
                        });
                    }
                    let operation_id = participant.pending.as_ref().map(|pending| pending.operation_id);
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.operation_id = operation_id;
                    }
                    send_pending(participant, &mut plan);
                    if participant.position_matches(number, recovery_click)
                        && participant.pending.is_none()
                        && participant.inflight.is_none()
                    {
                        if let Some(recovery) = participant.recovery.as_mut() {
                            recovery.phase = RecoveryPhase::Failed;
                            recovery.error = Some(
                                "Показ подтверждён с ошибкой; требуется повторная синхронизация".into()
                            );
                        }
                    }
                }
                self.finish_active_if_closed();
                return plan;
            }
            match target {
                ShowPosition::Single => {
                    if participant.current_position == Some(ShowPosition::Single) {
                        participant.pending = None;
                        participant.inflight = None;
                        participant.recovery = None;
                    }
                }
                ShowPosition::Indexed(number) => {
                    if !participant.slide_sync {
                        participant.pending = None;
                        participant.inflight = None;
                        participant.error = Some("Agent не поддерживает синхронизацию позиции".into());
                        if let Some(recovery) = participant.recovery.as_mut() {
                            recovery.phase = RecoveryPhase::Failed;
                            recovery.error = participant.error.clone();
                        }
                    } else if participant.position_matches(number, recovery_click)
                        && participant.inflight.is_none()
                        && participant.pending.is_none()
                    {
                        participant.recovery = None;
                    } else {
                        if participant.pending.is_none()
                            && (!participant.position_matches(number, recovery_click)
                                || participant.inflight.is_some())
                        {
                            let operation_id = next_operation();
                            let timeout = if participant.display_mode == DisplayMode::Raster {
                                RASTER_CONFIRM_TIMEOUT
                            } else {
                                SLIDE_CONFIRM_TIMEOUT
                            };
                            participant.pending = Some(PendingSlide {
                                operation_id,
                                target_slide: number,
                                target_click: recovery_click,
                                absolute_click: recovery_click.is_some()
                                    && participant.absolute_click,
                                sent: false,
                                accepted: false,
                                deadline: now + timeout,
                                error: None,
                                force: false
                            });
                        }
                        let operation_id = participant.pending.as_ref().map(|pending| pending.operation_id);
                        if let Some(recovery) = participant.recovery.as_mut() {
                            recovery.phase = RecoveryPhase::Navigating;
                            recovery.operation_id = operation_id;
                        }
                        send_pending(participant, &mut plan);
                        if participant.position_matches(number, recovery_click)
                            && participant.pending.is_none()
                            && participant.inflight.is_none()
                        {
                            participant.recovery = None;
                        }
                    }
                }
                ShowPosition::NotApplicable => participant.recovery = None,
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
                recovery.phase = RecoveryPhase::Opening;
                recovery.operation_id = Some(status.operation_id);
                if status_error.is_some() {
                    recovery.error = status_error;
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
                    recovery.phase = RecoveryPhase::WaitingMaterial;
                    recovery.operation_id = None;
                    recovery.retry_at = (status.phase == PresentationPhase::Failed).then_some(now + RECOVERY_RETRY_DELAY);
                    recovery.error = status.error.clone();
                }
            }
        }
        self.confirm_observed_restore_click();
        self.finish_active_if_closed();
        plan
    }

    fn apply_retired_status(&mut self, agent_id: &str, status: &PresentationStatus, trusted_session: bool) {
        let key = (agent_id.to_string(), status.show_id);
        let Some(retired) = self.retired.get_mut(&key) else { return };
        let idle_without_file = status.phase == PresentationPhase::Idle && status.file.is_none() && status.confirmed;
        if !same_material(&retired.material, status.file.as_ref()) && !idle_without_file {
            return;
        }
        if !session_matches(&mut retired.participant, status, trusted_session)
            || !apply_status(&mut retired.participant, status, MaterialKind::from_name(&retired.material.name))
        {
            return;
        }
        if status.phase == PresentationPhase::Idle {
            self.retired.remove(&key);
            self.retired_close_ops.remove(&key);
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

    /// Синхронная отправка Close retired-показу не удалась: разрешаем
    /// ограниченный повтор. После исчерпания попыток ошибка остаётся видимой,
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
        } else {
            state.retry_at = Some(now + RECOVERY_RETRY_DELAY);
        }
    }

    pub fn recovery_requests(&self) -> Vec<OpenCommand> {
        let Some(active) = self.active.as_ref() else { return Vec::new() };
        if active.closing {
            return Vec::new();
        }
        let target = active.target_slide.index().unwrap_or(1);
        active.participants.values().filter(|participant| {
            participant.online
                && participant.recovery.as_ref().is_some_and(|recovery| recovery.phase == RecoveryPhase::WaitingMaterial)
        }).map(|participant| OpenCommand {
            agent_id: participant.agent_id.clone(),
            session_id: participant.session_id,
            show_id: participant.show_id,
            operation_id: 0,
            intent_seq: active.intent_seq,
            file: active.material.clone(),
            display_mode: participant.display_mode,
            slide: (participant.display_mode == DisplayMode::Raster).then_some(target),
            total_slides: (participant.display_mode == DisplayMode::Raster).then_some(active.total_slides).flatten()
        }).collect()
    }

    /// Одноразовая проверка точного целевого PNG для Raster-recovery. UI
    /// передаёт запрос существующему Fleet Transfer; сам координатор не
    /// создаёт второй канал передачи.
    pub fn recovery_asset_request(&mut self, agent_id: &str) -> Option<OpenCommand> {
        let active = self.active.as_mut()?;
        if active.closing {
            return None;
        }
        let target = active.target_slide.index().unwrap_or(1);
        let total = active.total_slides;
        let material = active.material.clone();
        let intent_seq = active.intent_seq;
        let participant = active.participants.get_mut(agent_id)?;
        if !participant.online || participant.display_mode != DisplayMode::Raster {
            return None;
        }
        let recovery = participant.recovery.as_mut()?;
        if recovery.phase != RecoveryPhase::WaitingMaterial || recovery.asset_rechecked {
            return None;
        }
        recovery.asset_rechecked = true;
        Some(OpenCommand {
            agent_id: participant.agent_id.clone(),
            session_id: participant.session_id,
            show_id: participant.show_id,
            operation_id: 0,
            intent_seq,
            file: material,
            display_mode: DisplayMode::Raster,
            slide: Some(target),
            total_slides: total
        })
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
        let Some(active) = self.active.as_mut() else { return plan };
        if active.closing || active.intent_seq != request.intent_seq || active.material.sha256 != request.file.sha256 {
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
        let Some(recovery) = participant.recovery.as_mut() else { return plan };
        if recovery.phase != RecoveryPhase::WaitingMaterial
            || recovery.intent_seq != request.intent_seq
            || recovery.retry_at.is_some_and(|deadline| now < deadline)
            || recovery.open_attempts >= MAX_RECOVERY_OPENS
        {
            if recovery.open_attempts >= MAX_RECOVERY_OPENS {
                recovery.phase = RecoveryPhase::Failed;
                recovery.error.get_or_insert_with(|| "исчерпаны попытки автоматического восстановления".into());
            }
            return plan;
        }
        if request.display_mode == DisplayMode::Raster
            && (!participant.slide_sync || target.is_none())
        {
            recovery.phase = RecoveryPhase::Failed;
            recovery.operation_id = None;
            recovery.retry_at = None;
            recovery.error = Some("Raster недоступен без абсолютной навигации или целевой позиции".into());
            participant.error = recovery.error.clone();
            return plan;
        }
        let operation_id = next_operation();
        recovery.phase = RecoveryPhase::Opening;
        recovery.operation_id = Some(operation_id);
        recovery.open_attempts = recovery.open_attempts.saturating_add(1);
        recovery.retry_at = None;
        recovery.error = None;
        let mut command = request.clone();
        command.operation_id = operation_id;
        // Цель могла измениться после создания запроса: OpenRaster должен
        // сразу использовать последнюю позицию оператора.
        if request.display_mode == DisplayMode::Raster {
            command.slide = Some(target.unwrap_or(1));
            command.total_slides = total;
        }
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
    /// 8.10 FIX: операторский PowerPoint связан с активной группой, но не
    /// является её участником. Идентичность проверяется по group_id/show_id/SHA.
    #[allow(dead_code)]
    pub fn note_operator_runtime(
        &mut self,
        group_id: u64,
        show_id: u64,
        material: FileMeta
    ) -> bool {
        let Some(active) = self.active.as_mut() else { return false };
        if active.group_id != group_id
            || active.kind != Some(MaterialKind::PowerPoint)
            || show_id == 0
            || !active.material.sha256.eq_ignore_ascii_case(&material.sha256)
            || active.material.size != material.size
        {
            return false;
        }
        if active.operator_runtime.as_ref().is_some_and(|runtime| {
            runtime.show_id == show_id
                && runtime.material.sha256.eq_ignore_ascii_case(&material.sha256)
                && runtime.material.size == material.size
        }) {
            return true;
        }
        active.operator_runtime = Some(OperatorRuntime {
            group_id,
            show_id,
            material,
            phase: PresentationPhase::Preparing,
            current_slide: None,
            current_click: None,
            current_click_count: None,
            total_slides: None,
            pending: None,
            expected: None,
            expected_at: None,
            pending_at: None,
            last_completed: None,
            timeout_reported: false,
            position_log: None,
            suppressed: None,
            actual_at_send: None,
            mismatch_attempts: 0,
        });
        true
    }

    /// Привести цель шага к подтверждённому ClickCount текущего слайда.
    /// `None` не считается нулём; при подтверждённом нуле недопустимый шаг
    /// 1/0 превращается в 0/0 и больше не отправляется как абсолютная
    /// коррекция. Логируется только изменение.
    fn normalize_active_animation_target(&mut self, slide: Option<u32>, count: Option<i32>) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(slide) = slide.filter(|slide| *slide > 0) else { return };
        if active.target_slide != ShowPosition::Indexed(slide) {
            return;
        }
        let Some(count) = count.filter(|count| *count >= 0) else { return };
        let old_click = active.target_click;
        let old_count = active.target_click_count;
        if let Some(click) = normalize_animation_click(old_click, Some(count)) {
            if old_click.is_some_and(|old| old >= 0 && old > count) {
                jlog!(
                    "[ShowCoordinator] ANIMATION_TARGET_INVALID slide={slide} requested={old_click:?} count={count} corrected={click}"
                );
            }
            active.target_click = Some(click);
        }
        if old_count != Some(count) {
            jlog!(
                "[ShowCoordinator] ANIMATION_COUNT_CHANGED slide={slide} old={old_count:?} new={count}"
            );
            active.target_click_count = Some(count);
        }
    }

    #[allow(dead_code)]
    pub fn on_operator_position(
        &mut self,
        show_id: u64,
        phase: PresentationPhase,
        slide: Option<u32>,
        total_slides: Option<u32>,
        click_index: Option<i32>,
        click_count: Option<i32>
    ) -> bool {
        // Идентичность события проверяется до любой нормализации цели:
        // запоздавший Pos не должен менять target_click/target_click_count.
        {
            let Some(active) = self.active.as_ref() else { return false };
            let Some(runtime) = active.operator_runtime.as_ref() else { return false };
            if runtime.show_id != show_id
                || !runtime.material.sha256.eq_ignore_ascii_case(&active.material.sha256)
                || runtime.material.size != active.material.size
            {
                return false;
            }
        }
        self.normalize_active_animation_target(slide, click_count);
        let Some(active) = self.active.as_mut() else { return false };
        let Some(runtime) = active.operator_runtime.as_mut() else { return false };
        let previous = (runtime.current_slide, runtime.current_click);
        let observed = (slide.filter(|slide| *slide > 0), click_index);
        if previous != observed {
            runtime.mismatch_attempts = 0;
        }
        if let Some((suppressed_slide, _, suppressed_count)) = runtime.suppressed {
            if observed.0 != Some(suppressed_slide) || click_count != suppressed_count {
                runtime.suppressed = None;
                jlog!(
                    "[ShowCoordinator] ANIMATION_SEQUENCE_CANCELLED show={show_id} slide={} observed={:?}/{:?} reason=state_changed",
                    suppressed_slide,
                    observed.0,
                    observed.1
                );
            }
        }
        runtime.phase = phase;
        runtime.current_slide = observed.0;
        runtime.current_click = observed.1;
        runtime.current_click_count = click_count;
        if let Some(total) = total_slides.filter(|total| *total > 0) {
            runtime.total_slides = Some(total);
            active.total_slides = Some(total);
        }
        if let Some(expected) = runtime.expected.clone() {
            if operator_target_matches(
                observed.0,
                observed.1,
                runtime.current_click_count,
                &expected,
            ) {
                // Это наблюдаемая позиция уже отправленной команды, но ещё не
                // подтверждение COM. Expected освобождает только
                // GotoCompleted/ошибка/timeout, иначе следующая команда может
                // уйти поверх ещё выполняющегося вызова.
                let elapsed_ms = runtime
                    .expected_at
                    .map_or(0, |at| at.elapsed().as_millis() as u64);
                jlog!(
                    "[ShowCoordinator] OPERATOR_NAV_POSITION show={show_id} operation={} slide={} click={:?}/{:?} elapsed={elapsed_ms}ms waiting=GotoCompleted",
                    expected.operation_id,
                    expected.slide,
                    expected.click,
                    runtime.current_click_count
                );
                return false;
            }
            let Some(previous_slide) = previous.0 else {
                // Первое наблюдение после отправки команды ещё не доказывает
                // нативное действие.
                return false;
            };
            let Some(observed_slide) = observed.0 else {
                return false;
            };
            // Пока одна команда выполняется, PowerPoint может сообщать
            // промежуточные слайды на пути к цели. Это не действие оператора:
            // иначе запоздавший Pos от уже отправленной очереди откатывал бы
            // цель группы и заново рассылал пройденные переходы.
            let intermediate = if expected.slide >= previous_slide {
                observed_slide > previous_slide && observed_slide <= expected.slide
            } else {
                observed_slide < previous_slide && observed_slide >= expected.slide
            };
            // Любая наблюдаемая позиция, пока COM-вызов не завершён, не
            // освобождает expected и не создаёт новое намерение. Пользователь
            // может поставить новую цель через pending; её отправит
            // GotoCompleted/ошибка/ timeout. Одинаковая позиция каждого кадра
            // не пишется повторно.
            let observed_key = (Some(observed_slide), observed.1);
            if runtime.position_log != Some(observed_key) {
                runtime.position_log = Some(observed_key);
                jlog!(
                    "[ShowCoordinator] OPERATOR_NAV_POSITION_DURING_COMMAND show={show_id} operation={} observed={observed_slide}/{:?} previous={previous_slide} intermediate={intermediate} waiting=GotoCompleted",
                    expected.operation_id,
                    observed.1
                );
            }
            return false;
        }
        // Успешный GotoCompleted мог завершиться раньше, чем пришёл Pos.
        // Такой Pos подтверждает нашу команду, а не является новым вводом.
        if let Some((completed, at)) = runtime.last_completed.clone() {
            if operator_target_matches(
                observed.0,
                observed.1,
                runtime.current_click_count,
                &completed,
            ) || (observed.0 == Some(completed.slide)
                && at.elapsed() <= OPERATOR_COMPLETED_GRACE)
            {
                runtime.last_completed = None;
                return false;
            }
            if at.elapsed() <= OPERATOR_COMPLETED_GRACE {
                if let Some(previous_slide) = previous.0 {
                    if let Some(observed_slide) = observed.0 {
                        let intermediate = if completed.slide >= previous_slide {
                            observed_slide > previous_slide && observed_slide <= completed.slide
                        } else {
                            observed_slide < previous_slide && observed_slide >= completed.slide
                        };
                        if intermediate || observed_slide == previous_slide {
                            return false;
                        }
                    }
                }
            }
            runtime.last_completed = None;
        }
        match previous {
            (None, _) => false,
            _ => previous != observed,
        }
    }

    /// Забрать отложенную команду операторскому runtime после поздней
    /// готовности. Уже отправленная команда ожидает подтверждения в expected.
    #[allow(dead_code)]
    pub fn take_operator_command(&mut self, show_id: u64) -> Option<OperatorCommand> {
        let active = self.active.as_mut()?;
        let runtime = active.operator_runtime.as_mut()?;
        if runtime.show_id != show_id || runtime.phase != PresentationPhase::Shown {
            return None;
        }
        // Не более одной выполняемой COM-команды. Новая цель остаётся в
        // pending и заменит предыдущую, а не создаст очередь.
        if runtime.expected.is_some() {
            return None;
        }
        runtime.pending.take()
    }

    #[allow(dead_code)]
    pub fn operator_has_expected(&self, show_id: u64) -> bool {
        self.active
            .as_ref()
            .and_then(|active| active.operator_runtime.as_ref())
            .is_some_and(|runtime| runtime.show_id == show_id && runtime.expected.is_some())
    }

    /// Подтвердить факт постановки команды в COM; expected отделяет её от
    /// запоздавших сообщений о старой позиции.
    #[allow(dead_code)]
    pub fn operator_command_sent(&mut self, show_id: u64, command: &OperatorCommand) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(runtime) = active.operator_runtime.as_mut() else { return };
        if runtime.show_id != show_id {
            return;
        }
        if runtime
            .expected
            .as_ref()
            .is_some_and(|expected| expected.operation_id != command.operation_id)
        {
            // Подтверждение старой операции не должно подменять идентичность
            // уже ожидаемой новой.
            return;
        }
        let wait_ms = runtime
            .pending_at
            .take()
            .map_or(0, |at| at.elapsed().as_millis() as u64);
        if runtime
            .pending
            .as_ref()
            .is_some_and(|pending| pending.operation_id == command.operation_id)
        {
            runtime.pending = None;
        }
        runtime.last_completed = None;
        runtime.expected = Some(command.clone());
        runtime.expected_at = Some(Instant::now());
        runtime.timeout_reported = false;
        runtime.position_log = None;
        runtime.actual_at_send = Some((
            runtime.current_slide,
            runtime.current_click,
            runtime.current_click_count,
        ));
        jlog!(
            "[ShowCoordinator] OPERATOR_NAV_STARTED show={show_id} operation={} slide={} click={:?} absolute={} wait={wait_ms}ms",
            command.operation_id,
            command.slide,
            command.click,
            command.absolute
        );
    }

    #[allow(dead_code)]
    pub fn operator_command_failed(&mut self, show_id: u64, operation_id: u64) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(runtime) = active.operator_runtime.as_mut() else { return };
        if runtime.show_id != show_id {
            return;
        }
        if runtime
            .pending
            .as_ref()
            .is_some_and(|pending| pending.operation_id == operation_id)
        {
            runtime.pending = None;
        }
        if runtime
            .expected
            .as_ref()
            .is_some_and(|expected| expected.operation_id == operation_id)
        {
            runtime.expected = None;
            runtime.expected_at = None;
            runtime.timeout_reported = false;
            runtime.last_completed = None;
            runtime.position_log = None;
        }
    }

    /// Асинхронный результат COM-перехода операторского runtime. Успешный
    /// GotoCompleted освобождает именно эту операцию: ждать Pos больше не нужно,
    /// а следующая команда не попадёт поверх незавершённой.
    #[allow(dead_code)]
    pub fn on_operator_goto_result(
        &mut self,
        show_id: u64,
        operation_id: u64,
        result: Result<(), String>,
    ) {
        let Some(active) = self.active.as_mut() else { return };
        let Some(runtime) = active.operator_runtime.as_mut() else { return };
        if runtime.show_id != show_id
            || !runtime
                .expected
                .as_ref()
                .is_some_and(|expected| expected.operation_id == operation_id)
        {
            jlog!(
                "[ShowCoordinator] OPERATOR_NAV_STALE_RESULT show={show_id} operation={operation_id}"
            );
            return;
        }
        let Some(command) = runtime.expected.take() else { return };
        let elapsed_ms = runtime
            .expected_at
            .take()
            .map_or(0, |at| at.elapsed().as_millis() as u64);
        runtime.timeout_reported = false;
        runtime.position_log = None;
        let actual_match = operator_target_matches(
            runtime.current_slide,
            runtime.current_click,
            runtime.current_click_count,
            &command,
        );
        match result {
            Ok(()) if actual_match => {
                runtime.suppressed = None;
                runtime.mismatch_attempts = 0;
                runtime.last_completed = Some((command.clone(), Instant::now()));
                jlog!(
                    "[ShowCoordinator] OPERATOR_NAV_COMPLETED show={show_id} operation={operation_id} slide={} click={:?} actual={:?}/{:?} elapsed={elapsed_ms}ms",
                    command.slide,
                    command.click,
                    runtime.current_click,
                    runtime.current_click_count
                );
            }
            Ok(()) => {
                // COM-вызов завершился, но запрошенный шаг не достигнут.
                // Не выдавать его за подтверждённую позицию.
                jlog!(
                    "[ShowCoordinator] NAV_COMPLETED_WITH_MISMATCH show={show_id} operation={operation_id} requested={}/{:?} actual={:?}/{:?} count={:?} elapsed={elapsed_ms}ms",
                    command.slide,
                    command.click,
                    runtime.current_slide,
                    runtime.current_click,
                    runtime.current_click_count
                );
                let actual = (
                    runtime.current_slide,
                    runtime.current_click,
                    runtime.current_click_count,
                );
                if runtime.actual_at_send != Some(actual) {
                    runtime.mismatch_attempts = 0;
                } else {
                    runtime.mismatch_attempts = runtime.mismatch_attempts.saturating_add(1);
                }
                if runtime.mismatch_attempts >= 2 {
                    runtime.suppressed = Some((
                        command.slide,
                        command.click,
                        runtime.current_click_count,
                    ));
                    jlog!(
                        "[ShowCoordinator] ANIMATION_CORRECTION_SUPPRESSED show={show_id} operation={operation_id} slide={} click={:?} reason=no_progress",
                        command.slide,
                        command.click
                    );
                }
                let invalid_target = command.click.is_some_and(|click| {
                    click >= 0
                        && runtime
                            .current_click_count
                            .is_some_and(|count| count >= 0 && click > count)
                });
                if !invalid_target {
                    jlog!(
                        "[ShowCoordinator] ANIMATION_STEP_MISMATCH show={show_id} operation={operation_id} requested={}/{:?} actual={:?}/{:?}",
                        command.slide,
                        command.click,
                        runtime.current_click,
                        runtime.current_click_count
                    );
                }
                if invalid_target {
                    runtime.suppressed = Some((
                        command.slide,
                        command.click,
                        runtime.current_click_count,
                    ));
                    jlog!(
                        "[ShowCoordinator] ANIMATION_TARGET_INVALID show={show_id} operation={operation_id} requested={}/{:?} count={:?}",
                        command.slide,
                        command.click,
                        runtime.current_click_count
                    );
                    jlog!(
                        "[ShowCoordinator] ANIMATION_CORRECTION_SUPPRESSED show={show_id} operation={operation_id} slide={} click={:?} reason=invalid_target",
                        command.slide,
                        command.click
                    );
                }
            }
            Err(error) => {
                runtime.pending = None;
                jlog!(
                    "[ShowCoordinator] OPERATOR_NAV_FAILED show={show_id} operation={operation_id} slide={} click={:?} actual={:?}/{:?} elapsed={elapsed_ms}ms reason={error}",
                    command.slide,
                    command.click,
                    runtime.current_click,
                    runtime.current_click_count
                );
                if error.contains("вне диапазона")
                    || error.contains("вне допустимого")
                    || error.contains("подтверждённого диапазона")
                {
                    runtime.suppressed = Some((
                        command.slide,
                        command.click,
                        runtime.current_click_count,
                    ));
                    jlog!(
                        "[ShowCoordinator] ANIMATION_TARGET_INVALID show={show_id} operation={operation_id} requested={}/{:?} count={:?}",
                        command.slide,
                        command.click,
                        runtime.current_click_count
                    );
                    jlog!(
                        "[ShowCoordinator] ANIMATION_CORRECTION_SUPPRESSED show={show_id} operation={operation_id} slide={} click={:?} count={:?} reason=invalid",
                        command.slide,
                        command.click,
                        runtime.current_click_count
                    );
                }
            }
        }
    }

    /// Отметить, что GotoCompleted не пришёл за отведённое время. Метод сам
    /// не освобождает expected: UI после этого вызывает
    /// `operator_command_failed` и заново сверяет актуальную позицию. Так
    /// timeout не считается подтверждением COM, но и не блокирует навигацию
    /// навсегда. Работающий COM-вызов не прерывается, а новая цель остаётся
    /// одной pending-командой.
    #[allow(dead_code)]
    pub fn operator_command_timeout(&mut self, show_id: u64, now: Instant) -> Option<u64> {
        let active = self.active.as_mut()?;
        let runtime = active.operator_runtime.as_mut()?;
        if runtime.show_id != show_id || runtime.timeout_reported {
            return None;
        }
        let at = runtime.expected_at?;
        if now.saturating_duration_since(at) < OPERATOR_COMMAND_TIMEOUT {
            return None;
        }
        let operation_id = runtime.expected.as_ref()?.operation_id;
        runtime.timeout_reported = true;
        jlog!(
            "[ShowCoordinator] OPERATOR_NAV_TIMEOUT show={show_id} operation={operation_id} elapsed={}ms waiting=GotoCompleted",
            now.saturating_duration_since(at).as_millis()
        );
        Some(operation_id)
    }

    /// Идёт ли операторская навигация: optional preview exports должны
    /// уступить COM-навигации, пока очередь не успокоилась.
    #[allow(dead_code)]
    pub fn operator_navigation_busy(&self) -> bool {
        self.active
            .as_ref()
            .and_then(|active| active.operator_runtime.as_ref())
            .is_some_and(|runtime| {
                runtime.expected.is_some()
                    || runtime.pending.is_some()
                    || runtime.last_completed.as_ref().is_some_and(|(_, at)| {
                        at.elapsed() <= OPERATOR_COMPLETED_GRACE
                    })
            })
    }

    /// Догнать актуальную цель группы после поздней готовности/Recovery.
    /// Не создаёт команду, если уже есть pending/expected или позиция совпала.
    #[allow(dead_code)]
    pub fn ensure_operator_target(
        &mut self,
        show_id: u64,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Option<OperatorCommand> {
        let active = self.active.as_mut()?;
        if active.closing {
            return None;
        }
        // При председателе операторский PowerPoint не является источником
        // управления, но обязан догонять актуальную цель группы. Локальная
        // команда не рассылается и обратного управления не создаёт.
        let target = active.target_slide.index()?;
        let mut target_click = active.target_click;
        if let Some(click) = normalize_animation_click(target_click, active.target_click_count) {
            if target_click.is_some_and(|old| old >= 0 && old > click) {
                jlog!(
                    "[ShowCoordinator] ANIMATION_TARGET_INVALID slide={target} requested={target_click:?} count={:?} corrected={click}",
                    active.target_click_count
                );
                active.target_click = Some(click);
                target_click = Some(click);
            }
        }
        let runtime = active.operator_runtime.as_mut()?;
        if runtime.show_id != show_id || runtime.phase != PresentationPhase::Shown {
            return None;
        }
        if runtime.pending.is_some() || runtime.expected.is_some() {
            return None;
        }
        if runtime.suppressed.is_some_and(|(slide, click, count)| {
            slide == target
                && click == target_click
                && count == runtime.current_click_count
        }) {
            return None;
        }
        let matches = runtime.current_slide == Some(target)
            && operator_click_matches(
                target_click,
                runtime.current_click,
                runtime.current_click_count,
            );
        if matches {
            return None;
        }
        // Обычный догоняющий шаг выполняем последовательно: не больше одного
        // Click за COM-вызов. Абсолютный GotoClick оставляем для cross-slide,
        // Restore/Recovery и служебного -2.
        let (command_click, absolute) = match target_click {
            Some(click) if click >= 0 && runtime.current_slide == Some(target) => {
                match runtime.current_click {
                    Some(actual) if click > actual => (Some(actual.saturating_add(1)), false),
                    Some(actual) if click < actual => (Some(actual.saturating_sub(1)), false),
                    Some(_) => (target_click, true),
                    None => (target_click, true),
                }
            }
            _ => (target_click, true),
        };
        let command = OperatorCommand {
            operation_id: next_operation(),
            slide: target,
            click: command_click,
            absolute,
        };
        if command.click != target_click {
            jlog!(
                "[ShowCoordinator] ANIMATION_SEQUENCE_QUEUED show={show_id} slide={target} target_click={target_click:?} step_click={:?} absolute={absolute}",
                command.click
            );
        }
        runtime.pending = Some(command.clone());
        runtime.pending_at = Some(Instant::now());
        Some(command)
    }

    /// 8.10 FIX: навигация операторского runtime без участия Controller.
    /// Источник не получает обратную команду; удалённые участники получают
    /// только необходимое изменение цели.
    #[allow(dead_code)]
    pub fn on_operator_navigation(
        &mut self,
        event: &LocalNavigationEvent,
        total_slides: Option<u32>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let Some(active) = self.active.as_ref() else {
            return NavigationPlan::default();
        };
        if active.kind != Some(MaterialKind::PowerPoint)
            || active.participants.contains_key(LOCAL_TARGET)
            || active.closing
            || self.chairman.is_some()
            || event.show_id == 0
            || event.slide == 0
            || event.authority_epoch != self.authority_epoch
            || !event
                .presentation_sha256
                .eq_ignore_ascii_case(&active.material.sha256)
            || event.click_index.is_some_and(|click| click < 0)
            || event.click_count.is_some_and(|count| count < 0)
            || event
                .click_index
                .zip(event.click_count)
                .is_some_and(|(click, count)| click > count)
        {
            return NavigationPlan::default();
        }
        let Some(runtime) = active.operator_runtime.as_ref() else {
            return NavigationPlan::default();
        };
        if runtime.show_id != event.show_id
            || runtime.group_id != active.group_id
            || !runtime
                .material
                .sha256
                .eq_ignore_ascii_case(&active.material.sha256)
            || runtime.material.size != active.material.size
            || runtime.phase != PresentationPhase::Shown
            || runtime.current_slide.is_none()
            || runtime
                .total_slides
                .is_some_and(|total| event.slide > total)
            || total_slides.is_some_and(|total| event.slide > total)
        {
            return NavigationPlan::default();
        }
        let observed = ShowPosition::Indexed(event.slide);
        if active.target_slide == observed
            && match event.click_index {
                None => true,
                Some(click) if active.target_click == Some(click) => true,
                Some(0)
                    if active.target_click.is_none()
                        && (runtime.current_slide != Some(event.slide)
                            || runtime.current_click.is_none()) =>
                {
                    true
                }
                _ => false,
            }
        {
            return NavigationPlan::default();
        }
        if runtime.current_slide == Some(event.slide)
            && runtime.current_click == event.click_index
            && active.target_slide == ShowPosition::Indexed(event.slide)
            && active.target_click == event.click_index
        {
            return NavigationPlan::default();
        }
        {
            let Some(active) = self.active.as_mut() else {
                return NavigationPlan::default();
            };
            if let Some(runtime) = active.operator_runtime.as_mut() {
                runtime.current_slide = Some(event.slide);
                runtime.current_click = event.click_index;
                runtime.current_click_count = event.click_count;
                runtime.pending = None;
                runtime.expected = None;
                runtime.expected_at = None;
                if let Some(total) = total_slides.filter(|total| *total > 0) {
                    runtime.total_slides = Some(total);
                    active.total_slides = Some(total);
                }
            }
        }
        jlog!(
            "[ShowCoordinator] OPERATOR_NAV show={} slide={} click={:?} count={:?} epoch={}",
            event.show_id,
            event.slide,
            event.click_index,
            event.click_count,
            event.authority_epoch
        );
        let result = if let Some(click) = event.click_index {
            self.change_target_click(
                event.slide,
                click,
                event.click_count,
                false,
                false,
                now,
                next_operation,
                Some(OPERATOR_RUNTIME_ID)
            )
        } else {
            self.change_target(
                event.slide,
                false,
                false,
                now,
                next_operation,
                Some(OPERATOR_RUNTIME_ID)
            )
        };
        result.unwrap_or_default()
    }

    pub fn on_local_navigation(
        &mut self,
        event: &LocalNavigationEvent,        total_slides: Option<u32>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64
    ) -> NavigationPlan {
        let Some(active) = self.active.as_ref() else {
            return NavigationPlan::default();
        };
        if active.kind != Some(MaterialKind::PowerPoint)
            || event.show_id == 0
            || event.slide == 0
            || active.total_slides.is_some_and(|total| event.slide > total)
            || total_slides.is_some_and(|total| event.slide > total)
            || event.click_index.is_some_and(|click| click < 0)
            || event.click_count.is_some_and(|count| count < 0)
            || event
                .click_index
                .zip(event.click_count)
                .is_some_and(|(click, count)| click > count)
            || event.authority_epoch != self.authority_epoch
            || !event
                .presentation_sha256
                .eq_ignore_ascii_case(&active.material.sha256)
            || active
                .participants
                .get(LOCAL_TARGET)
                .is_none_or(|local| local.show_id != event.show_id)
        {
            return NavigationPlan::default();
        }

        let observed = Some(ShowPosition::Indexed(event.slide));
        let accept = {
            let active = self.active.as_ref().expect("active checked");
            let local = active
                .participants
                .get(LOCAL_TARGET)
                .expect("local checked");
            let material_ok = local.actual_material.as_ref().is_some_and(|file| {
                file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                    && file.size == active.material.size
            });
            let restore_running = self
                .restore_operations
                .get(LOCAL_TARGET)
                .is_some_and(|operation| {
                    operation.group_id == active.group_id
                        && operation
                            .material_sha256
                            .eq_ignore_ascii_case(&active.material.sha256)
                        && operation.result.outcome == RestoreOutcome::InProgress
                });
            let target_matches = active.target_slide == observed.expect("observed")
                && match event.click_index {
                    // Pos нового слайда может прийти до Click. Неизвестный шаг
                    // не должен сбрасывать уже заданный target_click.
                    None => true,
                    Some(click) if active.target_click == Some(click) => true,
                    // Первый достоверный нулевой Click после slide-only GoTo —
                    // подтверждение начального состояния, а не новая команда.
                    Some(0)
                        if active.target_click.is_none()
                            && (local.current_position != observed
                                || local.current_click.is_none()) =>
                    {
                        true
                    }
                    _ => false
                };
            self.chairman.is_none()
                && !active.closing
                && active.restore_click.is_none()
                && !restore_running
                && local.online
                && !local.locally_closed
                && local.phase == PresentationPhase::Shown
                && local.display_mode == DisplayMode::Native
                && local.actual_display_mode == Some(DisplayMode::Native)
                && local.actual_show_id == Some(event.show_id)
                && material_ok
                && local.recovery.is_none()
                && local.display_transition.is_none()
                && local.pending.is_none()
                && local.inflight.is_none()
                && local.current_position.is_some()
                && (local.current_position != observed
                    || local.current_click != event.click_index)
                && !target_matches
        };

        self.on_local_position_clicked(
            event.show_id,
            PresentationPhase::Shown,
            Some(event.slide),
            total_slides,
            event.click_index,
            event.click_count,
            now
        );
        if !accept {
            return NavigationPlan::default();
        }

        jlog!(
            "[ShowCoordinator] LOCAL_NAV show={} slide={} click={:?} count={:?} epoch={}",
            event.show_id,
            event.slide,
            event.click_index,
            event.click_count,
            event.authority_epoch
        );
        let result = if let Some(click) = event.click_index {
            self.change_target_click(
                event.slide,
                click,
                event.click_count,
                false,
                false,
                now,
                next_operation,
                Some(LOCAL_TARGET)
            )
        } else {
            self.change_target(
                event.slide,
                false,
                false,
                now,
                next_operation,
                Some(LOCAL_TARGET)
            )
        };
        let Ok(mut plan) = result else {
            return NavigationPlan::default();
        };
        self.append_animation_limit(&mut plan);
        plan
    }

    #[allow(dead_code)]
    pub fn on_local_position(
        &mut self,
        show_id: u64,
        phase: PresentationPhase,
        current_position: Option<u32>,
        total_slides: Option<u32>,
        now: Instant
    ) {
        self.on_local_position_clicked(
            show_id,
            phase,
            current_position,
            total_slides,
            None,
            None,
            now
        );
    }

    pub fn on_local_position_clicked(
        &mut self,
        show_id: u64,
        phase: PresentationPhase,
        current_position: Option<u32>,
        total_slides: Option<u32>,
        click_index: Option<i32>,
        click_count: Option<i32>,
        now: Instant
    ) {
        // Сначала подтверждаем принадлежность события локальному runtime;
        // только затем нормализуем цель. Иначе устаревший show_id мог изменить
        // target_click_count активной группы до отклонения события.
        {
            let Some(active) = self.active.as_ref() else { return };
            let Some(local) = active.participants.get(LOCAL_TARGET) else { return };
            if local.show_id != show_id || active.closing {
                return;
            }
        }
        self.normalize_active_animation_target(current_position, click_count);
        let Some(active) = self.active.as_mut() else { return };
        let material = active.material.clone();
        let Some(local) = active.participants.get_mut(LOCAL_TARGET) else { return };
        local.phase = phase;
        local.actual_display_mode = (phase != PresentationPhase::Idle).then_some(DisplayMode::Native);
        local.actual_show_id = (phase != PresentationPhase::Idle).then_some(show_id);
        local.actual_material = (phase != PresentationPhase::Idle).then_some(material);
        local.last_status_error = None;
        let previous_position = local.current_position;
        local.current_position = if active.kind == Some(MaterialKind::Image) {
            (phase == PresentationPhase::Shown).then_some(ShowPosition::Single)
        } else {
            current_position.map(ShowPosition::Indexed)
        };
        if previous_position != local.current_position {
            // Устаревшие медиаконтролы не должны пережить смену слайда.
            local.current_media = None;
        }
        if active.kind == Some(MaterialKind::PowerPoint) && phase == PresentationPhase::Shown {
            local.current_click = click_index;
            local.current_click_count = click_count;
        } else {
            local.current_click = None;
            local.current_click_count = None;
        }
        local.total_slides = total_slides;
        local.online = true;
        if phase == PresentationPhase::Shown && (current_position.is_some() || active.kind == Some(MaterialKind::Image)) {
            local.error = None;
            active.started_at.get_or_insert(now);
        }
        if let Some(total) = total_slides {
            if active.total_slides.is_some_and(|current| current != total) {
                local.error = Some(if active.kind == Some(MaterialKind::Pdf) {
                    "количество страниц на устройствах не совпадает".into()
                } else {
                    "количество слайдов на устройствах не совпадает".into()
                });
            } else {
                active.total_slides = Some(total);
            }
        }
        let target = local
            .pending
            .as_ref()
            .map(|pending| (pending.target_slide, pending.target_click, pending.force));
        if let Some((target, target_click, force)) = target {
            if !force
                && local.position_matches(target, target_click)
                && local.inflight.is_none()
                && !local.conflicting_inflight(target, target_click)
            {
                // Позиция совпала, но физический COM-переход уже завершён
                // (GotoCompleted получен) и не может изменить слайд позже.
                // Ручная синхронизация не принимает совпадение за норму.
                local.pending = None;
            } else if now >= local.pending.as_ref().map_or(now, |pending| pending.deadline) {
                // Тайм-аут не отменяет уже отправленный COM-переход.
                local.error.get_or_insert_with(|| "локальная позиция PowerPoint не подтверждена".into());
            }
        }
    }

    /// 6.7.3: подтверждённый список медиа локального Native-слайда.
    pub fn on_local_media(
        &mut self,
        show_id: u64,
        slide: u32,
        media: Option<Vec<MediaObjectStatus>>
    ) {
        let Some(active) = self.active.as_mut() else { return };
        if active.kind != Some(MaterialKind::PowerPoint) {
            return;
        }
        let Some(local) = active.participants.get_mut(LOCAL_TARGET) else { return };
        if local.show_id != show_id
            || local.phase != PresentationPhase::Shown
            || local.current_position != Some(ShowPosition::Indexed(slide))
        {
            return;
        }
        local.current_media = media;
    }

    /// Фактическое состояние локального видеопроигрывателя группы. Позиция
    /// используется только для отображения; SHA-256 и generation не дают
    /// независимому или устаревшему локальному показу подменить участника.
    pub fn on_local_video_status(&mut self, show_id: u64, video: crate::fleet::protocol::VideoStatus) {
        let Some(active) = self.active.as_mut() else { return };
        if active.kind != Some(MaterialKind::Video) {
            return;
        }
        let material_sha = active.material.sha256.clone();
        let Some(local) = active.participants.get_mut(LOCAL_TARGET) else { return };
        if local.show_id != show_id {
            return;
        }
        if video.generation != 0 && video.generation != show_id {
            return;
        }
        if !video.material_sha256.is_empty()
            && !video.material_sha256.eq_ignore_ascii_case(&material_sha)
        {
            return;
        }
        use crate::fleet::protocol::VideoPhase;
        local.phase = match video.state {
            VideoPhase::Preparing => PresentationPhase::Preparing,
            VideoPhase::Ready
            | VideoPhase::Playing
            | VideoPhase::Paused
            | VideoPhase::Stopped
            | VideoPhase::Ended => PresentationPhase::Shown,
            VideoPhase::Closing => PresentationPhase::Closing,
            VideoPhase::Closed => PresentationPhase::Idle,
            VideoPhase::Failed => PresentationPhase::Failed,
        };
        local.online = true;
        local.actual_show_id = Some(show_id);
        local.actual_material = Some(active.material.clone());
        local.actual_display_mode = Some(DisplayMode::Native);
        local.current_position = None;
        local.current_click = None;
        local.current_click_count = None;
        local.total_slides = None;
        local.focus = PresentationFocus::NotApplicable;
        local.last_status_error = video.playback_error.clone().or_else(|| video.mute_error.clone());
        local.error = video.playback_error.clone();
        if let Some(confirmed) = video.muted_confirmed {
            if local.video.muted_pending == Some(confirmed)
                || local.video.desired_muted == confirmed
            {
                local.video.muted_pending = None;
            }
        }
        if video.state == VideoPhase::Playing {
            active.started_at.get_or_insert(Instant::now());
        }
        if matches!(
            video.state,
            VideoPhase::Ready
                | VideoPhase::Playing
                | VideoPhase::Paused
                | VideoPhase::Stopped
                | VideoPhase::Ended
        ) {
            local.video_recovery = None;
        }
        local.video.status = Some(video);
    }

    pub fn on_local_focus(&mut self, focus: PresentationFocus) {
        if let Some(local) = self
            .active
            .as_mut()
            .and_then(|active| active.participants.get_mut(LOCAL_TARGET))
        {
            local.focus = focus;
        }
    }

    /// Локальный переход, который нужно отправить в COM (GotoChecked).
    /// Вызывается после получения подтверждённой позиции/фазы Shown.
    #[allow(dead_code)] // совместимый API тестов; UI использует clicked-вариант
    pub fn take_local_command(&mut self) -> Option<(u64, u32)> {
        self.take_local_command_clicked()
            .map(|(operation_id, slide, _, _)| (operation_id, slide))
    }

    /// 6.7.2/7.6.4.4: тот же локальный переход с шагом и абсолютным флагом.
    pub fn take_local_command_clicked(&mut self) -> Option<(u64, u32, Option<i32>, bool)> {
        let active = self.active.as_mut()?;
        let local = active.participants.get_mut(LOCAL_TARGET)?;
        if !local.online || local.phase != PresentationPhase::Shown {
            return None;
        }
        let pending = local.pending.as_ref()?;
        if pending.sent || pending.error.is_some() || local.inflight.is_some() {
            return None;
        }
        if !pending.force
            && local.position_matches(pending.target_slide, pending.target_click)
            && local.inflight.is_none()
            && !local.conflicting_inflight(pending.target_slide, pending.target_click)
        {
            local.pending = None;
            return None;
        }
        let (operation_id, target, click, absolute) =
            (pending.operation_id, pending.target_slide, pending.target_click, pending.absolute_click);
        mark_inflight(local);
        Some((operation_id, target, click, absolute))
    }

    /// Результат GotoChecked для локального участника. Позиция и результат
    /// вызова разделены: успех освобождает именно свою COM-операцию, а цель
    /// завершается только при совпадении фактической позиции.
    pub fn on_local_goto_result(&mut self, show_id: u64, operation_id: u64, result: Result<(), String>) {
        let Some(active) = self.active.as_mut() else { return;
        };
        let Some(local) = active.participants.get_mut(LOCAL_TARGET) else { return;
        };
        if local.show_id != show_id {
            return;
        }
        if local.inflight.is_some_and(|(id, _)| id == operation_id) {
            local.inflight = None;
        }
        // Завершившийся вызов мог изменить позицию, а новый Pos ещё не пришёл.
        // Если уже есть более новая цель, старое наблюдение не доказывает её.
        if local
            .pending
            .as_ref()
            .is_some_and(|pending| pending.operation_id != operation_id)
        {
            local.current_position = None;
            local.current_click = None;
            local.current_click_count = None;
        }
        let observed = local.current_position;
        let mut clear_pending = false;
        if let Some(pending) = local.pending.as_mut() {
            if pending.operation_id == operation_id {
                match result {
                    Ok(()) => {
                        pending.accepted = true;
                        if observed == Some(ShowPosition::Indexed(pending.target_slide)) {
                            clear_pending = true;
                        }
                    }
                    Err(error) => pending.error = Some(error)
                }
            }
        }
        if clear_pending {
            local.pending = None;
        }
    }

    /// Локальный показ заменён независимым материалом: убираем его из active,
    /// но сохраняем retired до подтверждения Closed, не закрывая новый показ.
    pub fn local_replaced(&mut self) {
        self.restore_operations.remove(LOCAL_TARGET);
        let Some(active) = self.active.as_mut() else { return;
        };
        let Some(local) = active.participants.remove(LOCAL_TARGET) else { return;
        };
        if local.phase != PresentationPhase::Idle && local.show_id != 0 {
            self.retired.insert(
                (LOCAL_TARGET.to_string(), local.show_id),
                RetiredShow { material: active.material.clone(), participant: local }
            );
        }
        if active.participants.is_empty() {
            self.active = None;
        }
    }

    /// Поколение локального показа, который ещё требует подтверждённого
    /// закрытия (active или retired). Нужно для повторного Close после ошибки.
    pub fn local_close_target(&self) -> Option<u64> {
        if let Some(active) = self.active.as_ref() {
            if let Some(local) = active.participants.get(LOCAL_TARGET) {
                if local.phase != PresentationPhase::Idle {
                    return Some(local.show_id);
                }
            }
        }
        self.retired
            .iter()
            .find(|((agent_id, _), _)| agent_id == LOCAL_TARGET)
            .map(|((_, show_id), _)| *show_id)
    }

    /// Локальный участник завершил показ без команды Controller.
    pub fn local_ended(&mut self, show_id: u64) {
        let Some(active) = self.active.as_mut() else { return;
        };
        if let Some(local) = active.participants.get_mut(LOCAL_TARGET) {
            if local.show_id != show_id {
                return;
            }
            local.phase = PresentationPhase::Idle;
            local.current_position = None;
            local.current_click = None;
            local.current_click_count = None;
            local.total_slides = None;
            local.pending = None;
            local.inflight = None;
        }
        let only_local = self.active.as_ref().is_some_and(|active| {
            active.participants.len() == 1 && active.participants.contains_key(LOCAL_TARGET)
        });
        if only_local {
            self.active = None;
        } else {
            self.finish_active_if_closed();
        }
    }

    /// Подтверждённое закрытие локального показа `show_id`. Событие другого
    /// поколения не завершает новый показ.
    pub fn confirm_local_closed(&mut self, show_id: u64) {
        if let Some(active) = self.active.as_mut() {
            if let Some(local) = active.participants.get_mut(LOCAL_TARGET) {
                if local.show_id == show_id {
                    local.phase = PresentationPhase::Idle;
                    local.current_position = None;
                    local.current_click = None;
                    local.current_click_count = None;
                    local.total_slides = None;
                    local.pending = None;
                    local.inflight = None;
                    local.error = None;
                }
            }
        }
        self.retired.retain(|(agent_id, retired_show), _| {
            agent_id != LOCAL_TARGET || *retired_show != show_id
        });
        self.finish_active_if_closed();
    }

    fn finish_active_if_closed(&mut self) {
        let closed = self.retired.is_empty()
            && self.active.as_ref().is_some_and(|active| {
                // Локальный Idle не является намерением оператора завершить группу.
                // Активное мероприятие снимается только после явного Close либо замены.
                active.closing
                    && !active.participants.is_empty()
                    && active.participants.values().all(|participant| {
                        participant.phase == PresentationPhase::Idle && participant.recovery.is_none()
                    })
            });
        if closed {
            self.active = None;
        }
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
            recovery.error = Some(error);
            recovery.asset_rechecked = false;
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
        let authority = self.chairman.as_ref().is_some_and(|chairman| {
            chairman.agent_id == agent_id && chairman.session_id == session_id
        });
        let candidate = self.chairman_transfer.as_ref().is_some_and(|transfer| {
            transfer.candidate == agent_id && transfer.session_id == session_id
        });
        if authority || candidate {
            self.abort_chairman_control("председатель потерял связь");
        }
        if let Some(active) = self.active.as_mut() {
            if let Some(participant) = active.participants.get_mut(agent_id) {
                if participant.session_id == session_id {
                    participant.online = false;
                    if let Some(pending) = participant.pending.as_mut() {
                        pending.error = Some("соединение прервано до подтверждения перехода".into());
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
                crate::fleet::protocol::VideoPhase::Preparing
                    | crate::fleet::protocol::VideoPhase::Failed
                    | crate::fleet::protocol::VideoPhase::Closing
                    | crate::fleet::protocol::VideoPhase::Closed
            ) && (video.material_sha256.is_empty()
                || video
                    .material_sha256
                    .eq_ignore_ascii_case(&active.material.sha256))
        })
}

fn video_restore_detail(
    state: Option<crate::fleet::protocol::VideoPhase>,
    local: bool
) -> String {
    use crate::fleet::protocol::VideoPhase;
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

fn restore_participant_ready(active: &ActiveShow, participant: &Participant) -> bool {
    participant.online
        && participant.phase == PresentationPhase::Shown
        && participant.actual_show_id == Some(participant.show_id)
        && participant.actual_display_mode == Some(participant.display_mode)
        && participant.actual_material.as_ref().is_some_and(|file| {
            file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                && file.size == active.material.size
        })
        && active.target_slide.index().is_some_and(|slide| {
            let click = if participant.animation_sync
                && participant.display_mode == DisplayMode::Native
            {
                active.target_click
            } else {
                None
            };
            participant.position_matches(slide, click)
        })
        && participant.pending.is_none()
        && participant.inflight.is_none()
        && participant.recovery.is_none()
        && participant.display_transition.is_none()
        && participant.last_status_error.is_none()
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

fn same_material(material: &FileMeta, status_file: Option<&FileMeta>) -> bool {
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
    participant.pending = None;
    participant.inflight = None;
    participant.error = None;
    true
}

fn update_total(group_total: &mut Option<u32>, kind: Option<MaterialKind>, participant: &mut Participant, status: &PresentationStatus) {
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

fn apply_status(participant: &mut Participant, status: &PresentationStatus, kind: Option<MaterialKind>) -> bool {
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
    let previous_position = participant.current_position;
    participant.current_position = current_position;
    if previous_position != current_position {
        participant.current_media = None;
    }
    if kind == Some(MaterialKind::PowerPoint) && status.display_mode == DisplayMode::Native {
        participant.current_click = status.click_index;
        participant.current_click_count = status.click_count;
        participant.current_media = status.media.clone();
    } else {
        participant.current_click = None;
        participant.current_click_count = None;
        participant.current_media = None;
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
    if pending.sent || participant.phase != PresentationPhase::Shown || !participant.online {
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
mod tests {
    use super::*;

    fn file() -> FileMeta {
        FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() }
    }

    fn other_file() -> FileMeta {
        FileMeta { sha256: "b".repeat(64), size: 2, name: "other.pptx".into() }
    }

    fn position(index: u32) -> Option<ShowPosition> {
        Some(ShowPosition::Indexed(index))
    }

    fn seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed { agent_id: id.into(), session_id: 1, show_id, slide_sync: true, chairman_control: false, raster_show: true, chairman_ack: false }
    }

    fn coordinator(two: bool) -> ShowCoordinator {
        let mut c = ShowCoordinator::default();
        let mut seeds = vec![seed("a", 10)];
        if two { seeds.push(seed("b", 20)); }
        c.start(1, file(), seeds);
        c
    }

    fn status(show_id: u64, slide: u32, operation: u64, seq: u64) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show_id;
        status.operation_id = operation;
        status.phase = PresentationPhase::Shown;
        status.current_slide = Some(slide);
        status.total_slides = Some(10);
        status.state_seq = seq;
        status.file = Some(file());
        status
    }

    fn raster_status(show_id: u64, slide: u32, operation: u64, seq: u64) -> PresentationStatus {
        let mut status = status(show_id, slide, operation, seq);
        status.display_mode = DisplayMode::Raster;
        status
    }

    fn status_click(
        show_id: u64,
        slide: u32,
        click: i32,
        count: i32,
        operation: u64,
        seq: u64
    ) -> PresentationStatus {
        let mut status = status(show_id, slide, operation, seq);
        status.click_index = Some(click);
        status.click_count = Some(count);
        status
    }

    fn media_obj(id: i32, video: bool) -> MediaObjectStatus {
        MediaObjectStatus {
            shape_id: id,
            name: format!("media-{id}"),
            video,
            state: Some(crate::fleet::protocol::MediaPlaybackState::NotStarted),
            position: Some(0),
            duration: Some(10),
            rect: [0.0, 0.0, 0.2, 0.2]
        }
    }

    fn status_with_media(
        show_id: u64,
        slide: u32,
        media: Vec<MediaObjectStatus>,
        seq: u64
    ) -> PresentationStatus {
        let mut status = status(show_id, slide, 0, seq);
        status.media = Some(media);
        status
    }

    fn enable_animation(c: &mut ShowCoordinator, ids: &[&str]) {
        for id in ids {
            c.update_slide_animation_capability(id, true);
        }
    }

    fn apply_commands(
        c: &mut ShowCoordinator,
        plan: &NavigationPlan,
        click: i32,
        count: i32,
        seq: u64,
        now: Instant
    ) {
        for command in &plan.commands {
            let show_id = if command.agent_id == "a" { 10 } else { 20 };
            c.on_status(
                &command.agent_id,
                &status_click(show_id, 2, click, count, command.operation_id, seq),
                now
            );
        }
    }

    #[test]
    fn stage672_steps_follow_three_click_animations_and_slide_boundaries() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        enable_animation(&mut c, &["a", "b"]);
        c.on_status("a", &status_click(10, 2, 0, 3, 0, 1), now);
        c.on_status("b", &status_click(20, 2, 0, 3, 0, 1), now);
        let mut id = 6700;
        let mut next = || {
            id += 1;
            id
        };
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert_eq!(step.commands.len(), 2);
        assert!(step.commands.iter().all(|command| command.click_index == Some(1)));
        apply_commands(&mut c, &step, 1, 3, 2, now);

        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(2));
        apply_commands(&mut c, &step, 2, 3, 3, now);
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(3));
        apply_commands(&mut c, &step, 3, 3, 4, now);

        // После последнего шага следующий переход — на следующий слайд с
        // достоверным начальным ClickIndex=0.
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert_eq!(c.active().unwrap().target_click, Some(0));
        assert!(step.commands.iter().all(|command| command.click_index == Some(0)));
        for command in &step.commands {
            let show_id = if command.agent_id == "a" { 10 } else { 20 };
            c.on_status(
                &command.agent_id,
                &status_click(show_id, 3, 0, 0, command.operation_id, 5),
                now
            );
        }

        // Previous с начала слайда возвращает предыдущий слайд в состояние
        // после всех анимаций (служебное -2, не шаг для UI).
        let step = c.prev(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, Some(-2));
        assert!(step.commands.iter().all(|command| command.click_index == Some(-2)));
        for command in &step.commands {
            let show_id = if command.agent_id == "a" { 10 } else { 20 };
            c.on_status(
                &command.agent_id,
                &status_click(show_id, 2, 3, 3, command.operation_id, 6),
                now
            );
        }
        let step = c.prev(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(2));
        assert!(step.commands.iter().all(|command| command.click_index == Some(2)));
    }

    #[test]
    fn stage672_direct_goto_resets_animation_and_mixed_raster_gets_slide_only() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let mut modes = BTreeMap::new();
        modes.insert("b".to_string(), DisplayMode::Raster);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20)],
            &modes
        );
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 2, 0, 3, 0, 1), now);
        c.on_status("b", &raster_status(20, 2, 0, 1), now);
        let mut id = 6800;
        let mut next = || {
            id += 1;
            id
        };
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(step.commands.len(), 1, "Raster не двигается внутри слайда");
        assert!(step
            .commands
            .iter()
            .any(|command| command.agent_id == "a" && command.click_index == Some(1)));
        assert!(!step.commands.iter().any(|command| command.agent_id == "b"));

        let direct = c.go_to(4, now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(4));
        assert_eq!(c.active().unwrap().target_click, None);
        assert!(direct.commands.iter().all(|command| command.click_index.is_none()));
        c.on_status("a", &status_click(10, 4, 0, 0, 0, 10), now);
        c.on_status("b", &raster_status(20, 4, 0, 10), now);
        let active = c.active().unwrap();
        // Raster не считается рассинхронизированным из-за отсутствия шагов.
        assert_ne!(active.participants["b"].state_in_group(active), SlideSyncState::OutOfSync);
    }

    #[test]
    fn stage898_group_native_buttons_follow_animation_steps_on_boundaries() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        let status = |slide, click, count, seq| {
            let mut status = status_click(10, slide, click, count, 0, seq);
            status.total_slides = Some(3);
            status
        };
        c.on_status("a", &status(1, 0, 3, 1), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true },
            "первый слайд до анимаций: вперёд есть шаг"
        );
        c.on_status("a", &status(1, 2, 3, 2), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: true },
            "после нескольких шагов назад уже можно"
        );
        c.on_status("a", &status(3, 1, 3, 3), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: true },
            "последний слайд с оставшимися анимациями"
        );
        c.on_status("a", &status(3, 3, 3, 4), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false },
            "после последней анимации последнего слайда вперёд нельзя"
        );
    }

    #[test]
    fn stage898_group_single_slide_and_unknown_step_are_not_zero() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        let status = |click: Option<i32>, count: Option<i32>, seq| {
            let mut status = status_click(10, 1, click.unwrap_or(0), count.unwrap_or(0), 0, seq);
            status.click_index = click;
            status.click_count = count;
            status.total_slides = Some(1);
            status
        };
        // Единственный слайд без достоверного шага: не считаем его нулевым.
        c.on_status("a", &status(None, None, 1), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: true },
            "неизвестный шаг не блокирует потенциальный переход"
        );
        // Единственный слайд с анимациями: фактический шаг управляет кнопками.
        c.on_status("a", &status(Some(0), Some(2), 2), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        c.on_status("a", &status(Some(2), Some(2), 3), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false }
        );
        // Единственный слайд без анимаций: обе кнопки недоступны.
        c.on_status("a", &status(Some(0), Some(0), 4), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: false }
        );
    }

    #[test]
    fn stage898_group_pending_target_prevents_skipping_animations() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        let mut status = status_click(10, 1, 0, 1, 0, 1);
        status.total_slides = Some(1);
        c.on_status("a", &status, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut id = 6900;
        let mut next = || {
            id += 1;
            id
        };
        c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false },
            "незавершённая команда учитывается по целевому шагу"
        );
        // Запоздавшее подтверждение старого шага не возвращает Next.
        let mut stale = status_click(10, 1, 0, 1, 0, 2);
        stale.total_slides = Some(1);
        c.on_status("a", &stale, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false },
            "целевой шаг важнее временного отставания подтверждений"
        );
    }

    #[test]
    fn stage898_group_raster_pdf_and_chairman_keep_expected_availability() {
        // Смешанная группа: Native-анимации ведут кнопки, Raster не мешает.
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Raster)
        ]);
        c.start_with_modes(1, file(), vec![seed("a", 10), seed("b", 20)], &modes);
        enable_animation(&mut c, &["a"]);
        let mut native = status_click(10, 1, 0, 2, 0, 1);
        native.total_slides = Some(1);
        c.on_status("a", &native, now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut done = status_click(10, 1, 2, 2, 0, 2);
        done.total_slides = Some(1);
        c.on_status("a", &done, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false }
        );

        // Raster без Native: обычные границы слайдов.
        let mut c = ShowCoordinator::default();
        let raster_modes = BTreeMap::from([("a".to_string(), DisplayMode::Raster)]);
        c.start_with_modes(1, file(), vec![seed("a", 10)], &raster_modes);
        let mut first = raster_status(10, 1, 0, 1);
        first.total_slides = Some(3);
        c.on_status("a", &first, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut id = 6900;
        let mut next = || {
            id += 1;
            id
        };
        c.go_to(3, now, &mut next).unwrap();
        let mut last = raster_status(10, 3, 0, 2);
        last.total_slides = Some(3);
        c.on_status("a", &last, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false }
        );

        // PDF: обычные границы страниц.
        let mut c = ShowCoordinator::default();
        let pdf = FileMeta { name: "deck.pdf".into(), ..file() };
        c.start(1, pdf, vec![seed("a", 10)]);
        let mut first = status(10, 1, 0, 1);
        first.total_slides = Some(3);
        c.on_status("a", &first, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: false, next: true }
        );
        let mut id = 6950;
        let mut next = || {
            id += 1;
            id
        };
        c.go_to(3, now, &mut next).unwrap();
        let mut last = status(10, 3, 0, 2);
        last.total_slides = Some(3);
        c.on_status("a", &last, now);
        assert_eq!(
            c.navigation_availability(),
            NavigationAvailability { prev: true, next: false }
        );

        // Действующий председатель блокирует кнопки оператора.
        let (mut chairman, now) = chairman_group();
        complete_assignment(&mut chairman, "a", now).unwrap();
        assert_eq!(
            chairman.navigation_availability(),
            NavigationAvailability::default()
        );
    }

    #[test]
    fn stage673_media_control_targets_selected_shape_and_skips_unavailable() {
        use crate::fleet::protocol::MediaControl;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        c.update_embedded_media_capability("a", true);
        c.update_embedded_media_capability("b", true);
        c.on_status(
            "a",
            &status_with_media(10, 1, vec![media_obj(5, true), media_obj(6, false)], 1),
            now
        );
        c.on_status(
            "b",
            &status_with_media(20, 1, vec![media_obj(5, true), media_obj(6, false)], 1),
            now
        );
        let mut id = 7100;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.media_control(1, 6, MediaControl::Restart, &mut next).unwrap();
        assert_eq!(plan.media.len(), 2);
        assert!(plan.media.iter().all(|command| command.shape_id == 6));
        assert!(plan.media.iter().all(|command| command.control == MediaControl::Restart));
        assert_eq!(plan.commands.len(), 0, "медиа не меняет слайд");
        assert!(c.media_control(1, 7, MediaControl::Play, &mut next).is_err());
        assert!(c.media_control(2, 5, MediaControl::Play, &mut next).is_err());

        // Один Agent без подтверждённого списка не блокирует второго.
        let mut no_media = status(10, 1, 0, 2);
        no_media.media = None;
        c.on_status("a", &no_media, now);
        let plan = c.media_control(1, 5, MediaControl::Play, &mut next).unwrap();
        assert_eq!(plan.media.len(), 1);
        assert_eq!(plan.media[0].agent_id, "b");

        // Старый Agent без capability не получает команду.
        c.update_embedded_media_capability("b", false);
        assert!(c.media_control(1, 5, MediaControl::Play, &mut next).is_err());
    }

    #[test]
    fn stage673_media_control_mixed_raster_and_local_controller() {
        use crate::fleet::protocol::MediaControl;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let mut modes = BTreeMap::new();
        modes.insert("b".to_string(), DisplayMode::Raster);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20), show_coordinator_local_seed(30)],
            &modes
        );
        c.update_embedded_media_capability("a", true);
        c.on_status("a", &status_with_media(10, 1, vec![media_obj(5, true)], 1), now);
        let mut raster = raster_status(20, 1, 0, 1);
        raster.media = None;
        c.on_status("b", &raster, now);
        c.on_local_position_clicked(30, PresentationPhase::Shown, Some(1), Some(10), Some(0), Some(0), now);
        c.on_local_media(30, 1, Some(vec![media_obj(5, true)]));
        let mut id = 7200;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.media_control(1, 5, MediaControl::Play, &mut next).unwrap();
        assert_eq!(plan.media.len(), 1);
        assert_eq!(plan.media[0].agent_id, "a");
        let local = plan.local_media.expect("локальный Controller управляется через COM");
        assert_eq!((local.1, local.2), (1, 5), "команда привязана к слайду и Shape.Id");
        assert!(plan.notice.is_some(), "Raster пропущен с явным предупреждением");
    }

    #[test]
    fn stage672_old_agent_without_capability_gets_only_slide_navigation() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        // Capability не включается: Agent 6.7.1 и старее.
        c.on_status("a", &status_click(10, 2, 0, 3, 0, 1), now);
        let mut id = 6950;
        let mut next = || {
            id += 1;
            id
        };
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, None);
        assert!(step.notice.as_deref().is_some_and(|notice| notice.contains("Шаг анимации")));
        assert!(step.commands.iter().all(|command| command.click_index.is_none()));
    }

    #[test]
    fn stage672_missing_animation_data_waits_instead_of_skipping_slide() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 6900;
        let mut next = || {
            id += 1;
            id
        };
        let error = c.next(now, &mut next).unwrap_err();
        assert!(
            error.contains("не подтверждён"),
            "отсутствие COM-данных не должно превращаться в переход по слайду: {error}"
        );
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(c.active().unwrap().target_click, None);
    }

    #[test]
    fn stage672_rapid_next_does_not_repeat_pending_click_and_local_uses_click() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            1,
            file(),
            vec![seed("a", 10), show_coordinator_local_seed(30)]
        );
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 2, 0, 3, 0, 1), now);
        c.on_local_position_clicked(30, PresentationPhase::Shown, Some(2), Some(10), Some(0), Some(3), now);
        let mut id = 7000;
        let mut next = || {
            id += 1;
            id
        };
        let step = c.next(now, &mut next).unwrap();
        assert_eq!(step.local_click, Some(1));
        let (operation, slide, click, _absolute) = c.take_local_command_clicked().unwrap();
        assert_eq!((slide, click), (2, Some(1)));
        let again = c.next(now, &mut next).unwrap();
        assert_eq!(again.local_click, Some(2), "быстрый Next ведёт к следующему шагу");
        assert_eq!(c.active().unwrap().target_click, Some(2));
        assert!(
            c.take_local_command_clicked().is_none(),
            "вторая команда ждёт подтверждения первой, а не пропускает шаг"
        );
        c.on_local_position_clicked(30, PresentationPhase::Shown, Some(2), Some(10), Some(1), Some(3), now);
        c.on_local_goto_result(30, operation, Ok(()));
        let (operation2, slide2, click2, _absolute2) = c.take_local_command_clicked().unwrap();
        assert_eq!((slide2, click2), (2, Some(2)));
        assert_ne!(operation, operation2, "новая команда не подменяет старую операцию");
        c.on_local_position_clicked(30, PresentationPhase::Shown, Some(2), Some(10), Some(2), Some(3), now);
        c.on_local_goto_result(30, operation2, Ok(()));
        assert!(c.active().unwrap().participants[LOCAL_TARGET].pending.is_none());
    }

    #[test]
    fn raster_mode_is_group_wide_for_remote_but_local_stays_native() {
        let mut c = ShowCoordinator::default();
        c.start_with_mode(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20), show_coordinator_local_seed(30)],
            DisplayMode::Raster,
        );
        let active = c.active().unwrap();
        assert_eq!(active.participants["a"].display_mode, DisplayMode::Raster);
        assert_eq!(active.participants["b"].display_mode, DisplayMode::Raster);
        assert_eq!(
            active.participants[LOCAL_TARGET].display_mode,
            DisplayMode::Native
        );
    }

    #[test]
    fn raster_status_is_visible_and_uses_a_longer_transition_timeout() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Raster));
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.go_to(2, now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1);
        let pending = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert!(
            pending.deadline >= now + Duration::from_secs(20),
            "передача PNG не должна обрываться таймаутом COM-навигации"
        );
    }

    #[test]
    fn manual_sync_does_not_force_matching_raster_goto() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        let mut id = 200;
        let mut next = || { id += 1; id };
        assert!(c.go_to(1, now, &mut next).unwrap().commands.is_empty());
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.commands.is_empty(), "Raster уже на целевом слайде");
    }

    #[test]
    fn native_status_cannot_claim_raster_participant_is_synchronized() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Native));
        assert_eq!(participant.state(1), SlideSyncState::OutOfSync);
        assert!(participant.error.as_deref().unwrap_or("").contains("PPTX"));
    }

    #[test]
    fn mixed_group_keeps_individual_modes_and_default_native() {
        let mut c = ShowCoordinator::default();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Raster),
        ]);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20), show_coordinator_local_seed(30)],
            &modes,
        );
        let active = c.active().unwrap();
        assert_eq!(active.participants["a"].display_mode, DisplayMode::Native);
        assert_eq!(active.participants["b"].display_mode, DisplayMode::Raster);
        assert_eq!(active.participants[LOCAL_TARGET].display_mode, DisplayMode::Native);
        assert_eq!(c.next_display_mode("missing"), DisplayMode::Native);
        c.set_next_display_mode("a", DisplayMode::Raster);
        assert_eq!(c.next_display_mode("a"), DisplayMode::Raster);
        c.set_next_display_mode("a", DisplayMode::Native);
        assert_eq!(c.next_display_mode("a"), DisplayMode::Native);
    }

    #[test]
    fn active_mode_change_does_not_change_next_launch_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 1, 1), now);
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Raster
        );
        assert_eq!(
            c.next_display_mode("a"),
            DisplayMode::Native,
            "временное переключение активного показа не меняет следующий запуск"
        );
    }

    #[test]
    fn native_to_raster_transition_closes_old_then_opens_new_runtime_at_target() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 300;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        // Новая цель приходит во время подготовки и должна попасть в Open.
        c.go_to(3, now, &mut next).unwrap();
        assert!(c.active().unwrap().participants["a"].display_transition.is_some());
        let close = c.begin_transition_close("a", now, &mut next).unwrap().expect("close old");
        assert_eq!(close.show_id, 10);
        let close_operation = close.operation_id;
        let mut idle = idle_without_file(10, close_operation, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert_eq!(plan.transition_open.len(), 1);
        let open = &plan.transition_open[0];
        assert_ne!(open.show_id, 10, "новый runtime получает отдельную идентичность");
        assert_eq!(open.display_mode, DisplayMode::Raster);
        assert_eq!(open.slide, Some(3), "Open получает последнюю цель группы");
        assert_eq!(c.active().unwrap().participants["a"].display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::OpeningNew);
        let new_show = open.show_id;
        let open_operation = open.operation_id;

        // Запоздалый Shown старого runtime не подменяет новый.
        let late = status(10, 9, 0, 3);
        let late_plan = c.on_status_reconciled("a", &late, now, &mut next);
        assert!(late_plan.transition_open.is_empty() && late_plan.commands.is_empty());

        let mut shown = raster_status(new_show, 3, open_operation, 4);
        shown.session_id = 1;
        let shown_plan = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(shown_plan.commands.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Raster));
        assert_eq!(participant.current_position, position(3));
        assert!(participant.display_transition.is_none(), "переход завершён на актуальной цели");
        assert_eq!(participant.state(3), SlideSyncState::Synchronized);
    }

    #[test]
    fn raster_to_native_transition_opens_native_and_restores_latest_target() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Raster)]),
        );
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 400;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().expect("close raster");
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert_eq!(plan.transition_open.len(), 1);
        let open = &plan.transition_open[0];
        assert_eq!(open.display_mode, DisplayMode::Native);
        assert_eq!(open.slide, None, "Native открывается без Raster-позиции");
        let new_show = open.show_id;
        let mut shown = status(new_show, 1, open.operation_id, 3);
        shown.session_id = 1;
        let _plan = c.on_status_reconciled("a", &shown, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Navigating);
        let plan = c.sync_transition_targets(now, &mut next);
        assert_eq!(plan.commands.len(), 1, "после Native Open отправляется цель 2");
        let goto = &plan.commands[0];
        assert_eq!(goto.position, ShowPosition::Indexed(2));
        let mut confirmed = status(new_show, 2, goto.operation_id, 4);
        confirmed.session_id = 1;
        c.on_status_reconciled("a", &confirmed, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Native));
        assert!(participant.display_transition.is_none());
        assert_eq!(participant.state(2), SlideSyncState::Synchronized);
    }

    #[test]
    fn target_changed_while_navigating_uses_latest_group_position() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 500;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        let open = plan.transition_open[0].clone();
        c.go_to(5, now, &mut next).unwrap();
        let mut shown = raster_status(open.show_id, 1, open.operation_id, 3);
        shown.session_id = 1;
        c.on_status_reconciled("a", &shown, now, &mut next);
        let plan = c.sync_transition_targets(now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(5));
        let mut confirmed = raster_status(open.show_id, 5, plan.commands[0].operation_id, 4);
        confirmed.session_id = 1;
        c.on_status_reconciled("a", &confirmed, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.display_transition.is_none());
        assert_eq!(participant.current_position, position(5));
    }

    #[test]
    fn local_escape_during_transition_does_not_open_new_runtime() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 600;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let local_idle = idle_without_file(10, 999, 2);
        let plan = c.on_status_reconciled("a", &local_idle, now, &mut next);
        assert!(plan.transition_open.is_empty(), "локальный Escape не открывает новый runtime");
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.locally_closed);
        assert_eq!(participant.display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);
    }

    #[test]
    fn failed_transition_preserves_old_show_and_can_be_retried() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        c.fail_transition("a", "PNG не готов".into());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.show_id, 10, "старый runtime не закрыт");
        assert_eq!(participant.actual_display_mode, Some(DisplayMode::Native));
        assert_eq!(participant.display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Failed);
        assert_eq!(participant.state(2), SlideSyncState::OutOfSync);
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.display_transition.as_ref().unwrap().phase, DisplayTransitionPhase::Preparing);
    }

    #[test]
    fn close_or_material_change_clears_pending_display_transition() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Raster)]),
        );
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        let plan = c.close_active();
        assert_eq!(plan.close.len(), 1);
        assert!(c.active().unwrap().participants["a"].display_transition.is_none());

        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        c.start(2, other_file(), vec![seed("a", 20)]);
        assert_eq!(c.active().unwrap().material, other_file());
        assert!(c.active().unwrap().participants["a"].display_transition.is_none());
    }

    #[test]
    fn retry_after_old_runtime_is_already_closed_opens_without_close() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 800;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        c.expire_transitions(now + DISPLAY_SWITCH_TIMEOUT + Duration::from_secs(1));
        let mut late_idle = idle_without_file(10, close.operation_id, 2);
        late_idle.session_id = 1;
        c.on_status_reconciled("a", &late_idle, now, &mut next);
        assert_eq!(
            c.active().unwrap().participants["a"].display_transition.as_ref().unwrap().phase,
            DisplayTransitionPhase::Failed
        );
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let open = c
            .begin_transition_open("a", now, &mut next)
            .unwrap()
            .expect("после закрытого старого runtime сразу открывается новый");
        assert_eq!(open.display_mode, DisplayMode::Raster);
        assert_eq!(open.slide, Some(2));
    }

    #[test]
    fn rapid_mode_change_during_opening_reopens_latest_desired_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 900;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        let raster_open = plan.transition_open[0].clone();
        assert_eq!(raster_open.display_mode, DisplayMode::Raster);
        // Пока Raster открывается, оператор вернул Native.
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        let transition = c.active().unwrap().participants["a"]
            .display_transition
            .as_ref()
            .unwrap();
        assert_eq!(transition.phase, DisplayTransitionPhase::OpeningNew);
        assert_eq!(transition.open_operation, raster_open.operation_id);
        let mut shown = raster_status(raster_open.show_id, 1, raster_open.operation_id, 3);
        shown.session_id = 1;
        c.on_status_reconciled("a", &shown, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.display_mode, DisplayMode::Native);
        assert_eq!(
            participant.display_transition.as_ref().unwrap().phase,
            DisplayTransitionPhase::Preparing,
            "открывшийся Raster будет закрыт перед Native"
        );
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        assert_eq!(close.show_id, raster_open.show_id);
        let mut idle = idle_without_file(raster_open.show_id, close.operation_id, 4);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert_eq!(plan.transition_open.len(), 1);
        assert_eq!(plan.transition_open[0].display_mode, DisplayMode::Native);
    }

    #[test]
    fn agent_reporting_wrong_mode_fails_without_reopen_loop() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)]),
        );
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 1000;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        let open = plan.transition_open[0].clone();
        assert_eq!(open.display_mode, DisplayMode::Raster);
        // Agent сообщает, что открыл Native, хотя запрашивался Raster.
        let mut wrong = status(open.show_id, 1, open.operation_id, 3);
        wrong.session_id = 1;
        let plan = c.on_status_reconciled("a", &wrong, now, &mut next);
        assert!(plan.transition_open.is_empty(), "повторный Open не запускается");
        let participant = &c.active().unwrap().participants["a"];
        let transition = participant.display_transition.as_ref().unwrap();
        assert_eq!(transition.phase, DisplayTransitionPhase::Failed);
        assert!(
            transition.error.as_deref().unwrap_or("").contains("Картинки"),
            "error={:?}",
            transition.error
        );
        assert_eq!(transition.open_operation, open.operation_id);
    }

    #[test]
    fn raster_recovery_opens_latest_target_in_raster_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        let mut id = 300;
        let mut next = || { id += 1; id };
        c.go_to(4, now, &mut next).unwrap();
        let active = c.active.as_mut().unwrap();
        let intent_seq = active.intent_seq;
        let participant = active.participants.get_mut("a").unwrap();
        let mut recovery = RecoveryState::new(1, intent_seq);
        recovery.phase = RecoveryPhase::WaitingMaterial;
        participant.recovery = Some(recovery);

        let request = c.recovery_requests().pop().expect("Raster waiting material");
        assert_eq!(request.display_mode, DisplayMode::Raster);
        assert_eq!(request.slide, Some(4));
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1, "Raster восстанавливается через OpenRaster");
        let command = &open.open[0];
        assert_eq!(command.display_mode, DisplayMode::Raster);
        assert_eq!(command.slide, Some(4), "используется последняя цель оператора");
        assert_eq!(command.total_slides, Some(10));
        assert!(c.active().unwrap().participants["a"].recovery.is_some());
    }

    fn show_coordinator_local_seed(show_id: u64) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: LOCAL_TARGET.into(),
            session_id: 0,
            show_id,
            slide_sync: true,
            chairman_control: false,
            raster_show: false,
            chairman_ack: false,
        }
    }

    #[test]
    fn selection_is_independent_from_active_participants_and_new_agents() {
        let mut c = coordinator(true);
        c.set_target_selected("c", true);
        assert_eq!(c.active().unwrap().participants.len(), 2);
        assert!(!c.active().unwrap().participants.contains_key("c"));
        let plan = c.start(2, file(), vec![seed("a", 30)]);
        assert_eq!(plan.close.len(), 1);
        assert_eq!(plan.close[0].agent_id, "b");
        assert!(c.retired().any(|old| old.participant.agent_id == "b"));
    }

    #[test]
    fn next_prev_and_absolute_navigation_use_target_not_actual_position() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1, "уже подтверждённый слайд не требует COM");
        assert_eq!(plan.commands[0].position, 2);
        assert_eq!(plan.commands[0].agent_id, "a");
        c.on_status("b", &status(20, 2, 101, 2), now);
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 2);
        assert!(plan.commands.iter().all(|command| command.position == 3));
        let plan = c.prev(now, &mut next).unwrap();
        assert!(plan.commands.iter().all(|command| command.position == 2));
        assert!(c.go_to(0, now, &mut next).is_err());
        assert!(c.go_to(11, now, &mut next).is_err());
    }

    #[test]
    fn missed_transition_is_repaired_by_absolute_next_or_manual_sync() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        let mut id = 0;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 2);
        c.on_status("a", &status(10, 2, 1, 2), now);
        assert_eq!(c.sync_summary(), Some((1, 2)));
        c.expire(now + Duration::from_secs(6));
        let plan = c.synchronize(now + Duration::from_secs(6), &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1, "команда нужна только участнику с ошибкой/тайм-аутом");
        assert_eq!(plan.commands[0].agent_id, "b");
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(2));
        for (index, command) in plan.commands.iter().enumerate() {
            c.on_status(
                &command.agent_id,
                &status(command.show_id, 2, command.operation_id, 3 + index as u64),
                now,
            );
        }
        assert_eq!(c.sync_summary(), Some((2, 2)));
        let plan = c.next(now, &mut next).unwrap();
        assert!(plan.commands.iter().all(|command| command.position == 3));
    }

    #[test]
    fn local_agent_change_does_not_drive_other_agent() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("a", &status(10, 4, 0, 2), now);
        assert_eq!(c.active().unwrap().target_slide, 1);
        assert_eq!(c.active().unwrap().participants["b"].current_position,
            position(1));
        assert_eq!(c.sync_summary(), Some((1, 2)));
    }

    #[test]
    fn rapid_navigation_keeps_latest_target_and_stale_operation_does_not_complete_it() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 0;
        let mut next = || { id += 1; id };
        for target in 2..=5 {
            c.go_to(target, now, &mut next).unwrap();
        }
        let pending = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert_eq!(pending.target_slide, 5);
        let operation = pending.operation_id;
        c.on_status("a", &status(10, 3, operation - 1, 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        c.on_status("a", &status(10, 5, operation, 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
    }

    #[test]
    fn starting_defers_navigation_and_close_cancels_it() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 0;
        let mut next = || { id += 1; id };
        assert!(c.go_to(3, now, &mut next).unwrap().commands.is_empty());
        let plan = c.on_status("a", &status(10, 1, 0, 1), now);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 3);
        c.go_to(4, now, &mut next).unwrap();
        let close = c.close_active();
        assert_eq!(close.close.len(), 1);
        assert!(c.active().unwrap().closing);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert!(c.go_to(5, now, &mut next).is_err());
    }

    #[test]
    fn force_finish_releases_group_and_keeps_each_unclosed_show_for_cleanup() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.close_active();
        c.on_offline("b", 1);
        let plan = c.force_finish_active();
        assert!(c.active().is_none(), "мероприятие освобождено сразу");
        assert_eq!(plan.close.len(), 1, "Close отправлен только доступному Agent");
        assert_eq!(plan.close[0].agent_id, "a");
        assert_eq!(c.retired().count(), 2, "оба старых runtime сохранены");
        assert!(c.retired().any(|r| r.participant.agent_id == "a" && r.participant.show_id == 10));
        assert!(c.retired().any(|r| r.participant.agent_id == "b" && r.participant.show_id == 20));
        let again = c.force_finish_active();
        assert!(again.close.is_empty() && !again.close_local);
        assert_eq!(c.retired().count(), 2, "повтор не теряет обязательства");
        c.on_status("b", &idle_without_file(20, 0, 5), now);
        assert_eq!(c.retired().count(), 1, "Idle закрывает только свой прежний show_id");
    }

    #[test]
    fn close_summary_separates_confirmed_closing_offline_and_failed() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20), seed("c", 30)]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("c", &status(30, 1, 0, 1), now);
        c.close_active();
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.on_offline("b", 1);
        c.active.as_mut().unwrap().participants.get_mut("c").unwrap().error = Some("stuck".into());
        let summary = c.close_summary().unwrap();
        assert_eq!(summary.total, 3);
        assert_eq!(summary.confirmed, 1);
        assert_eq!(summary.offline, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.closing, 0);
    }

    #[test]
    fn old_close_after_force_finish_does_not_touch_new_group() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.close_active();
        c.force_finish_active();
        c.start(2, other_file(), vec![seed("a", 30), seed("b", 40)]);
        assert_eq!(c.active().unwrap().participants["a"].show_id, 30);
        c.on_status("a", &idle_without_file(10, 0, 6), now);
        assert!(c.active().is_some(), "старый Close не завершает новое мероприятие");
        assert_eq!(c.active().unwrap().participants["a"].show_id, 30);
        assert!(!c.retired().any(|r| r.participant.show_id == 10));
    }

    #[test]
    fn force_finish_keeps_local_close_marker_and_clears_it_on_confirmation() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![local_seed(50)]);
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        c.close_active();
        let plan = c.force_finish_active();
        assert!(plan.close_local);
        assert!(c.active().is_none());
        assert!(c.retired().any(|r| r.participant.agent_id == LOCAL_TARGET));
        c.confirm_local_closed(50);
        assert!(!c.retired().any(|r| r.participant.agent_id == LOCAL_TARGET));
    }

    #[test]
    fn force_finish_revokes_chairman_and_stops_navigation() {
        let (mut c, now) = chairman_group();
        c.on_status("a", &status(10, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        assert!(matches!(c.control_source(), ControlSource::Chairman(_)));
        c.close_active();
        c.force_finish_active();
        assert!(matches!(c.control_source(), ControlSource::Operator));
        assert!(c.chairman_state_for_agent("a").is_none());
        assert!(c.active().is_none());
        let mut next = || 1;
        assert!(c.next(now, &mut next).is_err());
    }

    #[test]
    fn late_timeout_offline_reconnect_and_capability_are_explicit() {
        let mut c = coordinator(true);
        let now = Instant::now();
        let mut id = 0;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.next(now, &mut next).unwrap();
        c.expire(now + Duration::from_secs(6));
        assert!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().error.is_some());
        c.on_offline("a", 1);
        assert_eq!(c.active().unwrap().participants["a"].state(2), SlideSyncState::Offline);
        let mut returned = status(10, 4, 0, 4);
        returned.session_id = 2;
        let plan = c.on_status("a", &returned, now);
        assert!(plan.commands.is_empty(), "reconnect не запускает автоматический переход");
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.session_id, 2);
        assert_eq!(participant.current_position, position(4));
        assert!(participant.pending.is_none());
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 2, "оба участника с ошибкой/тайм-аутом требуют коррекции");
        assert!(sync.commands.iter().any(|command| command.agent_id == "a" && command.session_id == 2));
        let rejected_operation = c.active().unwrap().participants["b"].pending.as_ref().unwrap().operation_id;
        c.on_reject("b", 1, rejected_operation, "bad slide".into());
        assert!(c.active().unwrap().participants["b"].pending.as_ref().unwrap().error.is_some());
        c.active.as_mut().unwrap().participants.get_mut("b").unwrap().slide_sync = false;
        assert_eq!(c.active().unwrap().participants["b"].state(2), SlideSyncState::Unsupported);
    }

    #[test]
    fn reconnect_with_other_show_does_not_replace_participant() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_offline("a", 1);
        let mut other = status(99, 7, 0, 1);
        other.session_id = 2;
        other.file = Some(other_file());
        c.on_status("a", &other, now);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.session_id, 1);
        assert_eq!(participant.current_position, position(2));
        assert!(!participant.online);
    }

    #[test]
    fn failed_replacement_keeps_actual_old_show_and_close_targets_both() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        let mut failed = status(20, 1, 200, 2);
        failed.file = Some(other_file());
        failed.phase = PresentationPhase::Failed;
        failed.current_slide = None;
        failed.total_slides = None;
        failed.error = Some("open B failed".into());
        c.on_status("a", &failed, now);
        assert_eq!(c.active().unwrap().participants["a"].phase, PresentationPhase::Failed);
        assert_eq!(c.retired().next().unwrap().participant.current_position,
            position(3));
        let close = c.close_active();
        let mut ids: Vec<u64> = close.close.iter().map(|command| command.show_id).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![10, 20]);
        c.on_status("a", &failed, now);
        assert_eq!(c.retired().count(), 1, "ошибка B не подменяет фактический A");
    }

    #[test]
    fn close_waits_for_every_participant_and_can_be_retried() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        assert_eq!(c.close_active().close.len(), 2);
        assert!(c.active().is_some());
        c.on_offline("b", 1);
        assert!(c.close_active().close.iter().all(|command| command.agent_id == "a"));
        let mut idle = status(10, 1, 300, 2);
        idle.phase = PresentationPhase::Idle;
        idle.current_slide = None;
        idle.total_slides = None;
        c.on_status("a", &idle, now);
        assert!(c.active().is_some(), "отключившийся Agent с возможным показом не забыт");
    }

    #[test]
    fn unknown_position_wrong_show_material_and_local_generation_are_not_replaced() {
        let mut c = coordinator(false);
        c.start(2, file(), vec![
            seed("a", 10),
            ParticipantSeed { agent_id: LOCAL_TARGET.into(), session_id: 0, show_id: 50, slide_sync: true, chairman_control: false, raster_show: false, chairman_ack: false },
        ]);
        let now = Instant::now();
        c.on_local_position(49, PresentationPhase::Shown, Some(8), Some(10), now);
        assert_eq!(c.active().unwrap().participants[LOCAL_TARGET].current_position, None);
        c.on_local_position(50, PresentationPhase::Preparing, None, Some(10), now);
        assert_eq!(c.active().unwrap().participants[LOCAL_TARGET].state(1), SlideSyncState::Pending);
        let mut other = status(10, 3, 0, 2);
        other.file = Some(other_file());
        c.on_status("a", &other, now);
        assert_eq!(c.active().unwrap().participants["a"].current_position, None);
    }

    #[test]
    fn mass_selection_uses_agent_ids_and_does_not_mutate_active_group() {
        let mut c = coordinator(false);
        c.select_all(["a".to_string(), "b".to_string(), "c".to_string()], true);
        assert_eq!(c.selected_targets().len(), 3);
        c.set_target_selected("b", false);
        assert!(c.selected_targets().contains("a"));
        assert!(!c.selected_targets().contains("b"));
        assert_eq!(c.active().unwrap().participants.len(), 1);
        c.set_target_selected("new-agent", true);
        assert!(!c.active().unwrap().participants.contains_key("new-agent"));
        c.select_all(["a".to_string(), "b".to_string(), "c".to_string(), "new-agent".to_string()], false);
        assert!(c.selected_targets().is_empty());
    }

    #[test]
    fn local_and_remote_close_finish_only_after_both_confirmations() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![
            seed("a", 10),
            ParticipantSeed { agent_id: LOCAL_TARGET.into(), session_id: 0, show_id: 50, slide_sync: true, chairman_control: false, raster_show: false, chairman_ack: false },
        ]);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        let plan = c.close_active();
        assert!(plan.close_local);
        assert_eq!(plan.close.len(), 1);
        c.confirm_local_closed(50);
        assert!(c.active().is_some(), "удалённый участник ещё не подтвердил Close");
        let mut idle = status(10, 1, 500, 2);
        idle.phase = PresentationPhase::Idle;
        idle.current_slide = None;
        idle.total_slides = None;
        c.on_status("a", &idle, now);
        assert!(c.active().is_none());
    }

    #[test]
    fn stale_idle_cannot_forget_retired_show_and_new_idle_releases_it() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 5), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        let mut idle = status(10, 2, 400, 4);
        idle.phase = PresentationPhase::Idle;
        idle.current_slide = None;
        idle.total_slides = None;
        c.on_status("a", &idle, now);
        assert_eq!(c.retired().count(), 1, "запоздалый статус не доказывает закрытие");
        idle.state_seq = 6;
        c.on_status("a", &idle, now);
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn ten_agents_navigate_independently_and_one_failure_does_not_block_others() {
        let mut c = ShowCoordinator::default();
        let seeds: Vec<ParticipantSeed> = (0..10)
            .map(|index| seed(&format!("agent-{index}"), 10 + index))
            .collect();
        c.start(1, file(), seeds);
        let now = Instant::now();
        for index in 0..10u64 {
            c.on_status(&format!("agent-{index}"), &status(10 + index, 1, 0, 1), now);
        }
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 10);
        assert!(plan.commands.iter().all(|command| command.position == 2));
        let failed = plan.commands[3].clone();
        c.on_reject(&failed.agent_id, failed.session_id, failed.operation_id, "COM busy".into());
        let repair = c.synchronize(now, &mut next).unwrap();
        assert_eq!(repair.commands.len(), 1, "команда только участнику с ошибкой");
        assert!(repair
            .commands
            .iter()
            .any(|command| command.agent_id == failed.agent_id));
        for (index, command) in plan
            .commands
            .iter()
            .enumerate()
            .filter(|(_, command)| command.agent_id != failed.agent_id)
        {
            c.on_status(
                &command.agent_id,
                &status(command.show_id, 2, command.operation_id, 20 + index as u64),
                now,
            );
        }
        c.on_status(
            &failed.agent_id,
            &status(failed.show_id, 2, repair.commands[0].operation_id, 40),
            now,
        );
        assert_eq!(c.sync_summary(), Some((10, 10)));
        assert_eq!(c.close_active().close.len(), 10);
    }

    fn idle_without_file(show_id: u64, operation_id: u64, seq: u64) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show_id;
        status.operation_id = operation_id;
        status.state_seq = seq;
        status
    }

    fn local_seed(show_id: u64) -> ParticipantSeed {
        ParticipantSeed { agent_id: LOCAL_TARGET.into(), session_id: 0, show_id, slide_sync: true, chairman_control: false, raster_show: false, chairman_ack: false }
    }

    #[test]
    fn fast_seven_eight_seven_keeps_latest_target_and_overrides_inflight() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 7, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let first = c.go_to(8, now, &mut next).unwrap();
        assert_eq!(first.commands.len(), 1);
        assert_eq!(first.commands[0].position, 8);
        let operation_eight = first.commands[0].operation_id;
        let back = c.go_to(7, now, &mut next).unwrap();
        assert_eq!(back.commands.len(), 1, "возврат к известному слайду не отбрасывается");
        assert_eq!(back.commands[0].position, 7);
        assert_ne!(back.commands[0].operation_id, operation_eight);
        let operation_seven = back.commands[0].operation_id;
        // Запоздавший результат перехода на 8 не завершает новую операцию.
        let stale = c.on_status("a", &status(10, 8, operation_eight, 2), now);
        assert!(stale.commands.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().target_slide, 7);
        assert_ne!(c.active().unwrap().participants["a"].state(7), SlideSyncState::Synchronized);
        c.on_status("a", &status(10, 7, operation_seven, 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert_eq!(c.active().unwrap().participants["a"].state(7), SlideSyncState::Synchronized);
    }

    #[test]
    fn one_two_three_two_one_never_loses_latest_target() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let mut operations = Vec::new();
        for target in [2, 3, 2, 1] {
            let plan = c.go_to(target, now, &mut next).unwrap();
            let command = plan.commands.last().expect("each change sends the latest target");
            assert_eq!(command.position, target);
            operations.push(command.operation_id);
            assert_eq!(c.active().unwrap().target_slide, target);
        }
        assert_eq!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().target_slide, 1);
        // Промежуточные подтверждения другого слайда не отменяют цель 1.
        c.on_status("a", &status(10, 2, operations[0], 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        c.on_status("a", &status(10, 1, *operations.last().unwrap(), 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert_eq!(c.active().unwrap().participants["a"].state(1), SlideSyncState::Synchronized);
    }

    #[test]
    fn manual_sync_does_not_duplicate_matching_participant() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        assert!(
            c.go_to(1, now, &mut next).unwrap().commands.is_empty(),
            "обычный переход на совпадающую цель не дублируется"
        );
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.commands.is_empty(), "совпавшему участнику команда не нужна");
    }

    #[test]
    fn manual_sync_does_not_duplicate_matching_local_goto() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let now = Instant::now();
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        let mut id = 200;
        let mut next = || { id += 1; id };
        assert!(
            c.go_to(1, now, &mut next).unwrap().local_target.is_none(),
            "обычный переход на совпадающую цель не отправляется"
        );
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.local_target.is_none(), "совпавший локальный показ не дублируется");
        assert!(c.take_local_command().is_none());
    }

    #[test]
    fn manual_sync_sends_only_the_three_of_many_that_are_out_of_sync() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let seeds: Vec<ParticipantSeed> = (0..24)
            .map(|index| seed(&format!("agent-{index}"), 100 + index))
            .collect();
        c.start(1, file(), seeds);
        for index in 0..24u64 {
            c.on_status(&format!("agent-{index}"), &status(100 + index, 5, 0, 1), now);
        }
        let mut id = 10_000;
        let mut next = || { id += 1; id };
        c.go_to(5, now, &mut next).unwrap();
        for index in 0..3u64 {
            c.active
                .as_mut()
                .unwrap()
                .participants
                .get_mut(&format!("agent-{index}"))
                .unwrap()
                .current_position = position(4);
        }
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 3);
        assert!(sync.commands.iter().all(|command| command.position == ShowPosition::Indexed(5)));
        assert!(sync.media.is_empty() && sync.open.is_empty() && sync.video.is_empty());
        assert_eq!(c.sync_correction_count(), 0, "команды уже стоят в ожидании");
        assert_eq!(c.sync_summary(), Some((21, 24)));
        assert!(c.synchronize(now, &mut next).unwrap().commands.is_empty(),
            "повторное нажатие не дублирует корректные команды");
    }

    #[test]
    fn manual_sync_corrects_step_unknown_position_and_mixed_modes() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("native", 10), seed("raster", 20), seed("old", 30)],
            &BTreeMap::from([("raster".to_string(), DisplayMode::Raster)])
        );
        c.update_slide_animation_capability("native", true);
        c.update_absolute_click_capability("native", true);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        c.on_status("native", &status_click(10, 2, 1, 3, 0, 1), now);
        c.on_status("raster", &raster_status(20, 1, 0, 1), now);
        c.on_status("old", &status_click(30, 1, 0, 3, 0, 1), now);
        let mut id = 500;
        let mut next = || { id += 1; id };
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 3);
        let native = sync.commands.iter().find(|command| command.agent_id == "native").unwrap();
        assert_eq!(native.position, ShowPosition::Indexed(2));
        assert_eq!(native.click_index, Some(3), "Native корректирует шаг");
        assert!(native.absolute_click, "коррекция шага абсолютная");
        let raster = sync.commands.iter().find(|command| command.agent_id == "raster").unwrap();
        assert_eq!(raster.position, ShowPosition::Indexed(2));
        assert_eq!(raster.click_index, None, "Raster получает только слайд");
        assert!(!raster.absolute_click);
        let old = sync.commands.iter().find(|command| command.agent_id == "old").unwrap();
        assert_eq!(old.position, ShowPosition::Indexed(2));
        assert_eq!(old.click_index, None, "старый Agent без шагов сравнивается по слайду");
        assert!(!old.absolute_click);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, Some(3), "целевой шаг не сброшен");
    }

    #[test]
    fn manual_sync_uses_absolute_click_for_unknown_native_step() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_slide_animation_capability("a", true);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        c.active.as_mut().unwrap().target_click = Some(2);
        c.active.as_mut().unwrap().target_click_count = Some(4);
        let mut shown = status(10, 2, 0, 1);
        shown.click_index = None;
        shown.click_count = None;
        c.on_status("a", &shown, now);
        let mut id = 600;
        let mut next = || { id += 1; id };
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 1);
        assert_eq!(sync.commands[0].click_index, Some(2));
        assert!(sync.media.is_empty() && sync.open.is_empty());
    }

    #[test]
    fn manual_sync_skips_offline_and_unknown_runtime_without_fake_confirmation() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.active.as_mut().unwrap().participants.get_mut("b").unwrap().current_position = None;
        let mut id = 700;
        let mut next = || { id += 1; id };
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.commands.len(), 1);
        assert_eq!(sync.commands[0].agent_id, "b");
        assert_eq!(c.sync_correction_count(), 0);
        assert_eq!(c.sync_summary(), Some((0, 2)), "offline и unknown не выдаются за синхронизированные");
    }

    #[test]
    fn manual_sync_does_not_restart_media_or_reopen_healthy_show() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 800;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.commands.is_empty(), "корректная команда уже в полёте");
        let command = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert_eq!(command.target_slide, 2);
        c.on_status("a", &status(10, 2, command.operation_id, 2), now);
        assert!(c.synchronize(now, &mut next).unwrap().commands.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn compact_group_status_is_one_line_with_counts() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        assert_eq!(c.compact_group_status().as_deref(), Some("Показ открыт: 2/2"));
        c.on_offline("b", 1);
        assert_eq!(
            c.compact_group_status().as_deref(),
            Some("Открыто: 1/2 · Недоступно: 1")
        );
        let mut returned = status(20, 1, 0, 2);
        returned.session_id = 1;
        c.on_status("b", &returned, now);
        c.active.as_mut().unwrap().participants.get_mut("b").unwrap().error = Some("bad".into());
        assert_eq!(
            c.compact_group_status().as_deref(),
            Some("Открыто: 2/2 · Ошибок: 1")
        );
        c.close_active();
        c.on_status("a", &idle_without_file(10, 0, 3), now);
        assert_eq!(c.compact_group_status().as_deref(), Some("Завершение: 1/2"));
    }

    #[test]
    fn compact_group_status_shows_preparation_without_agent_list() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        assert_eq!(c.compact_group_status().as_deref(), Some("Подготовка: 1/2"));
        let text = c.compact_group_status().unwrap();
        assert!(!text.contains("a:") && !text.contains("b:"), "нет перечисления Agent");
    }

    #[test]
    fn manual_sync_corrects_local_participant_without_duplicate() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![local_seed(50)]);
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 250;
        let mut next = || { id += 1; id };
        let sync = c.synchronize(now, &mut next).unwrap();
        assert_eq!(sync.local_target, Some(2));
        assert!(sync.commands.is_empty());
        let (_, slide) = c.take_local_command().expect("локальная коррекция");
        assert_eq!(slide, 2);
        assert!(c.synchronize(now, &mut next).unwrap().local_target.is_none(),
            "корректная локальная команда не дублируется");
    }

    #[test]
    fn manual_sync_after_timeout_retries_unconfirmed_transition() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        let stale_operation = plan.commands[0].operation_id;
        c.expire(now + Duration::from_secs(6));
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.pending.is_some(), "тайм-аут не завершает операцию");
        assert!(participant.inflight.is_some(), "тайм-аут не освобождает COM-переход");
        let retry = c.synchronize(now + Duration::from_secs(6), &mut next).unwrap();
        assert_eq!(retry.commands.len(), 1);
        assert_ne!(retry.commands[0].operation_id, stale_operation);
        // Запоздавший успех старой операции не выдаётся за результат новой.
        c.on_status("a", &status(10, 2, stale_operation, 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        c.on_status("a", &status(10, 2, retry.commands[0].operation_id, 3), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn idle_without_file_releases_confirmed_show_but_not_arbitrary_idle() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        assert_eq!(c.retired().count(), 1);
        // Произвольный Idle другого show_id не освобождает прежний показ.
        c.on_status("a", &idle_without_file(99, 400, 2), now);
        assert_eq!(c.retired().count(), 1);
        // Подтверждённый Idle без FileMeta с тем же show_id — доказательство.
        c.on_status("a", &idle_without_file(10, 401, 3), now);
        assert_eq!(c.retired().count(), 0);
        c.on_status("a", &idle_without_file(20, 402, 4), now);
        assert!(c.active().is_some(), "локальный Idle не завершает мероприятие");
        assert!(c.active().unwrap().participants["a"].locally_closed);
        c.close_active();
        assert!(c.active().is_none(), "явное завершение оператором снимает уже закрытую группу");
    }

    #[test]
    fn overlapping_a_b_close_waits_for_each_confirmation_in_any_order() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        let mut b_status = status(20, 1, 200, 2);
        b_status.file = Some(other_file());
        c.on_status("a", &b_status, now);
        let close = c.close_active();
        let mut shows: Vec<u64> = close.close.iter().map(|command| command.show_id).collect();
        shows.sort_unstable();
        assert_eq!(shows, vec![10, 20]);
        c.on_status("a", &idle_without_file(20, 301, 3), now);
        assert!(c.active().is_some(), "A ещё не подтвердил освобождение");
        assert_eq!(c.retired().count(), 1);
        c.on_status("a", &idle_without_file(10, 302, 4), now);
        assert!(c.active().is_none());
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn cancelled_queued_b_and_late_a_release_complete_group_close() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 5, 0, 1), now);
        // B была поставлена в очередь, но отменена до COM Open.
        c.start(2, other_file(), vec![seed("a", 20)]);
        let close = c.close_active();
        assert_eq!(close.close.len(), 2);
        c.on_status("a", &idle_without_file(20, 310, 2), now);
        assert_eq!(c.active().unwrap().participants["a"].phase, PresentationPhase::Idle);
        c.on_status("a", &idle_without_file(10, 311, 3), now);
        assert!(c.active().is_none());
    }

    #[test]
    fn rejected_open_b_keeps_retired_a_and_close_retries_after_partial_failure() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 30), seed("b", 40)]);
        let mut failed = status(30, 1, 500, 2);
        failed.file = Some(other_file());
        failed.phase = PresentationPhase::Failed;
        failed.current_slide = None;
        failed.total_slides = None;
        failed.error = Some("B rejected".into());
        c.on_status("a", &failed, now);
        assert_eq!(c.active().unwrap().participants["a"].phase, PresentationPhase::Failed);
        assert_eq!(c.retired().count(), 2, "фактические A и B сохранены");
        // Отказ B не освобождает прежний Shown A.
        assert!(c.retired().any(|old| old.participant.show_id == 10 && old.participant.current_position == position(3)));
        let close = c.close_active();
        assert!(close.close.iter().any(|command| command.show_id == 10));
        // Частичный успех: один подтвердил, второй офлайн.
        c.on_status("a", &idle_without_file(10, 600, 3), now);
        c.on_offline("b", 1);
        assert!(c.active().is_some(), "неподтверждённый показ не забыт");
        let retry = c.close_active();
        assert!(retry.close.iter().any(|command| command.show_id == 30),
            "неподтверждённая новая операция B повторяется");
        assert!(!retry.close.iter().any(|command| command.show_id == 20),
            "офлайн-участнику команда не отправляется");
        let mut b_idle = idle_without_file(20, 601, 4);
        b_idle.session_id = 1;
        c.on_status("b", &b_idle, now);
        assert!(c.active().is_some(), "B30 ещё не подтвердила завершение");
        c.on_status("a", &idle_without_file(30, 602, 5), now);
        let mut b_final = idle_without_file(40, 603, 6);
        b_final.session_id = 1;
        c.on_status("b", &b_final, now);
        assert!(c.active().is_none());
        assert_eq!(c.retired().count(), 0);
        let repeated = c.close_active();
        assert!(repeated.close.is_empty() && !repeated.close_local, "повторный Close безопасен");
    }

    #[test]
    fn last_local_participant_ending_finishes_group() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let now = Instant::now();
        c.on_local_position(50, PresentationPhase::Shown, Some(2), Some(10), now);
        c.local_ended(50);
        assert!(c.active().is_none());
    }

    #[test]
    fn local_checked_transition_is_deferred_until_shown_and_stale_result_is_ignored() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let now = Instant::now();
        let mut id = 200;
        let mut next = || { id += 1; id };
        let deferred = c.go_to(3, now, &mut next).unwrap();
        assert_eq!(deferred.local_target, Some(3));
        assert!(c.take_local_command().is_none(), "до Shown COM-переход не отправляется");
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        let (first_operation, first_slide) = c.take_local_command().expect("цель сохранена до Shown");
        assert_eq!(first_slide, 3);
        // COM занят: новая цель только сохраняется, старый переход не отменяется.
        let mut second = c.go_to(2, now, &mut next).unwrap();
        assert_eq!(second.local_target, Some(2));
        assert!(c.take_local_command().is_none(), "новый COM-переход ждёт GotoCompleted");
        c.on_local_goto_result(50, first_operation, Ok(()));
        assert_eq!(c.active().unwrap().participants[LOCAL_TARGET].pending.as_ref().unwrap().target_slide, 2,
            "завершение старой операции не меняет новую цель");
        let (second_operation, second_slide) = c.take_local_command().expect("после GotoCompleted COM свободен");
        assert_eq!(second_slide, 2);
        assert_ne!(second_operation, first_operation);
        // Запоздалая ошибка уже завершённой операции не меняет новую.
        c.on_local_goto_result(50, first_operation, Err("late COM error".into()));
        assert!(c.active().unwrap().participants[LOCAL_TARGET].pending.as_ref().is_some_and(|pending| pending.error.is_none()));
        c.on_local_goto_result(50, second_operation, Err("COM busy".into()));
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.pending.as_ref().unwrap().error.is_some());
        assert_ne!(local.state(2), SlideSyncState::Synchronized);
        second = c.synchronize(now + Duration::from_secs(6), &mut next).unwrap();
        assert_eq!(second.local_target, Some(2), "ручная синхронизация повторяет цель");
    }

    #[test]
    fn local_pos_before_goto_completion_does_not_release_com_operation() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let now = Instant::now();
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        let mut id = 400;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        let (operation, _) = c.take_local_command().unwrap();
        c.on_local_position(50, PresentationPhase::Shown, Some(2), Some(10), now);
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.pending.is_some(), "Pos не заменяет GotoCompleted");
        assert_eq!(local.state(2), SlideSyncState::Pending);
        c.on_local_goto_result(50, operation, Ok(()));
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.pending.is_none());
        assert_eq!(local.state(2), SlideSyncState::Synchronized);
    }

    #[test]
    fn local_goto_completion_before_pos_waits_for_actual_position() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let now = Instant::now();
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        let mut id = 500;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        let (operation, _) = c.take_local_command().unwrap();
        c.on_local_goto_result(50, operation, Ok(()));
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.pending.is_some(), "успех вызова не подтверждает слайд");
        assert_ne!(local.state(2), SlideSyncState::Synchronized);
        c.on_local_position(50, PresentationPhase::Shown, Some(2), Some(10), now);
        assert!(c.active().unwrap().participants[LOCAL_TARGET].pending.is_none());
        assert_eq!(c.active().unwrap().participants[LOCAL_TARGET].state(2), SlideSyncState::Synchronized);
    }

    #[test]
    fn local_seven_eight_seven_waits_for_busy_com_before_override() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let now = Instant::now();
        c.on_local_position(50, PresentationPhase::Shown, Some(7), Some(10), now);
        let mut id = 600;
        let mut next = || { id += 1; id };
        c.go_to(8, now, &mut next).unwrap();
        let (eight_operation, _) = c.take_local_command().unwrap();
        let back = c.go_to(7, now, &mut next).unwrap();
        assert_eq!(back.local_target, Some(7));
        assert!(c.take_local_command().is_none(), "COM занят переходом на 8");
        // Позиция 7 ещё не доказывает завершение перехода на 8.
        c.on_local_position(50, PresentationPhase::Shown, Some(7), Some(10), now);
        assert!(c.active().unwrap().participants[LOCAL_TARGET].pending.is_some());
        c.on_local_goto_result(50, eight_operation, Ok(()));
        let (seven_operation, seven_slide) = c.take_local_command().expect("после 8 отправляется 7");
        assert_eq!(seven_slide, 7);
        c.on_local_goto_result(50, seven_operation, Ok(()));
        c.on_local_position(50, PresentationPhase::Shown, Some(7), Some(10), now);
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.pending.is_none());
        assert_eq!(local.state(7), SlideSyncState::Synchronized);
    }

    #[test]
    fn local_timeout_keeps_operation_until_late_goto_completion() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let now = Instant::now();
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        let mut id = 700;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        let (operation, _) = c.take_local_command().unwrap();
        c.expire(now + Duration::from_secs(6));
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.inflight.is_some(), "тайм-аут не освобождает COM");
        assert!(local.pending.as_ref().unwrap().error.is_some());
        assert_ne!(local.state(3), SlideSyncState::Synchronized);
        c.on_local_goto_result(50, operation, Ok(()));
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.inflight.is_none(), "поздний GotoCompleted освобождает свою операцию");
        assert!(local.pending.as_ref().is_some_and(|pending| pending.error.is_some()));
    }

    #[test]
    fn local_replacement_keeps_retired_a_until_closed_and_position_does_not_clear_it() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10), local_seed(50)]);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        c.local_replaced();
        assert!(c.has_retired_local(50), "A сохраняется до Closed");
        assert!(!c.active().unwrap().participants.contains_key(LOCAL_TARGET));
        assert_eq!(c.local_close_target(), Some(50));
        // Новый локальный показ B не снимает учёт освобождения A.
        c.start(2, other_file(), vec![seed("a", 20), local_seed(60)]);
        c.on_local_position(60, PresentationPhase::Shown, Some(1), Some(10), now);
        assert!(c.has_retired_local(50), "позиция B не закрывает A");
        c.confirm_local_closed(50);
        assert!(!c.has_retired_local(50));
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert_eq!(local.show_id, 60, "новый B не затронут поздним Closed A");
        assert_eq!(c.local_close_target(), Some(60));
    }

    #[test]
    fn sync_state_is_only_for_confirmed_shown_slide() {
        fn participant(phase: PresentationPhase) -> Participant {
            let mut participant = Participant::new(seed("a", 10), DisplayMode::Native);
            participant.phase = phase;
            participant.actual_display_mode = (phase != PresentationPhase::Idle)
                .then_some(DisplayMode::Native);
            participant.current_position = position(1);
            participant
        }
        let mut shown = participant(PresentationPhase::Shown);
        assert_eq!(shown.state(1), SlideSyncState::Synchronized);
        for phase in [PresentationPhase::Preparing, PresentationPhase::Starting, PresentationPhase::Closing] {
            assert_eq!(participant(phase).state(1), SlideSyncState::Pending);
        }
        for phase in [PresentationPhase::Idle, PresentationPhase::Failed] {
            assert_eq!(participant(phase).state(1), SlideSyncState::Unknown);
        }
        shown.current_position = None;
        assert_eq!(shown.state(1), SlideSyncState::Unknown);
        shown.current_position = position(1);
        shown.error = Some("клавиатурный фокус не подтверждён".into());
        shown.focus = PresentationFocus::Unconfirmed;
        assert_eq!(
            shown.state(1),
            SlideSyncState::Synchronized,
            "предупреждение о фокусе не является рассинхронизацией"
        );
        shown.pending = Some(PendingSlide {
            operation_id: 1,
            target_slide: 2,
            target_click: None,
            absolute_click: false,
            sent: true,
            accepted: false,
            deadline: Instant::now(),
            error: Some("slide sync failed".into()),
            force: false
        });
        assert_eq!(shown.state(1), SlideSyncState::OutOfSync);
        shown.error = None;
        shown.pending = Some(PendingSlide {
            operation_id: 1,
            target_slide: 1,
            target_click: None,
            absolute_click: false,
            sent: true,
            accepted: true,
            deadline: Instant::now(),
            error: Some("COM error".into()),
            force: false
        });
        assert_eq!(shown.state(1), SlideSyncState::OutOfSync);
        shown.pending = None;
        shown.online = false;
        assert_eq!(shown.state(1), SlideSyncState::Offline);
        shown.online = true;
        shown.slide_sync = false;
        assert_eq!(shown.state(1), SlideSyncState::Unsupported);
    }

    #[test]
    fn subset_of_selected_agents_receives_fanout_only() {
        let mut c = ShowCoordinator::default();
        c.select_all((0..10).map(|index| format!("agent-{index}")), true);
        c.set_target_selected("agent-3", false);
        let seeds: Vec<ParticipantSeed> = ["agent-1", "agent-7"]
            .into_iter()
            .map(|id| seed(id, 100))
            .collect();
        assert_eq!(seeds.len(), 2, "в группу попадает только выбранное подмножество");
        c.start(1, file(), seeds);
        let now = Instant::now();
        c.on_status("agent-1", &status(100, 1, 0, 1), now);
        c.on_status("agent-7", &status(100, 1, 0, 1), now);
        let mut id = 1000;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 2);
        assert!(plan.commands.iter().all(|command| command.agent_id == "agent-1" || command.agent_id == "agent-7"));
        assert_eq!(c.active().unwrap().participants.len(), 2);
    }

    #[test]
    fn mixed_group_routes_remote_command_and_local_checked_target_together() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10), local_seed(50)]);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        let mut id = 900;
        let mut next = || { id += 1; id };
        let plan = c.go_to(4, now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].agent_id, "a");
        assert_eq!(plan.commands[0].position, 4);
        assert_eq!(plan.local_target, Some(4));
        let remote = &c.active().unwrap().participants["a"];
        assert!(remote.inflight.is_some());
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.pending.is_some());
        assert!(local.inflight.is_none(), "локальная операция ещё не отправлена");
        let (operation, slide) = c.take_local_command().expect("локальная цель ждёт COM");
        assert_eq!(slide, 4);
        c.on_local_position(50, PresentationPhase::Shown, Some(4), Some(10), now);
        c.on_local_goto_result(50, operation, Ok(()));
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.pending.is_none());
        let _ = operation;
        c.on_status("a", &status(10, 4, plan.commands[0].operation_id, 2), now);
        assert_eq!(c.sync_summary(), Some((2, 2)));
    }

    #[test]
    fn retired_local_close_is_confirmed_by_show_id() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let plan = c.start(2, other_file(), vec![seed("a", 10)]);
        assert!(plan.close_local);
        assert!(c.has_retired_local(50));
        c.confirm_local_closed(49);
        assert!(c.has_retired_local(50), "чужое поколение не закрывает прежний показ");
        c.confirm_local_closed(50);
        assert!(!c.has_retired_local(50));
    }

    #[test]
    fn local_timeout_does_not_release_inflight_com_operation() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![local_seed(50)]);
        let now = Instant::now();
        c.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        let mut id = 300;
        let mut next = || { id += 1; id };
        c.go_to(4, now, &mut next).unwrap();
        let (old_operation, _) = c.take_local_command().expect("transition posted");
        c.expire(now + Duration::from_secs(6));
        let local = &c.active().unwrap().participants[LOCAL_TARGET];
        assert!(local.inflight.is_some(), "тайм-аут не освобождает COM-переход");
        assert!(local.pending.as_ref().unwrap().error.is_some());
        let retry = c.synchronize(now + Duration::from_secs(6), &mut next).unwrap();
        assert_eq!(retry.local_target, Some(4));
        assert!(c.take_local_command().is_none(), "новый переход ждёт завершения старого COM");
        c.on_local_goto_result(50, old_operation, Ok(()));
        assert!(c.take_local_command().is_some(), "после позднего GotoCompleted отправляется новая операция");
    }

    #[test]
    fn authorized_session_filters_late_status_and_reconciles_current_reconnect() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.authorize_session("a", 2);
        let mut stale = status(10, 5, 0, 2);
        stale.session_id = 1;
        c.on_status("a", &stale, now);
        assert_eq!(c.active().unwrap().participants["a"].current_position,
            position(2),
            "статус прежней сессии не применяется");
        let mut fresh = status(10, 6, 0, 3);
        fresh.session_id = 2;
        let mut id = 700;
        let mut next = || { id += 1; id };
        let plan = c.on_status_reconciled("a", &fresh, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 1);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.session_id, 2);
        assert_eq!(participant.current_position, position(6));
        assert!(participant.pending.is_some());
    }

    #[test]
    fn offline_close_then_reconnect_accepts_idle_without_file() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        assert!(c.close_active().close.is_empty());
        c.authorize_session("a", 2);
        let mut closed = idle_without_file(10, 700, 2);
        closed.session_id = 2;
        c.on_status("a", &closed, now);
        assert!(c.active().is_none(), "единственный участник подтвердил Idle без FileMeta");
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn restarted_agent_initial_idle_preserves_desired_show_for_recovery() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let plan = c.on_status("a", &initial, now);
        assert!(plan.commands.is_empty() && plan.open.is_empty(), "Open ждёт готовности материала");
        assert!(c.active().is_some(), "начальный Idle не удаляет желаемый показ");
        assert_eq!(c.active().unwrap().participants["a"].state(1), SlideSyncState::WaitingMaterial);
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn same_show_after_reconnect_restores_target_automatically() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut resumed = status(10, 6, 0, 2);
        resumed.session_id = 2;
        let mut id = 800;
        let mut next = || { id += 1; id };
        let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].session_id, 2);
        assert_eq!(plan.commands[0].position, 1);
        let repeated = c.on_status_reconciled("a", &resumed, now, &mut next);
        assert!(repeated.commands.is_empty(), "повторный статус не дублирует GoToSlide");
        let operation = plan.commands[0].operation_id;
        resumed.current_slide = Some(1);
        resumed.operation_id = operation;
        resumed.state_seq = 3;
        c.on_status_reconciled("a", &resumed, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn reconnect_with_other_show_keeps_desired_show_and_waits_for_current_material() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut other = status(99, 2, 0, 2);
        other.session_id = 2;
        other.file = Some(other_file());
        c.on_status("a", &other, now);
        let active = c.active().unwrap();
        let participant = &active.participants["a"];
        assert_eq!(participant.session_id, 2, "сессия обновлена по авторизованному соединению");
        assert_eq!(participant.show_id, 10, "желаемый показ не заменён фактическим чужим");
        assert_eq!(participant.current_position, position(2));
        assert_eq!(participant.state(1), SlideSyncState::WaitingMaterial);
    }

    #[test]
    fn server_stop_marks_sessions_offline_and_preserves_possible_resources() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.start(2, other_file(), vec![seed("a", 20)]);
        assert_eq!(c.retired().count(), 1);
        c.revoke_sessions();
        assert!(!c.active().unwrap().participants["a"].online);
        assert!(!c.retired().next().unwrap().participant.online);
        c.authorize_session("a", 5);
        let mut returned = idle_without_file(10, 710, 2);
        returned.session_id = 5;
        c.on_status("a", &returned, now);
        assert_eq!(c.retired().count(), 0, "подтверждённое состояние принято после рестарта сервера");
    }

    #[test]
    fn agent_restart_initial_idle_releases_only_that_agents_retired_shows() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        c.on_offline("a", 1);
        c.on_offline("b", 1);
        // B исключён из новой группы; A продолжает с новым материалом.
        c.start(2, other_file(), vec![seed("a", 30)]);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let mut id = 880;
        let mut next = || { id += 1; id };
        let plan = c.on_status_reconciled("a", &initial, now, &mut next);
        assert!(plan.commands.is_empty() && plan.close.is_empty() && plan.open.is_empty());
        assert_eq!(c.retired().count(), 1, "Idle A не освобождает retired B");
        assert!(c.retired().all(|old| old.participant.agent_id == "b"));
        assert_eq!(c.active().unwrap().participants["a"].state(1), SlideSyncState::WaitingMaterial);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    }

    #[test]
    fn image_status_is_single_without_fake_slide_and_is_synchronized() {
        let mut c = ShowCoordinator::default();
        let material = FileMeta { sha256: "c".repeat(64), size: 1, name: "photo.png".into() };
        c.start(8, material, vec![seed("a", 81)]);
        let mut shown = PresentationStatus::idle();
        shown.session_id = 1;
        shown.show_id = 81;
        shown.phase = PresentationPhase::Shown;
        shown.file = Some(FileMeta { sha256: "c".repeat(64), size: 1, name: "photo.png".into() });
        shown.current_slide = None;
        shown.total_slides = None;
        c.on_status("a", &shown, Instant::now());
        let active = c.active().unwrap();
        assert_eq!(active.target_slide, ShowPosition::Single);
        assert_eq!(active.participants["a"].current_position, Some(ShowPosition::Single));
        assert_eq!(active.participants["a"].state(ShowPosition::Single), SlideSyncState::Synchronized);
        assert!(c.next(Instant::now(), &mut || 1).is_err());
        assert!(c.go_to(1, Instant::now(), &mut || 1).is_err());
    }

    #[test]
    fn image_reconnect_reports_single_without_auto_open() {
        let mut c = ShowCoordinator::default();
        let material = FileMeta { sha256: "d".repeat(64), size: 1, name: "photo.png".into() };
        c.start(9, material.clone(), vec![seed("a", 91)]);
        c.authorize_session("a", 1);
        let mut shown = PresentationStatus::idle();
        shown.session_id = 1;
        shown.show_id = 91;
        shown.phase = PresentationPhase::Shown;
        shown.file = Some(material);
        c.on_status("a", &shown, Instant::now());
        assert_eq!(c.active().unwrap().participants["a"].current_position, Some(ShowPosition::Single));
        c.revoke_sessions();
        assert_eq!(c.active().unwrap().participants["a"].state(ShowPosition::Single), SlideSyncState::Offline);
        c.authorize_session("a", 2);
        shown.session_id = 2;
        c.on_status("a", &shown, Instant::now());
        assert_eq!(c.active().unwrap().participants["a"].current_position, Some(ShowPosition::Single));
        assert_eq!(c.active().unwrap().participants["a"].state(ShowPosition::Single), SlideSyncState::Synchronized);
    }

    #[test]
    fn non_indexed_material_rejects_navigation_and_close_has_no_fake_slide() {
        for name in ["image.png", "clip.mp4", "sound.mp3", "unknown.exe"] {
            let mut c = ShowCoordinator::default();
            c.start(
                1,
                FileMeta {
                    sha256: "a".repeat(64),
                    size: 1,
                    name: name.into()
                },
                vec![seed("a", 10)]
            );
            let before = c.active().unwrap().target_slide;
            let mut id = 0;
            let mut next = || {
                id += 1;
                id
            };
            assert!(c.next(Instant::now(), &mut next).is_err());
            assert!(c.prev(Instant::now(), &mut next).is_err());
            assert!(c.go_to(2, Instant::now(), &mut next).is_err());
            let synchronization = c.synchronize(Instant::now(), &mut next);
            if name == "image.png" {
                assert!(synchronization.is_ok(), "синхронизация изображения восстанавливает отсутствующий показ");
            } else {
                assert!(synchronization.is_err());
            }
            assert_eq!(c.active().unwrap().target_slide, before);
            let close = c.close_active();
            assert_eq!(close.close[0].position, ShowPosition::NotApplicable);
        }
    }

    #[test]
    fn pdf_has_an_explicit_page_contract_but_no_position_is_invented_for_unknown_actual() {
        let mut c = ShowCoordinator::default();
        c.start(
            1,
            FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "document.pdf".into()
            },
            vec![seed("a", 10)]
        );
        let active = c.active().unwrap();
        assert_eq!(active.kind, Some(MaterialKind::Pdf));
        assert_eq!(active.target_slide, ShowPosition::Indexed(1));
        assert_eq!(active.participants["a"].current_position, None);
        assert_eq!(active.participants["a"].state(1), SlideSyncState::Pending);
    }

    fn pdf_file() -> FileMeta {
        FileMeta { sha256: "a".repeat(64), size: 1, name: "document.pdf".into() }
    }

    fn pdf_status(show_id: u64, page: u32, operation: u64, seq: u64, session: u64) -> PresentationStatus {
        let mut status = status(show_id, page, operation, seq);
        status.session_id = session;
        status.file = Some(pdf_file());
        status
    }

    #[test]
    fn stage7_reconnect_with_correct_position_creates_no_commands() {
        let mut c = ShowCoordinator::default();
        c.start(1, pdf_file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &pdf_status(10, 4, 0, 1, 1), now);
        let mut id = 100;
        let mut next = || { id += 1; id };
        assert!(c.go_to(4, now, &mut next).unwrap().commands.is_empty());
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let plan = c.on_status_reconciled("a", &pdf_status(10, 4, 0, 2, 2), now, &mut next);
        assert!(plan.commands.is_empty() && plan.open.is_empty() && plan.close.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn stage7_reconnect_restores_latest_target_changed_while_offline() {
        let mut c = ShowCoordinator::default();
        c.start(1, pdf_file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &pdf_status(10, 1, 0, 1, 1), now);
        c.on_offline("a", 1);
        let mut id = 200;
        let mut next = || { id += 1; id };
        assert!(c.go_to(5, now, &mut next).unwrap().commands.is_empty());
        c.authorize_session("a", 2);
        let plan = c.on_status_reconciled("a", &pdf_status(10, 2, 0, 2, 2), now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 5);
        assert_eq!(plan.commands[0].session_id, 2);
        assert_eq!(c.active().unwrap().target_slide, 5);
    }

    #[test]
    fn stage7_material_change_while_offline_opens_only_new_material() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        let mut id = 300;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        c.authorize_session("a", 2);
        let mut old = status(10, 1, 0, 2);
        old.session_id = 2;
        let plan = c.on_status_reconciled("a", &old, now, &mut next);
        assert!(plan.open.is_empty(), "сначала дожидаемся точного материала в кэше");
        let request = c.recovery_requests().pop().expect("ожидание материала B");
        assert_eq!(request.file, other_file());
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].show_id, 20);
        assert_eq!(open.open[0].file, other_file());
        assert!(c.recovery_action_current(&open.open[0]));

        let mut released_a = idle_without_file(10, 301, 3);
        released_a.session_id = 2;
        let after_release = c.on_status_reconciled("a", &released_a, now, &mut next);
        assert!(after_release.open.is_empty(), "Idle retired A не отменяет уже отправленный Open B");
        assert_eq!(c.retired().count(), 0);
        let mut shown_b = status(20, 1, open.open[0].operation_id, 4);
        shown_b.session_id = 2;
        shown_b.file = Some(other_file());
        let sync = c.on_status_reconciled("a", &shown_b, now, &mut next);
        assert!(sync.open.is_empty());
        assert_eq!(sync.commands.len(), 1);
        assert_eq!(sync.commands[0].position, 3);
    }

    #[test]
    fn stage7_close_cancels_deferred_open_and_reconnect_close_is_not_repeated() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let mut id = 400;
        let mut next = || { id += 1; id };
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().unwrap();
        c.close_active();
        assert!(c.recovery_requests().is_empty());
        assert!(c.recover_open(&request, now, &mut next).open.is_empty(), "Close отменяет отложенный Open");

        let mut shown = status(10, 1, 0, 2);
        shown.session_id = 2;
        let close = c.on_status_reconciled("a", &shown, now, &mut next);
        assert_eq!(close.close.len(), 1);
        assert_eq!(close.close[0].show_id, 10);
        let repeated = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(repeated.close.is_empty());
        let mut idle = idle_without_file(10, close.close[0].operation_id, 3);
        idle.session_id = 2;
        c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(c.active().is_none());
    }

    #[test]
    fn stage7_close_after_offline_material_change_waits_for_both_show_ids() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        c.close_active();
        c.authorize_session("a", 2);
        let mut old = status(10, 1, 0, 2);
        old.session_id = 2;
        let mut id = 450;
        let mut next = || { id += 1; id };
        let close = c.on_status_reconciled("a", &old, now, &mut next);
        assert_eq!(close.close.len(), 2);
        assert!(close.close.iter().any(|command| command.show_id == 10));
        assert!(close.close.iter().any(|command| command.show_id == 20));
        assert!(c.on_status_reconciled("a", &old, now, &mut next).close.is_empty());

        let mut idle_a = idle_without_file(10, 451, 3);
        idle_a.session_id = 2;
        c.on_status_reconciled("a", &idle_a, now, &mut next);
        assert!(c.active().is_some(), "Idle A не подтверждает закрытие B");
        let mut idle_b = idle_without_file(20, 452, 4);
        idle_b.session_id = 2;
        c.on_status_reconciled("a", &idle_b, now, &mut next);
        assert!(c.active().is_none());
    }

    #[test]
    fn stage7_stale_session_and_duplicate_status_do_not_repeat_commands() {
        let mut c = ShowCoordinator::default();
        c.start(1, pdf_file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &pdf_status(10, 1, 0, 1, 1), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut id = 500;
        let mut next = || { id += 1; id };
        let stale = pdf_status(10, 4, 0, 2, 1);
        assert!(c.on_status_reconciled("a", &stale, now, &mut next).commands.is_empty());
        let fresh = pdf_status(10, 3, 0, 3, 2);
        let first = c.on_status_reconciled("a", &fresh, now, &mut next);
        assert_eq!(first.commands.len(), 1);
        assert!(c.on_status_reconciled("a", &fresh, now, &mut next).commands.is_empty());
        let stale_operation = pdf_status(10, 3, 999, 4, 2);
        assert!(c.on_status_reconciled("a", &stale_operation, now, &mut next).commands.is_empty());
        assert!(c.active().unwrap().participants["a"].pending.is_some());
        let done = pdf_status(10, 1, first.commands[0].operation_id, 5, 2);
        c.on_status_reconciled("a", &done, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn stage7_image_single_reconnect_needs_no_navigation_and_can_reopen() {
        let material = FileMeta { sha256: "d".repeat(64), size: 1, name: "photo.png".into() };
        let mut c = ShowCoordinator::default();
        c.start(1, material.clone(), vec![seed("a", 10)]);
        let now = Instant::now();
        let mut shown = PresentationStatus::idle();
        shown.session_id = 1;
        shown.show_id = 10;
        shown.phase = PresentationPhase::Shown;
        shown.file = Some(material.clone());
        shown.state_seq = 1;
        c.on_status("a", &shown, now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        shown.session_id = 2;
        shown.state_seq = 2;
        let mut id = 600;
        let mut next = || { id += 1; id };
        let correct = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(correct.commands.is_empty() && correct.open.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());

        c.on_offline("a", 2);
        c.authorize_session("a", 3);
        let mut initial = idle_without_file(0, 0, 3);
        initial.session_id = 3;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().unwrap();
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        shown.session_id = 3;
        shown.operation_id = open.open[0].operation_id;
        shown.state_seq = 4;
        let reopened = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(reopened.commands.is_empty(), "Single не получает GoToSlide");
        assert_eq!(c.active().unwrap().participants["a"].state(ShowPosition::Single), SlideSyncState::Synchronized);
    }

    #[test]
    fn stage7_target_change_while_waiting_material_is_applied_after_actual_shown() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut id = 1000;
        let mut next = || { id += 1; id };
        let mut old = status(10, 2, 0, 2);
        old.session_id = 2;
        let waiting = c.on_status_reconciled("a", &old, now, &mut next);
        assert!(waiting.commands.is_empty() && waiting.open.is_empty());
        assert_eq!(
            c.active().unwrap().participants["a"].recovery.as_ref().unwrap().phase,
            RecoveryPhase::WaitingMaterial
        );

        let changed = c.go_to(6, now, &mut next).unwrap();
        assert!(changed.commands.is_empty(), "GoTo старому show_id не отправляется");
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(6));
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.recovery.as_ref().unwrap().phase, RecoveryPhase::WaitingMaterial);
        assert!(participant.pending.is_none());

        // Поздний Shown прежнего материала не превращает ожидание в Navigating.
        let mut late_old = status(10, 2, 0, 3);
        late_old.session_id = 2;
        let late = c.on_status_reconciled("a", &late_old, now, &mut next);
        assert!(late.commands.is_empty());
        assert_eq!(
            c.active().unwrap().participants["a"].recovery.as_ref().unwrap().phase,
            RecoveryPhase::WaitingMaterial
        );

        let request = c.recovery_requests().pop().expect("ожидание актуального материала");
        assert_eq!(request.intent_seq, c.active().unwrap().intent_seq);
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].show_id, 20);

        let mut shown = status(20, 1, open.open[0].operation_id, 4);
        shown.session_id = 2;
        shown.file = Some(other_file());
        let sync = c.on_status_reconciled("a", &shown, now, &mut next);
        assert_eq!(sync.commands.len(), 1, "после Shown B применяется последняя цель");
        assert_eq!(sync.commands[0].show_id, 20);
        assert_eq!(sync.commands[0].position, 6);
        assert_eq!(sync.commands[0].session_id, 2);
    }

    #[test]
    fn stage7_excluded_offline_agent_closes_retired_show_without_reopening() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.on_status("b", &status(20, 5, 0, 1), now);
        c.on_offline("a", 1);
        // A исключён из новой группы, B продолжает с новым материалом.
        c.start(2, other_file(), vec![seed("b", 30)]);
        c.authorize_session("a", 2);
        let mut id = 1100;
        let mut next = || { id += 1; id };
        assert!(c.recovery_requests().is_empty(), "исключённому Agent не отправляется Open");
        let closes = c.retired_close_requests(now, &mut next);
        assert_eq!(closes.len(), 1);
        assert_eq!(closes[0].agent_id, "a");
        assert_eq!(closes[0].show_id, 10);
        assert_eq!(closes[0].session_id, 2);
        assert!(c.retired_close_requests(now, &mut next).is_empty(), "Close не дублируется до подтверждения");

        let active = c.active().unwrap();
        assert!(active.participants.contains_key("b"));
        assert_eq!(active.participants["b"].show_id, 30);
        assert_eq!(active.participants["b"].phase, PresentationPhase::Preparing);

        let mut released = idle_without_file(10, closes[0].operation_id, 2);
        released.session_id = 2;
        c.on_status("a", &released, now);
        assert!(c.retired().all(|old| old.participant.agent_id == "b"));
        assert!(c.active().is_some(), "активный показ B не затронут");
        assert!(c.active().unwrap().participants.contains_key("b"));
    }

    #[test]
    fn stage7_online_excluded_agent_close_is_not_duplicated_by_recovery_tick() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        let plan = c.start(2, other_file(), vec![seed("b", 30)]);
        assert!(plan.close.iter().any(|command| command.agent_id == "a" && command.show_id == 10));
        let mut id = 1150;
        let mut next = || { id += 1; id };
        assert!(c.retired_close_requests(now, &mut next).is_empty(), "Close из start-плана уже отправлен");

        // После смены сессии прежний Close не подтверждён — команда повторяется.
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let closes = c.retired_close_requests(now, &mut next);
        assert_eq!(closes.len(), 1);
        assert_eq!(closes[0].agent_id, "a");
        assert_eq!(closes[0].session_id, 2);
    }

    #[test]
    fn stage7_excluded_agent_retired_close_works_while_active_group_is_closing() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        c.on_offline("a", 1);
        // A исключён из новой группы и остаётся offline в момент Close.
        c.start(2, other_file(), vec![seed("b", 30)]);
        c.close_active();
        assert!(c.active().unwrap().closing);
        c.authorize_session("a", 2);
        let mut id = 1160;
        let mut next = || { id += 1; id };
        let closes = c.retired_close_requests(now, &mut next);
        assert_eq!(closes.len(), 1, "закрытие активной группы не блокирует retired A");
        assert_eq!(closes[0].agent_id, "a");
        assert_eq!(closes[0].show_id, 10);
        assert_eq!(closes[0].session_id, 2);
    }

    #[test]
    fn stage7_failed_retired_close_send_has_limited_retry() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("b", &status(20, 2, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("b", 30)]);
        c.authorize_session("a", 2);
        let mut id = 1170;
        let mut next = || { id += 1; id };

        let first = c.retired_close_requests(now, &mut next);
        assert_eq!(first.len(), 1);
        c.on_retired_close_failed(&first[0], now);
        assert!(c.retired_close_requests(now, &mut next).is_empty(), "повтор ждёт задержку");

        let second = c.retired_close_requests(now + RECOVERY_RETRY_DELAY, &mut next);
        assert_eq!(second.len(), 1);
        assert_ne!(second[0].operation_id, first[0].operation_id);
        c.on_retired_close_failed(&second[0], now + RECOVERY_RETRY_DELAY);

        let third = c.retired_close_requests(now + RECOVERY_RETRY_DELAY * 2, &mut next);
        assert_eq!(third.len(), 1);
        c.on_retired_close_failed(&third[0], now + RECOVERY_RETRY_DELAY * 2);

        assert!(c.retired_close_requests(now + RECOVERY_RETRY_DELAY * 3, &mut next).is_empty(),
            "после лимита автоматический повтор прекращается");
        assert!(c.retired().next().unwrap().participant.error.as_deref()
            .is_some_and(|error| error.contains("вручную")));
    }

    #[test]
    fn stage7_restarted_agent_opens_current_material_and_restores_latest_target() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        let now = Instant::now();
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 1200;
        let mut next = || { id += 1; id };
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        c.go_to(3, now, &mut next).unwrap();
        c.authorize_session("a", 2);

        // Перезапущенный Agent с тем же профилем и кэшем начинает с Idle 0.
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let plan = c.on_status_reconciled("a", &initial, now, &mut next);
        assert!(plan.commands.is_empty() && plan.open.is_empty());
        assert_eq!(c.retired().count(), 0, "прежний процесс Agent больше не держит показ");
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));

        let request = c.recovery_requests().pop().expect("ожидание материала в кэше");
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].show_id, 20);
        let mut shown = status(20, 1, open.open[0].operation_id, 2);
        shown.session_id = 2;
        shown.file = Some(other_file());
        let goto = c.on_status_reconciled("a", &shown, now, &mut next);
        assert_eq!(goto.commands.len(), 1);
        assert_eq!(goto.commands[0].position, 3);
        let mut done = status(20, 3, goto.commands[0].operation_id, 3);
        done.session_id = 2;
        done.file = Some(other_file());
        c.on_status_reconciled("a", &done, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn stage7_multiple_close_commands_for_one_agent_keep_separate_operations() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 4, 0, 1), now);
        c.on_offline("a", 1);
        c.start(2, other_file(), vec![seed("a", 20)]);
        c.on_offline("a", 1);
        c.close_active();
        c.authorize_session("a", 2);
        let mut id = 1300;
        let mut next = || { id += 1; id };
        let mut old = status(10, 4, 0, 2);
        old.session_id = 2;
        let close = c.on_status_reconciled("a", &old, now, &mut next);
        assert_eq!(close.close.len(), 2, "закрываются фактический A и ожидаемый B");
        let mut operations = BTreeMap::new();
        for command in &close.close {
            operations.insert(command.show_id, command.operation_id);
        }
        assert_eq!(operations.len(), 2);
        assert_ne!(operations[&10], operations[&20], "у каждого Close своя операция");
        let recovery = c.active().unwrap().participants["a"].recovery.as_ref().unwrap();
        assert_eq!(recovery.phase, RecoveryPhase::Closing);
        assert!(recovery.close_operations.contains_key(&10));
        assert!(recovery.close_operations.contains_key(&20));

        let mut idle_a = idle_without_file(10, 1401, 3);
        idle_a.session_id = 2;
        let after_a = c.on_status_reconciled("a", &idle_a, now, &mut next);
        assert!(after_a.close.iter().all(|command| command.show_id != 20),
            "освобождение A не подтверждает и не дублирует Close B");
        assert!(c.active().is_some());
        let recovery = c.active().unwrap().participants["a"].recovery.as_ref().unwrap();
        assert!(recovery.close_operations.contains_key(&10), "операция A не потеряна");
        assert!(recovery.close_operations.contains_key(&20));

        let mut idle_b = idle_without_file(20, 1402, 4);
        idle_b.session_id = 2;
        c.on_status_reconciled("a", &idle_b, now, &mut next);
        assert!(c.active().is_none());
        assert_eq!(c.retired().count(), 0);
    }

    #[test]
    fn stage7_return_all_local_exits_preserve_event_until_operator_close() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.on_status("b", &idle_without_file(20, 0, 2), now);
        assert!(c.active().is_some());
        assert!(c.active().unwrap().participants.values().all(|participant| participant.locally_closed));
        assert!(c.recovery_requests().is_empty(), "Escape не запускает автоматический Open");
        assert_eq!(c.return_state("a").unwrap().phase, ShowReturnPhase::Ready);
        c.close_active();
        assert!(c.active().is_none());
    }

    #[test]
    fn stage7_return_agent_request_reopens_once_and_restores_latest_target() {
        let mut c = coordinator(true);
        let now = Instant::now();
        let mut id = 1500;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        let navigation = c.go_to(4, now, &mut next).unwrap();
        for command in navigation.commands {
            c.on_status(&command.agent_id, &status(command.show_id, 4, command.operation_id, 2), now);
        }
        c.on_status("a", &idle_without_file(10, 0, 3), now);
        let intent = c.active().unwrap().intent_seq;
        c.request_return("a", 1, 10, intent).unwrap();
        c.request_return("a", 1, 10, intent).unwrap();
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].agent_id, "a");
        assert_eq!(requests[0].file.sha256, file().sha256);
        let open = c.recover_open(&requests[0], now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert!(c.recover_open(&requests[0], now, &mut next).open.is_empty(), "повтор не создаёт второй Open");
        let operation = open.open[0].operation_id;
        let shown = status(10, 1, operation, 4);
        let goto = c.on_status_reconciled("a", &shown, now, &mut next);
        assert_eq!(goto.commands.len(), 1);
        assert_eq!(goto.commands[0].position, ShowPosition::Indexed(4));
        let done = status(10, 4, goto.commands[0].operation_id, 5);
        c.on_status_reconciled("a", &done, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(!participant.locally_closed);
        assert!(participant.recovery.is_none());
        assert!(c.return_state("a").is_none());
        assert_eq!(c.active().unwrap().participants["b"].phase, PresentationPhase::Shown);
        assert!(c.active().unwrap().participants["b"].recovery.is_none());
    }

    #[test]
    fn stage7_return_local_exit_survives_reconnect_without_automatic_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 3, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        let mut initial = PresentationStatus::idle();
        initial.session_id = 2;
        initial.state_seq = 1;
        c.on_status("a", &initial, now);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.online && participant.locally_closed);
        assert!(participant.recovery.is_none());
        assert!(c.recovery_requests().is_empty());
        assert!(c.request_return("a", 1, 10, 1).is_err(), "старая сессия не авторизует возврат");
    }

    #[test]
    fn stage7_return_material_change_and_close_cancel_stale_requests() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 1600;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.request_return("a", 1, 10, 1).unwrap();
        let old_open = c.recovery_requests().pop().unwrap();
        c.start(2, other_file(), vec![seed("a", 20)]);
        assert!(c.request_return("a", 1, 10, 1).is_err());
        assert!(c.recover_open(&old_open, now, &mut next).open.is_empty());
        assert_eq!(c.active().unwrap().material, other_file());
        assert!(c.return_state("a").is_none());

        c.on_status("a", &idle_without_file(20, 0, 1), now);
        c.request_return("a", 1, 20, 2).unwrap();
        let waiting = c.recovery_requests().pop().unwrap();
        c.close_active();
        assert!(c.active().is_none());
        assert!(c.recover_open(&waiting, now, &mut next).open.is_empty());
        assert!(c.request_return("a", 1, 20, 2).is_err());
    }

    #[test]
    fn stage7_return_controller_restore_and_sync_only_affect_participants() {
        let mut c = coordinator(true);
        let now = Instant::now();
        let mut id = 1700;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        let sync = c.synchronize(now, &mut next).unwrap();
        assert!(sync.commands.is_empty(), "обычная синхронизация не переоткрывает закрытый показ");
        assert!(c.recovery_requests().is_empty());
        c.restore_agent("a").unwrap();
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].agent_id, "a");
        assert!(c.restore_agent("c").is_err(), "постороннее устройство не включается в мероприятие");
        c.on_status("b", &idle_without_file(20, 0, 3), now);
        c.restore_agent("b").unwrap();
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().any(|request| request.agent_id == "b"));
        assert_eq!(c.active().unwrap().participants["a"].recovery.as_ref().unwrap().open_attempts, 0,
            "восстановление b не перезапускает уже ожидающий показ a");

        let image = FileMeta { sha256: "c".repeat(64), size: 3, name: "image.png".into() };
        let mut images = ShowCoordinator::default();
        images.start(5, image.clone(), vec![seed("a", 30), seed("b", 40)]);
        for (agent, show) in [("a", 30), ("b", 40)] {
            let mut shown = status(show, 1, 0, 1);
            shown.file = Some(image.clone());
            shown.current_slide = None;
            images.on_status(agent, &shown, now);
        }
        let mut idle = idle_without_file(30, 0, 2);
        idle.file = Some(image);
        images.on_status("a", &idle, now);
        let plan = images.synchronize(now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        images.restore_agent("a").unwrap();
        let requests = images.recovery_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].agent_id, "a");
        assert_eq!(requests[0].intent_seq, images.active().unwrap().intent_seq);
    }

    #[test]
    fn stage7_return_escape_during_recovery_cancels_open_cycle() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 1800;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.request_return("a", 1, 10, 1).unwrap();
        let request = c.recovery_requests().pop().unwrap();
        assert_eq!(c.recover_open(&request, now, &mut next).open.len(), 1);
        let idle = idle_without_file(10, 0, 3);
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.open.is_empty() && plan.commands.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.locally_closed);
        assert!(participant.recovery.is_none());
        assert!(c.recovery_requests().is_empty(), "локальный Escape не приводит к повторному Open");
        assert!(c.recover_open(&request, now, &mut next).open.is_empty());
    }

    #[test]
    fn stage7_return_material_change_closes_already_sent_return_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut id = 1900;
        let mut next = || { id += 1; id };
        c.on_status("a", &status(10, 2, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.request_return("a", 1, 10, 1).unwrap();
        let request = c.recovery_requests().pop().unwrap();
        assert_eq!(c.recover_open(&request, now, &mut next).open.len(), 1);
        let replacement = c.start(2, other_file(), vec![seed("a", 20)]);
        assert_eq!(replacement.close.len(), 1);
        assert_eq!(replacement.close[0].show_id, 10);
        assert!(c.recover_open(&request, now, &mut next).open.is_empty());
        assert_eq!(c.active().unwrap().material, other_file());
    }

    #[test]
    fn stage7_img5_raster_reconnect_with_running_runtime_needs_no_open() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 3, 0, 1), now);
        let mut id = 2000;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut resumed = raster_status(10, 3, 0, 2);
        resumed.session_id = 2;
        let plan = c.on_status_reconciled("a", &resumed, now, &mut next);
        assert!(plan.open.is_empty(), "работающий Raster не открывается повторно");
        assert!(plan.commands.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn stage7_img5_raster_restart_restores_latest_target() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2100;
        let mut next = || { id += 1; id };
        c.go_to(4, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().expect("Raster waiting material");
        assert_eq!(request.display_mode, DisplayMode::Raster);
        assert_eq!(request.slide, Some(4));
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Raster);
        assert_eq!(open.open[0].slide, Some(4));
        let mut shown = raster_status(10, 4, open.open[0].operation_id, 2);
        shown.session_id = 2;
        c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn stage7_img5_raster_return_after_escape_uses_open_raster() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2200;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.on_status("a", &idle_without_file(10, 500, 2), now);
        assert!(c.active().unwrap().participants["a"].locally_closed);
        let state = c.return_state("a").expect("return state");
        assert_eq!(state.display_mode, DisplayMode::Raster);
        assert_eq!(state.phase, ShowReturnPhase::Ready);
        c.restore_agent("a").unwrap();
        let request = c.recovery_requests().pop().expect("Raster return");
        assert_eq!(request.display_mode, DisplayMode::Raster);
        assert_eq!(request.slide, Some(2));
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Raster);
        let shown = raster_status(10, 2, open.open[0].operation_id, 3);
        c.on_status_reconciled("a", &shown, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(!participant.locally_closed);
        assert!(participant.recovery.is_none());
    }

    #[test]
    fn stage7_img5_manual_sync_reconciles_wrong_display_mode() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 2300;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        assert_eq!(
            c.active().unwrap().participants["a"].state_in_group(c.active().unwrap()),
            SlideSyncState::OutOfSync
        );
        let plan = c.synchronize(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "перед переключением режима GoTo не отправляется");
        let transition = c.active().unwrap().participants["a"].display_transition.clone().unwrap();
        assert_eq!(transition.desired, DisplayMode::Raster);
        assert_eq!(transition.phase, DisplayTransitionPhase::Preparing);
    }

    #[test]
    fn stage7_img5_loss_during_native_to_raster_restores_desired_raster() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Native);
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 2400;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        assert!(c.begin_transition_close("a", now, &mut next).unwrap().is_some());
        c.authorize_session("a", 2);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.display_transition.is_none(), "старый переход инвалидирован");
        assert_eq!(participant.display_mode, DisplayMode::Raster);
        assert!(participant.recovery.as_ref().unwrap().resume_transition);
        let mut idle = idle_without_file(10, 0, 1);
        idle.session_id = 2;
        c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(!c.active().unwrap().participants["a"].locally_closed);
        let request = c.recovery_requests().pop().expect("Raster recovery");
        assert_eq!(request.display_mode, DisplayMode::Raster);
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Raster);
    }

    #[test]
    fn stage7_img5_loss_during_raster_to_native_restores_desired_native() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2500;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        assert!(c.begin_transition_close("a", now, &mut next).unwrap().is_some());
        c.authorize_session("a", 2);
        assert_eq!(c.active().unwrap().participants["a"].display_mode, DisplayMode::Native);
        let mut idle = idle_without_file(10, 0, 1);
        idle.session_id = 2;
        c.on_status_reconciled("a", &idle, now, &mut next);
        let request = c.recovery_requests().pop().expect("Native recovery");
        assert_eq!(request.display_mode, DisplayMode::Native);
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Native);
    }

    #[test]
    fn stage7_img5_mode_and_target_changes_during_recovery_use_latest_intent() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2600;
        let mut next = || { id += 1; id };
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        c.request_display_mode("a", DisplayMode::Native, now).unwrap();
        assert!(c.active().unwrap().participants["a"].display_transition.is_none(),
            "recovery владеет операцией, второй переход не создан");
        c.go_to(5, now, &mut next).unwrap();
        let request = c.recovery_requests().pop().expect("recovery latest intent");
        assert_eq!(request.display_mode, DisplayMode::Native);
        assert_eq!(request.slide, None);
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Native);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(5));
    }

    #[test]
    fn stage7_img5_controller_restore_and_sync_use_raster_and_do_not_restart_others() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Raster),
                ("b".to_string(), DisplayMode::Raster),
            ])
        );
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 600, 2), now);
        assert!(c.active().unwrap().participants["a"].locally_closed);
        let mut id = 2200;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        let plan = c.synchronize(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "работающий Raster B уже получил GoTo; повтор не нужен");
        assert!(c.recovery_requests().is_empty());
        c.restore_agent("a").unwrap();
        let request = c.recovery_requests().pop().expect("Raster A возвращается");
        assert_eq!(request.agent_id, "a");
        assert_eq!(request.display_mode, DisplayMode::Raster);
        assert_eq!(request.slide, Some(2));
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        assert_eq!(open.open[0].display_mode, DisplayMode::Raster);
    }

    #[test]
    fn stage7_img5_raster_asset_recheck_is_bounded_and_reset_after_error() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2700;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let asset = c.recovery_asset_request("a").expect("asset recheck");
        assert_eq!(asset.slide, Some(3));
        assert!(c.recovery_asset_request("a").is_none(), "одна проверка на попытку");
        let request = c.recovery_requests().pop().unwrap();
        let open = c.recover_open(&request, now, &mut next);
        c.on_recovery_open_error(
            "a",
            2,
            10,
            open.open[0].operation_id,
            "PNG отсутствует".into(),
        );
        assert!(c.recovery_asset_request("a").is_some(), "следующая попытка снова проверяет PNG");
    }

    #[test]
    fn stage7_img5_unconfirmed_and_error_statuses_do_not_complete_operations() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Native);
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 2800;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        let operation = c.active().unwrap().participants["a"].pending.as_ref().unwrap().operation_id;
        let mut unconfirmed = status(10, 3, operation, 2);
        unconfirmed.confirmed = false;
        c.on_status_reconciled("a", &unconfirmed, now, &mut next);
        assert!(c.active().unwrap().participants["a"].pending.is_some(),
            "неподтверждённый Shown не завершает переход");
        let mut with_error = status(10, 3, operation, 3);
        with_error.error = Some("ошибка показа".into());
        c.on_status_reconciled("a", &with_error, now, &mut next);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.pending.is_some(), "статус с ошибкой не успех");
        assert_eq!(participant.state_in_group(c.active().unwrap()), SlideSyncState::OutOfSync);
        let done = status(10, 3, operation, 4);
        c.on_status_reconciled("a", &done, now, &mut next);
        assert_eq!(c.sync_summary(), Some((1, 1)));
    }

    #[test]
    fn stage7_img5_unconfirmed_recovery_shown_is_ignored() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 2950;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().unwrap();
        let open = c.recover_open(&request, now, &mut next);
        let mut shown = raster_status(10, 2, open.open[0].operation_id, 2);
        shown.session_id = 2;
        shown.confirmed = false;
        c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_some(),
            "неподтверждённый Shown не завершает recovery");
        shown.confirmed = true;
        shown.state_seq = 3;
        c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn stage7_img5_unconfirmed_transition_status_does_not_open_new_runtime() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Native);
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 2900;
        let mut next = || { id += 1; id };
        c.request_display_mode("a", DisplayMode::Raster, now).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        let mut idle = idle_without_file(10, close.operation_id, 2);
        idle.confirmed = false;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.transition_open.is_empty());
        assert_eq!(
            c.active().unwrap().participants["a"].display_transition.as_ref().unwrap().phase,
            DisplayTransitionPhase::ClosingOld
        );
        let mut confirmed = idle.clone();
        confirmed.confirmed = true;
        let plan = c.on_status_reconciled("a", &confirmed, now, &mut next);
        assert_eq!(plan.transition_open.len(), 1);
        assert_eq!(plan.transition_open[0].display_mode, DisplayMode::Raster);
        let open = &plan.transition_open[0];
        let mut shown_with_error = raster_status(open.show_id, 1, open.operation_id, 3);
        shown_with_error.error = Some("кадр не подтверждён".into());
        c.on_status_reconciled("a", &shown_with_error, now, &mut next);
        let transition = c.active().unwrap().participants["a"].display_transition.as_ref().unwrap();
        assert_eq!(transition.phase, DisplayTransitionPhase::Failed,
            "Shown с ошибкой не завершает переключение");
    }

    #[test]
    fn stage7_img5_material_change_cancels_sent_raster_recovery_open() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Raster);
        c.on_status("a", &raster_status(10, 2, 0, 1), now);
        let mut id = 3000;
        let mut next = || { id += 1; id };
        c.go_to(3, now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        c.on_status_reconciled("a", &initial, now, &mut next);
        let request = c.recovery_requests().pop().unwrap();
        let open = c.recover_open(&request, now, &mut next);
        assert_eq!(open.open.len(), 1);
        let replacement = c.start_with_modes(
            2,
            other_file(),
            vec![seed("a", 20)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        assert!(replacement.close.iter().any(|command| {
            command.agent_id == "a" && command.show_id == 10 && command.session_id == 2
        }), "поздний Raster Open получает Close");
        assert!(c.recover_open(&request, now, &mut next).open.is_empty());
    }

    fn chairman_seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: id.into(),
            session_id: 1,
            show_id,
            slide_sync: true,
            chairman_control: true,
            raster_show: true,
            chairman_ack: true,
        }
    }

    fn chairman_group() -> (ShowCoordinator, Instant) {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Raster),
            ])
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        (c, now)
    }

    fn chairman_event(epoch: u64, sequence: u64, slide: u32) -> ChairmanNavigationEvent {
        ChairmanNavigationEvent {
            show_id: 10,
            presentation_sha256: file().sha256,
            slide,
            click_index: None,
            click_count: None,
            authority_epoch: epoch,
            sequence,
            goto_operation_id: 0,
        }
    }

    fn chairman_legacy_seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: id.into(),
            session_id: 1,
            show_id,
            slide_sync: true,
            chairman_control: true,
            raster_show: true,
            chairman_ack: false,
        }
    }

    fn force_ready(c: &mut ShowCoordinator, agent_id: &str, mode: DisplayMode, show_id: u64) {
        let target = c.active().unwrap().target_slide;
        let material = c.active().unwrap().material.clone();
        let participant = c
            .active
            .as_mut()
            .unwrap()
            .participants
            .get_mut(agent_id)
            .unwrap();
        participant.display_mode = mode;
        participant.actual_display_mode = Some(mode);
        participant.show_id = show_id;
        participant.actual_show_id = Some(show_id);
        participant.actual_material = Some(material);
        participant.phase = PresentationPhase::Shown;
        participant.current_position = Some(target);
        participant.display_transition = None;
        participant.recovery = None;
        participant.pending = None;
        participant.inflight = None;
        participant.locally_closed = false;
        participant.last_status_error = None;
        participant.error = None;
    }

    fn force_all_ready(c: &mut ShowCoordinator) {
        let desired: Vec<(String, DisplayMode, u64)> = c
            .active()
            .unwrap()
            .participants
            .values()
            .filter(|participant| participant.agent_id != LOCAL_TARGET)
            .map(|participant| {
                (
                    participant.agent_id.clone(),
                    participant.display_mode,
                    participant.show_id
                )
            })
            .collect();
        for (agent_id, mode, show_id) in desired {
            force_ready(c, &agent_id, mode, show_id);
        }
    }

    /// Тестовое проведение полного согласования: режимы считаются
    /// переключёнными, затем выдаётся новое поколение и приходит ack.
    fn complete_assignment(
        c: &mut ShowCoordinator,
        agent_id: &str,
        now: Instant
    ) -> Result<u64, String> {
        if let ControlSource::Chairman(current) = c.control_source() {
            if current == agent_id {
                return Ok(c.chairman_state_for_agent(agent_id).unwrap().authority_epoch);
            }
        }
        let started = c.begin_chairman_transfer(agent_id, now)?;
        if !started && c.chairman_transfer().is_none() {
            return Err("подготовка не началась".into());
        }
        force_all_ready(c);
        let existing = c.chairman_transfer().and_then(|transfer| {
            (transfer.phase == ChairmanTransferPhase::AwaitingAuthority).then(|| {
                ChairmanAuthorityState {
                    show_id: transfer.show_id,
                    presentation_sha256: transfer.material_sha256.clone(),
                    authority_epoch: transfer.authority_epoch
                }
            })
        });
        let state = match existing {
            Some(state) => state,
            None => c
                .chairman_prepare_tick(now)?
                .ok_or_else(|| "полномочия не выданы".to_string())?,
        };
        let session_id = c
            .active()
            .unwrap()
            .participants
            .get(agent_id)
            .unwrap()
            .session_id;
        c.on_chairman_authority_delivered(
            agent_id,
            session_id,
            &Some(state.clone()),
            &Ok(()),
            now
        );
        let target = c.active().unwrap().target_slide.index().unwrap();
        let ack = ChairmanAuthorityAck {
            state: Some(state.clone()),
            applied: true,
            slide: Some(target),
            sequence: 0,
            error: None
        };
        c.on_chairman_ack(agent_id, session_id, &ack, now)?;
        if c.control_source() == ControlSource::Chairman(agent_id.into()) {
            Ok(state.authority_epoch)
        } else {
            Err("председатель не активирован".into())
        }
    }

    #[test]
    fn stage7_chair2_assignment_requires_capability_and_prepares_position() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("b", now).is_err(), "без capability нельзя");
        assert!(c.begin_chairman_transfer("missing", now).is_err());
        let mut local = ShowCoordinator::default();
        local.start(1, file(), vec![chairman_seed("a", 10), show_coordinator_local_seed(50)]);
        local.on_status("a", &status(10, 1, 0, 1), now);
        local.on_local_position(50, PresentationPhase::Shown, Some(1), Some(10), now);
        assert!(local.begin_chairman_transfer(LOCAL_TARGET, now).is_err());
        let mut pdf = ShowCoordinator::default();
        pdf.start(
            1,
            FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pdf".into() },
            vec![chairman_seed("a", 10)]
        );
        assert!(pdf.begin_chairman_transfer("a", now).is_err());

        let (mut position, now) = chairman_group();
        position.on_status("a", &status(10, 2, 0, 2), now);
        assert!(position.begin_chairman_transfer("a", now).unwrap());
        assert!(position.chairman_prepare_tick(now).unwrap().is_none());
        assert!(position
            .chairman_transfer()
            .unwrap()
            .error
            .as_deref()
            .is_some_and(|error| error.contains("позиции")));
        position.cancel_chairman_transfer().unwrap();
        assert_eq!(position.control_source(), ControlSource::Operator);

        let mut unsupported = ShowCoordinator::default();
        let mut no_raster = seed("b", 20);
        no_raster.raster_show = false;
        unsupported.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), no_raster],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Native),
            ])
        );
        unsupported.authorize_session("a", 1);
        unsupported.authorize_session("b", 1);
        unsupported.on_status("a", &status(10, 1, 0, 1), now);
        unsupported.on_status("b", &status(20, 1, 0, 1), now);
        assert!(
            unsupported.begin_chairman_transfer("a", now).unwrap(),
            "участник без Raster больше не блокирует председателя"
        );
        assert_eq!(
            unsupported.active().unwrap().participants["b"].display_mode,
            DisplayMode::Native,
            "режим остального участника не изменён"
        );
        assert!(
            unsupported.active().unwrap().participants["b"]
                .display_transition
                .is_none(),
            "остальные участники не переводятся в Raster"
        );
    }

    #[test]
    fn stage7_chair2_assignment_does_not_switch_other_participants() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Native),
            ])
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert_eq!(
            c.active().unwrap().participants["b"].display_mode,
            DisplayMode::Native,
            "назначение председателя сохраняет Native остальных"
        );
    }

    #[test]
    fn stage7_chair2_switch_a_to_b_does_not_restart_third_participant() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![
                chairman_seed("a", 10),
                chairman_seed("b", 20),
                seed("c", 30),
            ],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Raster),
                ("c".to_string(), DisplayMode::Raster),
            ])
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.authorize_session("c", 1);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        c.on_status("c", &raster_status(30, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        let c_show = c.active().unwrap().participants["c"].show_id;
        assert!(c.begin_chairman_transfer("b", now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(c.active().unwrap().participants["a"].display_mode, DisplayMode::Native);
        assert_eq!(c.active().unwrap().participants["b"].display_mode, DisplayMode::Native);
        assert!(
            c.active().unwrap().participants["a"].display_transition.is_none(),
            "бывший председатель остаётся Native без переключения"
        );
        assert!(c.active().unwrap().participants["b"].display_transition.is_some());
        assert!(c.active().unwrap().participants["c"].display_transition.is_none());
        assert_eq!(c.active().unwrap().participants["c"].show_id, c_show);
        complete_assignment(&mut c, "b", now).unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("b".into()));
        assert_eq!(c.active().unwrap().participants["c"].show_id, c_show);
    }

    #[test]
    fn stage7_chair2_target_change_during_preparation_uses_latest() {
        let (mut c, now) = chairman_group();
        let mut next_id = 5000;
        let mut next = || {
            next_id += 1;
            next_id
        };
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        c.go_to(5, now, &mut next).unwrap();
        force_all_ready(&mut c);
        complete_assignment(&mut c, "a", now).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(5));
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 5000;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 1, 10), now, &mut next)
            .unwrap();
        assert_eq!(plan.commands[0].position, 10);
    }

    #[test]
    fn stage7_chair2_fast_a_b_c_uses_last_intent_and_ignores_stale_ack() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![
                chairman_seed("a", 10),
                chairman_seed("b", 20),
                chairman_seed("c", 30),
            ],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Raster),
                ("c".to_string(), DisplayMode::Raster),
            ])
        );
        for id in ["a", "b", "c"] {
            c.authorize_session(id, 1);
        }
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        c.on_status("c", &raster_status(30, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        assert!(c.begin_chairman_transfer("b", now).unwrap());
        force_all_ready(&mut c);
        let b_state = c.chairman_prepare_tick(now).unwrap().expect("b authority");
        assert!(c.begin_chairman_transfer("c", now).unwrap());
        assert_eq!(c.chairman_transfer().unwrap().candidate, "c");
        force_all_ready(&mut c);
        let c_state = c.chairman_prepare_tick(now).unwrap().expect("c authority");
        assert!(c_state.authority_epoch > b_state.authority_epoch);
        let stale = ChairmanAuthorityAck {
            state: Some(b_state),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("b", 1, &stale, now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        complete_assignment(&mut c, "c", now).unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("c".into()));
    }

    #[test]
    fn stage7_chair2_delivery_failures_are_bounded() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        for _ in 0..3 {
            c.on_chairman_authority_delivered(
                "a",
                1,
                &Some(state.clone()),
                &Err("очередь заполнена".into()),
                now
            );
        }
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(
            c.chairman_transfer().unwrap().phase,
            ChairmanTransferPhase::Failed
        );
        assert!(c.chairman_transfer().unwrap().error.is_some());
        // Повторная попытка явно начинает новую подготовку.
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        assert_eq!(
            c.chairman_transfer().unwrap().phase,
            ChairmanTransferPhase::Preparing
        );
    }

    #[test]
    fn stage7_chair2_ack_timeout_issues_new_epoch_and_ignores_old_ack() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let first = c.chairman_prepare_tick(now).unwrap().unwrap();
        let later = now + CHAIRMAN_AUTHORITY_TIMEOUT + Duration::from_millis(1);
        assert!(c.chairman_prepare_tick(later).unwrap().is_none());
        let retry = later + CHAIRMAN_RETRY_DELAY + Duration::from_millis(1);
        let second = c.chairman_prepare_tick(retry).unwrap().unwrap();
        assert!(second.authority_epoch > first.authority_epoch);
        let old_ack = ChairmanAuthorityAck {
            state: Some(first),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("a", 1, &old_ack, retry).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        let new_ack = ChairmanAuthorityAck {
            state: Some(second),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(c.on_chairman_ack("a", 1, &new_ack, retry).unwrap());
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
    }

    #[test]
    fn stage7_chair2_capture_during_preparation_cancels_and_ignores_ack() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        c.capture_control().unwrap();
        assert!(c.chairman_transfer().is_none());
        assert!(c.chairman_appointment().is_none());
        assert_eq!(c.control_source(), ControlSource::Operator);
        let late = ChairmanAuthorityAck {
            state: Some(state),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("a", 1, &late, now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
    }

    #[test]
    fn stage7_chair2_candidate_offline_and_native_error_clear_appointment() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        c.on_offline("a", 1);
        assert!(c.chairman_transfer().is_none());
        assert!(c.chairman_appointment().is_none());
        assert_eq!(c.control_source(), ControlSource::Operator);

        let (mut error, now) = chairman_group();
        assert!(error.begin_chairman_transfer("a", now).unwrap());
        let mut failed = status(10, 1, 0, 2);
        failed.phase = PresentationPhase::Failed;
        failed.error = Some("Native runtime error".into());
        error.on_status("a", &failed, now);
        assert!(error.chairman_prepare_tick(now).is_err());
        assert!(error.chairman_transfer().is_none());
        assert!(error.chairman_appointment().is_none());
        assert_eq!(error.control_source(), ControlSource::Operator);
    }

    #[test]
    fn stage7_chair2_pptx_replacement_preserves_device_with_new_epoch() {
        let (mut c, now) = chairman_group();
        let old_epoch = complete_assignment(&mut c, "a", now).unwrap();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Raster),
        ]);
        let plan = c.start_with_modes(
            2,
            other_file(),
            vec![chairman_seed("a", 30), seed("b", 40)],
            &modes
        );
        assert!(plan.close.is_empty());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(c.chairman_appointment(), Some("a"));
        assert_eq!(c.active().unwrap().material, other_file());
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Native
        );
        assert_eq!(
            c.active().unwrap().participants["b"].display_mode,
            DisplayMode::Raster
        );
        assert!(c.chairman_transfer().is_some());
        let new_epoch = complete_assignment(&mut c, "a", now).unwrap();
        assert!(new_epoch > old_epoch, "новый материал получает новое поколение");
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
    }

    #[test]
    fn stage7_chair2_reconnect_does_not_restore_authority_or_appointment() {
        let (mut c, now) = chairman_group();
        let epoch = complete_assignment(&mut c, "a", now).unwrap();
        c.authorize_session("a", 2);
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c.chairman_appointment().is_none());
        let mut reconnected = status(10, 1, 0, 2);
        reconnected.session_id = 2;
        c.on_status("a", &reconnected, now);
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c
            .on_chairman_navigation("a", 2, &chairman_event(epoch, 5, 6), now, &mut || 1)
            .is_err());
    }

    #[test]
    fn stage7_chair2_close_during_transfer_clears_everything() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        c.close_active();
        assert!(c.chairman_transfer().is_none());
        assert!(c.chairman_appointment().is_none());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c.active().unwrap().closing);
    }

    #[test]
    fn stage7_chair2_legacy_chairman_without_ack_activates_after_delivery() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            1,
            file(),
            vec![chairman_legacy_seed("a", 10), seed("b", 20)],
            &BTreeMap::from([
                ("a".to_string(), DisplayMode::Native),
                ("b".to_string(), DisplayMode::Raster),
            ])
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        assert!(!c.chairman_transfer().unwrap().requires_ack);
        c.on_chairman_authority_delivered("a", 1, &Some(state), &Ok(()), now);
        assert!(c.chairman_prepare_tick(now).unwrap().is_none());
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
    }

    #[test]
    fn stage7_chair2_navigation_does_not_clear_pending_controller_command() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        {
            let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
            participant.pending = Some(PendingSlide {
                operation_id: 777,
                target_slide: 5,
                target_click: None,
                absolute_click: false,
                sent: true,
                accepted: false,
                deadline: now + SLIDE_CONFIRM_TIMEOUT,
                error: None,
                force: true
            });
            participant.inflight = Some((777, 5));
        }
        let mut id = 6000;
        let mut next = || { id += 1; id };
        let mut stale = chairman_event(epoch, 1, 6);
        stale.goto_operation_id = 0;
        let plan = c
            .on_chairman_navigation("a", 1, &stale, now, &mut next)
            .unwrap();
        assert!(plan.commands.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.pending.is_some());
        assert!(participant.inflight.is_some());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        // Событие, наблюдённое уже после завершения GoTo Controller, является
        // самостоятельным переходом и освобождает операцию.
        let mut after_goto = chairman_event(epoch, 2, 6);
        after_goto.goto_operation_id = 777;
        let plan = c
            .on_chairman_navigation("a", 1, &after_goto, now, &mut next)
            .unwrap();
        assert_eq!(plan.commands[0].position, 6);
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.pending.is_none());
        assert!(participant.inflight.is_none());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(6));
    }

    fn restored_seed(id: &str, show_id: u64, mode: DisplayMode) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: id.into(),
            session_id: 0,
            show_id,
            slide_sync: true,
            chairman_control: false,
            raster_show: mode == DisplayMode::Raster,
            chairman_ack: false
        }
    }

    fn restored_group() -> (ShowCoordinator, Instant) {
        let mut c = ShowCoordinator::default();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Raster)
        ]);
        c.start_with_modes(
            7_400,
            file(),
            vec![
                restored_seed("a", 10, DisplayMode::Native),
                restored_seed("b", 20, DisplayMode::Raster)
            ],
            &modes
        );
        c.restore_active_state(
            ShowPosition::Indexed(3),
            Some(10),
            Some(Instant::now() - Duration::from_secs(30)),
            false
        );
        c.restore_participant("a", 10, false);
        c.restore_participant("b", 20, false);
        let now = Instant::now();
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.update_remote_capabilities("a", true, false, false, false);
        c.update_remote_capabilities("b", true, false, true, false);
        (c, now)
    }

    #[test]
    fn stage74_running_native_and_raster_are_accepted_without_open() {
        let (mut c, now) = restored_group();
        let mut next = || 9000;
        let native = c.on_status_reconciled("a", &status(10, 3, 0, 1), now, &mut next);
        assert!(native.open.is_empty());
        assert!(native.commands.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
        let raster = c.on_status_reconciled("b", &raster_status(20, 3, 0, 1), now, &mut next);
        assert!(raster.open.is_empty());
        assert!(raster.commands.is_empty());
        assert!(c.active().unwrap().participants["b"].recovery.is_none());
        assert_eq!(c.sync_summary(), Some((2, 2)));
    }

    #[test]
    fn stage74_running_runtime_with_changed_position_gets_absolute_goto() {
        let (mut c, now) = restored_group();
        let mut id = 9100;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.on_status_reconciled("a", &status(10, 2, 0, 1), now, &mut next);
        assert!(plan.open.is_empty());
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 3);
        assert_eq!(plan.commands[0].show_id, 10);
    }

    #[test]
    fn stage74_missing_runtime_allocates_new_show_id_and_opens() {
        let (mut c, now) = restored_group();
        let mut id = 9200;
        let mut next = || {
            id += 1;
            id
        };
        let mut idle = idle_without_file(10, 0, 2);
        idle.session_id = 1;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.open.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.show_id, 9201, "новый runtime получает новый идентификатор");
        assert_eq!(participant.recovery.as_ref().unwrap().phase, RecoveryPhase::WaitingMaterial);
        let requests = c.recovery_requests();
        let request = requests.iter().find(|request| request.agent_id == "a").unwrap();
        assert_eq!(request.show_id, 9201);
        assert_eq!(request.file, file());
    }

    #[test]
    fn stage74_saved_local_exit_is_not_reopened() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            7_401,
            file(),
            vec![restored_seed("a", 10, DisplayMode::Native)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        c.restore_active_state(ShowPosition::Indexed(3), Some(10), Some(Instant::now()), false);
        c.restore_participant("a", 10, true);
        c.authorize_session("a", 1);
        let now = Instant::now();
        let mut idle = idle_without_file(10, 0, 2);
        idle.session_id = 1;
        let mut next = || 9300;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.open.is_empty());
        assert!(c.recovery_requests().is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.locally_closed);
        assert!(participant.recovery.is_none());
    }

    #[test]
    fn stage74_local_exit_while_controller_absent_is_not_reopened() {
        let (mut c, now) = restored_group();
        let mut idle = status(10, 0, 0, 2);
        idle.phase = PresentationPhase::Idle;
        idle.current_slide = None;
        idle.session_id = 1;
        let mut next = || 9350;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert!(plan.open.is_empty());
        assert!(c.recovery_requests().is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert!(participant.locally_closed);
        assert!(participant.recovery.is_none());
    }

    #[test]
    fn stage74_foreign_runtime_is_conflict_without_close_or_open() {
        let (mut c, now) = restored_group();
        let mut foreign = status(30, 2, 0, 1);
        foreign.file = Some(other_file());
        let mut next = || 9400;
        let plan = c.on_status_reconciled("a", &foreign, now, &mut next);
        assert!(plan.open.is_empty());
        assert!(plan.commands.is_empty());
        assert!(plan.close.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.recovery.as_ref().unwrap().phase, RecoveryPhase::Failed);
        assert!(participant.error.is_some());
    }

    #[test]
    fn stage74_restored_retired_runtime_is_closed_after_authorization() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            7_402,
            file(),
            vec![restored_seed("a", 10, DisplayMode::Native)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        c.restore_active_state(ShowPosition::Indexed(3), Some(10), Some(Instant::now()), false);
        c.restore_participant("a", 10, false);
        c.restore_retired_show("b", 44, other_file());
        c.authorize_session("b", 5);
        let now = Instant::now();
        let mut id = 9500;
        let mut next = || {
            id += 1;
            id
        };
        let close = c.retired_close_requests(now, &mut next);
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].agent_id, "b");
        assert_eq!(close[0].show_id, 44);
        assert_eq!(close[0].position, ShowPosition::NotApplicable);
    }

    #[test]
    fn stage74_restored_timer_keeps_elapsed_across_reboot() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            7_403,
            file(),
            vec![restored_seed("a", 10, DisplayMode::Native)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        c.restore_active_state_elapsed(
            ShowPosition::Indexed(3),
            Some(10),
            Some(Instant::now()),
            Some(Duration::from_secs(90)),
            false
        );
        let elapsed = c.started_elapsed(Instant::now()).unwrap();
        assert!(elapsed >= Duration::from_secs(90));
        assert!(elapsed < Duration::from_secs(92));
    }

    #[test]
    fn stage74_restored_mode_mismatch_uses_display_transition_without_open() {
        let (mut c, now) = restored_group();
        let mut next = || 9700;
        let plan = c.on_status_reconciled("b", &status(20, 3, 0, 1), now, &mut next);
        assert!(plan.open.is_empty());
        assert!(plan.commands.is_empty());
        let participant = &c.active().unwrap().participants["b"];
        assert!(participant.display_transition.is_some());
        assert_eq!(
            participant.display_transition.as_ref().unwrap().phase,
            DisplayTransitionPhase::Preparing
        );
    }

    #[test]
    fn stage74_open_in_flight_is_not_repeated() {
        let (mut c, now) = restored_group();
        let mut preparing = status(10, 3, 0, 1);
        preparing.phase = PresentationPhase::Preparing;
        let mut next = || 9800;
        let plan = c.on_status_reconciled("a", &preparing, now, &mut next);
        assert!(plan.open.is_empty());
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(
            participant.recovery.as_ref().map(|recovery| recovery.phase),
            Some(RecoveryPhase::Opening)
        );
    }

    #[test]
    fn stage74_saved_material_change_replaces_known_retired_runtime() {
        let mut c = ShowCoordinator::default();
        c.start_with_modes(
            7_404,
            other_file(),
            vec![restored_seed("a", 30, DisplayMode::Native)],
            &BTreeMap::from([("a".to_string(), DisplayMode::Native)])
        );
        c.restore_active_state(ShowPosition::Indexed(2), Some(10), Some(Instant::now()), false);
        c.restore_participant("a", 30, false);
        c.restore_retired_show("a", 10, file());
        c.authorize_session("a", 1);
        let now = Instant::now();
        let mut next = || 9900;
        let plan = c.on_status_reconciled("a", &status(10, 1, 0, 1), now, &mut next);
        assert!(plan.open.is_empty(), "старый runtime сначала известен как retired");
        assert!(c.recovery_requests().iter().any(|request| {
            request.agent_id == "a" && request.show_id == 30 && request.file == other_file()
        }));
        let mut new_shown = status(30, 2, 0, 2);
        new_shown.file = Some(other_file());
        let plan = c.on_status_reconciled("a", &new_shown, now, &mut next);
        assert!(plan.open.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn stage74_restored_chairman_authority_is_not_restored() {
        let (c, _) = restored_group();
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert!(c.chairman_state_for_agent("a").is_none());
        assert!(c.chairman_state_for_agent("b").is_none());
    }

    #[test]
    fn stage74_restored_closing_group_sends_close_without_open() {
        let (mut c, now) = restored_group();
        c.restore_active_state(
            ShowPosition::Indexed(3),
            Some(10),
            Some(Instant::now()),
            true
        );
        let mut id = 9600;
        let mut next = || {
            id += 1;
            id
        };
        let plan = c.on_status_reconciled("a", &status(10, 3, 0, 2), now, &mut next);
        assert!(plan.open.is_empty());
        assert_eq!(plan.close.len(), 1);
        assert_eq!(plan.close[0].show_id, 10);
    }

    #[test]
    fn stage7_chair2_invalid_ack_does_not_activate_or_change_target() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        let before = c.active().unwrap().target_slide;
        c.active.as_mut().unwrap().total_slides = Some(5);
        let out_of_range = ChairmanAuthorityAck {
            state: Some(state.clone()),
            applied: true,
            slide: Some(99),
            sequence: 0,
            error: None
        };
        assert!(c.on_chairman_ack("a", 1, &out_of_range, now).is_err());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(c.active().unwrap().target_slide, before);
        let wrong_session = ChairmanAuthorityAck {
            state: Some(state),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("a", 2, &wrong_session, now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        assert_eq!(c.active().unwrap().target_slide, before);
    }

    #[test]
    fn stage7_chair2_ack_position_change_without_operator_intent_is_adopted() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        // Председатель успел перейти на слайд 4 после проверки готовности,
        // но до применения полномочий; цель оператора не менялась.
        let ack = ChairmanAuthorityAck {
            state: Some(state),
            applied: true,
            slide: Some(4),
            sequence: 0,
            error: None
        };
        let mut id = 7000;
        let mut next = || { id += 1; id };
        let (active, plan) = c
            .on_chairman_ack_reconciled("a", 1, &ack, now, &mut next)
            .unwrap();
        assert!(active);
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(4));
        assert!(plan.commands.iter().all(|command| command.agent_id == "b"));
        assert_eq!(plan.commands[0].position, 4);
    }

    #[test]
    fn stage7_chair2_operator_target_change_during_ack_reissues_authority() {
        let (mut c, now) = chairman_group();
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        force_all_ready(&mut c);
        let first = c.chairman_prepare_tick(now).unwrap().unwrap();
        let mut id = 7100;
        let mut next = || { id += 1; id };
        c.go_to(5, now, &mut next).unwrap();
        let stale = ChairmanAuthorityAck {
            state: Some(first.clone()),
            applied: true,
            slide: Some(1),
            sequence: 0,
            error: None
        };
        assert!(!c.on_chairman_ack("a", 1, &stale, now).unwrap());
        assert_eq!(c.control_source(), ControlSource::Operator);
        force_all_ready(&mut c);
        let retry = now + CHAIRMAN_RETRY_DELAY + Duration::from_millis(1);
        let second = c.chairman_prepare_tick(retry).unwrap().unwrap();
        assert!(second.authority_epoch > first.authority_epoch);
        let ack = ChairmanAuthorityAck {
            state: Some(second),
            applied: true,
            slide: Some(5),
            sequence: 0,
            error: None
        };
        assert!(c.on_chairman_ack("a", 1, &ack, retry).unwrap());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(5));
    }

    #[test]
    fn stage7_chair2_navigation_updates_group_without_reverse_goto() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4000;
        let mut next = || { id += 1; id };
        let plan = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 1, 3), now, &mut next)
            .unwrap();
        assert!(plan.commands.iter().all(|command| command.agent_id == "b"),
            "председатель не получает обратный GoTo");
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, 3);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert_eq!(c.sync_summary(), Some((1, 2)));
        let mut confirmed = status(10, 3, 0, 2);
        confirmed.session_id = 1;
        let repeat = c.on_status("a", &confirmed, now);
        assert!(repeat.commands.is_empty(), "подтверждение статуса не создаёт команду");
        assert!(c.chairman_state_for_agent("a").is_some());
    }

    #[test]
    fn stage674_partial_animation_capability_does_not_block_native_steps() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        c.update_slide_animation_capability("a", true);
        c.on_status("a", &status_click(10, 1, 0, 2, 0, 1), now);
        c.on_status("b", &status_click(20, 1, 0, 2, 0, 1), now);
        let mut id = 4500;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert!(plan
            .commands
            .iter()
            .all(|command| command.agent_id == "a" && command.click_index == Some(1)));
        assert!(plan
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("b")));
    }

    #[test]
    fn stage674_default_native_and_explicit_raster_persist_between_presentations() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10), seed("b", 20)]);
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Native
        );
        assert_eq!(
            c.active().unwrap().participants["b"].display_mode,
            DisplayMode::Native,
            "новые участники по умолчанию Native"
        );
        c.set_next_display_mode("b", DisplayMode::Raster);
        let seeds = vec![seed("a", 30), seed("b", 40)];
        let modes = BTreeMap::from([("b".to_string(), DisplayMode::Raster)]);
        c.start_with_modes(2, other_file(), seeds, &modes);
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Native
        );
        assert_eq!(
            c.active().unwrap().participants["b"].display_mode,
            DisplayMode::Raster,
            "явный выбор оператора сохраняется для следующей презентации"
        );
        let mut failed = status(30, 1, 0, 1);
        failed.phase = PresentationPhase::Failed;
        failed.error = Some("PowerPoint не запустился".into());
        c.on_status("a", &failed, std::time::Instant::now());
        assert_eq!(
            c.active().unwrap().participants["a"].display_mode,
            DisplayMode::Native,
            "ошибка Native не переключает режим автоматически"
        );
    }

    #[test]
    fn stage674_restored_animation_waits_for_explicit_operator_step() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_slide_animation_capability("a", true);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        c.restore_active_state_elapsed_click(
            ShowPosition::Indexed(2),
            Some(10),
            None,
            None,
            false,
            Some(2),
            Some(3)
        );
        assert_eq!(c.active().unwrap().target_click, None);
        assert_eq!(c.active().unwrap().restore_click, Some(2));
        let mut id = 4400;
        let mut next = || { id += 1; id };
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(2));
        assert_eq!(c.active().unwrap().restore_click, None);
        assert!(plan.commands.iter().all(|command| command.click_index == Some(2)));
        assert!(plan
            .notice
            .as_deref()
            .is_some_and(|notice| notice.contains("Восстановлен сохранённый шаг")));
        let plan = c.next(now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(3));
        assert!(plan.commands.iter().all(|command| command.click_index == Some(3)));
    }

    #[test]
    fn stage674_chairman_click_updates_native_steps_and_raster_slide_only() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Native),
            ("c".to_string(), DisplayMode::Raster),
        ]);
        c.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), chairman_seed("b", 20), seed("c", 30)],
            &modes
        );
        c.update_slide_animation_capability("a", true);
        c.update_slide_animation_capability("b", true);
        for id in ["a", "b", "c"] {
            c.authorize_session(id, 1);
        }
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        c.on_status("b", &status_click(20, 1, 0, 3, 0, 1), now);
        c.on_status("c", &raster_status(30, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        assert!(
            c.request_display_mode("a", DisplayMode::Raster, now).is_err(),
            "действующего председателя нельзя переключить в Raster"
        );
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4200;
        let mut next = || { id += 1; id };

        let mut click = chairman_event(epoch, 1, 1);
        click.click_index = Some(1);
        click.click_count = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &click, now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_click, Some(1));
        assert_eq!(
            plan.commands.len(),
            1,
            "Raster не получает шаг анимации: {:?}",
            plan.commands
        );
        assert_eq!(plan.commands[0].agent_id, "b");
        assert_eq!(plan.commands[0].click_index, Some(1));
        assert!(!plan.commands.iter().any(|command| command.agent_id == "a"));

        let mut hyperlink = chairman_event(epoch, 2, 2);
        hyperlink.click_index = Some(0);
        hyperlink.click_count = Some(3);
        let plan = c.on_chairman_navigation("a", 1, &hyperlink, now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        assert_eq!(c.active().unwrap().target_click, Some(0));
        let b = plan
            .commands
            .iter()
            .find(|command| command.agent_id == "b")
            .expect("Native получает шаг");
        assert_eq!(b.click_index, Some(0));
        let c_command = plan
            .commands
            .iter()
            .find(|command| command.agent_id == "c")
            .expect("Raster получает новый слайд");
        assert_eq!(c_command.position, ShowPosition::Indexed(2));
        assert_eq!(c_command.click_index, None);
    }

    #[test]
    fn reconnect_mixed_native_raster_old_uses_individual_capabilities() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_modes(
            1,
            file(),
            vec![seed("native", 10), seed("raster", 20), seed("old", 30)],
            &BTreeMap::from([("raster".to_string(), DisplayMode::Raster)])
        );
        c.update_slide_animation_capability("native", true);
        c.update_absolute_click_capability("native", true);
        for (id, show) in [("native", 10), ("raster", 20), ("old", 30)] {
            c.on_status(id, &status_click(show, 12, 0, 3, 0, 1), now);
            c.on_offline(id, 1);
            c.authorize_session(id, 2);
        }
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        let mut next = || 777;
        let mut native = status_click(10, 12, 0, 3, 0, 2);
        native.session_id = 2;
        let plan = c.on_status_reconciled("native", &native, now, &mut next);
        assert_eq!(plan.commands[0].click_index, Some(3));
        assert!(plan.commands[0].absolute_click);
        let mut raster = raster_status(20, 12, 0, 2);
        raster.session_id = 2;
        let plan = c.on_status_reconciled("raster", &raster, now, &mut next);
        assert_eq!(plan.commands[0].click_index, None);
        assert!(!plan.commands[0].absolute_click);
        let mut old = status_click(30, 12, 0, 3, 0, 2);
        old.session_id = 2;
        let plan = c.on_status_reconciled("old", &old, now, &mut next);
        assert_eq!(plan.commands[0].click_index, None);
        assert!(!plan.commands[0].absolute_click);
    }

    #[test]
    fn reconnect_matrix_24_native_only_corrects_needed_and_repeats_safely() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let seeds: Vec<ParticipantSeed> = (0..24)
            .map(|index| seed(&format!("agent-{index}"), 10 + index as u64))
            .collect();
        c.start(1, file(), seeds);
        for index in 0..24usize {
            let id = format!("agent-{index}");
            c.update_slide_animation_capability(&id, true);
            c.update_absolute_click_capability(&id, true);
            c.on_status(&id, &status_click(10 + index as u64, 12, 0, 3, 0, 1), now);
        }
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        let mut operation = 1000u64;
        let mut next = || { operation += 1; operation };
        let mut commands = Vec::new();
        for index in 0..24usize {
            let id = format!("agent-{index}");
            c.on_offline(&id, 1);
            c.authorize_session(&id, 2);
            let mut observed = status_click(10 + index as u64, 12, 0, 3, 0, 2);
            observed.session_id = 2;
            let plan = c.on_status_reconciled(&id, &observed, now, &mut next);
            assert!(plan.open.is_empty(), "reconnect не переоткрывает исправный показ");
            assert_eq!(plan.commands.len(), 1, "{id}");
            assert_eq!(plan.commands[0].position, ShowPosition::Indexed(15));
            assert_eq!(plan.commands[0].click_index, Some(3));
            assert!(plan.commands[0].absolute_click);
            commands.push((id, plan.commands[0].operation_id));
        }
        for (id, operation) in commands {
            let mut confirmed = status_click(10 + id[6..].parse::<u64>().unwrap(), 15, 3, 3, operation, 3);
            confirmed.session_id = 2;
            let plan = c.on_status_reconciled(&id, &confirmed, now, &mut next);
            assert!(plan.commands.is_empty());
            assert!(c.active().unwrap().participants[&id].recovery.is_none());
        }
        // Повторный короткий обрыв не повторяет уже достигнутую цель.
        c.on_offline("agent-0", 2);
        c.authorize_session("agent-0", 3);
        let mut observed = status_click(10, 15, 3, 3, 0, 4);
        observed.session_id = 3;
        let plan = c.on_status_reconciled("agent-0", &observed, now, &mut next);
        assert!(plan.commands.is_empty(), "повторный reconnect без изменений");
    }

    #[test]
    fn reconnect_corrects_slide_and_step_with_absolute_command_without_reopen() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_slide_animation_capability("a", true);
        c.update_absolute_click_capability("a", true);
        c.on_status("a", &status_click(10, 12, 0, 3, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        c.active.as_mut().unwrap().target_click = Some(3);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut next = || 500;
        let mut observed = status_click(10, 12, 0, 3, 0, 2);
        observed.session_id = 2;
        let plan = c.on_status_reconciled("a", &observed, now, &mut next);
        assert!(plan.open.is_empty(), "исправную презентацию не переоткрываем");
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(15));
        assert_eq!(plan.commands[0].click_index, Some(3));
        assert!(plan.commands[0].absolute_click, "reconnect использует абсолютный шаг");
        let operation = plan.commands[0].operation_id;
        let mut confirmed_status = status_click(10, 15, 3, 3, operation, 3);
        confirmed_status.session_id = 2;
        let confirmed = c.on_status_reconciled("a", &confirmed_status, now, &mut next);
        assert!(confirmed.commands.is_empty());
        assert!(c.active().unwrap().participants["a"].recovery.is_none());
    }

    #[test]
    fn reconnect_same_position_and_old_agent_produce_no_extra_step_command() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status_click(10, 15, 2, 3, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        c.active.as_mut().unwrap().target_click = Some(2);
        c.active.as_mut().unwrap().target_click_count = Some(3);
        c.on_offline("a", 1);
        c.authorize_session("a", 2);
        let mut next = || 501;
        let mut observed = status_click(10, 15, 2, 3, 0, 2);
        observed.session_id = 2;
        let plan = c.on_status_reconciled("a", &observed, now, &mut next);
        assert!(plan.commands.is_empty(), "совпадение не требует команды");
        assert!(c.active().unwrap().participants["a"].recovery.is_none());

        // Старый Agent без шагов: сравнение только по слайду.
        let mut old = ShowCoordinator::default();
        old.start(1, file(), vec![seed("old", 10)]);
        old.on_status("old", &status_click(10, 15, 2, 3, 0, 1), now);
        old.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(15);
        old.active.as_mut().unwrap().target_click = Some(2);
        old.active.as_mut().unwrap().target_click_count = Some(3);
        old.on_offline("old", 1);
        old.authorize_session("old", 2);
        let mut next = || 502;
        let mut observed = status_click(10, 15, 0, 3, 0, 2);
        observed.session_id = 2;
        let plan = old.on_status_reconciled("old", &observed, now, &mut next);
        assert!(plan.commands.is_empty(), "старый Agent сравнивается только по слайду");
    }

    #[test]
    fn stage674_restore_8_8_applies_saved_click_without_full_slide_reset() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10)]);
        c.update_slide_animation_capability("a", true);
        c.on_status("a", &status_click(10, 2, 1, 3, 0, 1), now);
        c.restore_active_state_elapsed_click(
            ShowPosition::Indexed(2),
            Some(10),
            None,
            None,
            false,
            Some(2),
            Some(3)
        );
        let mut id = 4600;
        let mut next = || { id += 1; id };
        let plan = c.restore_agent_at("a", now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(2));
        assert_eq!(
            plan.commands[0].click_index,
            Some(2),
            "Restore применяет шаг без сброса слайда в начало"
        );
        assert_eq!(c.active().unwrap().target_click, Some(2));
        assert_eq!(c.active().unwrap().restore_click, None);
    }

    #[test]
    fn stage674_chairman_media_targets_selected_shape_without_loop() {
        use crate::fleet::protocol::{ChairmanMediaCommand, MediaControl};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            1,
            file(),
            vec![chairman_seed("a", 10), chairman_seed("b", 20)]
        );
        c.update_embedded_media_capability("a", true);
        c.update_embedded_media_capability("b", true);
        for id in ["a", "b"] {
            c.authorize_session(id, 1);
        }
        c.on_status(
            "a",
            &status_with_media(10, 1, vec![media_obj(5, true), media_obj(6, false)], 1),
            now
        );
        c.on_status(
            "b",
            &status_with_media(20, 1, vec![media_obj(5, true), media_obj(6, false)], 1),
            now
        );
        complete_assignment(&mut c, "a", now).unwrap();
        let quiet = c.on_status(
            "a",
            &status_with_media(10, 1, vec![media_obj(5, true), media_obj(6, false)], 2),
            now
        );
        assert!(
            quiet.media.is_empty(),
            "изменение Player.State не создаёт групповое медианамерение"
        );
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4300;
        let mut next = || { id += 1; id };
        assert!(
            c.media_control(1, 5, MediaControl::Play, &mut next).is_err(),
            "оператор не конкурирует с председателем"
        );
        let command = ChairmanMediaCommand {
            show_id: 10,
            presentation_sha256: file().sha256,
            slide: 1,
            shape_id: 6,
            authority_epoch: epoch,
            sequence: 1,
            control: MediaControl::Restart
        };
        let plan = c
            .on_chairman_media_command("a", 1, &command, &mut next)
            .unwrap();
        assert_eq!(plan.media.len(), 2, "явная команда идёт и председателю, и Native-участнику");
        assert!(plan.media.iter().any(|command| command.agent_id == "a"));
        assert!(plan.media.iter().any(|command| command.agent_id == "b"));
        assert!(plan.media.iter().all(|command| command.shape_id == 6));
        assert!(plan
            .media
            .iter()
            .all(|command| command.control == MediaControl::Restart));
        assert_ne!(
            plan.media[0].operation_id,
            plan.media[1].operation_id,
            "каждое устройство получает отдельную операцию"
        );
        let repeat = c
            .on_chairman_media_command("a", 1, &command, &mut next)
            .unwrap();
        assert!(repeat.media.is_empty(), "повторная sequence не выполняется");
        let mut wrong_shape = command.clone();
        wrong_shape.sequence = 2;
        wrong_shape.shape_id = 99;
        assert!(c
            .on_chairman_media_command("a", 1, &wrong_shape, &mut next)
            .is_err());
        let mut wrong_slide = command.clone();
        wrong_slide.sequence = 2;
        wrong_slide.slide = 2;
        assert!(c
            .on_chairman_media_command("a", 1, &wrong_slide, &mut next)
            .is_err());
        let mut wrong_sha = command.clone();
        wrong_sha.sequence = 2;
        wrong_sha.presentation_sha256 = "b".repeat(64);
        assert!(c
            .on_chairman_media_command("a", 1, &wrong_sha, &mut next)
            .is_err());
        c.capture_control().unwrap();
        let mut after_revoke = command.clone();
        after_revoke.sequence = 3;
        assert!(c
            .on_chairman_media_command("a", 1, &after_revoke, &mut next)
            .is_err());
    }

    #[test]
    fn stage674_chairman_media_executes_on_single_native_and_skips_raster() {
        use crate::fleet::protocol::{ChairmanMediaCommand, MediaControl};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("c".to_string(), DisplayMode::Raster),
        ]);
        c.start_with_modes(
            1,
            file(),
            vec![chairman_seed("a", 10), seed("c", 30)],
            &modes
        );
        c.update_embedded_media_capability("a", true);
        for id in ["a", "c"] {
            c.authorize_session(id, 1);
        }
        c.on_status(
            "a",
            &status_with_media(10, 1, vec![media_obj(5, true)], 1),
            now
        );
        c.on_status("c", &raster_status(30, 1, 0, 1), now);
        complete_assignment(&mut c, "a", now).unwrap();
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4320;
        let mut next = || { id += 1; id };
        let command = ChairmanMediaCommand {
            show_id: 10,
            presentation_sha256: file().sha256,
            slide: 1,
            shape_id: 5,
            authority_epoch: epoch,
            sequence: 1,
            control: MediaControl::Play
        };
        let plan = c
            .on_chairman_media_command("a", 1, &command, &mut next)
            .unwrap();
        assert_eq!(plan.media.len(), 1, "Raster не получает MediaControl");
        assert_eq!(plan.media[0].agent_id, "a");
        assert_eq!(plan.media[0].control, MediaControl::Play);
    }

    #[test]
    fn stage7_chair2_ordinary_agent_and_stale_epoch_do_not_change_target() {
        let (mut c, now) = chairman_group();
        let mut id = 4100;
        let mut next = || { id += 1; id };
        complete_assignment(&mut c, "a", now).unwrap();
        let mut old_epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let before = c.active().unwrap().target_slide;
        assert!(c
            .on_chairman_navigation("b", 1, &chairman_event(old_epoch, 1, 5), now, &mut next)
            .is_err());
        let mut wrong_sha = chairman_event(old_epoch, 1, 5);
        wrong_sha.presentation_sha256 = "b".repeat(64);
        assert!(c
            .on_chairman_navigation("a", 1, &wrong_sha, now, &mut next)
            .is_err());
        let mut wrong_show = chairman_event(old_epoch, 1, 5);
        wrong_show.show_id = 99;
        assert!(c
            .on_chairman_navigation("a", 1, &wrong_show, now, &mut next)
            .is_err());
        assert_eq!(c.active().unwrap().target_slide, before);
        c.capture_control().unwrap();
        old_epoch = 1;
        assert!(c
            .on_chairman_navigation("a", 1, &chairman_event(old_epoch, 2, 6), now, &mut next)
            .is_err());
        assert_eq!(c.active().unwrap().target_slide, before, "старый epoch игнорируется");
        assert_eq!(c.control_source(), ControlSource::Operator);
    }

    #[test]
    fn stage7_chair2_capture_restores_operator_navigation_and_epoch_is_monotonic() {
        let (mut c, now) = chairman_group();
        let mut id = 4200;
        let mut next = || { id += 1; id };
        let first_epoch = complete_assignment(&mut c, "a", now).unwrap();
        assert!(c.next(now, &mut next).is_err());
        assert!(c.prev(now, &mut next).is_err());
        assert!(c.go_to(2, now, &mut next).is_err());
        assert!(c.synchronize(now, &mut next).is_ok(), "ручная синхронизация разрешена");
        c.capture_control().unwrap();
        let before = c.active().unwrap().target_slide;
        c.go_to(2, now, &mut next).unwrap();
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
        force_all_ready(&mut c);
        let second_epoch = complete_assignment(&mut c, "a", now).unwrap();
        assert!(second_epoch > first_epoch, "отзыв и назначение увеличивают поколение");
        assert!(c
            .on_chairman_navigation("a", 1, &chairman_event(first_epoch, 3, 7), now, &mut next)
            .is_err());
        assert_ne!(c.active().unwrap().target_slide, ShowPosition::Indexed(7));
        assert_eq!(before, ShowPosition::Indexed(1));
    }

    #[test]
    fn stage7_chair2_revokes_on_offline_error_local_exit_material_and_close() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        c.on_offline("a", 1);
        assert_eq!(c.control_source(), ControlSource::Operator);
        c.authorize_session("a", 2);
        c.on_status("a", &status(10, 1, 0, 2), now);
        assert_eq!(c.control_source(), ControlSource::Operator, "reconnect не возвращает власть");

        let (mut error, now) = chairman_group();
        complete_assignment(&mut error, "a", now).unwrap();
        let mut failed = status(10, 1, 0, 2);
        failed.error = Some("Native runtime error".into());
        error.on_status("a", &failed, now);
        assert_eq!(error.control_source(), ControlSource::Operator);
        assert!(error.chairman_appointment().is_none());

        let (mut local, now) = chairman_group();
        complete_assignment(&mut local, "a", now).unwrap();
        local.on_status("a", &idle_without_file(10, 0, 2), now);
        local.validate_chairman();
        assert_eq!(local.control_source(), ControlSource::Operator);

        let (mut material, _) = chairman_group();
        complete_assignment(&mut material, "a", now).unwrap();
        material.start(2, other_file(), vec![chairman_seed("a", 30)]);
        assert_eq!(material.control_source(), ControlSource::Operator);

        let (mut closed, _) = chairman_group();
        complete_assignment(&mut closed, "a", now).unwrap();
        closed.close_active();
        assert_eq!(closed.control_source(), ControlSource::Operator);
    }

    #[test]
    fn stage7_chair2_arbitrary_slide_jump_and_fast_changes_use_latest_target() {
        let (mut c, now) = chairman_group();
        complete_assignment(&mut c, "a", now).unwrap();
        let epoch = c.chairman_state_for_agent("a").unwrap().authority_epoch;
        let mut id = 4300;
        let mut next = || { id += 1; id };
        let first = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 1, 10), now, &mut next)
            .unwrap();
        assert!(first.commands.iter().all(|command| command.agent_id == "b"));
        assert_eq!(first.commands[0].position, 10);
        let back = c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 2, 3), now, &mut next)
            .unwrap();
        assert!(back.commands.iter().all(|command| command.agent_id == "b"));
        assert_eq!(back.commands[0].position, 3);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert!(c
            .on_chairman_navigation("a", 1, &chairman_event(epoch, 2, 10), now, &mut next)
            .is_ok_and(|plan| plan.commands.is_empty()), "устаревшая последовательность не применяется");
    }

    #[test]
    fn stage7_img5_sync_requires_actual_material_and_show_identity() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start_with_mode(1, file(), vec![seed("a", 10)], DisplayMode::Native);
        c.on_status("a", &status(10, 2, 0, 1), now);
        let mut id = 3100;
        let mut next = || { id += 1; id };
        c.go_to(2, now, &mut next).unwrap();
        assert_eq!(c.sync_summary(), Some((1, 1)));
        c.active.as_mut().unwrap().participants.get_mut("a").unwrap().actual_material = Some(other_file());
        assert_eq!(
            c.active().unwrap().participants["a"].state_in_group(c.active().unwrap()),
            SlideSyncState::OutOfSync
        );
        c.active.as_mut().unwrap().participants.get_mut("a").unwrap().actual_show_id = Some(99);
        assert_eq!(
            c.active().unwrap().participants["a"].state_in_group(c.active().unwrap()),
            SlideSyncState::OutOfSync
        );
    }

    #[test]
    fn stage88_01_no_active_show_does_not_start_event() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let mut id = 8000;
        let mut next = || { id += 1; id };
        assert!(c.restore_all(now, &mut next).is_err());
        assert!(c.restore_agent_at("a", now, &mut next).is_err());
        assert!(c.active.is_none());
        assert!(c.restore_operations.is_empty());
    }

    #[test]
    fn stage88_02_healthy_show_is_not_reopened_or_navigated() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, pdf_file(), vec![seed("a", 10)]);
        c.on_status("a", &pdf_status(10, 1, 0, 1, 1), now);
        let mut id = 8010;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        assert!(plan.open.is_empty());
        assert!(plan.close.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].show_id, 10);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
    }

    #[test]
    fn stage88_03_lagging_agent_gets_absolute_goto_without_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(3);
        let mut id = 8020;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(3));
        assert!(plan.open.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].show_id, 10);
    }

    #[test]
    fn stage88_04_wrong_material_uses_existing_recovery_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        {
            let participant = c.active.as_mut().unwrap().participants.get_mut("a").unwrap();
            participant.phase = PresentationPhase::Shown;
            participant.actual_show_id = Some(10);
            participant.actual_material = Some(other_file());
            participant.actual_display_mode = Some(DisplayMode::Native);
            participant.current_position = position(1);
        }
        let mut id = 8030;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "чужой материал не получает GoTo");
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].file, file());
        assert_eq!(requests[0].show_id, 10);
    }

    #[test]
    fn stage88_05_missing_runtime_is_opened_once_at_current_target() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        assert!(c.active().unwrap().participants["a"].locally_closed);
        let mut id = 8040;
        let mut next = || { id += 1; id };
        let plan = c.restore_agent_at("a", now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        assert_eq!(c.recovery_requests().len(), 1);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::InProgress);
    }

    #[test]
    fn stage88_06_offline_agent_is_unavailable_without_queued_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_offline("a", 1);
        let mut id = 8050;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        assert!(c.recovery_requests().is_empty());
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Unavailable);
    }

    #[test]
    fn stage88_07_partial_group_success_does_not_hide_offline_agent() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_offline("b", 1);
        let mut id = 8060;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "здоровый Native не получает лишний GoTo");
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::Unavailable);
    }

    #[test]
    fn stage88_08_individual_restore_does_not_touch_other_participant() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        let mut id = 8070;
        let mut next = || { id += 1; id };
        let plan = c.restore_agent_at("b", now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "здоровый b не перенавигается");
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
        assert!(c.restore_result("a").is_none());
    }

    #[test]
    fn stage88_09_replaced_independent_local_material_is_not_a_target() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, file(), vec![seed("a", 10), local_seed(30)]);
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.local_replaced();
        let mut id = 8080;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.local_target.is_none());
        assert!(plan.close.is_empty());
        assert!(c.restore_result(LOCAL_TARGET).is_none());
        assert!(
            plan.commands.is_empty(),
            "здоровый Native не получает лишний GoTo"
        );
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
    }

    #[test]
    fn stage88_10_excluded_agent_never_receives_restore_open() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.start(2, file(), vec![seed("a", 30)]);
        c.on_status("a", &status(30, 1, 0, 1), now);
        let mut id = 8090;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.iter().all(|command| command.agent_id != "b"));
        assert!(plan.open.iter().all(|command| command.agent_id != "b"));
        assert!(c.recovery_requests().iter().all(|command| command.agent_id != "b"));
        assert!(c.restore_result("b").is_none());
    }

    #[test]
    fn stage88_11_repeated_click_does_not_create_competing_operation() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8100;
        let mut next = || { id += 1; id };
        let first = c.restore_all(now, &mut next).unwrap();
        let operation = first.commands[0].operation_id;
        let second = c.restore_all(now + Duration::from_millis(10), &mut next).unwrap();
        assert!(second.commands.is_empty());
        assert!(second.open.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].pending.as_ref().unwrap().operation_id, operation);
    }

    #[test]
    fn stage88_12_material_change_invalidates_restore_operation() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 8110;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        c.start(2, other_file(), vec![seed("a", 30)]);
        assert!(c.restore_result("a").is_none());
        assert!(c.recovery_requests().is_empty());
        c.on_status("a", &status(10, 1, 0, 2), now);
        assert!(c.active().unwrap().participants["a"].pending.is_none());
    }

    #[test]
    fn stage88_13_close_during_restore_cancels_operation_without_reopen() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        let mut id = 8120;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        c.close_active();
        assert!(c.restore_result("a").is_none());
        assert!(c.restore_all(now, &mut next).is_err());
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn stage88_14_stale_response_does_not_complete_new_target_generation() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8130;
        let mut next = || { id += 1; id };
        let first = c.restore_all(now, &mut next).unwrap();
        let stale_operation = first.commands[0].operation_id;
        let latest = c.go_to(3, now, &mut next).unwrap();
        let latest_operation = latest.commands[0].operation_id;
        c.on_status("a", &status(10, 1, stale_operation, 2), now);
        c.restore_tick(now);
        let participant = &c.active().unwrap().participants["a"];
        assert_eq!(participant.pending.as_ref().unwrap().operation_id, latest_operation);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::InProgress);
        c.on_status("a", &status(10, 3, latest_operation, 3), now);
        c.restore_tick(now);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Restored);
    }

    #[test]
    fn stage88_15_unconfirmed_old_runtime_release_blocks_new_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &raster_status(10, 1, 0, 1), now);
        let mut id = 8140;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        let close = c.begin_transition_close("a", now, &mut next).unwrap().unwrap();
        assert_eq!(close.position, ShowPosition::NotApplicable);
        assert!(c.begin_transition_open("a", now, &mut next).unwrap().is_none());
        c.restore_tick(now + RESTORE_CONFIRM_TIMEOUT);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Unconfirmed);
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn stage88_16_native_and_raster_keep_assigned_modes() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([("a".into(), DisplayMode::Native), ("b".into(), DisplayMode::Raster)]);
        c.start_with_modes(1, file(), vec![seed("a", 10), seed("b", 20)], &modes);
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        let mut id = 8150;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "исправные показы не перенавигаются");
        assert!(plan.open.is_empty());
        assert_eq!(c.active().unwrap().participants["a"].display_mode, DisplayMode::Native);
        assert_eq!(c.active().unwrap().participants["b"].display_mode, DisplayMode::Raster);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn stage88_17_healthy_video_has_no_restart_seek_or_time_sync() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let video = FileMeta { sha256: "v".repeat(64), size: 9, name: "clip.mp4".into() };
        c.start(1, video.clone(), vec![local_seed(30)]);
        {
            let local = c.active.as_mut().unwrap().participants.get_mut(LOCAL_TARGET).unwrap();
            local.phase = PresentationPhase::Shown;
            local.actual_show_id = Some(30);
            local.actual_material = Some(video);
            local.actual_display_mode = Some(DisplayMode::Native);
            local.current_position = Some(ShowPosition::NotApplicable);
            local.focus = PresentationFocus::Confirmed;
            local.video.status = Some(crate::fleet::protocol::VideoStatus {
                generation: 30,
                material_sha256: "v".repeat(64),
                state: crate::fleet::protocol::VideoPhase::Ready,
                duration: Some(10.0),
                position: Some(0.0),
                muted_desired: false,
                muted_confirmed: Some(false),
                mute_error: None,
                playback_error: None
            });
        }
        let mut id = 8160;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.commands.is_empty());
        assert!(plan.open.is_empty());
        assert!(plan.local_target.is_none());
        assert_eq!(c.active().unwrap().participants[LOCAL_TARGET].show_id, 30);
        assert_eq!(c.restore_result(LOCAL_TARGET).unwrap().outcome, RestoreOutcome::AlreadyHealthy);
    }

    #[test]
    fn stage88_video_local_restore_prepares_ready_without_start() {
        use crate::fleet::protocol::{VideoPhase, VideoStatus};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let video = FileMeta {
            sha256: "v".repeat(64),
            size: 9,
            name: "clip.mp4".into()
        };
        c.start(1, video.clone(), vec![local_seed(30)]);
        {
            let local = c.active.as_mut().unwrap().participants.get_mut(LOCAL_TARGET).unwrap();
            local.phase = PresentationPhase::Idle;
            local.actual_show_id = None;
            local.actual_material = None;
        }
        let mut id = 8170;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.open.is_empty(), "локальный Open выполняет UI Controller");
        assert_eq!(c.restore_result(LOCAL_TARGET).unwrap().outcome, RestoreOutcome::InProgress);
        {
            let local = c.active.as_mut().unwrap().participants.get_mut(LOCAL_TARGET).unwrap();
            local.phase = PresentationPhase::Shown;
            local.actual_show_id = Some(30);
            local.actual_material = Some(video);
            local.video.status = Some(VideoStatus {
                generation: 30,
                material_sha256: "v".repeat(64),
                state: VideoPhase::Ready,
                duration: Some(10.0),
                position: Some(0.0),
                muted_desired: false,
                muted_confirmed: Some(false),
                mute_error: None,
                playback_error: None
            });
        }
        c.restore_tick(now);
        let result = c.restore_result(LOCAL_TARGET).unwrap();
        assert_eq!(result.outcome, RestoreOutcome::Restored);
        assert!(result.detail.contains("ожидает запуска"));
    }

    #[test]
    fn stage88_18_windows_focus_denial_is_not_reported_as_success() {
        let mut c = coordinator(false);
        let now = Instant::now();
        let mut initial = status(10, 1, 0, 1);
        initial.focus = PresentationFocus::Unconfirmed;
        initial.error = Some("Показ виден, но клавиатурный фокус не подтверждён".into());
        c.on_status("a", &initial, now);
        let mut id = 8170;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        let operation = plan.commands[0].operation_id;
        let mut response = status(10, 1, operation, 2);
        response.focus = PresentationFocus::Unconfirmed;
        c.on_status("a", &response, now);
        c.restore_tick(now);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Unconfirmed);
        assert_ne!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Restored);
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn stage88_runtime_lost_during_navigation_escalates_to_existing_recovery() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8180;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        c.on_status("a", &idle_without_file(10, 0, 2), now);
        c.restore_tick(now);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::InProgress);
        assert_eq!(c.recovery_requests().len(), 1);
    }

    #[test]
    fn stage751_two_offline_agents_get_latest_target_after_reconnect() {
        let mut c = coordinator(true);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &status(20, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.on_offline("b", 1);
        let mut id = 8200;
        let mut next = || { id += 1; id };
        let plan = c.go_to(5, now, &mut next).unwrap();
        assert!(plan.commands.is_empty(), "offline Agent не получает накопленный GoTo");
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(5));

        c.authorize_session("a", 2);
        c.authorize_session("b", 2);
        let mut a = status(10, 1, 0, 2);
        a.session_id = 2;
        let plan = c.on_status_reconciled("a", &a, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(5));
        assert!(plan.open.is_empty());
        let mut b = status(20, 1, 0, 2);
        b.session_id = 2;
        let plan = c.on_status_reconciled("b", &b, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(5));
        assert!(plan.open.is_empty());
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn stage751_mixed_native_raster_group_restores_modes_after_reconnect() {
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Raster)
        ]);
        c.start_with_modes(1, file(), vec![seed("a", 10), seed("b", 20)], &modes);
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        c.on_offline("a", 1);
        c.on_offline("b", 1);
        let mut id = 8210;
        let mut next = || { id += 1; id };
        c.go_to(4, now, &mut next).unwrap();
        c.authorize_session("a", 2);
        c.authorize_session("b", 2);

        let mut native = status(10, 1, 0, 2);
        native.session_id = 2;
        let plan = c.on_status_reconciled("a", &native, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(4));
        assert!(plan.open.is_empty());
        let mut raster = raster_status(20, 1, 0, 2);
        raster.session_id = 2;
        let plan = c.on_status_reconciled("b", &raster, now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(4));
        assert!(plan.open.is_empty());
        let active = c.active().unwrap();
        assert_eq!(active.participants["a"].display_mode, DisplayMode::Native);
        assert_eq!(active.participants["b"].display_mode, DisplayMode::Raster);
        assert_eq!(active.participants["a"].actual_display_mode, Some(DisplayMode::Native));
        assert_eq!(active.participants["b"].actual_display_mode, Some(DisplayMode::Raster));
        assert!(c.recovery_requests().is_empty());
    }

    #[test]
    fn stage751_manual_restore_and_auto_recovery_share_one_open() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8230;
        let mut next = || { id += 1; id };
        c.restore_all(now, &mut next).unwrap();
        c.on_offline("a", 1);
        c.authorize_session("a", 2);

        let mut initial = idle_without_file(0, 0, 1);
        initial.session_id = 2;
        let plan = c.on_status_reconciled("a", &initial, now, &mut next);
        assert!(plan.open.is_empty());
        let requests = c.recovery_requests();
        assert_eq!(requests.len(), 1, "автоматическое восстановление не дублирует Open");
        let open = c.recover_open(&requests[0], now, &mut next);
        assert_eq!(open.open.len(), 1);
        c.restore_tick(now);
        assert_eq!(
            c.recovery_requests().len(),
            0,
            "ручная операция не создаёт второй Open после отправки recovery Open"
        );
        assert_eq!(
            c.restore_result("a").map(|result| result.outcome),
            Some(RestoreOutcome::InProgress)
        );
    }

    #[test]
    fn stage751_offline_during_restore_is_reported_without_open_or_second_operation() {
        let mut c = coordinator(false);
        let now = Instant::now();
        c.on_status("a", &status(10, 1, 0, 1), now);
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(2);
        let mut id = 8220;
        let mut next = || { id += 1; id };
        let first = c.restore_all(now, &mut next).unwrap();
        assert_eq!(first.commands.len(), 1);
        let operation = first.commands[0].operation_id;
        c.on_offline("a", 1);
        c.restore_tick(now);
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::Unavailable);
        assert!(c.recovery_requests().is_empty(), "offline restore не ставит Open в очередь");

        c.authorize_session("a", 2);
        let mut shown = status(10, 1, operation, 2);
        shown.session_id = 2;
        let plan = c.on_status_reconciled("a", &shown, now, &mut next);
        assert!(plan.open.is_empty());
        let retry = c.restore_all(now, &mut next).unwrap();
        assert_eq!(retry.open.len(), 0, "ручной повтор не дублирует Open");
        assert_eq!(c.recovery_requests().len(), 0);
        let pending = c.active().unwrap().participants["a"].pending.as_ref().unwrap();
        assert_ne!(pending.operation_id, operation, "повтор создаёт новую операцию только для навигации");
    }

    fn video_file() -> FileMeta {
        FileMeta { sha256: "e".repeat(64), size: 1024, name: "clip.mp4".into() }
    }

    fn video_status(show_id: u64, state: crate::fleet::protocol::VideoPhase, seq: u64) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show_id;
        status.phase = PresentationPhase::Shown;
        status.file = Some(video_file());
        status.state_seq = seq;
        status.video = Some(crate::fleet::protocol::VideoStatus {
            generation: 1,
            material_sha256: video_file().sha256,
            state,
            duration: Some(10.0),
            position: Some(0.0),
            muted_desired: false,
            muted_confirmed: Some(false),
            mute_error: None,
            playback_error: None
        });
        status
    }

    #[test]
    fn stage642_video_group_prepares_and_controls_all_ready_participants() {
        use crate::fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        // group_id намеренно больше show_id участников: команда должна идти
        // на фактически открытый show_id Agent, а не на групповой счётчик.
        c.start(5000, video_file(), vec![seed("a", 10), seed("b", 20)]);
        assert_eq!(c.active().unwrap().kind, Some(MaterialKind::Video));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::NotApplicable);
        c.on_status("a", &video_status(10, VideoPhase::Ready, 1), now);
        c.on_status("b", &video_status(20, VideoPhase::Ready, 1), now);
        assert_eq!(c.video_ready_count(), 2);
        assert!(c.active().unwrap().started_at.is_some());
        let mut probe = || 1;
        assert!(c.go_to(2, now, &mut probe).is_err(), "GoToSlide не применяется к видео");

        let mut id = 9000;
        let mut next = || { id += 1; id };
        let plan = c.video_control_all(VideoControl::Start, &mut next).unwrap();
        assert_eq!(plan.video.len(), 2);
        assert!(plan.video.iter().all(|command| command.control == VideoControl::Start));
        assert!(plan.video.iter().all(|command| command.show_id == 10 || command.show_id == 20));

        c.on_status("a", &video_status(10, VideoPhase::Playing, 2), now);
        c.on_status("b", &video_status(20, VideoPhase::Playing, 2), now);
        assert_eq!(
            c.video_status("a").map(|status| status.state),
            Some(VideoPhase::Playing)
        );
        let pause = c.video_control_all(VideoControl::Pause, &mut next).unwrap();
        assert_eq!(pause.video.len(), 2);
        c.on_status("a", &video_status(10, VideoPhase::Paused, 3), now);
        assert_eq!(c.video_status("a").map(|status| status.state), Some(VideoPhase::Paused));
        assert_eq!(c.video_control_all(VideoControl::Stop, &mut next).unwrap().video.len(), 2);
        let mute = c.video_control_all(VideoControl::SetMuted(true), &mut next).unwrap();
        assert_eq!(mute.video.len(), 2);
        assert_eq!(c.video_desired_muted("a"), Some(true));
        let individual = c.video_control_agent("b", VideoControl::SetMuted(false), &mut next).unwrap();
        assert_eq!(individual.video.len(), 1);
        assert_eq!(individual.video[0].agent_id, "b");
        assert_eq!(c.video_desired_muted("a"), Some(true));
        assert_eq!(c.video_desired_muted("b"), Some(false));
    }

    #[test]
    fn stage642_video_partial_ready_and_reconnect_apply_only_latest_mute() {
        use crate::fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![seed("a", 10), seed("b", 20)]);
        c.on_status("a", &video_status(10, VideoPhase::Ready, 1), now);
        let mut id = 9100;
        let mut next = || { id += 1; id };
        let plan = c.video_control_all(VideoControl::Start, &mut next).unwrap();
        assert_eq!(plan.video.len(), 1, "неготовый Agent не блокирует готового");
        assert!(c.active().unwrap().participants["b"].error.is_some());
        let mute = c.video_set_muted_all(true, &mut next).unwrap();
        assert_eq!(mute.video.len(), 1);
        assert_eq!(c.video_desired_muted("b"), Some(true), "offline/неготовый сохраняет намерение");

        c.authorize_session("b", 2);
        let mut ready = video_status(20, VideoPhase::Ready, 1);
        ready.session_id = 2;
        let plan = c.on_status_reconciled("b", &ready, now, &mut next);
        assert_eq!(plan.video.len(), 1);
        assert_eq!(plan.video[0].control, VideoControl::SetMuted(true));
        assert_eq!(plan.video[0].agent_id, "b");
    }

    #[test]
    fn stage643_video_start_waits_for_confirmed_mute() {
        use crate::fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![seed("a", 10), seed("b", 20)]);
        let mut ready = video_status(10, VideoPhase::Ready, 1);
        ready.video.as_mut().unwrap().muted_confirmed = Some(false);
        c.on_status("a", &ready, now);
        let mut ready_b = video_status(20, VideoPhase::Ready, 1);
        ready_b.video.as_mut().unwrap().muted_confirmed = None;
        c.on_status("b", &ready_b, now);
        let mut id = 9200;
        let mut next = || { id += 1; id };
        c.video_set_muted_all(true, &mut next).unwrap();
        let plan = c.video_control_all(VideoControl::Start, &mut next).unwrap();
        assert!(plan.video.is_empty(), "Start не отправляется до подтверждения mute");
        assert!(c.active().unwrap().participants["a"].error.is_some());
        let mut muted = video_status(10, VideoPhase::Ready, 2);
        muted.video.as_mut().unwrap().muted_confirmed = Some(true);
        c.on_status("a", &muted, now);
        let plan = c.video_control_all(VideoControl::Start, &mut next).unwrap();
        assert_eq!(plan.video.len(), 1);
        assert_eq!(plan.video[0].agent_id, "a");
        assert_eq!(plan.video[0].control, VideoControl::Start);
    }

    #[test]
    fn stage643_local_video_status_rejects_other_material_and_generation() {
        use crate::fleet::protocol::{VideoPhase, VideoStatus};
        let mut c = ShowCoordinator::default();
        c.start(
            1,
            video_file(),
            vec![ParticipantSeed {
                agent_id: LOCAL_TARGET.into(),
                session_id: 0,
                show_id: 50,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false
            }]
        );
        let other = VideoStatus {
            generation: 50,
            material_sha256: "f".repeat(64),
            state: VideoPhase::Playing,
            duration: Some(10.0),
            position: Some(1.0),
            muted_desired: false,
            muted_confirmed: Some(false),
            mute_error: None,
            playback_error: None
        };
        c.on_local_video_status(50, other.clone());
        assert!(c.video_status(LOCAL_TARGET).is_none());
        let mut wrong_gen = other.clone();
        wrong_gen.material_sha256 = video_file().sha256.clone();
        wrong_gen.generation = 49;
        c.on_local_video_status(50, wrong_gen);
        assert!(c.video_status(LOCAL_TARGET).is_none());
        let valid = VideoStatus {
            generation: 50,
            material_sha256: video_file().sha256.clone(),
            state: VideoPhase::Stopped,
            ..other
        };
        c.on_local_video_status(50, valid);
        assert_eq!(
            c.video_status(LOCAL_TARGET).map(|status| status.state),
            Some(VideoPhase::Stopped)
        );
        assert_eq!(
            c.active().unwrap().participants[LOCAL_TARGET].phase,
            PresentationPhase::Shown
        );
    }

    fn video_chair_seed(id: &str, show_id: u64) -> ParticipantSeed {
        ParticipantSeed {
            agent_id: id.into(),
            session_id: 1,
            show_id,
            slide_sync: true,
            chairman_control: true,
            raster_show: false,
            chairman_ack: true
        }
    }

    fn enable_video_chairman(c: &mut ShowCoordinator, ids: &[&str]) {
        for id in ids {
            c.update_video_chairman_capability(id, true);
        }
    }

    fn video_chair_status(
        show_id: u64,
        state: crate::fleet::protocol::VideoPhase,
        seq: u64,
        muted_confirmed: Option<bool>,
        mute_error: Option<&str>
    ) -> PresentationStatus {
        let mut status = video_status(show_id, state, seq);
        if let Some(video) = status.video.as_mut() {
            video.muted_confirmed = muted_confirmed;
            video.mute_error = mute_error.map(str::to_owned);
            video.muted_desired = muted_confirmed == Some(true);
        }
        status
    }

    #[test]
    fn stage644_restart_respects_latest_mute_policy() {
        use crate::fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            5000,
            video_file(),
            vec![video_chair_seed("a", 10), video_chair_seed("b", 20)]
        );
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 1, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 1, Some(false), None), now);
        let mut id = 9700;
        let mut next = || { id += 1; id };
        // Mute → Unmute → Mute: актуально последнее желаемое значение.
        c.video_set_muted_all(true, &mut next).unwrap();
        c.video_set_muted_all(false, &mut next).unwrap();
        c.video_set_muted_all(true, &mut next).unwrap();
        let blocked = c.video_control_all(VideoControl::Restart, &mut next).unwrap();
        assert!(blocked.video.is_empty(), "Restart не обходит неподтверждённый mute");
        // Устаревшее подтверждение false не считается подтверждением последнего mute.
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 2, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 2, Some(false), None), now);
        assert!(
            c.video_control_all(VideoControl::Restart, &mut next)
                .unwrap()
                .video
                .is_empty()
        );
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 3, None, Some("mute failed")), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 3, None, Some("mute failed")), now);
        assert!(
            c.video_control_all(VideoControl::Restart, &mut next)
                .unwrap()
                .video
                .is_empty(),
            "ошибка mute запрещает запуск"
        );
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 4, Some(true), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 4, Some(true), None), now);
        let allowed = c.video_control_all(VideoControl::Restart, &mut next).unwrap();
        assert_eq!(allowed.video.len(), 2, "подтверждённый mute разрешает Restart");
        c.video_set_muted_all(false, &mut next).unwrap();
        let audible = c.video_control_all(VideoControl::Restart, &mut next).unwrap();
        assert_eq!(audible.video.len(), 2, "при включённом звуке Restart разрешён");
    }

    #[test]
    fn stage644_video_chairman_assigns_controls_and_revokes() {
        use crate::fleet::protocol::{
            ChairmanVideoCommand, ChairmanVideoControl, VideoControl, VideoPhase
        };
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            5000,
            video_file(),
            vec![video_chair_seed("a", 10), video_chair_seed("b", 20)]
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        enable_video_chairman(&mut c, &["a", "b"]);
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 1, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Ready, 1, Some(false), None), now);
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        let state = c.chairman_prepare_tick(now).unwrap().expect("video authority");
        let ack = crate::fleet::protocol::ChairmanAuthorityAck {
            state: Some(state.clone()),
            applied: true,
            slide: None,
            sequence: 0,
            error: None
        };
        c.on_chairman_authority_delivered("a", 1, &Some(state.clone()), &Ok(()), now);
        c.on_chairman_ack_reconciled("a", 1, &ack, now, &mut || 1).unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert!(c.chairman_state_for_agent("a").is_some());
        let mut id = 9800;
        let mut next = || { id += 1; id };
        let command = ChairmanVideoCommand {
            show_id: 10,
            presentation_sha256: video_file().sha256,
            authority_epoch: state.authority_epoch,
            sequence: 1,
            control: ChairmanVideoControl::Start
        };
        let plan = c.on_chairman_video_command("a", 1, &command, &mut next).unwrap();
        assert_eq!(plan.video.len(), 2);
        assert!(plan.video.iter().all(|command| command.control == VideoControl::Start));
        let duplicate = c.on_chairman_video_command("a", 1, &command, &mut next).unwrap();
        assert!(duplicate.video.is_empty(), "повтор sequence не исполняется");
        let mut stale = command.clone();
        stale.sequence = 2;
        stale.authority_epoch = stale.authority_epoch.saturating_sub(1);
        assert!(c.on_chairman_video_command("a", 1, &stale, &mut next).is_err());
        let mut ordinary = command.clone();
        ordinary.sequence = 3;
        assert!(c.on_chairman_video_command("b", 1, &ordinary, &mut next).is_err());
        let mut pause = command.clone();
        pause.sequence = 4;
        pause.control = ChairmanVideoControl::Pause;
        assert_eq!(
            c.on_chairman_video_command("a", 1, &pause, &mut next)
                .unwrap()
                .video
                .len(),
            2
        );
        c.capture_control().unwrap();
        let mut after_revoke = command.clone();
        after_revoke.sequence = 5;
        assert!(c.on_chairman_video_command("a", 1, &after_revoke, &mut next).is_err());
        assert_eq!(c.control_source(), ControlSource::Operator);
    }

    #[test]
    fn stage644_video_chairman_assignment_rejects_missing_runtime_and_reissues_for_new_material() {
        use crate::fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![video_chair_seed("a", 10)]);
        enable_video_chairman(&mut c, &["a"]);
        c.authorize_session("a", 1);
        assert!(
            c.begin_chairman_transfer("a", now)
                .unwrap_err()
                .contains("VideoRuntime")
        );
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 1, Some(false), None), now);
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        let first = c.chairman_prepare_tick(now).unwrap().expect("authority");
        c.on_chairman_authority_delivered("a", 1, &Some(first.clone()), &Ok(()), now);
        c.on_chairman_ack_reconciled(
            "a",
            1,
            &crate::fleet::protocol::ChairmanAuthorityAck {
                state: Some(first.clone()),
                applied: true,
                slide: None,
                sequence: 0,
                error: None
            },
            now,
            &mut || 1
        )
        .unwrap();
        // Новый доклад с тем же проверенным видео: назначение сохраняется,
        // старое право отзывается и epoch выдаётся заново.
        c.start(2, video_file(), vec![video_chair_seed("a", 30)]);
        enable_video_chairman(&mut c, &["a"]);
        assert_eq!(c.chairman_appointment(), Some("a"));
        assert!(c.chairman_state_for_agent("a").is_none());
        c.on_status("a", &video_chair_status(30, VideoPhase::Ready, 1, Some(false), None), now);
        c.authorize_session("a", 1);
        // start_with_modes уже создала подготовку для сохранённого назначения;
        // повторный begin может вернуть false, но новое право всё равно выдаётся.
        let _ = c.begin_chairman_transfer("a", now).unwrap();
        let second = c.chairman_prepare_tick(now).unwrap().expect("new authority");
        assert!(
            second.authority_epoch > first.authority_epoch,
            "epoch не переносится на новый материал"
        );
        assert_eq!(second.show_id, 30);
    }

    #[test]
    fn stage644_video_reconnect_reopens_missing_runtime_ready_without_start() {
        use crate::fleet::protocol::{VideoControl, VideoPhase};
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(5000, video_file(), vec![video_chair_seed("a", 10)]);
        c.authorize_session("a", 1);
        c.on_status("a", &video_chair_status(10, VideoPhase::Ready, 1, Some(false), None), now);
        let mut id = 9900;
        let mut next = || { id += 1; id };
        // Оператор выключил звук; Agent временно потерял runtime/сессию.
        c.video_set_muted_all(true, &mut next).unwrap();
        c.authorize_session("a", 2);
        assert!(
            c.active().unwrap().participants["a"].video_recovery.is_some(),
            "reconnect должен включить VideoRecovery"
        );
        let mut idle = PresentationStatus::idle();
        idle.session_id = 2;
        idle.confirmed = true;
        let plan = c.on_status_reconciled("a", &idle, now, &mut next);
        assert_eq!(plan.open.len(), 1, "отсутствующий VideoRuntime готовится заново");
        assert!(
            plan.video.iter().all(|command| {
                !matches!(
                    command.control,
                    VideoControl::Start | VideoControl::Resume | VideoControl::Restart
                )
            }),
            "воспроизведение после reconnect автоматически не запускается"
        );
        let open = plan.open[0].clone();
        assert_eq!(open.display_mode, DisplayMode::Native);
        assert_eq!(open.slide, None);
        assert!(
            c.recovery_action_current(&open),
            "VideoRecovery Open не должен отбрасываться при отправке"
        );
        assert!(c.recovery_open_matches(
            "a",
            open.session_id,
            open.show_id,
            open.operation_id
        ));
        let mut preparing = video_chair_status(open.show_id, VideoPhase::Preparing, 1, None, None);
        preparing.session_id = 2;
        preparing.phase = PresentationPhase::Preparing;
        c.on_status_reconciled("a", &preparing, now, &mut next);
        let mut ready = video_chair_status(open.show_id, VideoPhase::Ready, 2, Some(false), None);
        ready.session_id = 2;
        let plan = c.on_status_reconciled("a", &ready, now, &mut next);
        assert!(plan.open.is_empty(), "повторный Open не создаётся");
        assert!(plan.video.iter().all(|command| command.control == VideoControl::SetMuted(true)));
        assert_eq!(c.video_status("a").map(|video| video.state), Some(VideoPhase::Ready));
        assert!(c.active().unwrap().participants["a"].video_recovery.is_none());
    }

    #[test]
    fn stage644_restore_video_keeps_states_and_prepares_missing_without_start() {
        use crate::fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            5000,
            video_file(),
            vec![
                video_chair_seed("a", 10),
                video_chair_seed("b", 20),
                video_chair_seed("c", 30)
            ]
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.authorize_session("c", 1);
        c.on_status("a", &video_chair_status(10, VideoPhase::Playing, 1, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Paused, 1, Some(false), None), now);
        c.on_status("c", &video_chair_status(30, VideoPhase::Ended, 1, Some(false), None), now);
        let mut id = 10000;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.open.is_empty());
        assert!(plan.video.is_empty(), "Restore не запускает и не перезапускает видео");
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("c").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.video_status("a").map(|video| video.state), Some(VideoPhase::Playing));
        assert_eq!(c.video_status("b").map(|video| video.state), Some(VideoPhase::Paused));
        assert_eq!(c.video_status("c").map(|video| video.state), Some(VideoPhase::Ended));

        let mut idle = PresentationStatus::idle();
        idle.session_id = 1;
        idle.show_id = 0;
        idle.confirmed = true;
        c.on_status("c", &idle, now);
        c.validate_chairman();
        let plan = c.restore_agent_at("c", now, &mut next).unwrap();
        assert_eq!(plan.open.len(), 1, "потерянный runtime готовится заново");
        let operation = plan.open[0].clone();
        let mut ready = video_chair_status(operation.show_id, VideoPhase::Ready, 2, Some(false), None);
        ready.session_id = 1;
        c.on_status("c", &ready, now);
        c.restore_tick(now);
        assert_eq!(c.restore_result("c").unwrap().outcome, RestoreOutcome::Restored);
        assert!(c.restore_result("c").unwrap().detail.contains("ожидает"));
        assert!(c.active().unwrap().participants["c"].video_recovery.is_none());
    }

    #[test]
    fn stage644_video_chairman_appointment_survives_ppt_video_ppt_without_old_epoch() {
        let (mut c, now) = chairman_group();
        let first_epoch = complete_assignment(&mut c, "a", now).unwrap();
        let video = FileMeta {
            sha256: "9".repeat(64),
            size: 2048,
            name: "clip.mp4".into()
        };
        c.start(2, video, vec![video_chair_seed("a", 40)]);
        enable_video_chairman(&mut c, &["a"]);
        assert_eq!(c.chairman_appointment(), Some("a"));
        assert_eq!(c.control_source(), ControlSource::Operator);
        let transfer = c.chairman_transfer().expect("video authority prepared");
        assert_eq!(transfer.kind, MaterialKind::Video);
        assert_eq!(
            c.chairman_state_for_agent("a"),
            None,
            "старый epoch не переносится"
        );
        // Затем возврат к PowerPoint: назначение сохраняется и снова требует
        // отдельного подтверждения для нового материала.
        c.start(3, file(), vec![chairman_seed("a", 50)]);
        assert_eq!(c.chairman_appointment(), Some("a"));
        let transfer = c.chairman_transfer().expect("ppt authority prepared");
        assert_eq!(transfer.kind, MaterialKind::PowerPoint);
        assert!(first_epoch > 0);
    }

    #[test]
    fn stage644_restore_video_partial_offline_and_existing_open_are_not_duplicated() {
        use crate::fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(
            5000,
            video_file(),
            vec![video_chair_seed("a", 10), video_chair_seed("b", 20)]
        );
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.on_status("a", &video_chair_status(10, VideoPhase::Playing, 1, Some(false), None), now);
        c.on_status("b", &video_chair_status(20, VideoPhase::Playing, 1, Some(false), None), now);
        c.on_offline("b", 1);
        let mut id = 10100;
        let mut next = || { id += 1; id };
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.open.is_empty());
        assert_eq!(c.restore_result("a").unwrap().outcome, RestoreOutcome::AlreadyHealthy);
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::Unavailable);
        // Потерянный runtime уже готовится после reconnect: Restore All не
        // создаёт второй Open.
        c.authorize_session("b", 2);
        let mut idle = PresentationStatus::idle();
        idle.session_id = 2;
        idle.confirmed = true;
        let plan = c.on_status_reconciled("b", &idle, now, &mut next);
        assert_eq!(plan.open.len(), 1);
        let plan = c.restore_all(now, &mut next).unwrap();
        assert!(plan.open.is_empty(), "повторный Restore All не дублирует Open");
        assert_eq!(c.restore_result("b").unwrap().outcome, RestoreOutcome::InProgress);
    }

    #[test]
    fn stage644_video_chairman_is_revoked_on_offline_and_not_restored_by_reconnect() {
        use crate::fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![video_chair_seed("a", 10)]);
        c.authorize_session("a", 1);
        enable_video_chairman(&mut c, &["a"]);
        c.on_status("a", &video_chair_status(10, VideoPhase::Playing, 1, Some(false), None), now);
        assert!(c.begin_chairman_transfer("a", now).unwrap());
        let state = c.chairman_prepare_tick(now).unwrap().unwrap();
        c.on_chairman_authority_delivered("a", 1, &Some(state.clone()), &Ok(()), now);
        c.on_chairman_ack_reconciled(
            "a",
            1,
            &crate::fleet::protocol::ChairmanAuthorityAck {
                state: Some(state),
                applied: true,
                slide: None,
                sequence: 0,
                error: None
            },
            now,
            &mut || 1
        )
        .unwrap();
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        c.on_offline("a", 1);
        assert_eq!(c.control_source(), ControlSource::Operator);
        c.authorize_session("a", 2);
        let mut playing = video_chair_status(10, VideoPhase::Playing, 1, Some(false), None);
        playing.session_id = 2;
        c.on_status("a", &playing, now);
        assert_eq!(
            c.control_source(),
            ControlSource::Operator,
            "reconnect не восстанавливает полномочия автоматически"
        );
        assert_eq!(
            c.video_status("a").map(|video| video.state),
            Some(VideoPhase::Playing)
        );
    }

    #[test]
    fn stage642_video_close_and_stale_video_status_are_bounded() {
        use crate::fleet::protocol::VideoPhase;
        let mut c = ShowCoordinator::default();
        let now = Instant::now();
        c.start(1, video_file(), vec![seed("a", 10)]);
        c.on_status("a", &video_status(10, VideoPhase::Playing, 3), now);
        assert_eq!(c.video_status("a").map(|status| status.state), Some(VideoPhase::Playing));
        c.on_status("a", &video_status(10, VideoPhase::Ready, 2), now);
        assert_eq!(
            c.video_status("a").map(|status| status.state),
            Some(VideoPhase::Playing),
            "старый state_seq не откатывает видео назад"
        );
        let close = c.close_active();
        assert_eq!(close.close.len(), 1);
        let mut idle = PresentationStatus::idle();
        idle.session_id = 1;
        idle.show_id = 10;
        idle.operation_id = close.close[0].operation_id;
        c.on_status("a", &idle, now);
        assert!(c.active().is_none(), "видео закрывается только после Idle");
    }

    fn stage675_group() -> ShowCoordinator {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10), local_seed(30)]);
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        c.on_local_position_clicked(
            30,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(0),
            Some(3),
            now
        );
        c
    }

    fn stage675_event(
        c: &ShowCoordinator,
        slide: u32,
        click: Option<i32>,
        count: Option<i32>
    ) -> LocalNavigationEvent {
        LocalNavigationEvent {
            show_id: 30,
            presentation_sha256: c.active().expect("active").material.sha256.clone(),
            slide,
            click_index: click,
            click_count: count,
            authority_epoch: c.authority_epoch()
        }
    }

    #[test]
    fn stage810_operator_delayed_position_does_not_reverse_group_target() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        assert!(!c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(1),
            Some(3),
            Some(0),
            Some(0)
        ));
        let mut id = 81100;
        let mut next = || { id += 1; id };
        let plan = c.go_to(2, now, &mut next).expect("Next/GoTo plan");
        let command = plan.operator.expect("operator command в NavigationPlan");
        assert_eq!(command.slide, 2);
        c.operator_command_sent(77, &command);
        // Запоздавшее старое наблюдение не является навигацией.
        assert!(!c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(1),
            Some(3),
            Some(0),
            Some(0)
        ));
        // Подтверждение целевой позиции также не создаёт новый fan-out.
        assert!(!c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(2),
            Some(3),
            Some(0),
            Some(0)
        ));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(2));
    }

    #[test]
    fn stage810_operator_first_late_position_after_command_is_not_navigation() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        let mut id = 81150;
        let mut next = || { id += 1; id };
        assert!(c.note_operator_runtime(1, 78, file()));
        let plan = c.go_to(3, now, &mut next).expect("command before first Pos");
        let command = plan.operator.expect("operator command");
        c.operator_command_sent(78, &command);
        assert!(!c.on_operator_position(
            78,
            PresentationPhase::Shown,
            Some(1),
            Some(3),
            Some(0),
            Some(0)
        ));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
    }

    #[test]
    fn stage810_operator_command_plan_survives_late_runtime_ready() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        let mut id = 81200;
        let mut next = || { id += 1; id };
        let plan = c.go_to(3, now, &mut next).expect("GoTo plan");
        assert!(plan.operator.is_some(), "команда запланирована до готовности");
        assert!(c.take_operator_command(77).is_none(), "runtime ещё Preparing");
        c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(1),
            Some(3),
            Some(0),
            Some(0)
        );
        let command = c.take_operator_command(77).expect("команда после готовности");
        assert_eq!(command.slide, 3);
        c.operator_command_sent(77, &command);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
    }

    #[test]
    fn operator_goto_completed_does_not_confirm_unreached_animation_step() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(0),
            Some(0),
        );
        c.active.as_mut().unwrap().target_click = Some(1);
        c.active.as_mut().unwrap().target_click_count = None;
        let command = OperatorCommand {
            operation_id: 93_100,
            slide: 1,
            click: Some(1),
            absolute: true,
        };
        c.operator_command_sent(77, &command);
        c.on_operator_goto_result(77, command.operation_id, Ok(()));
        let runtime = c.active().unwrap().operator_runtime.as_ref().unwrap();
        assert!(runtime.last_completed.is_none(), "недостигнутый шаг не подтверждён");
        assert_eq!(
            runtime.suppressed,
            Some((1, Some(1), Some(0))),
            "подтверждённо недопустимая цель 1/0 подавлена сразу"
        );
        let mut id = 93_200;
        let mut next = || {
            id += 1;
            id
        };
        assert!(
            c.ensure_operator_target(77, &mut next).is_none(),
            "коррекция 1/0 не повторяется"
        );
        // Новое явное намерение снимает подавление.
        c.active.as_mut().unwrap().target_click = Some(0);
        c.active.as_mut().unwrap().target_click_count = Some(0);
        assert!(c.ensure_operator_target(77, &mut next).is_none());
    }

    #[test]
    fn stage810_operator_rapid_next_and_prev_coalesce_to_one_latest_target() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 30, 1, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        assert!(!c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(0),
            Some(30)
        ));
        let mut id = 90_000;
        let mut next = || {
            id += 1;
            id
        };
        let mut expected = Vec::new();
        let mut first_command = None;
        for step in 0..20 {
            let plan = c.next(now, &mut next).expect("rapid next");
            if step == 0 {
                assert!(plan.operator.is_some(), "первая команда отправляется");
                let command = plan.operator.clone().unwrap();
                c.operator_command_sent(77, &command);
                first_command = Some(command);
            } else {
                assert!(
                    plan.operator.is_none(),
                    "вторая COM-команда не отправляется поверх выполняемой"
                );
            }
            let active = c.active().unwrap();
            let slide = active.target_slide.index().unwrap();
            let click = active.target_click.unwrap_or(0);
            if let Some((last_slide, last_click)) = expected.last().copied() {
                assert!(
                    slide > last_slide || (slide == last_slide && click >= last_click),
                    "Next не должен откатывать цель: {last_slide}/{last_click} -> {slide}/{click}"
                );
            }
            expected.push((slide, click));
        }
        let final_target = *expected.last().unwrap();
        // Pos сам по себе не освобождает первую COM-команду: её завершает
        // только GotoCompleted. После него отправляется последняя цель.
        assert!(!c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(1),
            Some(30)
        ));
        assert!(c.operator_has_expected(77));
        let first = first_command.expect("первая команда");
        c.on_operator_goto_result(77, first.operation_id, Ok(()));
        let command = c.take_operator_command(77).expect("последняя цель");
        assert_eq!(command.slide, final_target.0);
        assert_eq!(command.click, Some(final_target.1));
        c.operator_command_sent(77, &command);
        // Промежуточные Pos между первой и последней целью не создают fan-out.
        assert!(!c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(2),
            Some(30)
        ));
        assert!(!c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(final_target.0),
            Some(10),
            Some(final_target.1),
            Some(30)
        ));
        assert_eq!(
            c.active().unwrap().target_slide,
            ShowPosition::Indexed(final_target.0)
        );
        assert_eq!(c.active().unwrap().target_click, Some(final_target.1));
        assert!(c.operator_has_expected(77), "Pos не заменяет GotoCompleted");
        c.on_operator_goto_result(77, command.operation_id, Ok(()));
        assert!(!c.operator_has_expected(77));

        // 20 Previous также оставляют только одну актуальную цель и не
        // разворачивают направление назад вперёд.
        let mut previous_slide = final_target.0;
        for step in 0..20 {
            let plan = c.prev(now, &mut next).expect("rapid prev");
            if step == 0 {
                assert!(plan.operator.is_some(), "первый Previous отправляется");
                let command = plan.operator.clone().unwrap();
                c.operator_command_sent(77, &command);
            } else {
                assert!(
                    plan.operator.is_none(),
                    "второй Previous не отправляется поверх выполняемого"
                );
            }
            let slide = c.active().unwrap().target_slide.index().unwrap();
            assert!(
                slide <= previous_slide,
                "Previous не должен уходить вперёд: {previous_slide} -> {slide}"
            );
            previous_slide = slide;
        }
        let previous = c.active().unwrap();
        let previous_slide = previous.target_slide.index().unwrap();
        let previous_click = previous.target_click.unwrap_or(0);
        assert!(
            previous_slide < final_target.0
                || (previous_slide == final_target.0 && previous_click < final_target.1),
            "быстрые Previous уменьшают цель"
        );
    }

    #[test]
    fn stage810_operator_alternating_next_prev_keeps_target_in_bounds() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 3, 1, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        c.on_operator_position(77, PresentationPhase::Shown, Some(1), Some(10), Some(0), Some(3));
        let mut id = 93_000;
        let mut next = || {
            id += 1;
            id
        };
        for step in 0..20 {
            let plan = if step % 2 == 0 {
                c.next(now, &mut next).expect("alternating next")
            } else {
                c.prev(now, &mut next).expect("alternating prev")
            };
            if let Some(command) = plan.operator {
                c.operator_command_sent(77, &command);
            }
            let active = c.active().unwrap();
            assert!((1..=10).contains(&active.target_slide.index().unwrap()));
            assert!(active.target_click.unwrap_or(0) >= -2);
        }
    }

    #[test]
    fn stage810_operator_goto_completion_and_timeout_keep_single_flight() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status_click(10, 1, 0, 3, 1, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        c.on_operator_position(77, PresentationPhase::Shown, Some(1), Some(10), Some(0), Some(3));
        let mut id = 91_000;
        let mut next = || {
            id += 1;
            id
        };
        let first = c.go_to(2, now, &mut next).unwrap().operator.unwrap();
        c.operator_command_sent(77, &first);
        assert!(c.operator_has_expected(77));
        // Новая цель накапливается, но не отправляется поверх выполняемой.
        let second = c.go_to(3, now, &mut next).unwrap();
        assert!(second.operator.is_none());
        assert!(c.ensure_operator_target(77, &mut next).is_none());

        // Timeout сам не считает COM завершённым: expected сохраняется, пока
        // UI не выполнит безопасную сверку. Затем ожидание снимается, и
        // отправляется только последняя pending-цель — один COM-вызов.
        let timed_out = c
            .operator_command_timeout(
                77,
                Instant::now() + OPERATOR_COMMAND_TIMEOUT + Duration::from_millis(1)
            )
            .expect("timeout обнаружен");
        assert!(c.operator_has_expected(77), "timeout не означает завершение COM");
        c.operator_command_failed(77, timed_out);
        assert!(!c.operator_has_expected(77));
        let latest = c.take_operator_command(77).expect("последняя цель");
        assert_eq!(latest.slide, 3);
        c.operator_command_sent(77, &latest);
        c.on_operator_goto_result(77, latest.operation_id, Err("COM отказал".into()));
        assert!(!c.operator_has_expected(77), "ошибка COM снимает expected");
        // Устаревший GotoCompleted первой операции не трогает новую.
        c.operator_command_sent(77, &latest);
        c.on_operator_goto_result(77, first.operation_id, Ok(()));
        assert!(c.operator_has_expected(77), "старый результат не снимает новую операцию");
    }

    #[test]
    fn stage810_operator_negative_click_completion_is_not_literal() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status_click(10, 2, 0, 3, 1, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        c.on_operator_position(77, PresentationPhase::Shown, Some(2), Some(10), Some(0), Some(3));
        let mut id = 94_000;
        let mut next = || {
            id += 1;
            id
        };
        let command = c
            .step_to(2, -2, None, now, &mut next)
            .expect("Previous to all animations")
            .operator
            .expect("operator command");
        assert_eq!(command.click, Some(-2));
        c.operator_command_sent(77, &command);
        // Фактический ClickIndex неотрицателен; служебное -2 не сравнивается
        // буквально. Pos не освобождает expected — это делает только
        // GotoCompleted.
        assert!(!c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(2),
            Some(10),
            Some(3),
            Some(3)
        ));
        assert!(c.operator_has_expected(77));
        c.on_operator_goto_result(77, command.operation_id, Ok(()));
        assert!(!c.operator_has_expected(77));
    }

    #[test]
    fn stage810_closing_group_rejects_pending_operator_navigation() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status_click(10, 1, 0, 3, 1, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        c.on_operator_position(77, PresentationPhase::Shown, Some(1), Some(10), Some(0), Some(3));
        let mut id = 92_000;
        let mut next = || {
            id += 1;
            id
        };
        c.close_active();
        assert!(c.next(now, &mut next).is_err(), "закрываемая группа не навигируется");
        assert!(c.go_to(2, now, &mut next).is_err());
        assert!(c.take_operator_command(77).is_none());
    }

    #[test]
    fn stage810_operator_runtime_navigates_remote_group_without_participant() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        assert_eq!(c.active().unwrap().participants.len(), 1, "operator runtime не participant");
        c.on_operator_position(77, PresentationPhase::Shown, Some(1), Some(3), Some(0), Some(0));
        let event = LocalNavigationEvent {
            show_id: 77,
            presentation_sha256: c.active().unwrap().material.sha256.clone(),
            slide: 2,
            click_index: Some(1),
            click_count: Some(3),
            authority_epoch: c.authority_epoch(),
        };
        let mut id = 81000;
        let mut next = || { id += 1; id };
        let plan = c.on_operator_navigation(&event, Some(3), now, &mut next);
        assert_eq!(plan.commands.len(), 1);
        assert_eq!(plan.commands[0].agent_id, "a");
        assert_eq!(plan.commands[0].position, ShowPosition::Indexed(2));
        assert_eq!(plan.commands[0].click_index, Some(1));
        assert!(
            plan.commands.iter().all(|command| command.show_id != 77),
            "источнику не отправляется обратная команда"
        );
        let repeated = c.on_operator_navigation(&event, Some(3), now, &mut next);
        assert!(repeated.commands.is_empty(), "повтор не дублирует fan-out");
        let mut stale = event.clone();
        stale.show_id = 78;
        assert!(c.on_operator_navigation(&stale, Some(3), now, &mut next).commands.is_empty());
    }

    #[test]
    fn stage810_operator_runtime_follows_group_target_under_chairman_without_reverse_control() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        c.on_status("a", &status_click(10, 1, 0, 3, 1, 1), now);
        assert!(c.note_operator_runtime(1, 77, file()));
        c.on_operator_position(
            77,
            PresentationPhase::Shown,
            Some(1),
            Some(3),
            Some(0),
            Some(3),
        );
        c.active.as_mut().unwrap().target_slide = ShowPosition::Indexed(3);
        c.active.as_mut().unwrap().target_click = Some(0);
        c.chairman = Some(ChairmanAuthority {
            agent_id: "a".into(),
            session_id: 1,
            show_id: 10,
            material_sha256: file().sha256,
            kind: MaterialKind::PowerPoint,
            authority_epoch: c.authority_epoch(),
            last_sequence: 1,
            last_video_sequence: 0,
            last_media_sequence: 0,
        });
        let mut id = 81100;
        let mut next = || {
            id += 1;
            id
        };
        let command = c
            .ensure_operator_target(77, &mut next)
            .expect("операторский PowerPoint догоняет цель председателя");
        assert_eq!(command.slide, 3);
        assert_eq!(command.click, Some(0));
        // Это локальная команда операторскому runtime, а не рассылка Agent.
        assert!(c.active().unwrap().participants["a"].pending.is_none());
    }

    #[test]
    fn stage675_local_hyperlinks_and_arbitrary_slides_update_group_without_reverse_goto() {
        let mut c = stage675_group();
        let now = Instant::now();
        let mut id = 67500;
        let mut next = || { id += 1; id };

        let forward = c.on_local_navigation(
            &stage675_event(&c, 7, Some(0), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(forward.commands.len(), 1);
        assert_eq!(forward.commands[0].agent_id, "a");
        assert_eq!(forward.commands[0].position, ShowPosition::Indexed(7));
        assert_eq!(forward.commands[0].click_index, Some(0));
        assert!(forward.local_target.is_none(), "Controller уже показал слайд");
        assert!(c.take_local_command_clicked().is_none());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(7));
        c.on_status(
            "a",
            &status_click(10, 7, 0, 3, forward.commands[0].operation_id, 2),
            now
        );

        let back = c.on_local_navigation(
            &stage675_event(&c, 3, Some(0), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(back.commands.len(), 1);
        assert_eq!(back.commands[0].position, ShowPosition::Indexed(3));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert!(back.local_target.is_none());
    }

    #[test]
    fn stage675_local_animation_steps_and_previous_step_do_not_repeat() {
        let mut c = stage675_group();
        let now = Instant::now();
        let mut id = 67510;
        let mut next = || { id += 1; id };

        let step = c.on_local_navigation(
            &stage675_event(&c, 1, Some(1), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(step.commands.len(), 1);
        assert_eq!(step.commands[0].click_index, Some(1));
        assert_eq!(c.active().unwrap().target_click, Some(1));
        let repeated = c.on_local_navigation(
            &stage675_event(&c, 1, Some(1), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert!(repeated.commands.is_empty());
        assert_eq!(c.active().unwrap().intent_seq, 2);
        c.on_status(
            "a",
            &status_click(10, 1, 1, 3, step.commands[0].operation_id, 2),
            now
        );

        let previous = c.on_local_navigation(
            &stage675_event(&c, 1, Some(0), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(previous.commands.len(), 1);
        assert_eq!(previous.commands[0].click_index, Some(0));
        assert!(previous.local_target.is_none());
        assert!(previous.local_media.is_none(), "навигация не повторяет медиакоманду");
    }

    #[test]
    fn stage675_mixed_raster_and_legacy_agents_follow_only_supported_position() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        let modes = BTreeMap::from([
            ("a".to_string(), DisplayMode::Native),
            ("b".to_string(), DisplayMode::Raster),
            ("c".to_string(), DisplayMode::Native)
        ]);
        c.start_with_modes(
            1,
            file(),
            vec![seed("a", 10), seed("b", 20), seed("c", 40), local_seed(30)],
            &modes
        );
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        c.on_status("b", &raster_status(20, 1, 0, 1), now);
        c.on_status("c", &status(40, 1, 0, 1), now);
        c.on_local_position_clicked(
            30,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(0),
            Some(3),
            now
        );
        let mut id = 67520;
        let mut next = || { id += 1; id };

        let slide = c.on_local_navigation(
            &stage675_event(&c, 2, Some(0), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(slide.commands.len(), 3);
        assert!(slide.commands.iter().any(|command| {
            command.agent_id == "a" && command.click_index == Some(0)
        }));
        assert!(slide.commands.iter().any(|command| {
            command.agent_id == "b" && command.click_index.is_none()
        }));
        assert!(slide.commands.iter().any(|command| {
            command.agent_id == "c" && command.click_index.is_none()
        }));
        for command in &slide.commands {
            let mut confirmed = if command.agent_id == "b" {
                raster_status(command.show_id, 2, command.operation_id, 2)
            } else if command.agent_id == "a" {
                status_click(command.show_id, 2, 0, 3, command.operation_id, 2)
            } else {
                status(command.show_id, 2, command.operation_id, 2)
            };
            confirmed.session_id = 1;
            c.on_status(&command.agent_id, &confirmed, now);
        }

        let click = c.on_local_navigation(
            &stage675_event(&c, 2, Some(1), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(click.commands.len(), 1, "Raster и старый Agent не получают шаг");
        assert_eq!(click.commands[0].agent_id, "a");
        assert_eq!(click.commands[0].click_index, Some(1));
        assert!(click.notice.as_deref().is_some_and(|notice| notice.contains("c")));
    }

    #[test]
    fn stage675_presentator_next_confirmation_is_not_a_second_navigation() {
        let mut c = stage675_group();
        let now = Instant::now();
        let mut id = 67530;
        let mut next = || { id += 1; id };

        let requested = c.next(now, &mut next).unwrap();
        assert_eq!(requested.local_click, Some(1));
        assert_eq!(requested.commands.len(), 1);
        let (operation, slide, click, _absolute) = c.take_local_command_clicked().unwrap();
        assert_eq!((slide, click), (1, Some(1)));
        let during = c.on_local_navigation(
            &stage675_event(&c, 1, Some(1), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert!(during.commands.is_empty());
        assert!(during.local_target.is_none());
        c.on_local_goto_result(30, operation, Ok(()));
        let after = c.on_local_navigation(
            &stage675_event(&c, 1, Some(1), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert!(after.commands.is_empty(), "подтверждение не создаёт второй GoToClick");
        assert_eq!(c.active().unwrap().intent_seq, 2);

        let independent = c.on_local_navigation(
            &stage675_event(&c, 1, Some(2), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(independent.commands.len(), 1);
        assert_eq!(independent.commands[0].click_index, Some(2));
        assert!(independent.local_target.is_none());
    }

    #[test]
    fn stage675_stale_identity_independent_show_and_material_change_are_ignored() {
        let mut c = stage675_group();
        let now = Instant::now();
        let mut id = 67540;
        let mut next = || { id += 1; id };

        let mut wrong_show = stage675_event(&c, 2, Some(0), Some(3));
        wrong_show.show_id = 29;
        assert!(c.on_local_navigation(&wrong_show, Some(10), now, &mut next).commands.is_empty());
        let mut wrong_sha = stage675_event(&c, 2, Some(0), Some(3));
        wrong_sha.presentation_sha256 = "b".repeat(64);
        assert!(c.on_local_navigation(&wrong_sha, Some(10), now, &mut next).commands.is_empty());
        let mut wrong_epoch = stage675_event(&c, 2, Some(0), Some(3));
        wrong_epoch.authority_epoch += 1;
        assert!(c.on_local_navigation(&wrong_epoch, Some(10), now, &mut next).commands.is_empty());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(
            c.active().unwrap().participants[LOCAL_TARGET].current_position,
            position(1)
        );

        c.local_replaced();
        let independent = stage675_event(&c, 2, Some(0), Some(3));
        assert!(c.on_local_navigation(&independent, Some(10), now, &mut next).commands.is_empty());

        c.start(2, other_file(), vec![seed("a", 50), local_seed(60)]);
        let stale = LocalNavigationEvent {
            show_id: 30,
            presentation_sha256: file().sha256,
            slide: 4,
            click_index: Some(0),
            click_count: Some(0),
            authority_epoch: c.authority_epoch()
        };
        assert!(c.on_local_navigation(&stale, Some(10), now, &mut next).commands.is_empty());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
    }

    #[test]
    fn stage675_first_shown_recovery_and_restore_do_not_become_user_navigation() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10), local_seed(30)]);
        enable_animation(&mut c, &["a"]);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        let mut id = 67550;
        let mut next = || { id += 1; id };

        let recovered = stage675_event(&c, 4, Some(2), Some(3));
        let initial = c.on_local_navigation(&recovered, Some(10), now, &mut next);
        assert!(initial.commands.is_empty());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        assert_eq!(
            c.active().unwrap().participants[LOCAL_TARGET].current_position,
            position(4)
        );

        c.restore_operations.insert(
            LOCAL_TARGET.to_string(),
            RestoreOperation::new(1, file().sha256, now)
        );
        let restore_event = stage675_event(&c, 5, Some(0), Some(3));
        assert!(c.on_local_navigation(&restore_event, Some(10), now, &mut next).commands.is_empty());
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        c.restore_operations.remove(LOCAL_TARGET);

        let after_restore = c.on_local_navigation(
            &stage675_event(&c, 6, Some(0), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(after_restore.commands.len(), 1, "после Restore новая ручная навигация разрешена");
        assert_eq!(after_restore.commands[0].position, ShowPosition::Indexed(6));
    }

    #[test]
    fn stage675_unknown_intermediate_click_does_not_reset_target() {
        let mut c = stage675_group();
        let now = Instant::now();
        let mut id = 67560;
        let mut next = || { id += 1; id };
        c.on_local_navigation(
            &stage675_event(&c, 1, Some(2), Some(3)),
            Some(10),
            now,
            &mut next
        );

        let transient = c.on_local_navigation(
            &stage675_event(&c, 1, None, None),
            Some(10),
            now,
            &mut next
        );
        assert!(transient.commands.is_empty());
        assert_eq!(c.active().unwrap().target_click, Some(2));
        let confirmed = c.on_local_navigation(
            &stage675_event(&c, 1, Some(2), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert!(confirmed.commands.is_empty());
        assert_eq!(c.active().unwrap().target_click, Some(2));
    }

    #[test]
    fn stage675_chairman_epoch_owns_navigation_until_capture() {
        let now = Instant::now();
        let mut c = ShowCoordinator::default();
        c.start(
            1,
            file(),
            vec![chairman_seed("a", 10), seed("b", 20), local_seed(30)]
        );
        enable_animation(&mut c, &["a", "b"]);
        c.authorize_session("a", 1);
        c.authorize_session("b", 1);
        c.on_status("a", &status_click(10, 1, 0, 3, 0, 1), now);
        c.on_status("b", &status_click(20, 1, 0, 3, 0, 1), now);
        c.on_local_position_clicked(
            30,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(0),
            Some(3),
            now
        );
        complete_assignment(&mut c, "a", now).unwrap();
        let chairman_epoch = c.authority_epoch();
        let mut id = 67570;
        let mut next = || { id += 1; id };

        let during = c.on_local_navigation(
            &stage675_event(&c, 2, Some(0), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert!(during.commands.is_empty());
        assert_eq!(c.control_source(), ControlSource::Chairman("a".into()));
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(1));
        c.capture_control().unwrap();
        assert!(c.authority_epoch() > chairman_epoch);

        let mut stale = stage675_event(&c, 3, Some(0), Some(3));
        stale.authority_epoch = chairman_epoch;
        assert!(c.on_local_navigation(&stale, Some(10), now, &mut next).commands.is_empty());
        let repeated = c.on_local_navigation(
            &stage675_event(&c, 2, Some(0), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert!(repeated.commands.is_empty(), "событие до отзыва не исполняется после него");
        let new_action = c.on_local_navigation(
            &stage675_event(&c, 3, Some(0), Some(3)),
            Some(10),
            now,
            &mut next
        );
        assert_eq!(new_action.commands.len(), 2);
        assert_eq!(c.active().unwrap().target_slide, ShowPosition::Indexed(3));
        assert_eq!(c.control_source(), ControlSource::Operator);
    }

    #[test]
    fn stale_operator_position_does_not_change_animation_target() {
        let mut c = ShowCoordinator::default();
        c.start(1, file(), vec![seed("a", 10)]);
        {
            let active = c.active.as_mut().unwrap();
            active.target_slide = ShowPosition::Indexed(1);
            active.target_click = Some(2);
            active.target_click_count = None;
        }
        assert!(!c.on_operator_position(
            999,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(0),
            Some(0)
        ));
        let active = c.active().unwrap();
        assert_eq!(active.target_click, Some(2));
        assert_eq!(active.target_click_count, None);
    }

    #[test]
    fn stale_local_position_does_not_change_animation_target() {
        let mut c = ShowCoordinator::default();
        c.start(
            1,
            file(),
            vec![ParticipantSeed {
                agent_id: LOCAL_TARGET.into(),
                session_id: 0,
                show_id: 30,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            }],
        );
        {
            let active = c.active.as_mut().unwrap();
            active.target_slide = ShowPosition::Indexed(1);
            active.target_click = Some(2);
            active.target_click_count = None;
        }
        c.on_local_position_clicked(
            999,
            PresentationPhase::Shown,
            Some(1),
            Some(10),
            Some(0),
            Some(0),
            Instant::now(),
        );
        let active = c.active().unwrap();
        assert_eq!(active.target_click, Some(2));
        assert_eq!(active.target_click_count, None);
    }
}

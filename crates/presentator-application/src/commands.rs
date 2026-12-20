//! Предварительный внутренний контракт прикладных команд.
//!
//! Команды выражают намерение пользователя или адаптера, а не вызов
//! конкретного движка. Полная стабилизация публичного Application API —
//! пакет №9; здесь фиксируются только операции, владельцем которых уже стал
//! `application::runtime`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use presentator_fleet::protocol::{MediaControl, NativeAction, VideoControl};
use presentator_recovery::SavedActiveShow;
use presentator_core::material::DisplayMode;
use crate::show_coordinator::{OpenCommand, ParticipantSeed};

use super::effects::PlatformEffectResult;
use super::material_runtime::{EventCommand, MaterialCommand};

/// Идентификатор команды в пределах одного экземпляра runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(pub u64);

/// Идентификатор операции. Отделён от сетевых `operation_id`, `show_id`,
/// `session_id` и `generation` Protocol 4; используется реестром операций и
/// snapshot. Кооперативная отмена появится вместе с переносом длительных
/// движков и получит отдельное подтверждение.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OperationId {
    pub instance: u64,
    pub sequence: u64,
}

/// Фактический результат сетевого dispatch команды показа.
///
/// `open_*` относятся только к Open новой группы, `close_*` — к Close прежних
/// участников. Успешный Close не должен выглядеть как успешный Open. Эти
/// счётчики описывают отправку, а не исполнение команды Agent.
#[derive(Clone, Copy, Debug, Default)]
pub struct ShowDispatch {
    pub sent: usize,
    pub failed: usize,
    pub open_sent: usize,
    pub open_failed: usize,
    pub close_sent: usize,
    pub close_failed: usize,
}

/// Наблюдение адаптера о текущем показе. Это не команда: runtime использует
/// его только для сохранения восстановимого состояния.
#[derive(Clone, Debug)]
pub struct RecoveryObservation {
    /// Снимок активного мероприятия либо обязательств закрытия.
    pub saved: Option<Arc<SavedActiveShow>>,
    /// Есть ли активная группа (желаемое состояние, не подтверждение Agent).
    pub active: bool,
    /// Остались ли retired-показы, требующие отдельной записи Cleanup.
    pub retired: bool,
    /// Запущен ли Fleet-сервер: от него зависит отправка Close при finish.
    pub controller_active: bool,
}

/// Команды подсистемы восстановления.
#[derive(Clone, Debug)]
pub enum RecoveryCommand {
    /// Перечитать состояние с диска (повтор после ошибки).
    Reload,
    /// Критическая запись перед Open/Close. `Ok` означает, что байты на диске.
    SaveCritical {
        saved: Option<Arc<SavedActiveShow>>,
        active: bool,
    },
    /// Штатная запись последнего состояния при завершении.
    Flush {
        saved: Option<Arc<SavedActiveShow>>,
        active: bool,
    },
    /// Забрать ожидающее решение оператора. Runtime очищает prompt; тяжёлое
    /// восстановление ShowCoordinator выполняет legacy-адаптер.
    TakePrompt,
    /// Полностью очистить сохранённое состояние и ожидание восстановления.
    Discard,
    /// Отменить ещё не начатую фоновую запись.
    CancelPending,
    /// Разрешить/запретить сохранение после решения оператора.
    SetEnabled(bool),
    /// Завершение уже восстановленного показа подтверждено/отменено.
    SetFinishPending(bool),
    /// Локальный источник материала для последующих снимков.
    SetMaterialHint {
        source: Option<String>,
        item_id: Option<u64>,
    },
    /// Информационное прежнее назначение председателя.
    SetChairmanHint(Option<String>),
    /// Ошибка локального источника при восстановлении.
    SetSourceError(Option<String>),
    /// Детерминированная подмена store в тестах: production-команда не имеет
    /// доступа к пути и не может переключить writer lock на чужой файл.
    #[cfg(any(test, debug_assertions))]
    TestReplaceStore(std::path::PathBuf),
    #[cfg(any(test, debug_assertions))]
    TestSetPrompt(Arc<SavedActiveShow>),
    #[cfg(any(test, debug_assertions))]
    TestSetEnabled(bool),
}

/// Прикладные команды Fleet Controller. `Attach` переносит единственный
/// authoritative receiver; `handle` — thread-safe service handle, а не второй
/// владелец registry.
pub enum FleetCommand {
    Attach {
        receiver: std::sync::mpsc::Receiver<presentator_fleet::FleetEvent>,
        handle: Option<Arc<presentator_fleet::ControllerHandle>>,
        reset: bool,
    },
    Detach { clear: bool },
    Reset,
    /// Удалить запись из прикладного registry после локального удаления
    /// устройства из trust store.
    ForgetAgent(String),
    RenameAgent { agent_id: String, name: String },
}

/// Прикладные команды показа. GUI выражает намерение; ShowService внутри
/// runtime проверяет доступность, формирует план и исполняет сетевую часть.
#[derive(Clone, Debug)]
pub struct ShowRecoveryHint {
    pub source: Option<String>,
    pub item_id: Option<u64>,
    pub total_slides: Option<u32>,
}

#[derive(Clone, Debug)]
pub enum ShowCommand {
    /// Основной пользовательский запуск: только материал. Runtime сам
    /// определяет участников по registry, авторизации, readiness и
    /// авторитетной политике show_enabled.
    StartAuto {
        material_id: u64,
    },
    /// Legacy/специализированный запуск по явно выбранным целям. Сохранён для
    /// совместимости и scoped workflows; не является основным способом показа.
    StartSelected {
        material_id: u64,
        targets: Vec<String>,
        modes: BTreeMap<String, DisplayMode>,
    },
    /// Ручное разрешение/запрет показа на конкретном Agent. Соединение,
    /// авторизация, heartbeat, trust, кэш и sync не затрагиваются.
    SetAgentShowEnabled {
        agent_id: String,
        enabled: bool,
    },
    SetAllAgentsShowEnabled {
        enabled: bool,
    },
    Start {
        group_id: u64,
        /// Материал берётся из авторитетного MaterialService runtime, а не из
        /// GUI-копии. FileMeta/SHA/kind/pages разрешаются внутри runtime.
        material_id: u64,
        seeds: Vec<ParticipantSeed>,
        modes: BTreeMap<String, DisplayMode>,
        recovery_hint: Option<ShowRecoveryHint>,
    },
    Close {
        saved: Option<Arc<SavedActiveShow>>,
    },
    ForceFinish {
        saved: Option<Arc<SavedActiveShow>>,
    },
    ForceResetShow,
    ForceResetAgentShow {
        agent_id: String,
    },
    Next,
    Previous,
    GoToSlide(u32),
    /// Проверенная trusted OOXML activation; цель вычислена Host из PPTX
    /// metadata и повторно проверяется против текущей authoritative identity.
    ActivateHyperlink {
        interaction_id: String,
        region: presentator_core::interactive::InteractiveRegionId,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
        target_slide: u32,
        last_viewed: bool,
    },
    ActivateTrigger {
        interaction_id: String,
        trigger: presentator_core::interactive::TriggerIdentity,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
    },
    ActivateMedia {
        interaction_id: String,
        media: presentator_core::interactive::MediaIdentity,
        control: MediaControl,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
    },
    NativeAction(NativeAction),
    Synchronize,
    RestoreAll,
    RestoreDevice(String),
    SetChairman(String),
    CancelChairman,
    CaptureControl,
    VideoControl {
        agent_id: Option<String>,
        control: VideoControl,
    },
    MediaControl {
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        agent_id: Option<String>,
    },
    SetDisplayMode {
        agent_id: String,
        mode: DisplayMode,
        active: bool,
    },
    SetForcedDisplayMode {
        mode: Option<DisplayMode>,
    },
    SetTargetSelected {
        agent_id: String,
        selected: bool,
    },
    SelectAll {
        agent_ids: Vec<String>,
        selected: bool,
    },
    LocalNativeObservation {
        group_id: u64,
        material_sha256: String,
        engine_generation: u64,
        authority_epoch: u64,
        slide: u32,
        click: Option<i32>,
        click_count: Option<i32>,
    },
    /// Наблюдение платформенного adapter'а о локальном движке: identity,
    /// generation, фаза и позиция. Не является командой движку.
    LocalEngine(crate::playback::LocalEngineObservation),
    /// Terminal semantic outcome ранее принятого локального navigation intent.
    /// Только Application Runtime решает, требуется ли действие Native/Raster.
    LocalNavigationOutcome(crate::playback::LocalNavigationOutcome),
    LocalOperatorClick {
        group_id: u64,
        material_sha256: String,
        engine_generation: u64,
        authority_epoch: u64,
        slide: u32,
        click: i32,
        click_count: Option<i32>,
    },
    TransitionOpen {
        agent_id: String,
    },
    TransitionClose {
        agent_id: String,
    },
    TransitionFailed {
        agent_id: String,
        error: String,
    },
    RestoreSaved {
        saved: Arc<SavedActiveShow>,
        finish: bool,
    },
    RecoveryCleanup {
        saved: Arc<SavedActiveShow>,
    },
    /// Continue Recovery: Runtime сам забирает TakePrompt и применяет
    /// RestoreSaved/RecoveryCleanup в одной команде, без потери prompt при
    /// Busy последующего submit.
    ContinueRecovery {
        finish: bool,
    },
    SetAnimationExpectations(BTreeMap<u32, u32>),
    SetLocalEngineState {
        ppt_closing: bool,
    },
    RecoveryNoteError {
        agent_id: String,
        error: String,
    },
    RecoveryOpen(OpenCommand),
    EffectResult(PlatformEffectResult),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationCommand {
    Next,
    Previous,
}

/// Прикладные команды Runtime. Показ, восстановление и Fleet registry
/// исполняются application-владельцами; GUI не вызывает их mutable API напрямую.
///
/// Команда не обязана быть `Clone`: `FleetCommand::Attach` переносит
/// единственный receiver транспортных событий и shared service handle.
pub enum AppCommand {
    Recovery(RecoveryCommand),
    Fleet(FleetCommand),
    Show(ShowCommand),
    Navigate(NavigationCommand),
    VideoControl {
        agent_id: Option<String>,
        control: VideoControl,
    },
    Playback(crate::playback::PlaybackCommand),
    Audio(crate::audio::AudioCommand),
    Preview(crate::preview::PreviewCommand),
    Raster(crate::raster::RasterCommand),
    OfflineExport(crate::offline::OfflineExportCommand),
    Vinteo(crate::vinteo::VinteoCommand),
    Scene(crate::scene::SceneCommand),
    Sync(crate::sync::SyncCommand),
    Material(MaterialCommand),
    Event(EventCommand),
    /// Диагностическая пауза runtime. Компилируется только в debug-сборке,
    /// чтобы probe мог проверить timeout принятой команды без второго runtime.
    /// Необязательный acknowledgement подтверждает фактический вход в паузу.
    #[cfg(debug_assertions)]
    DiagnosticHold(
        std::time::Duration,
        Option<std::sync::mpsc::SyncSender<()>>,
    ),
    /// Diagnostics/probe: добавить AgentRecord в runtime registry без живого
    /// транспорта. Не является production route.
    #[cfg(debug_assertions)]
    TestAgentUpsert(presentator_fleet::registry::AgentRecord),
}

impl AppCommand {
    pub fn diagnostic_name(&self) -> &'static str {
        match self {
            Self::Material(command) => match command {
                MaterialCommand::AddMaterials { .. } => "add_materials",
                MaterialCommand::RemoveMaterial { .. } => "remove_material",
                MaterialCommand::RenameMaterial { .. } => "rename_material",
                MaterialCommand::MoveMaterial { .. } => "move_material",
                MaterialCommand::SetRepeat { .. } => "set_repeat",
                MaterialCommand::PrepareMaterial { .. } => "prepare_material",
                MaterialCommand::RetryPreparation { .. } => "retry_preparation",
                MaterialCommand::CancelPreparation { .. } => "cancel_preparation",
                MaterialCommand::PreparationFinished { .. } => "preparation_finished",
                MaterialCommand::IdentityReady { .. } => "identity_ready",
                MaterialCommand::IdentityObserved { .. } => "identity_observed",
                MaterialCommand::IdentityFailed { .. } => "identity_failed",
                MaterialCommand::UpdatePages { .. } => "update_pages",
                MaterialCommand::UpdateRasterReadiness { .. } => "update_raster_readiness",
                MaterialCommand::UpdateTransferState { .. } => "update_transfer_state",
                MaterialCommand::UpdateAgentReadiness { .. } => "update_agent_readiness",
                MaterialCommand::SetActiveMaterial { .. } => "set_active_material",
                MaterialCommand::ClearMaterials => "clear_materials",
            },
            Self::Show(command) => match command {
                ShowCommand::StartAuto { .. } => "start_auto",
                ShowCommand::StartSelected { .. } => "start_selected",
                ShowCommand::Start { .. } => "start",
                ShowCommand::Close { .. } => "close",
                ShowCommand::ForceFinish { .. } => "force_finish",
                ShowCommand::ForceResetShow => "force_reset_show",
                ShowCommand::ForceResetAgentShow { .. } => "force_reset_agent_show",
                ShowCommand::Next => "next",
                ShowCommand::Previous => "previous",
                ShowCommand::GoToSlide(_) => "go_to_slide",
                ShowCommand::Synchronize => "synchronize",
                ShowCommand::RestoreAll => "restore_all",
                ShowCommand::RestoreDevice(_) => "restore_device",
                ShowCommand::SetChairman(_) => "set_chairman",
                ShowCommand::CancelChairman => "cancel_chairman",
                ShowCommand::CaptureControl => "capture_control",
                ShowCommand::SetAgentShowEnabled { .. } => "set_agent_show_enabled",
                ShowCommand::SetAllAgentsShowEnabled { .. } => "set_all_agents_show_enabled",
                ShowCommand::VideoControl { .. } => "video_control",
                ShowCommand::MediaControl { .. } => "media_control",
                ShowCommand::SetDisplayMode { .. } => "set_display_mode",
                ShowCommand::SetForcedDisplayMode { .. } => "set_forced_display_mode",
                _ => "show_internal",
            },
            _ => self.kind(),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Recovery(_) => "recovery",
            Self::Fleet(_) => "fleet",
            Self::Show(_) => "show",
            Self::Navigate(_) => "navigate",
            Self::VideoControl { .. } => "video_control",
            Self::Playback(_) => "playback",
            Self::Audio(_) => "audio",
            Self::Preview(_) => "preview",
            Self::Raster(_) => "raster",
            Self::OfflineExport(_) => "offline_export",
            Self::Vinteo(_) => "vinteo",
            Self::Scene(_) => "scene",
            Self::Sync(_) => "sync",
            Self::Material(_) => "material",
            Self::Event(_) => "event",
            #[cfg(debug_assertions)]
            Self::DiagnosticHold(..) => "diagnostic_hold",
            #[cfg(debug_assertions)]
            Self::TestAgentUpsert(_) => "test_agent_upsert",
        }
    }
}

/// Ответ runtime на команду. `Accepted` означает только приём и исполнение
/// применения команды, но не завершение длительной операции.
#[derive(Clone, Debug)]
pub enum CommandReply {
    /// Команда принята и исполнена runtime. Для длительной операции это не
    /// означает её завершение.
    Accepted { operation: Option<OperationId> },
    /// Команда показа принята; dispatch уже выполнен, но подтверждение Agent
    /// ещё не получено. Счётчики разделяют Open новой группы и Close прежних
    /// участников.
    ShowAccepted {
        operation: Option<OperationId>,
        dispatch: ShowDispatch,
        /// Ревизия ApplicationSnapshot, в которой уже видно применённый
        /// результат команды. GUI не должен считать результат поздним, пока
        /// snapshot ниже этой ревизии.
        revision: u64,
    },
    /// Команда уже находится в очереди, но не подтвердила результат за срок
    /// ожидания GUI. Не является отказом и не должна повторяться автоматически.
    Pending { command: CommandId },
    /// Команда была в очереди на момент начала shutdown и не исполнялась.
    Cancelled { command: CommandId },
    Rejected(AppError),
    /// Ответ на `TakePrompt`.
    Prompt {
        saved: Option<Arc<SavedActiveShow>>,
        finish_pending: bool,
    },
    /// Ответ на `SaveCritical`/`Flush`: результат записи на диск.
    Saved(Result<(), String>),
    /// Ответ на `Discard`.
    Discarded(Result<(), String>),
}

/// Ошибка принятия команды. Технические детали остаются в журнале.
#[derive(Clone, Debug)]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
}

impl AppError {
    pub fn busy() -> Self {
        Self {
            code: "runtime_busy",
            message: "прикладной runtime занят: команда не принята".into(),
        }
    }

    pub fn stopped() -> Self {
        Self {
            code: "runtime_stopped",
            message: "прикладной runtime остановлен".into(),
        }
    }

    pub fn shutting_down() -> Self {
        Self {
            code: "runtime_shutting_down",
            message: "прикладной runtime завершает работу; новые команды не принимаются".into(),
        }
    }

    pub fn operation_limit(message: impl Into<String>) -> Self {
        Self {
            code: "operation_limit",
            message: message.into(),
        }
    }

    pub fn rejected_fleet(message: impl Into<String>) -> Self {
        Self {
            code: "fleet_attach_rejected",
            message: message.into(),
        }
    }
}

/// Сколько GUI ждёт ответа на синхронную команду. Это срок подтверждения
/// принятия/короткой записи, а не завершения длительной операции.
pub const COMMAND_REPLY_TIMEOUT: Duration = Duration::from_secs(5);

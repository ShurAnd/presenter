//! Предварительный внутренний контракт прикладных команд.
//!
//! Команды выражают намерение пользователя или адаптера, а не вызов
//! конкретного движка. Полная стабилизация публичного Application API —
//! пакет №9; здесь фиксируются только операции, владельцем которых уже стал
//! `application::runtime`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use crate::fleet::protocol::{MediaControl, NativeAction, VideoControl};
use crate::fleet::recovery::SavedActiveShow;
use crate::core::material::DisplayMode;
use crate::application::show_coordinator::{OpenCommand, ParticipantSeed};

use super::effects::PlatformEffectResult;
use super::material_runtime::{EventCommand, MaterialCommand};

/// Идентификатор команды в пределах одного экземпляра runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct CommandId(pub(crate) u64);

/// Идентификатор операции. Отделён от сетевых `operation_id`, `show_id`,
/// `session_id` и `generation` Protocol 4; используется реестром операций и
/// snapshot. Кооперативная отмена появится вместе с переносом длительных
/// движков и получит отдельное подтверждение.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct OperationId {
    pub(crate) instance: u64,
    pub(crate) sequence: u64,
}

/// Фактический результат сетевого dispatch команды показа.
///
/// `open_*` относятся только к Open новой группы, `close_*` — к Close прежних
/// участников. Успешный Close не должен выглядеть как успешный Open. Эти
/// счётчики описывают отправку, а не исполнение команды Agent.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ShowDispatch {
    pub(crate) sent: usize,
    pub(crate) failed: usize,
    pub(crate) open_sent: usize,
    pub(crate) open_failed: usize,
    pub(crate) close_sent: usize,
    pub(crate) close_failed: usize,
}

/// Наблюдение адаптера о текущем показе. Это не команда: runtime использует
/// его только для сохранения восстановимого состояния.
#[derive(Clone, Debug)]
pub(crate) struct RecoveryObservation {
    /// Снимок активного мероприятия либо обязательств закрытия.
    pub(crate) saved: Option<Arc<SavedActiveShow>>,
    /// Есть ли активная группа (желаемое состояние, не подтверждение Agent).
    pub(crate) active: bool,
    /// Остались ли retired-показы, требующие отдельной записи Cleanup.
    pub(crate) retired: bool,
    /// Запущен ли Fleet-сервер: от него зависит отправка Close при finish.
    pub(crate) controller_active: bool,
}

/// Команды подсистемы восстановления.
#[derive(Clone, Debug)]
pub(crate) enum RecoveryCommand {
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
    #[cfg(test)]
    TestReplaceStore(std::path::PathBuf),
    #[cfg(test)]
    TestSetPrompt(Arc<SavedActiveShow>),
    #[cfg(test)]
    TestSetEnabled(bool),
}

/// Прикладные команды Fleet Controller. `Attach` переносит единственный
/// authoritative receiver; `handle` — thread-safe service handle, а не второй
/// владелец registry.
pub(crate) enum FleetCommand {
    Attach {
        receiver: std::sync::mpsc::Receiver<crate::fleet::FleetEvent>,
        handle: Option<Arc<crate::fleet::ControllerHandle>>,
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
pub(crate) struct ShowRecoveryHint {
    pub(crate) source: Option<String>,
    pub(crate) item_id: Option<u64>,
    pub(crate) total_slides: Option<u32>,
}

#[derive(Clone, Debug)]
pub(crate) enum ShowCommand {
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
    Next,
    Previous,
    GoToSlide(u32),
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
    },
    SetDisplayMode {
        agent_id: String,
        mode: DisplayMode,
        active: bool,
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
    LocalEngine(crate::application::playback::LocalEngineObservation),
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

/// Прикладные команды Runtime. Показ, восстановление и Fleet registry
/// исполняются application-владельцами; GUI не вызывает их mutable API напрямую.
///
/// Команда не обязана быть `Clone`: `FleetCommand::Attach` переносит
/// единственный receiver транспортных событий и shared service handle.
pub(crate) enum AppCommand {
    Recovery(RecoveryCommand),
    Fleet(FleetCommand),
    Show(ShowCommand),
    Playback(crate::application::playback::PlaybackCommand),
    Audio(crate::application::audio::AudioCommand),
    Preview(crate::application::preview::PreviewCommand),
    Raster(crate::application::raster::RasterCommand),
    OfflineExport(crate::application::offline::OfflineExportCommand),
    Vinteo(crate::application::vinteo::VinteoCommand),
    Scene(crate::application::scene::SceneCommand),
    Sync(crate::application::sync::SyncCommand),
    Material(MaterialCommand),
    Event(EventCommand),
    /// Диагностическая пауза runtime. Компилируется только в debug-сборке,
    /// чтобы probe мог проверить timeout принятой команды без второго runtime.
    #[cfg(debug_assertions)]
    DiagnosticHold(std::time::Duration),
    /// Diagnostics/probe: добавить AgentRecord в runtime registry без живого
    /// транспорта. Не является production route.
    #[cfg(debug_assertions)]
    TestAgentUpsert(crate::fleet::registry::AgentRecord),
}

/// Ответ runtime на команду. `Accepted` означает только приём и исполнение
/// применения команды, но не завершение длительной операции.
#[derive(Clone, Debug)]
pub(crate) enum CommandReply {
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
pub(crate) struct AppError {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl AppError {
    pub(crate) fn busy() -> Self {
        Self {
            code: "runtime_busy",
            message: "прикладной runtime занят: команда не принята".into(),
        }
    }

    pub(crate) fn stopped() -> Self {
        Self {
            code: "runtime_stopped",
            message: "прикладной runtime остановлен".into(),
        }
    }

    pub(crate) fn shutting_down() -> Self {
        Self {
            code: "runtime_shutting_down",
            message: "прикладной runtime завершает работу; новые команды не принимаются".into(),
        }
    }

    pub(crate) fn operation_limit(message: impl Into<String>) -> Self {
        Self {
            code: "operation_limit",
            message: message.into(),
        }
    }

    pub(crate) fn rejected_fleet(message: impl Into<String>) -> Self {
        Self {
            code: "fleet_attach_rejected",
            message: message.into(),
        }
    }
}

/// Сколько GUI ждёт ответа на синхронную команду. Это срок подтверждения
/// принятия/короткой записи, а не завершения длительной операции.
pub(crate) const COMMAND_REPLY_TIMEOUT: Duration = Duration::from_secs(5);

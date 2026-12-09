//! Предварительный внутренний контракт прикладных команд.
//!
//! Команды выражают намерение пользователя или адаптера, а не вызов
//! конкретного движка. Полная стабилизация публичного Application API —
//! пакет №9; здесь фиксируются только операции, владельцем которых уже стал
//! `application::runtime`.

use std::sync::Arc;
use std::time::Duration;

use crate::fleet::recovery::SavedActiveShow;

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

/// Прикладные команды пакета №5. Остальные намерения пока исполняет
/// legacy-адаптер egui; они не объявляются здесь, чтобы не создавать второй
/// набор бизнес-правил.
///
/// Команда не обязана быть `Clone`: `FleetCommand::Attach` переносит
/// единственный receiver транспортных событий и shared service handle.
pub(crate) enum AppCommand {
    Recovery(RecoveryCommand),
    Fleet(FleetCommand),
    /// Диагностическая пауза runtime. Компилируется только в debug-сборке,
    /// чтобы probe мог проверить timeout принятой команды без второго runtime.
    #[cfg(debug_assertions)]
    DiagnosticHold(std::time::Duration),
}

/// Ответ runtime на команду. `Accepted` означает только приём и исполнение
/// применения команды, но не завершение длительной операции.
#[derive(Clone, Debug)]
pub(crate) enum CommandReply {
    /// Команда принята и исполнена runtime. Для длительной операции это не
    /// означает её завершение.
    Accepted { operation: Option<OperationId> },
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

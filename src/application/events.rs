//! События прикладного runtime.
//!
//! События — уведомления, а не источник истины: GUI всегда может прочитать
//! актуальный `ApplicationSnapshot`. Поэтому переполнение визуального канала
//! отмечается `EventGap`, но не теряет терминальные результаты операций: они
//! остаются в snapshot до следующего чтения.

use super::commands::{CommandId, OperationId};

#[derive(Clone, Debug)]
pub(crate) enum ApplicationEvent {
    /// Команда отклонена до исполнения.
    CommandRejected { command: CommandId, code: &'static str, message: String },
    /// Runtime изменил snapshot; GUI должен перечитать его.
    StateChanged { revision: u64 },
    /// Пора сформировать новое наблюдение о показе (не чаще 250 мс).
    RecoveryObservationDue,
    /// Восстановленное мероприятие ожидает подтверждения закрытия.
    RecoveryFinishDue,
    /// Результат длительной операции.
    OperationFinished { id: OperationId, outcome: OperationOutcome },
    /// Очередь событий была переполнена. Snapshot остаётся авторитетным.
    EventGap,
    /// Runtime завершил цикл и подтвердил остановку.
    RuntimeStopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OperationOutcome {
    Completed,
    Failed,
}

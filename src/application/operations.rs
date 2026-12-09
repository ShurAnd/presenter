//! Ограниченный реестр фазы применения/dispatch команды.
//!
//! Реестр наблюдает `Accepted → Running → Failed/Partial/Dispatched`.
//! `Dispatched` — терминальное состояние: отправка завершена, но исполнение
//! Agent не подтверждено. Второй механизм координации сетевых подтверждений
//! здесь намеренно не создаётся; для показа подтверждения ведёт
//! `ShowRuntime`/`pending_presentations`, а snapshot отражает их отдельно.

use std::collections::BTreeMap;

use super::commands::OperationId;
use super::events::OperationOutcome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OperationState {
    Running,
    Completed,
    Failed,
    /// Dispatch завершён; это не подтверждение исполнения Agent.
    Dispatched,
    Partial,
}

#[derive(Clone, Debug)]
pub(crate) struct OperationView {
    pub(crate) id: OperationId,
    pub(crate) kind: &'static str,
    pub(crate) label: String,
    pub(crate) state: OperationState,
    pub(crate) message: String,
}

/// Жёсткие пределы реестра. Активная операция не вытесняется никогда:
/// переполнение возвращает явную ошибку до начала работы.
pub(crate) const MAX_ACTIVE_OPERATIONS: usize = 32;
pub(crate) const MAX_OPERATION_HISTORY: usize = 128;

#[derive(Default)]
pub(crate) struct OperationRegistry {
    next: u64,
    entries: BTreeMap<OperationId, OperationView>,
}

impl OperationRegistry {
    pub(crate) fn begin(
        &mut self,
        instance: u64,
        kind: &'static str,
        label: impl Into<String>,
    ) -> Result<OperationId, String> {
        let active = self
            .entries
            .values()
            .filter(|view| view.state == OperationState::Running)
            .count();
        if active >= MAX_ACTIVE_OPERATIONS {
            return Err(format!(
                "активных операций уже {active}; предел {MAX_ACTIVE_OPERATIONS}"
            ));
        }
        self.next = self.next.saturating_add(1).max(1);
        let id = OperationId { instance, sequence: self.next };
        self.entries.insert(
            id,
            OperationView {
                id,
                kind,
                label: label.into(),
                state: OperationState::Running,
                message: String::new(),
            },
        );
        self.prune_finished();
        Ok(id)
    }

    fn prune_finished(&mut self) {
        let finished = self
            .entries
            .values()
            .filter(|view| view.state != OperationState::Running)
            .count();
        if finished <= MAX_OPERATION_HISTORY {
            return;
        }
        let mut remove = finished - MAX_OPERATION_HISTORY;
        let ids: Vec<OperationId> = self
            .entries
            .values()
            .filter(|view| view.state != OperationState::Running)
            .map(|view| view.id)
            .take(remove)
            .collect();
        for id in ids {
            self.entries.remove(&id);
            remove = remove.saturating_sub(1);
            if remove == 0 {
                break;
            }
        }
    }

    pub(crate) fn finish(&mut self, id: OperationId, outcome: OperationOutcome, message: impl Into<String>) -> bool {
        let Some(view) = self.entries.get_mut(&id) else { return false };
        if view.state != OperationState::Running {
            return false;
        }
        view.state = match outcome {
            OperationOutcome::Completed => OperationState::Completed,
            OperationOutcome::Failed => OperationState::Failed,
            OperationOutcome::Dispatched => OperationState::Dispatched,
            OperationOutcome::Partial => OperationState::Partial,
        };
        view.message = message.into();
        true
    }

    pub(crate) fn view(&self) -> Vec<OperationView> {
        self.entries.values().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatched_is_terminal_dispatch_phase_not_running_confirmation() {
        let mut registry = OperationRegistry::default();
        let id = registry.begin(1, "show_start", "запуск").unwrap();
        assert!(registry.finish(
            id,
            OperationOutcome::Dispatched,
            "dispatch завершён; подтверждение Agent ожидается"
        ));
        let view = registry.view();
        assert_eq!(view[0].state, OperationState::Dispatched);
        assert!(
            view[0].message.contains("подтверждение Agent"),
            "сообщение не выдаёт dispatch за подтверждённый показ"
        );
        assert!(
            !registry.finish(id, OperationOutcome::Completed, "late"),
            "повторное завершение недопустимо"
        );
        // Dispatched не занимает слот активной операции и не мешает новой.
        let _next = registry.begin(1, "show_start", "следующий запуск").unwrap();
    }
}

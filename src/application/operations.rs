//! Ограниченный реестр длительных операций.
//!
//! Пакет №5 использует его для операций, которые уже можно наблюдать как
//! `Accepted → Running → Completed/Failed`. Кооперативная отмена появится
//! вместе с миграцией конкретных длительных движков и их подтверждением.

use std::collections::BTreeMap;

use super::commands::OperationId;
use super::events::OperationOutcome;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OperationState {
    Running,
    Completed,
    Failed,
    Dispatching,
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
            OperationOutcome::Dispatching => OperationState::Dispatching,
            OperationOutcome::Partial => OperationState::Partial,
        };
        view.message = message.into();
        true
    }

    pub(crate) fn view(&self) -> Vec<OperationView> {
        self.entries.values().cloned().collect()
    }
}

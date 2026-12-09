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
}

#[derive(Clone, Debug)]
pub(crate) struct OperationView {
    pub(crate) id: OperationId,
    pub(crate) kind: &'static str,
    pub(crate) label: String,
    pub(crate) state: OperationState,
    pub(crate) message: String,
}

#[derive(Default)]
pub(crate) struct OperationRegistry {
    next: u64,
    entries: BTreeMap<OperationId, OperationView>,
}

impl OperationRegistry {
    pub(crate) fn begin(&mut self, instance: u64, kind: &'static str, label: impl Into<String>) -> OperationId {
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
        // История ограничена: старые завершённые записи не растут бесконечно.
        while self.entries.len() > 64 {
            let Some(oldest) = self.entries.values().find(|view| view.state != OperationState::Running).map(|view| view.id) else {
                break;
            };
            self.entries.remove(&oldest);
        }
        id
    }

    pub(crate) fn finish(&mut self, id: OperationId, outcome: OperationOutcome, message: impl Into<String>) -> bool {
        let Some(view) = self.entries.get_mut(&id) else { return false };
        if view.state != OperationState::Running {
            return false;
        }
        view.state = match outcome {
            OperationOutcome::Completed => OperationState::Completed,
            OperationOutcome::Failed => OperationState::Failed,
        };
        view.message = message.into();
        true
    }

    pub(crate) fn view(&self) -> Vec<OperationView> {
        self.entries.values().cloned().collect()
    }
}

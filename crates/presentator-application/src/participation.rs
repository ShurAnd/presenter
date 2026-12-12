//! Авторитетная политика участия Agent в показе.
//!
//! Владелец — Application Runtime. Политика не является вторым AgentRegistry:
//! подключение, авторизация, capabilities и readiness остаются в Fleet и
//! Material runtime. Здесь хранится только решение оператора «показ разрешён»
//! и незавершённое изменение участия.
//!
//! Семантика:
//! - новый/ранее неизвестный Agent по умолчанию получает `show_enabled = true`;
//! - ручное отключение хранится в рабочей сессии Controller и не сбрасывается
//!   переподключением, сменой материала, RestoreAll или восстановлением;
//! - повторное подключение не заменяет stable agent_id и не отменяет решение;
//! - состояние не сохраняется на диск между перезапусками программы.

use std::collections::{BTreeMap, BTreeSet};

/// Верхняя граница числа ручных исключений/ожиданий в одной рабочей сессии.
/// Ограничение не даёт frontend/ошибочному AgentId создать неограниченную карту.
pub const MAX_PARTICIPATION_ENTRIES: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticipationChange {
    Enabling,
    Disabling,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParticipationTarget {
    pub show_enabled: bool,
    pub pending: Option<ParticipationChange>,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParticipationSnapshot {
    pub revision: u64,
    pub disabled: BTreeSet<String>,
    /// Только записи с отличием от default: ручное отключение, pending или error.
    pub targets: BTreeMap<String, ParticipationTarget>,
}

impl ParticipationSnapshot {
    pub fn show_enabled(&self, agent_id: &str) -> bool {
        !self.disabled.contains(agent_id)
    }
}

#[derive(Clone, Debug)]
pub struct ParticipationService {
    disabled: BTreeSet<String>,
    pending: BTreeMap<String, ParticipationChange>,
    errors: BTreeMap<String, String>,
    revision: u64,
    dirty: bool,
}

impl Default for ParticipationService {
    fn default() -> Self {
        Self {
            disabled: BTreeSet::new(),
            pending: BTreeMap::new(),
            errors: BTreeMap::new(),
            revision: 0,
            dirty: false,
        }
    }
}

impl ParticipationService {
    pub fn show_enabled(&self, agent_id: &str) -> bool {
        !self.disabled.contains(agent_id)
    }

    pub fn is_manual_exclusion(&self, agent_id: &str) -> bool {
        self.disabled.contains(agent_id)
    }

    /// Возвращает `true`, если решение оператора изменилось.
    pub fn set_show_enabled(&mut self, agent_id: &str, enabled: bool) -> Result<bool, String> {
        if agent_id.is_empty() || agent_id.len() > 256 {
            return Err("недопустимый идентификатор Agent".into());
        }
        if enabled {
            if self.disabled.remove(agent_id) {
                self.errors.remove(agent_id);
                self.touch();
                return Ok(true);
            }
            // Повторное включение уже участвующего Agent не является ошибкой:
            // default true не требует отдельной записи и не растёт с числом
            // произвольных AgentId.
            return Ok(false);
        }
        if self.disabled.contains(agent_id) {
            return Ok(false);
        }
        if self.disabled.len() >= MAX_PARTICIPATION_ENTRIES {
            return Err("слишком много Agent с отключённым показом".into());
        }
        self.disabled.insert(agent_id.to_string());
        self.errors.remove(agent_id);
        self.touch();
        Ok(true)
    }

    pub fn set_all(&mut self, agent_ids: &[String], enabled: bool) -> Result<usize, String> {
        if !enabled && self.disabled.len().saturating_add(agent_ids.len()) > MAX_PARTICIPATION_ENTRIES {
            return Err("слишком много Agent с отключённым показом".into());
        }
        let mut changed = 0;
        for agent_id in agent_ids {
            if self.set_show_enabled(agent_id, enabled)? {
                changed += 1;
            }
        }
        Ok(changed)
    }

    pub fn begin_change(&mut self, agent_id: &str, change: ParticipationChange) {
        if !self.pending.contains_key(agent_id) && self.pending.len() >= MAX_PARTICIPATION_ENTRIES {
            if let Some(oldest) = self.pending.keys().next().cloned() {
                self.pending.remove(&oldest);
            }
        }
        self.pending.insert(agent_id.to_string(), change);
        self.touch();
    }

    pub fn complete_change(&mut self, agent_id: &str) {
        if self.pending.remove(agent_id).is_some() {
            self.touch();
        }
    }

    pub fn note_error(&mut self, agent_id: &str, error: impl Into<String>) {
        if !self.errors.contains_key(agent_id) && self.errors.len() >= MAX_PARTICIPATION_ENTRIES {
            if let Some(oldest) = self.errors.keys().next().cloned() {
                self.errors.remove(&oldest);
            }
        }
        self.errors.insert(agent_id.to_string(), error.into());
        self.pending.remove(agent_id);
        self.touch();
    }

    pub fn clear_error(&mut self, agent_id: &str) {
        if self.errors.remove(agent_id).is_some() {
            self.touch();
        }
    }

    pub fn error(&self, agent_id: &str) -> Option<&str> {
        self.errors.get(agent_id).map(String::as_str)
    }

    pub fn pending(&self, agent_id: &str) -> Option<ParticipationChange> {
        self.pending.get(agent_id).copied()
    }

    pub fn snapshot(&self) -> ParticipationSnapshot {
        let mut targets = BTreeMap::new();
        for agent_id in &self.disabled {
            targets.insert(
                agent_id.clone(),
                ParticipationTarget {
                    show_enabled: false,
                    pending: self.pending.get(agent_id).copied(),
                    last_error: self.errors.get(agent_id).cloned(),
                },
            );
        }
        for (agent_id, pending) in &self.pending {
            targets.entry(agent_id.clone()).or_insert(ParticipationTarget {
                show_enabled: self.show_enabled(agent_id),
                pending: Some(*pending),
                last_error: self.errors.get(agent_id).cloned(),
            });
        }
        for (agent_id, error) in &self.errors {
            targets.entry(agent_id.clone()).or_insert(ParticipationTarget {
                show_enabled: self.show_enabled(agent_id),
                pending: None,
                last_error: Some(error.clone()),
            });
        }
        ParticipationSnapshot {
            revision: self.revision,
            disabled: self.disabled.clone(),
            targets,
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    fn touch(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_enabled_and_manual_disable_survives_reconnect() {
        let mut service = ParticipationService::default();
        assert!(service.show_enabled("agent-a"));
        assert!(service.set_show_enabled("agent-a", false).unwrap());
        assert!(!service.show_enabled("agent-a"));
        // Reconnect/переключение материала не вызывают метод политики.
        assert!(!service.show_enabled("agent-a"));
        assert!(service.set_show_enabled("agent-a", true).unwrap());
        assert!(service.show_enabled("agent-a"));
    }

    #[test]
    fn repeated_changes_are_idempotent() {
        let mut service = ParticipationService::default();
        assert!(service.set_show_enabled("a", false).unwrap());
        assert!(!service.set_show_enabled("a", false).unwrap());
        assert!(service.set_show_enabled("a", true).unwrap());
        assert!(!service.set_show_enabled("a", true).unwrap());
    }
}

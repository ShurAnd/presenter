//! Реестр устройств в GUI-потоке. Идентификатор устройства (AgentId) не зависит
//! от сетевой сессии: переподключение обновляет запись, а запоздалые события
//! старой сессии не должны переводить новую в Offline.

use super::protocol::AgentCapabilities;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AgentConnectionState {
    #[default]
    Offline,
    Online,
    Incompatible,
    Error,
}

impl AgentConnectionState {
    pub fn label(self) -> &'static str {
        match self {
            AgentConnectionState::Offline => "офлайн",
            AgentConnectionState::Online => "онлайн",
            AgentConnectionState::Incompatible => "несовместим",
            AgentConnectionState::Error => "ошибка",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AgentRecord {
    pub agent_id: String,
    pub name: String,
    pub address: String,
    pub app_version: String,
    pub protocol_version: u32,
    pub capabilities: AgentCapabilities,
    pub state: AgentConnectionState,
    pub connected_at: Option<Instant>,
    pub last_seen: Option<Instant>,
    pub last_heartbeat: Option<Instant>,
    pub last_error: String,
    pub session_id: u64,
    pub ping_ms: Option<u64>,
    pub last_command: Option<u64>,
    pub last_result: String,
}

impl AgentRecord {
    pub fn new(agent_id: &str, name: &str) -> Self {
        Self {
            agent_id: agent_id.into(),
            name: name.into(),
            address: String::new(),
            app_version: String::new(),
            protocol_version: 0,
            capabilities: AgentCapabilities::default(),
            state: AgentConnectionState::Offline,
            connected_at: None,
            last_seen: None,
            last_heartbeat: None,
            last_error: String::new(),
            session_id: 0,
            ping_ms: None,
            last_command: None,
            last_result: String::new(),
        }
    }

    pub fn short_id(&self) -> String {
        self.agent_id.chars().take(8).collect()
    }
}

#[derive(Default)]
pub struct AgentRegistry {
    agents: Vec<AgentRecord>,
}

impl AgentRegistry {
    pub fn agents(&self) -> &[AgentRecord] {
        &self.agents
    }

    pub fn get(&self, id: &str) -> Option<&AgentRecord> {
        self.agents.iter().find(|a| a.agent_id == id)
    }

    /// Новая сессия того же AgentId обновляет запись, а не добавляет дубликат.
    pub fn upsert(&mut self, record: AgentRecord) {
        if let Some(slot) = self.agents.iter_mut().find(|a| a.agent_id == record.agent_id) {
            *slot = record;
        } else {
            self.agents.push(record);
        }
        self.agents.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    }

    /// Отключение учитывается только для той сессии, которая сейчас в записи.
    pub fn offline(&mut self, id: &str, session_id: u64, error: &str) {
        if let Some(a) = self.agents.iter_mut().find(|a| a.agent_id == id) {
            if a.session_id == session_id {
                a.state = AgentConnectionState::Offline;
                a.last_error = error.into();
                a.session_id = 0;
            }
        }
    }

    pub fn set_error(&mut self, id: &str, session_id: u64, error: &str) {
        if let Some(a) = self.agents.iter_mut().find(|a| a.agent_id == id) {
            if session_id == 0 || a.session_id == session_id {
                a.last_error = error.into();
                if a.state == AgentConnectionState::Online {
                    a.state = AgentConnectionState::Error;
                }
            }
        }
    }

    pub fn online_count(&self) -> usize {
        self.agents.iter().filter(|a| a.state == AgentConnectionState::Online).count()
    }

    pub fn clear(&mut self) {
        self.agents.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: &str, session: u64) -> AgentRecord {
        let mut r = AgentRecord::new(id, id);
        r.state = AgentConnectionState::Online;
        r.session_id = session;
        r
    }

    #[test]
    fn reconnect_updates_without_duplicate() {
        let mut reg = AgentRegistry::default();
        reg.upsert(rec("a", 1));
        reg.upsert(rec("a", 2));
        assert_eq!(reg.agents().len(), 1);
        assert_eq!(reg.agents()[0].session_id, 2);
        assert_eq!(reg.online_count(), 1);
    }

    #[test]
    fn late_offline_of_old_session_is_ignored() {
        let mut reg = AgentRegistry::default();
        reg.upsert(rec("a", 2));
        reg.offline("a", 1, "old");
        assert_eq!(reg.agents()[0].state, AgentConnectionState::Online);
        reg.offline("a", 2, "lost");
        assert_eq!(reg.agents()[0].state, AgentConnectionState::Offline);
        assert_eq!(reg.agents()[0].last_error, "lost");
    }

    #[test]
    fn multiple_agents_are_kept() {
        let mut reg = AgentRegistry::default();
        reg.upsert(rec("a", 1));
        reg.upsert(rec("b", 2));
        assert_eq!(reg.agents().len(), 2);
        assert_eq!(reg.online_count(), 2);
    }
}

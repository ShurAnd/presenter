//! Реестр устройств в GUI-потоке. Идентификатор устройства (AgentId) не зависит
//! от сетевой сессии: переподключение обновляет запись, а запоздалые события
//! старой сессии не должны переводить новую в Offline.

use super::protocol::AgentCapabilities;
use std::time::Instant;

/// Разумный верхний предел известных устройств: значительно выше целевых десяти,
/// но память не растёт бесконечно. Активные записи при вытеснении не удаляются.
pub const MAX_KNOWN_AGENTS: usize = 512;
/// Сколько последних отказов хранит интерфейс Controller.
pub const MAX_REJECTIONS: usize = 50;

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

#[derive(Clone, Debug, PartialEq)]
pub struct AgentRecord {
    pub agent_id: String,
    pub name: String,
    pub address: String,
    pub app_version: String,
    pub protocol_version: u32,
    pub capabilities: AgentCapabilities,
    /// Сохранённое Agent preference; старые Hello означают Native.
    pub preferred_display_mode: presentator_core::material::DisplayMode,
    pub state: AgentConnectionState,
    pub connected_at: Option<Instant>,
    pub last_seen: Option<Instant>,
    pub last_heartbeat: Option<Instant>,
    pub last_error: String,
    pub session_id: u64,
    pub ping_ms: Option<u64>,
    pub last_command: Option<u64>,
    pub last_result: String,
    /// Сведения из Hello: компьютер, ОС, архитектура, основной экран.
    pub computer: String,
    pub os_version: String,
    pub arch: String,
    pub primary_screen: String,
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
            preferred_display_mode: presentator_core::material::DisplayMode::Native,
            state: AgentConnectionState::Offline,
            connected_at: None,
            last_seen: None,
            last_heartbeat: None,
            last_error: String::new(),
            session_id: 0,
            ping_ms: None,
            last_command: None,
            last_result: String::new(),
            computer: String::new(),
            os_version: String::new(),
            arch: String::new(),
            primary_screen: String::new(),
        }
    }

    pub fn short_id(&self) -> String {
        self.agent_id.chars().take(8).collect()
    }
}

/// Неудачная попытка подключения не должна менять данные активной сессии.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // Внутренняя ограниченная история для диагностики, не показывается в UI.
pub struct Rejection {
    pub agent_id: String,
    pub name: String,
    pub address: String,
    pub reason: String,
    pub at: Instant,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentRegistry {
    agents: Vec<AgentRecord>,
    rejections: Vec<Rejection>,
}

impl AgentRegistry {
    pub fn agents(&self) -> &[AgentRecord] {
        &self.agents
    }

    #[allow(dead_code)] // История отказов хранится для журнала/будущей диагностики.
    pub fn rejections(&self) -> &[Rejection] {
        &self.rejections
    }

    pub fn get(&self, id: &str) -> Option<&AgentRecord> {
        self.agents.iter().find(|a| a.agent_id == id)
    }

    pub fn remove(&mut self, id: &str) {
        self.agents.retain(|a| a.agent_id != id);
    }

    pub fn rename(&mut self, id: &str, name: &str) {
        if let Some(a) = self.agents.iter_mut().find(|a| a.agent_id == id) {
            a.name = name.into();
        }
    }

    /// Новая сессия того же AgentId обновляет запись, а не добавляет дубликат.
    pub fn upsert(&mut self, record: AgentRecord) {
        if let Some(slot) = self.agents.iter_mut().find(|a| a.agent_id == record.agent_id) {
            *slot = record;
        } else {
            if self.agents.len() >= MAX_KNOWN_AGENTS {
                self.evict_one();
            }
            self.agents.push(record);
        }
        self.agents.sort_by_key(|a| a.name.to_lowercase());
    }

    /// Освободить место: удаляем самую старую неактивную запись. Активные
    /// (Online) не вытесняются; если все активны, реестр остаётся переполненным
    /// на одну запись, но контроллер и так ограничивает число сессий.
    fn evict_one(&mut self) {
        if let Some((idx, _)) = self
            .agents
            .iter()
            .enumerate()
            .filter(|(_, a)| a.state != AgentConnectionState::Online)
            .min_by_key(|(_, a)| a.last_seen.or(a.connected_at).unwrap_or(Instant::now()))
        {
            self.agents.remove(idx);
        }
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

    /// Отказ второго подключения с тем же AgentId. Если запись уже Online,
    /// её состояние, сессия и результаты не меняются — отказ виден отдельно.
    fn push_rejection(&mut self, agent_id: &str, name: &str, address: &str, reason: &str) {
        if self.rejections.len() >= MAX_REJECTIONS {
            self.rejections.remove(0);
        }
        self.rejections.push(Rejection {
            agent_id: agent_id.into(),
            name: name.into(),
            address: address.into(),
            reason: reason.into(),
            at: Instant::now(),
        });
    }

    /// Только диагностическая история, без появления отклонённого устройства
    /// в оперативном списке Controller.
    pub fn note_rejection_history(&mut self, agent_id: &str, name: &str, address: &str, reason: &str) {
        self.push_rejection(agent_id, name, address, reason);
    }

    #[allow(dead_code)] // Полная запись отказа сохранена для будущей диагностики; UI использует history-only.
    pub fn note_rejection(&mut self, agent_id: &str, name: &str, address: &str, reason: &str, incompatible: bool) {
        self.push_rejection(agent_id, name, address, reason);
        match self.agents.iter_mut().find(|a| a.agent_id == agent_id) {
            Some(a) if a.state == AgentConnectionState::Online => {}
            Some(a) => {
                a.last_error = reason.into();
                a.state = if incompatible { AgentConnectionState::Incompatible } else { AgentConnectionState::Error };
            }
            None => {
                let mut rec = AgentRecord::new(agent_id, name);
                rec.address = address.into();
                rec.last_error = reason.into();
                rec.state = if incompatible { AgentConnectionState::Incompatible } else { AgentConnectionState::Error };
                self.upsert(rec);
            }
        }
    }

    /// Результат команды применяется только к своей сессии. Возвращает false,
    /// если событие устарело и запись не тронута.
    pub fn apply_result(
        &mut self,
        id: &str,
        session_id: u64,
        command_id: u64,
        text: &str,
        outcome: super::protocol::CommandOutcome,
        rtt_ms: Option<u64>,
    ) -> bool {
        if session_id == 0 {
            // Синтетический ответ (офлайн/очередь переполнена) не доказывает
            // активность удалённой стороны.
            return false;
        }
        let Some(a) = self.agents.iter_mut().find(|a| a.agent_id == id) else { return false };
        if a.session_id != session_id {
            return false;
        }
        a.last_result = text.chars().take(512).collect();
        a.last_command = Some(command_id);
        a.last_seen = Some(Instant::now());
        if outcome == super::protocol::CommandOutcome::Ok {
            a.ping_ms = rtt_ms;
        }
        if outcome == super::protocol::CommandOutcome::Offline {
            a.state = AgentConnectionState::Offline;
        }
        true
    }

    pub fn online_count(&self) -> usize {
        self.agents.iter().filter(|a| a.state == AgentConnectionState::Online).count()
    }

    /// Отметка активности применяется только к своей активной сессии.
    pub fn apply_activity(&mut self, id: &str, session_id: u64, heartbeat: bool) -> bool {
        let Some(a) = self.agents.iter_mut().find(|a| a.agent_id == id) else { return false };
        if a.state != AgentConnectionState::Online || a.session_id != session_id {
            return false;
        }
        let now = Instant::now();
        a.last_seen = Some(now);
        if heartbeat {
            a.last_heartbeat = Some(now);
        }
        true
    }

    /// Все записи в Offline (остановка сервера), активные сессии сбрасываются.
    pub fn mark_all_offline(&mut self, error: &str) {
        for a in &mut self.agents {
            if a.state == AgentConnectionState::Online {
                a.state = AgentConnectionState::Offline;
                a.session_id = 0;
                a.last_error = error.into();
            }
        }
    }

    /// Заменить реестр авторитетным снимком Controller. История отказов
    /// сохраняется отдельно; устаревшие события сюда уже не примешиваются.
    pub fn reconcile(&mut self, mut records: Vec<AgentRecord>) {
        records.sort_by_key(|a| a.name.to_lowercase());
        while records.len() > MAX_KNOWN_AGENTS {
            let victim = records
                .iter()
                .enumerate()
                .filter(|(_, a)| a.state != AgentConnectionState::Online)
                .min_by_key(|(_, a)| a.last_seen.or(a.connected_at).unwrap_or(Instant::now()))
                .map(|(i, _)| i);
            match victim {
                Some(i) => {
                    records.remove(i);
                }
                None => break,
            }
        }
        self.agents = records;
    }

    pub fn clear(&mut self) {
        self.agents.clear();
        self.rejections.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::CommandOutcome;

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

    #[test]
    fn duplicate_rejection_does_not_damage_online_record() {
        let mut reg = AgentRegistry::default();
        let mut first = rec("a", 7);
        first.last_result = "новый результат".into();
        reg.upsert(first);
        reg.note_rejection("a", "Второй", "127.0.0.1:2", "AgentId уже подключён", false);
        let a = reg.get("a").unwrap();
        assert_eq!(a.state, AgentConnectionState::Online);
        assert_eq!(a.session_id, 7);
        assert_eq!(a.last_result, "новый результат");
        assert_eq!(reg.rejections().len(), 1);
    }

    #[test]
    fn stale_result_does_not_touch_new_session() {
        let mut reg = AgentRegistry::default();
        reg.upsert(rec("a", 2));
        assert!(!reg.apply_result("a", 1, 10, "старый", CommandOutcome::Ok, Some(5)));
        assert_eq!(reg.get("a").unwrap().last_result, "");
        assert!(reg.apply_result("a", 2, 11, "новый", CommandOutcome::Ok, Some(7)));
        assert_eq!(reg.get("a").unwrap().last_result, "новый");
        assert_eq!(reg.get("a").unwrap().ping_ms, Some(7));
    }

    #[test]
    fn late_activity_does_not_return_offline_agent_online() {
        let mut reg = AgentRegistry::default();
        reg.upsert(rec("a", 2));
        reg.offline("a", 2, "manual");
        assert!(!reg.apply_activity("a", 2, true));
        assert_eq!(reg.get("a").unwrap().state, AgentConnectionState::Offline);
        assert_eq!(reg.get("a").unwrap().session_id, 0);
        assert!(!reg.apply_activity("a", 1, false));
        assert_eq!(reg.get("a").unwrap().state, AgentConnectionState::Offline);
    }

    #[test]
    fn rejection_history_is_bounded() {
        let mut reg = AgentRegistry::default();
        for i in 0..(MAX_REJECTIONS + 20) {
            reg.note_rejection(&format!("id-{i}"), "x", "a", "r", false);
        }
        assert_eq!(reg.rejections().len(), MAX_REJECTIONS);
    }

    #[test]
    fn known_agents_do_not_grow_without_bound_and_keep_online() {
        let mut reg = AgentRegistry::default();
        let mut online = rec("active", 1);
        online.name = "000 active".into();
        reg.upsert(online);
        for i in 0..(MAX_KNOWN_AGENTS + 50) {
            let mut r = AgentRecord::new(&format!("old-{i}"), &format!("old-{i:05}"));
            r.state = AgentConnectionState::Offline;
            r.last_seen = Some(Instant::now());
            reg.upsert(r);
        }
        assert!(reg.agents().len() <= MAX_KNOWN_AGENTS);
        assert!(reg.get("active").is_some(), "активная запись не вытесняется");
    }
}

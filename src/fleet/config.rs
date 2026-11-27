//! Настройки подсистемы агентов — отдельный файл `fleet_settings.json`.
//! Классический `presentator_settings.json` не меняется, поэтому Classic
//! продолжает работать со старыми конфигурациями. Секреты хранятся только как
//! DPAPI-blob (base64), открытый текст живёт лишь в памяти формы.

use super::auth;
use super::protocol::DEFAULT_PORT;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FleetConfig {
    pub controller: ControllerSettings,
    pub agent: AgentSettings,
}

impl Default for FleetConfig {
    fn default() -> Self {
        Self { controller: ControllerSettings::default(), agent: AgentSettings::default() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ControllerSettings {
    /// Интерфейс прослушивания. Пусто — все интерфейсы.
    pub listen: String,
    pub port: u16,
    /// DPAPI-blob секрета подключения.
    pub secret_blob: Option<String>,
}

impl Default for ControllerSettings {
    fn default() -> Self {
        Self { listen: String::new(), port: DEFAULT_PORT, secret_blob: None }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    pub server: String,
    pub port: u16,
    pub name: String,
    /// Постоянный идентификатор; создаётся один раз и хранится между запусками.
    pub agent_id: String,
    /// DPAPI-blob секрета подключения.
    pub secret_blob: Option<String>,
    pub auto_reconnect: bool,
    pub heartbeat_secs: u64,
    pub command_timeout_secs: u64,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            server: String::new(),
            port: DEFAULT_PORT,
            name: String::new(),
            agent_id: String::new(),
            secret_blob: None,
            auto_reconnect: true,
            heartbeat_secs: 5,
            command_timeout_secs: 6,
        }
    }
}

impl FleetConfig {
    /// Создать AgentId при первой настройке. Возвращает true, если поле изменилось.
    pub fn ensure_agent_id(&mut self) -> bool {
        if self.agent.agent_id.trim().is_empty() {
            self.agent.agent_id = auth::generate_agent_id();
            return true;
        }
        false
    }

    /// Значения из файла с проверкой диапазонов.
    pub fn sane(mut self) -> Self {
        if self.controller.port == 0 {
            self.controller.port = DEFAULT_PORT;
        }
        if self.agent.port == 0 {
            self.agent.port = DEFAULT_PORT;
        }
        self.agent.heartbeat_secs = self.agent.heartbeat_secs.clamp(2, 60);
        self.agent.command_timeout_secs = self.agent.command_timeout_secs.clamp(2, 60);
        self
    }
}

pub fn settings_path() -> PathBuf {
    crate::config_path()
        .parent()
        .map(|p| p.join("fleet_settings.json"))
        .unwrap_or_else(|| crate::app_dir().join("fleet_settings.json"))
}

pub fn load_from(path: &std::path::Path) -> FleetConfig {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<FleetConfig>(&s).ok())
        .map(FleetConfig::sane)
        .unwrap_or_default()
}

#[allow(dead_code)] // удобная точка для будущих режимов; сейчас путь задаётся явно
pub fn load() -> FleetConfig {
    load_from(&settings_path())
}

pub fn save_to(path: &std::path::Path, cfg: &FleetConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("не удалось создать папку настроек: {e}"))?;
    }
    crate::config::write_atomic(path, &text).map_err(|e| e.to_string())
}

pub fn save(cfg: &FleetConfig) -> Result<(), String> {
    save_to(&settings_path(), cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_do_not_touch_classic_config() {
        let cfg = FleetConfig::default();
        assert_eq!(cfg.controller.port, DEFAULT_PORT);
        assert_eq!(cfg.agent.port, DEFAULT_PORT);
        assert!(!cfg.controller.listen.contains("14999"));
        assert_ne!(cfg.controller.port, 14999);
    }

    #[test]
    fn roundtrip_and_agent_id_is_stable() {
        let dir = std::env::temp_dir().join(format!("presentator_fleet_cfg_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");
        let mut cfg = FleetConfig::default();
        assert!(cfg.ensure_agent_id());
        cfg.agent.name = "Планшет 01".into();
        cfg.agent.server = "192.0.2.100".into();
        save_to(&path, &cfg).unwrap();
        let loaded = load_from(&path);
        assert_eq!(loaded.agent.agent_id, cfg.agent.agent_id);
        assert_eq!(loaded.agent.name, "Планшет 01");
        let mut again = loaded;
        assert!(!again.ensure_agent_id(), "AgentId не меняется между запусками");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

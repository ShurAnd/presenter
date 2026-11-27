//! Настройки подсистемы агентов — отдельный файл `fleet_settings.json`.
//! Классический `presentator_settings.json` не меняется, поэтому Classic
//! продолжает работать со старыми конфигурациями. Секреты хранятся только как
//! DPAPI-blob (base64), открытый текст живёт лишь в памяти формы.

use super::auth;
use super::protocol::DEFAULT_PORT;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FleetConfig {
    pub controller: ControllerSettings,
    pub agent: AgentSettings,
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

/// Какой раздел общего файла имеет право менять процесс. Один атомарный rename
/// не спасает от потери изменений другого процесса: нужен read-modify-write
/// под межпроцессной блокировкой.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FleetSection {
    Controller,
    Agent,
    Both,
}

/// Сохранить только свой раздел, не затирая параллельно изменённый чужой.
/// Старый `fleet_settings.json` с обоими разделами читается и мигрирует
/// естественным образом; AgentId и DPAPI-blob не теряются.
pub fn save_section(path: &std::path::Path, cfg: &FleetConfig, section: FleetSection) -> Result<(), String> {
    let _lock = crate::lockfile::FileLock::acquire(path)?;
    let mut disk = load_from(path);
    match section {
        FleetSection::Controller => disk.controller = cfg.controller.clone(),
        FleetSection::Agent => disk.agent = cfg.agent.clone(),
        FleetSection::Both => disk = cfg.clone(),
    }
    // AgentId — постоянный идентификатор; если его ещё нет, создаём один раз.
    if section != FleetSection::Controller {
        disk.ensure_agent_id();
    }
    if section == FleetSection::Both && disk.agent.agent_id.is_empty() {
        disk.agent.agent_id = cfg.agent.agent_id.clone();
    }
    save_to(path, &disk)
}

/// Настройки лабораторного профиля при первом создании: Controller слушает
/// только loopback, Agent подключается к loopback. Уже существующие настройки
/// (в том числе рабочего профиля) никогда не переписываются.
pub fn load_for_profile(path: &std::path::Path, controller_mode: bool) -> FleetConfig {
    let existed = path.exists();
    let mut cfg = load_from(path);
    if !existed && crate::profile::is_active() {
        if controller_mode {
            cfg.agent.server = "127.0.0.1".into();
            cfg.controller.listen = "127.0.0.1".into();
            cfg.controller.port = DEFAULT_PORT;
        } else {
            cfg.agent.server = "127.0.0.1".into();
            cfg.agent.port = DEFAULT_PORT;
        }
    }
    cfg
}

#[allow(dead_code)] // удобная точка для тестов и ручных операций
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

    #[test]
    fn controller_and_agent_sections_do_not_overwrite_each_other() {
        let dir = std::env::temp_dir().join(format!("presentator_fleet_sections_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");

        let mut controller = FleetConfig::default();
        controller.controller.listen = "127.0.0.1".into();
        controller.controller.port = 15901;
        controller.controller.secret_blob = Some("dpapi-controller".into());
        save_section(&path, &controller, FleetSection::Controller).unwrap();

        // Второй процесс пишет только свой раздел, не читая чужой в память.
        let mut agent = FleetConfig::default();
        agent.agent.name = "Тестовый агент 01".into();
        agent.agent.agent_id = "agent-fixed-id".into();
        agent.agent.secret_blob = Some("dpapi-agent".into());
        save_section(&path, &agent, FleetSection::Agent).unwrap();

        let disk = load_from(&path);
        assert_eq!(disk.controller.listen, "127.0.0.1");
        assert_eq!(disk.controller.port, 15901);
        assert_eq!(disk.controller.secret_blob.as_deref(), Some("dpapi-controller"));
        assert_eq!(disk.agent.agent_id, "agent-fixed-id");
        assert_eq!(disk.agent.secret_blob.as_deref(), Some("dpapi-agent"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_section_writes_keep_both_sections() {
        let dir = std::env::temp_dir().join(format!("presentator_fleet_concurrent_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let (p1, p2, b1, b2) = (path.clone(), path.clone(), barrier.clone(), barrier.clone());
        let controller = std::thread::spawn(move || {
            b1.wait();
            for i in 0..20 {
                let mut cfg = FleetConfig::default();
                cfg.controller.port = 16000 + i;
                cfg.controller.secret_blob = Some("controller-dpapi".into());
                save_section(&p1, &cfg, FleetSection::Controller).unwrap();
            }
        });
        let agent = std::thread::spawn(move || {
            b2.wait();
            for i in 0..20 {
                let mut cfg = FleetConfig::default();
                cfg.agent.agent_id = "concurrent-agent-id".into();
                cfg.agent.name = format!("Агент {i}");
                cfg.agent.secret_blob = Some("agent-dpapi".into());
                save_section(&p2, &cfg, FleetSection::Agent).unwrap();
            }
        });
        controller.join().unwrap();
        agent.join().unwrap();
        let disk = load_from(&path);
        assert_eq!(disk.controller.port, 16019, "раздел Controller не потерян");
        assert_eq!(disk.controller.secret_blob.as_deref(), Some("controller-dpapi"));
        assert_eq!(disk.agent.agent_id, "concurrent-agent-id", "раздел Agent не потерян");
        assert_eq!(disk.agent.secret_blob.as_deref(), Some("agent-dpapi"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_both_section_file_is_read_and_migrates() {
        let dir = std::env::temp_dir().join(format!("presentator_fleet_legacy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");
        std::fs::write(
            &path,
            r#"{"controller":{"listen":"","port":15900,"secret_blob":"old-controller"},"agent":{"server":"10.0.0.1","port":15900,"name":"Старый","agent_id":"legacy-id","secret_blob":"old-agent","auto_reconnect":true,"heartbeat_secs":5,"command_timeout_secs":6}}"#,
        )
        .unwrap();
        let mut disk = load_from(&path);
        assert_eq!(disk.agent.agent_id, "legacy-id");
        assert_eq!(disk.agent.secret_blob.as_deref(), Some("old-agent"));
        disk.controller.port = 15910;
        save_section(&path, &disk, FleetSection::Controller).unwrap();
        let again = load_from(&path);
        assert_eq!(again.agent.agent_id, "legacy-id", "миграция не теряет AgentId");
        assert_eq!(again.agent.secret_blob.as_deref(), Some("old-agent"), "DPAPI-секрет сохранён");
        assert_eq!(again.controller.port, 15910);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

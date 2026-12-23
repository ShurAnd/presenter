//! Настройки подсистемы агентов — отдельный файл `fleet_settings.json`.
//! Классический `presentator_settings.json` не меняется, поэтому Classic
//! продолжает работать со старыми конфигурациями. Секреты хранятся только как
//! DPAPI-blob (base64), открытый текст живёт лишь в памяти формы.

use super::auth;
use super::protocol::DEFAULT_PORT;
use presentator_core::SecretProtector;
use presentator_storage::ports::FileLockProvider;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn manual_approval_missing() -> Option<bool> {
    None
}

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
    /// DPAPI-blob устаревшего общего секрета. Не используется для авторизации.
    pub secret_blob: Option<String>,
    /// Глобальная политика Controller. `None` в старом файле означает
    /// «не задана»: при миграции она выводится из ранее выпущенных приглашений.
    #[serde(default = "manual_approval_missing")]
    pub manual_approval: Option<bool>,
    /// 0 — бессрочный сертификат; иначе 1, 5 или 10 лет.
    pub certificate_validity_years: u32,
    /// Диагностический стенд: не отвечать на heartbeat (проверка hung server).
    #[serde(default, skip_serializing)]
    pub suppress_heartbeat_ack: bool,
    /// 7.6.4.3: одновременно передаваемых файлов на Agent (1–4).
    #[serde(default = "default_parallel_transfers")]
    pub max_parallel_transfers: u8,
    /// 7.6.4.3: общий лимит скорости всех файловых передач Controller в
    /// мегабитах в секунду. 0 — без дополнительного ограничения.
    #[serde(default)]
    pub transfer_rate_limit_mbit: u32,
}

fn default_parallel_transfers() -> u8 {
    4
}

impl Default for ControllerSettings {
    fn default() -> Self {
        Self {
            listen: String::new(),
            port: DEFAULT_PORT,
            secret_blob: None,
            manual_approval: Some(false),
            certificate_validity_years: 0,
            suppress_heartbeat_ack: false,
            max_parallel_transfers: 4,
            transfer_rate_limit_mbit: 0,
        }
    }
}

impl ControllerSettings {
    pub fn manual_approval(&self) -> bool {
        self.manual_approval.unwrap_or(false)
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
    /// Устаревший общий секрет предыдущих этапов. Для авторизации не используется.
    pub secret_blob: Option<String>,
    /// Controller, которому доверяет Agent.
    pub controller_id: String,
    pub controller_name: String,
    /// Публичный сертификат Controller (DER, base64) и его SHA-256.
    pub certificate_der_base64: Option<String>,
    pub certificate_sha256: String,
    pub certificate_not_after: String,
    /// Текущее/последнее приглашение.
    pub enrollment_id: String,
    pub enrollment_token_blob: Option<String>,
    /// `None` — бессрочное приглашение.
    pub enrollment_expires_at: Option<u64>,
    pub enrollment_require_approval: bool,
    /// Индивидуальный долговременный секрет Agent (DPAPI).
    pub agent_secret_blob: Option<String>,
    /// Индивидуальное доверие уже подтверждено Controller. Для старых профилей
    /// выводится при загрузке из наличия секрета и отсутствия токена.
    pub trusted: bool,
    pub auto_reconnect: bool,
    /// Предпочтение следующего PPTX показа; старый Raster читается как PSE.
    #[serde(deserialize_with = "presentator_core::material::deserialize_saved_display_mode")]
    pub pptx_display_mode: presentator_core::material::DisplayMode,
    pub heartbeat_secs: u64,
    pub command_timeout_secs: u64,
    /// Путь к fleet_settings.json этого процесса. Не сериализуется; нужен
    /// сетевому клиенту для надёжного сохранения секрета до регистрации.
    #[serde(skip)]
    pub source_path: Option<PathBuf>,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            server: String::new(),
            port: DEFAULT_PORT,
            name: String::new(),
            agent_id: String::new(),
            secret_blob: None,
            controller_id: String::new(),
            controller_name: String::new(),
            certificate_der_base64: None,
            certificate_sha256: String::new(),
            certificate_not_after: String::new(),
            enrollment_id: String::new(),
            enrollment_token_blob: None,
            enrollment_expires_at: None,
            enrollment_require_approval: false,
            agent_secret_blob: None,
            trusted: false,
            auto_reconnect: true,
            pptx_display_mode: presentator_core::material::DisplayMode::Pse,
            heartbeat_secs: 5,
            command_timeout_secs: 6,
            source_path: None,
        }
    }
}

impl AgentSettings {
    pub fn certificate_der(&self) -> Option<Vec<u8>> {
        use base64::Engine as _;
        let b64 = self.certificate_der_base64.as_deref()?;
        base64::engine::general_purpose::STANDARD.decode(b64.as_bytes()).ok()
    }

    pub fn agent_secret(&self, secrets: &dyn SecretProtector) -> Option<String> {
        let blob = self.agent_secret_blob.as_deref()?;
        secrets.unprotect(blob).ok()
    }

    pub fn enrollment_token(&self, secrets: &dyn SecretProtector) -> Option<String> {
        let blob = self.enrollment_token_blob.as_deref()?;
        secrets.unprotect(blob).ok()
    }

    /// Готов ли профиль к WSS-подключению (есть закреплённый сертификат).
    pub fn has_pinned_controller(&self) -> bool {
        self.certificate_der().is_some()
            && self.certificate_sha256.len() == 64
            && !self.controller_id.is_empty()
            && !self.server.trim().is_empty()
            && self.port != 0
    }

    /// Миграция профилей этапа 2: токен там уже удалялся после регистрации,
    /// поэтому наличие секрета без токена означает подтверждённое доверие.
    fn migrate_trust(&mut self) {
        if !self.trusted
            && self.agent_secret_blob.is_some()
            && self.enrollment_token_blob.is_none()
            && !self.controller_id.is_empty()
        {
            self.trusted = true;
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
        if !matches!(self.controller.certificate_validity_years, 0 | 1 | 5 | 10) {
            self.controller.certificate_validity_years = 0;
        }
        self.controller.max_parallel_transfers = self.controller.max_parallel_transfers.clamp(1, 4);
        self.controller.transfer_rate_limit_mbit = self.controller.transfer_rate_limit_mbit.min(100_000);
        self.agent.migrate_trust();
        self
    }
}

pub fn load_from(path: &std::path::Path) -> FleetConfig {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<FleetConfig>(&s).ok())
        .map(FleetConfig::sane)
        .unwrap_or_default()
}

pub fn save_to(path: &std::path::Path, cfg: &FleetConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("не удалось создать папку настроек: {e}"))?;
    }
    presentator_storage::config::write_atomic(path, &text).map_err(|e| e.to_string())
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
pub fn save_section(
    path: &std::path::Path,
    cfg: &FleetConfig,
    section: FleetSection,
    locks: &dyn FileLockProvider,
) -> Result<(), String> {
    let _lock = locks.acquire(path)?;
    let mut disk = load_from(path);
    match section {
        FleetSection::Controller => disk.controller = cfg.controller.clone(),
        FleetSection::Agent => {
            // Индивидуальный секрет и состояние доверия принадлежат сетевому
            // клиенту. Обычное сохранение пользовательских настроек не должно
            // перезаписывать их устаревшей GUI-копией.
            let secret = disk.agent.agent_secret_blob.clone();
            let trusted = disk.agent.trusted;
            disk.agent = cfg.agent.clone();
            disk.agent.agent_secret_blob = secret;
            disk.agent.trusted = trusted;
        }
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

/// Точечно обновить Agent-профиль, не перезаписывая более свежие поля,
/// которые мог изменить GUI. Используется сетевым клиентом при сохранении
/// нового индивидуального секрета/состояния доверия.
fn update_agent_file(
    path: &std::path::Path,
    locks: &dyn FileLockProvider,
    f: impl FnOnce(&mut AgentSettings),
) -> Result<(), String> {
    let _lock = locks.acquire(path)?;
    let mut disk = load_from(path);
    f(&mut disk.agent);
    save_to(path, &disk)
}

pub fn persist_agent_secret(
    path: &std::path::Path,
    secret_blob: &str,
    trusted: bool,
    controller_id: &str,
    locks: &dyn FileLockProvider,
) -> Result<(), String> {
    let _lock = locks.acquire(path)?;
    let mut disk = load_from(path);
    if !disk.agent.controller_id.is_empty() && disk.agent.controller_id != controller_id {
        return Err("сохранённый секрет принадлежит другому ControllerId".into());
    }
    if disk.agent.controller_id.is_empty() {
        disk.agent.controller_id = controller_id.to_string();
    }
    disk.agent.agent_secret_blob = Some(secret_blob.to_string());
    disk.agent.secret_blob = None;
    disk.agent.trusted = trusted;
    save_to(path, &disk)
}

/// Явно записать Agent-раздел вместе с секретом/доверием. Используется только
/// импортом нового файла и первичной подготовкой профиля.
pub fn save_agent_with_secrets(
    path: &std::path::Path,
    cfg: &FleetConfig,
    locks: &dyn FileLockProvider,
) -> Result<(), String> {
    let _lock = locks.acquire(path)?;
    let mut disk = load_from(path);
    disk.agent = cfg.agent.clone();
    save_to(path, &disk)
}

pub fn persist_agent_trusted(
    path: &std::path::Path,
    trusted: bool,
    locks: &dyn FileLockProvider,
) -> Result<(), String> {
    update_agent_file(path, locks, |agent| agent.trusted = trusted)
}

/// Настройки лабораторного профиля при первом создании: Controller слушает
/// только loopback, Agent подключается к loopback. Уже существующие настройки
/// (в том числе рабочего профиля) никогда не переписываются.
pub fn load_for_profile(
    path: &std::path::Path,
    controller_mode: bool,
    isolated_profile: bool,
) -> FleetConfig {
    let existed = path.exists();
    let mut cfg = load_from(path);
    if !existed && isolated_profile {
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
        save_section(&path, &controller, FleetSection::Controller, &presentator_platform_windows::WindowsFileLockProvider).unwrap();

        // Второй процесс пишет только свой раздел, не читая чужой в память.
        let mut agent = FleetConfig::default();
        agent.agent.name = "Тестовый агент 01".into();
        agent.agent.agent_id = "agent-fixed-id".into();
        agent.agent.secret_blob = Some("dpapi-agent".into());
        save_section(&path, &agent, FleetSection::Agent, &presentator_platform_windows::WindowsFileLockProvider).unwrap();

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
                save_section(&p1, &cfg, FleetSection::Controller, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
            }
        });
        let agent = std::thread::spawn(move || {
            b2.wait();
            for i in 0..20 {
                let mut cfg = FleetConfig::default();
                cfg.agent.agent_id = "concurrent-agent-id".into();
                cfg.agent.name = format!("Агент {i}");
                cfg.agent.secret_blob = Some("agent-dpapi".into());
                save_section(&p2, &cfg, FleetSection::Agent, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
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
    fn normal_agent_save_does_not_overwrite_network_owned_secret() {
        let dir = std::env::temp_dir().join(format!("presentator_fleet_authoritative_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");
        let mut cfg = FleetConfig::default();
        cfg.agent.controller_id = "controller-1".into();
        cfg.agent.name = "Old name".into();
        cfg.agent.agent_secret_blob = Some("stale-A".into());
        cfg.agent.enrollment_token_blob = Some("dpapi-token".into());
        cfg.agent.trusted = true;
        save_to(&path, &cfg).unwrap();
        // Сетевой клиент сохранил новый секрет B; GUI-событие потеряно.
        persist_agent_secret(&path, "new-B", false, "controller-1", &presentator_platform_windows::WindowsFileLockProvider).unwrap();
        // GUI сохраняет устаревшую копию с другим именем и старым секретом.
        let mut gui = load_from(&path);
        gui.agent.name = "New name".into();
        gui.agent.agent_secret_blob = Some("stale-A".into());
        gui.agent.trusted = true;
        save_section(&path, &gui, FleetSection::Agent, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
        let disk = load_from(&path);
        assert_eq!(disk.agent.name, "New name", "пользовательские настройки сохранены");
        assert_eq!(disk.agent.agent_secret_blob.as_deref(), Some("new-B"), "секрет B не перезаписан");
        assert!(!disk.agent.trusted, "устаревшее trusted не перезаписало диск");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_agent_secret_preserves_other_fresh_fields() {
        let dir = std::env::temp_dir().join(format!("presentator_fleet_persist_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");
        let mut cfg = FleetConfig::default();
        cfg.agent.name = "Планшет".into();
        cfg.agent.server = "192.0.2.10".into();
        cfg.agent.enrollment_id = "invite-1".into();
        cfg.agent.enrollment_token_blob = Some("dpapi-token".into());
        save_to(&path, &cfg).unwrap();
        persist_agent_secret(&path, "dpapi-new-secret", false, &cfg.agent.controller_id, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
        let disk = load_from(&path);
        assert_eq!(disk.agent.name, "Планшет");
        assert_eq!(disk.agent.server, "192.0.2.10");
        assert_eq!(disk.agent.enrollment_id, "invite-1");
        assert_eq!(disk.agent.enrollment_token_blob.as_deref(), Some("dpapi-token"));
        assert_eq!(disk.agent.agent_secret_blob.as_deref(), Some("dpapi-new-secret"));
        assert!(!disk.agent.trusted);
        persist_agent_trusted(&path, true, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
        assert!(load_from(&path).agent.trusted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_agent_secret_write_error_is_reported() {
        let dir = std::env::temp_dir().join(format!("presentator_fleet_persist_err_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, b"not a directory").unwrap();
        assert!(persist_agent_secret(&blocker.join("fleet_settings.json"), "blob", false, "controller-1", &presentator_platform_windows::WindowsFileLockProvider).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agent_profile_is_inferred_trusted_and_new_defaults_are_auto() {
        let dir = std::env::temp_dir().join(format!("presentator_fleet_trusted_migrate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");
        std::fs::write(
            &path,
            r#"{"controller":{"listen":"","port":15900},"agent":{"server":"10.0.0.1","port":15900,"agent_id":"legacy","controller_id":"c1","agent_secret_blob":"dpapi-secret","enrollment_expires_at":1760000000}}"#,
        )
        .unwrap();
        let cfg = load_from(&path);
        assert!(cfg.agent.trusted, "старый профиль с секретом без токена уже доверенный");
        assert_eq!(cfg.agent.enrollment_expires_at, Some(1760000000));
        assert_eq!(cfg.controller.manual_approval, None);
        assert_eq!(cfg.controller.certificate_validity_years, 0);
        let defaults = FleetConfig::default();
        assert_eq!(defaults.controller.manual_approval, Some(false));
        assert_eq!(defaults.agent.enrollment_expires_at, None);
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
        save_section(&path, &disk, FleetSection::Controller, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
        let again = load_from(&path);
        assert_eq!(again.agent.agent_id, "legacy-id", "миграция не теряет AgentId");
        assert_eq!(again.agent.secret_blob.as_deref(), Some("old-agent"), "DPAPI-секрет сохранён");
        assert_eq!(again.controller.port, 15910);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_display_mode_migrates_to_pse_without_resetting_agent_settings() {
        let dir = std::env::temp_dir().join(format!("presentator_display_mode_migration_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fleet_settings.json");
        for (saved, expected) in [
            ("native", presentator_core::material::DisplayMode::Native),
            ("pse", presentator_core::material::DisplayMode::Pse),
            ("raster", presentator_core::material::DisplayMode::Pse),
        ] {
            std::fs::write(&path, format!(
                r#"{{"agent":{{"name":"Сохранённое имя","agent_id":"agent-1","server":"127.0.0.1","port":15900,"pptx_display_mode":"{saved}"}}}}"#,
            )).unwrap();
            let config = load_from(&path);
            assert_eq!(config.agent.pptx_display_mode, expected);
            assert_eq!(config.agent.name, "Сохранённое имя");
            save_section(&path, &config, FleetSection::Agent, &presentator_platform_windows::WindowsFileLockProvider).unwrap();
            let again = load_from(&path);
            assert_eq!(again.agent.pptx_display_mode, expected, "миграция идемпотентна");
            assert_eq!(again.agent.agent_id, "agent-1");
        }
        assert_eq!(AgentSettings::default().pptx_display_mode, presentator_core::material::DisplayMode::Pse);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Подсистема агентов показа: управляющий сервер и агент. Полностью отдельная
//! от классического протокола Presentator (`net.rs`) и от Vinteo.
//!
//! Подключение нескольких Agent, HMAC-авторизация, heartbeat, переподключение,
//! диагностика, автоматическая передача файлов и удалённый PowerPoint.

pub mod agent;
pub mod auth;
pub mod config;
pub mod controller;
pub mod enrollment;
pub mod lab;
pub mod offline;
pub mod protocol;
pub mod recovery;
pub mod raster;
pub mod registry;
pub mod sync;
pub mod tls;
pub mod transfer;
pub mod trust;
#[cfg(test)]
mod tests;

pub use agent::{AgentEvent, AgentHandle, AgentLinkState};
pub use config::{AgentSettings, ControllerSettings, FleetConfig};
pub use controller::{ControllerHandle, FleetEvent};
pub use registry::AgentRegistry;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

use crate::fleet::tls::ControllerIdentity;

/// Режим запуска приложения.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AppMode {
    #[default]
    Controller,
    Agent,
}

impl AppMode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            // Совместимый устаревший алиас: отдельного режима Classic больше нет.
            "" | "classic" | "controller" => Ok(AppMode::Controller),
            "agent" => Ok(AppMode::Agent),
            other => Err(format!("неизвестный режим «{other}»: допустимы controller и agent")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AppMode::Controller => "controller",
            AppMode::Agent => "agent",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AppMode::Controller => "Controller — полный функционал Presentator и управление агентами",
            AppMode::Agent => "Agent — управляемое устройство",
        }
    }
}

/// Оперативное состояние управляющего сервера (соединения в JSON не пишутся).
pub struct ControllerUi {
    pub cfg: ControllerSettings,
    /// Thread-safe service handle. Application runtime получает его Arc-копию
    /// для reconcile/control results; владельцем registry остаётся runtime.
    pub handle: Option<Arc<ControllerHandle>>,
    /// Остановленные серверы, ещё освобождающие порт.
    pub closing: Vec<Arc<ControllerHandle>>,
    pub status: String,
    pub address: String,
    pub selected: HashSet<String>,
    /// Последний результат команды по AgentId.
    pub results: HashMap<String, String>,
    /// Локальный тестовый стенд: только процессы, созданные этим Controller.
    pub lab: lab::LabManager,
    pub lab_count: usize,
    /// Сколько агентов досоздать после события ServerStarted (автозапуск скрипта).
    pub lab_pending_spawn: usize,
    /// Фоновая подготовка/запуск: GUI не блокируется.
    pub lab_spawn_rx: Option<Receiver<Vec<lab::SpawnResult>>>,
    pub lab_spawn_pending: HashSet<String>,
    pub lab_spawn_cancel: Arc<AtomicBool>,
    /// Постоянная TLS-идентичность Controller и реестр доверия.
    pub identity: Option<ControllerIdentity>,
    pub identity_error: String,
    pub security: Option<Arc<trust::SecurityStore>>,
    pub security_error: String,
    pub security_message: String,
    pub export_name: String,
    pub export_address: String,
    pub export_invite_name: String,
    /// `None` — бессрочное приглашение.
    pub export_expiry_hours: Option<u64>,
    pub export_custom_days: u64,
    pub export_max: u32,
    pub export_loopback_ack: bool,
    pub pending_names: HashMap<String, String>,
    pub selected_pending: HashSet<String>,
    pub rename_names: HashMap<String, String>,
    pub delete_armed: Option<String>,
    pub control_pending: HashSet<String>,
    pub replace_identity_armed: bool,
    /// Менеджер автоматической передачи материалов (этап 3).
    pub sync: Option<sync::Handle>,
    /// Hash generation, зафиксированная в момент запуска sync-набора.
    /// Результат старого sync не может получить новую generation задним числом.
    pub sync_material_generations: HashMap<String, u64>,
    /// Остановленные менеджеры, ещё завершающие worker-потоки.
    pub sync_closing: Vec<Arc<AtomicBool>>,
    /// Последнее фактическое состояние PowerPoint по AgentId.
    pub presentations: HashMap<String, protocol::PresentationStatus>,
    /// Ожидания операций по `(AgentId, operation_id)`: несколько Close/Open
    /// одному Agent не перезаписывают операции и ошибки друг друга.
    pub pending_presentations: HashMap<(String, u64), PendingPresentation>,
    /// Последнее отправленное Agent состояние возможности возврата.
    pub return_states: HashMap<String, (u64, Option<protocol::ShowReturnState>)>,
    /// Последнее разосланное право председателя.
    pub chairman_states: HashMap<String, (u64, Option<protocol::ChairmanAuthorityState>)>,
    /// Доставка полномочий, ожидающая результата очереди сессии Agent.
    pub chairman_deliveries: HashMap<String, ChairmanDelivery>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingPresentationKind {
    Open,
    Close,
}

/// Ожидание подтверждения команды Controller; не является фактическим
/// состоянием Agent. Хранится отдельно от `presentations`.
#[derive(Clone, Debug)]
pub struct PendingPresentation {
    pub session_id: u64,
    pub operation_id: u64,
    pub show_id: u64,
    pub kind: PendingPresentationKind,
    pub accepted: bool,
    pub ack_deadline: Instant,
    pub result_deadline: Instant,
    pub error: Option<String>,
}

/// Ожидание результата постановки полномочий в очередь сессии Agent.
#[derive(Clone, Debug)]
pub struct ChairmanDelivery {
    pub session_id: u64,
    pub state: Option<protocol::ChairmanAuthorityState>,
    pub attempts: u8,
    pub retry_at: Instant,
}

impl Default for ControllerUi {
    fn default() -> Self {
        Self {
            cfg: ControllerSettings::default(),
            handle: None,
            closing: Vec::new(),
            status: "сервер не запущен".into(),
            address: String::new(),
            selected: HashSet::new(),
            results: HashMap::new(),
            lab: lab::LabManager::default(),
            lab_count: 2,
            lab_pending_spawn: 0,
            lab_spawn_rx: None,
            lab_spawn_pending: HashSet::new(),
            lab_spawn_cancel: Arc::new(AtomicBool::new(false)),
            identity: None,
            identity_error: String::new(),
            security: None,
            security_error: String::new(),
            security_message: String::new(),
            export_name: "Presentator Controller".into(),
            export_address: String::new(),
            export_invite_name: "Регистрация устройств".into(),
            export_expiry_hours: None,
            export_custom_days: 30,
            export_max: 100,
            export_loopback_ack: false,
            pending_names: HashMap::new(),
            selected_pending: HashSet::new(),
            rename_names: HashMap::new(),
            delete_armed: None,
            control_pending: HashSet::new(),
            replace_identity_armed: false,
            sync: None,
            sync_material_generations: HashMap::new(),
            sync_closing: Vec::new(),
            presentations: HashMap::new(),
            pending_presentations: HashMap::new(),
            return_states: HashMap::new(),
            chairman_states: HashMap::new(),
            chairman_deliveries: HashMap::new(),
        }
    }
}

/// Оперативное состояние агента.
pub struct AgentUi {
    pub cfg: AgentSettings,
    pub handle: Option<AgentHandle>,
    pub rx: Option<Receiver<AgentEvent>>,
    pub closing: Vec<AgentHandle>,
    pub state: AgentLinkState,
    pub note: String,
    pub secret_plain: String,
    pub status: String,
    pub identify_until: Option<Instant>,
    pub identify_name: String,
    pub last_activity: Option<Instant>,
}

impl Default for AgentUi {
    fn default() -> Self {
        Self {
            cfg: AgentSettings::default(),
            handle: None,
            rx: None,
            closing: Vec::new(),
            state: AgentLinkState::Disconnected,
            note: "не подключено".into(),
            secret_plain: String::new(),
            status: String::new(),
            identify_until: None,
            identify_name: String::new(),
            last_activity: None,
        }
    }
}

pub struct FleetState {
    pub cfg: FleetConfig,
    pub cfg_path: Option<PathBuf>,
    pub controller: ControllerUi,
    pub agent: AgentUi,
    /// Read-only snapshot, публикуемый application runtime. GUI не изменяет
    /// registry; источник истины — `application::fleet::FleetService`.
    pub registry: Arc<AgentRegistry>,
}

impl FleetState {
    pub fn new(cfg: FleetConfig, cfg_path: Option<PathBuf>) -> Self {
        let mut cfg = cfg;
        let _ = cfg.ensure_agent_id();
        let mut agent_cfg = cfg.agent.clone();
        if agent_cfg.source_path.is_none() {
            agent_cfg.source_path = cfg_path.clone();
        }
        Self {
            controller: ControllerUi { cfg: cfg.controller.clone(), ..Default::default() },
            agent: AgentUi { cfg: agent_cfg, ..Default::default() },
            cfg,
            cfg_path,
            registry: Arc::new(AgentRegistry::default()),
        }
    }

    /// Сохранить только раздел своей роли. Controller и Agent могут работать
    /// одновременно и не должны затирать изменения друг друга.
    /// Явно сохранить Agent-раздел вместе с новым секретом/доверием. Только
    /// импорт и лабораторная подготовка; обычные настройки используют
    /// `save_section`, который не перезаписывает авторитетные поля.
    pub fn save_agent_with_secrets(&mut self) -> Result<(), String> {
        self.cfg.agent = self.agent.cfg.clone();
        let res = match &self.cfg_path {
            Some(p) => config::save_agent_with_secrets(p, &self.cfg),
            None => config::save_agent_with_secrets(&config::settings_path(), &self.cfg),
        };
        if let Err(e) = &res {
            self.agent.status = format!("настройки не сохранены: {e}");
        }
        res
    }

    pub fn save_section(&mut self, section: config::FleetSection) -> Result<(), String> {
        self.cfg.controller = self.controller.cfg.clone();
        self.cfg.agent = self.agent.cfg.clone();
        if self.cfg.ensure_agent_id() && self.agent.cfg.agent_id.is_empty() {
            self.agent.cfg.agent_id = self.cfg.agent.agent_id.clone();
        }
        if section != config::FleetSection::Controller {
            // AgentId, созданный в общем состоянии, должен попасть и в снимок агента.
            if self.agent.cfg.agent_id.is_empty() {
                self.agent.cfg.agent_id = self.cfg.agent.agent_id.clone();
            }
            self.cfg.agent.agent_id = self.agent.cfg.agent_id.clone();
        }
        let res = match &self.cfg_path {
            Some(p) => config::save_section(p, &self.cfg, section),
            None => config::save_section(&config::settings_path(), &self.cfg, section),
        };
        if let Err(e) = &res {
            self.controller.status = format!("настройки не сохранены: {e}");
            self.agent.status = format!("настройки не сохранены: {e}");
        }
        res
    }
}

impl Default for FleetState {
    fn default() -> Self {
        Self::new(FleetConfig::default(), None)
    }
}

/// Адрес для файла подключения: loopback для лаборатории, иначе первичный
/// локальный IPv4, который можно изменить вручную. VPN/виртуальные адаптеры
/// оператор видит и корректирует сам.
pub fn default_export_address() -> String {
    if crate::profile::is_lab() {
        return "127.0.0.1".into();
    }
    let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") else { return String::new() };
    // UDP connect не отправляет пакеты, но подсказывает адрес исходящего интерфейса.
    if sock.connect("192.0.2.1:9").is_ok() {
        if let Ok(addr) = sock.local_addr() {
            return addr.ip().to_string();
        }
    }
    String::new()
}

pub fn identity_file() -> PathBuf {
    crate::profile::data_dir().join("fleet_identity.json")
}

pub fn trust_file() -> PathBuf {
    crate::profile::data_dir().join("fleet_trust.json")
}

/// Путь резервной копии рядом с исходным файлом: `<name>.bak`.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    path.with_file_name(name)
}

/// Сохранить копию существующего файла до разрушительной операции. Повреждённый
/// файл тоже копируется как есть. `false` — исходного файла не было.
pub fn backup_file(path: &Path) -> Result<bool, String> {
    match std::fs::copy(path, backup_path(path)) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!(
            "не удалось создать резервную копию {}: {e}",
            path.display()
        )),
    }
}

/// Вернуть файл из резервной копии, если она есть.
pub fn restore_file(path: &Path) -> Result<(), String> {
    let backup = backup_path(path);
    if !backup.exists() {
        return Ok(());
    }
    std::fs::copy(&backup, path)
        .map(|_| ())
        .map_err(|e| format!("не удалось восстановить {}: {e}", path.display()))
}

pub fn remove_file_if_exists(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("не удалось удалить {}: {e}", path.display())),
    }
}

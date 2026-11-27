//! Подсистема агентов показа: управляющий сервер и агент. Полностью отдельная
//! от классического протокола Presentator (`net.rs`) и от Vinteo.
//!
//! Первый этап: режимы Classic/Controller/Agent, подключение нескольких агентов,
//! HMAC-авторизация, реестр, heartbeat, переподключение и три диагностические
//! команды. Передача файлов и удалённый показ появятся на следующих этапах.

pub mod agent;
pub mod auth;
pub mod config;
pub mod controller;
pub mod lab;
pub mod protocol;
pub mod registry;
#[cfg(test)]
mod tests;

pub use agent::{AgentEvent, AgentHandle, AgentLinkState};
pub use config::{AgentSettings, ControllerSettings, FleetConfig};
pub use controller::{ControllerHandle, FleetEvent};
pub use registry::AgentRegistry;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

/// Режим запуска приложения.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AppMode {
    #[default]
    Classic,
    Controller,
    Agent,
}

impl AppMode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "classic" => Ok(AppMode::Classic),
            "controller" => Ok(AppMode::Controller),
            "agent" => Ok(AppMode::Agent),
            other => Err(format!("неизвестный режим «{other}»: допустимы classic, controller, agent")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AppMode::Classic => "classic",
            AppMode::Controller => "controller",
            AppMode::Agent => "agent",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AppMode::Classic => "Classic — показ и управление как раньше",
            AppMode::Controller => "Controller — управление агентами",
            AppMode::Agent => "Agent — экран показа",
        }
    }
}

/// Оперативное состояние управляющего сервера (соединения в JSON не пишутся).
pub struct ControllerUi {
    pub cfg: ControllerSettings,
    pub handle: Option<ControllerHandle>,
    pub rx: Option<Receiver<FleetEvent>>,
    /// Остановленные серверы, ещё освобождающие порт.
    pub closing: Vec<ControllerHandle>,
    pub secret_plain: String,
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
}

impl Default for ControllerUi {
    fn default() -> Self {
        Self {
            cfg: ControllerSettings::default(),
            handle: None,
            rx: None,
            closing: Vec::new(),
            secret_plain: String::new(),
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
    pub registry: AgentRegistry,
}

impl FleetState {
    pub fn new(cfg: FleetConfig, cfg_path: Option<PathBuf>) -> Self {
        let mut cfg = cfg;
        let _ = cfg.ensure_agent_id();
        Self {
            controller: ControllerUi { cfg: cfg.controller.clone(), ..Default::default() },
            agent: AgentUi { cfg: cfg.agent.clone(), ..Default::default() },
            cfg,
            cfg_path,
            registry: AgentRegistry::default(),
        }
    }

    /// Сохранить настройки (AgentId и DPAPI-blob уже внутри). Ошибка — в статус.
    #[allow(dead_code)] // полная запись нужна тестам и будущим операциям
    pub fn save(&mut self) -> Result<(), String> {
        self.save_section(config::FleetSection::Both)
    }

    /// Сохранить только раздел своей роли. Controller и Agent могут работать
    /// одновременно и не должны затирать изменения друг друга.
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

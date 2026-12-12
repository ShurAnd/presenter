//! Application-owned Vinteo core. Транспорт/worker находятся в `presentator-vinteo`;
//! этот модуль владеет прикладным состоянием и не импортирует egui.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use presentator_core::{Clock, SecretProtector};
use presentator_storage::ports::ConfigFileLockProvider;
use presentator_vinteo::config::{self, VinteoConfig};
use presentator_vinteo::models::{
    AuthState, Availability, CallState, Favorite, Freshness, PendingOp,
};
use presentator_vinteo::protocol::{CallParams, CallProtocol};
#[cfg(debug_assertions)]
use presentator_vinteo::protocol::VinteoApi;
#[cfg(debug_assertions)]
use presentator_vinteo::spawn;
use presentator_vinteo::{
    client, start, start_diagnostic, VinteoEvent, VinteoHandle, VinteoRequest, VinteoWhat,
};

const MAX_EVENTS_PER_TICK: usize = 256;
const START_RETRY: Duration = Duration::from_secs(5);
const CHECK_COOLDOWN: Duration = Duration::from_millis(500);

/// Пароль передаётся только этим приватным payload. Debug намеренно скрывает
/// значение, чтобы случайное логирование команды не раскрыло секрет.
#[derive(Clone)]
pub struct VinteoPassword(String);

impl VinteoPassword {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for VinteoPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VinteoPassword(<redacted>)")
    }
}

#[derive(Clone)]
pub struct VinteoConfigInput {
    pub base_url: String,
    pub username: String,
    pub save_password: bool,
    pub insecure: bool,
    pub connection_timeout: String,
    pub request_timeout: String,
    pub poll_interval: String,
    pub protocol: String,
    pub typed_password: Option<VinteoPassword>,
}

impl std::fmt::Debug for VinteoConfigInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VinteoConfigInput")
            .field("base_url", &self.base_url)
            .field("username", &self.username)
            .field("save_password", &self.save_password)
            .field("typed_password", &self.typed_password.is_some())
            .finish()
    }
}

pub enum VinteoCommand {
    Connect,
    ConnectWithPassword(VinteoPassword),
    Disconnect,
    CheckOnce,
    Call { address: String },
    HangUp,
    Acknowledge,
    SetEnabled(bool),
    ApplyConfig(VinteoConfigInput),
    SetProtocol(CallProtocol),
    SaveFavorite {
        original: Option<Favorite>,
        favorite: Favorite,
    },
    RemoveFavorite(Favorite),
    ClearCredentials,
    /// Diagnostics only: подменить внешний HTTP transport.
    #[cfg(debug_assertions)]
    TestApi(Arc<dyn Fn(&VinteoConfig, Arc<AtomicBool>) -> Result<Box<dyn VinteoApi>, String> + Send + Sync>),
    #[cfg(debug_assertions)]
    TestConfigPath(std::path::PathBuf),
    /// Unit tests: выполнить подготовку/чтение авторитетного состояния в
    /// runtime-потоке. В production-сборке вариант отсутствует.
    #[cfg(any(test, debug_assertions))]
    Test(Box<dyn FnOnce(&mut VinteoService) + Send>),
    /// Probe: проверить production apply_event на устаревшей generation.
    #[cfg(debug_assertions)]
    TestProbe(Box<dyn FnOnce(&mut VinteoService) -> Result<(), String> + Send>),
}

impl std::fmt::Debug for VinteoCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Connect => "Connect",
            Self::ConnectWithPassword(_) => "ConnectWithPassword(<redacted>)",
            Self::Disconnect => "Disconnect",
            Self::CheckOnce => "CheckOnce",
            Self::Call { .. } => "Call",
            Self::HangUp => "HangUp",
            Self::Acknowledge => "Acknowledge",
            Self::SetEnabled(_) => "SetEnabled",
            Self::ApplyConfig(_) => "ApplyConfig",
            Self::SetProtocol(_) => "SetProtocol",
            Self::SaveFavorite { .. } => "SaveFavorite",
            Self::RemoveFavorite(_) => "RemoveFavorite",
            Self::ClearCredentials => "ClearCredentials",
            #[cfg(debug_assertions)]
            Self::TestApi(_) => "TestApi",
            #[cfg(debug_assertions)]
            Self::TestConfigPath(_) => "TestConfigPath",
            #[cfg(any(test, debug_assertions))]
            Self::Test(_) => "Test",
            #[cfg(debug_assertions)]
            Self::TestProbe(_) => "TestProbe",
        };
        f.write_str(name)
    }
}

#[derive(Clone, Debug, Default)]
pub struct VinteoErrorInfo {
    pub text: String,
}

/// Read-only проекция для GUI. Секреты, DPAPI blobs и handle сюда не входят.
#[derive(Clone, Debug)]
pub struct VinteoSnapshot {
    pub revision: u64,
    pub generation: u64,
    pub enabled: bool,
    pub base_url: String,
    pub username: String,
    pub insecure: bool,
    pub connection_timeout: String,
    pub request_timeout: String,
    pub poll_interval: String,
    pub call_protocol: String,
    pub favorites: Vec<Favorite>,
    pub has_password: bool,
    /// Есть сохранённый DPAPI-blob (не раскрывается).
    pub has_stored_password: bool,
    /// Есть пароль только текущего сеанса (не раскрывается).
    pub has_session_password: bool,
    pub save_password: bool,
    pub password_prompt: bool,
    pub requested: bool,
    pub diagnostic: bool,
    pub active: bool,
    pub connected: bool,
    pub closing: bool,
    /// Worker запущен или подтверждает остановку (для доступности «Проверить»).
    pub worker_present: bool,
    pub avail: Availability,
    pub avail_note: String,
    pub confirmed: bool,
    pub hardware_tested: bool,
    pub auth_required: bool,
    pub auth: AuthState,
    pub auth_note: String,
    pub params: Option<CallParams>,
    pub call: CallState,
    pub call_peer: String,
    pub call_note: String,
    pub call_protocol_state: String,
    pub call_participant: String,
    pub participants: usize,
    pub call_fresh: Freshness,
    pub call_ok_text: String,
    pub call_confirmed_at: Option<Instant>,
    pub call_at: Option<(Instant, bool)>,
    pub last_ok_text: String,
    pub last_check_ok: Option<bool>,
    pub last_check_text: String,
    pub pending: PendingOp,
    pub pending_id: u64,
    pub pending_at: Option<Instant>,
    pub status: String,
    pub error: Option<VinteoErrorInfo>,
    pub can_dial: Option<String>,
    pub can_hangup: Option<String>,
    pub can_check: Option<String>,
    pub can_acknowledge: bool,
    pub unresolved_origins: usize,
    pub lifecycle: VinteoLifecycle,
}

impl Default for VinteoSnapshot {
    fn default() -> Self {
        Self {
            revision: 0,
            generation: 0,
            enabled: false,
            base_url: String::new(),
            username: String::new(),
            insecure: false,
            connection_timeout: String::new(),
            request_timeout: String::new(),
            poll_interval: String::new(),
            call_protocol: String::new(),
            favorites: Vec::new(),
            has_password: false,
            has_stored_password: false,
            has_session_password: false,
            save_password: false,
            password_prompt: false,
            requested: false,
            diagnostic: false,
            active: false,
            connected: false,
            closing: false,
            worker_present: false,
            avail: Availability::Disabled,
            avail_note: String::new(),
            confirmed: false,
            hardware_tested: false,
            auth_required: true,
            auth: AuthState::Unknown,
            auth_note: String::new(),
            params: None,
            call: CallState::Unknown,
            call_peer: String::new(),
            call_note: String::new(),
            call_protocol_state: String::new(),
            call_participant: String::new(),
            participants: 0,
            call_fresh: Freshness::Unknown,
            call_ok_text: String::new(),
            call_confirmed_at: None,
            call_at: None,
            last_ok_text: String::new(),
            last_check_ok: None,
            last_check_text: String::new(),
            pending: PendingOp::None,
            pending_id: 0,
            pending_at: None,
            status: String::new(),
            error: None,
            can_dial: None,
            can_hangup: None,
            can_check: None,
            can_acknowledge: false,
            unresolved_origins: 0,
            lifecycle: VinteoLifecycle::NeverStarted,
        }
    }
}

impl VinteoSnapshot {
    /// Разрешён ли исходящий вызов по текущей проекции.
    pub fn can_dial(&self) -> Result<(), String> {
        match &self.can_dial {
            None => Ok(()),
            Some(reason) => Err(reason.clone()),
        }
    }

    pub fn can_hangup(&self) -> Result<(), String> {
        match &self.can_hangup {
            None => Ok(()),
            Some(reason) => Err(reason.clone()),
        }
    }

    pub fn can_check(&self) -> Result<(), String> {
        match &self.can_check {
            None => Ok(()),
            Some(reason) => Err(reason.clone()),
        }
    }

    pub fn can_acknowledge(&self) -> bool {
        self.can_acknowledge
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn connected(&self) -> bool {
        self.connected
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VinteoLifecycle {
    #[default]
    NeverStarted,
    Running,
    StopPending,
    ConfirmedStopped,
    Unconfirmed,
}

impl VinteoLifecycle {
    pub fn label(self) -> &'static str {
        match self {
            Self::NeverStarted => "never-started",
            Self::Running => "running",
            Self::StopPending => "stop-pending",
            Self::ConfirmedStopped => "confirmed-stopped",
            Self::Unconfirmed => "unconfirmed",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct VinteoShutdownReport {
    pub lifecycle: VinteoLifecycle,
    pub stop_posted: bool,
    pub release_confirmed: bool,
    pub unresolved_operations: usize,
    pub pending_operation: bool,
    pub last_error: Option<String>,
}

struct SessionSecret {
    key: String,
    secret: String,
}

#[derive(Clone)]
struct UnresolvedOp {
    op: u64,
    what: VinteoWhat,
    at: Instant,
}

pub struct VinteoService {
    cfg: VinteoConfig,
    cfg_path: std::path::PathBuf,
    clock: Arc<dyn Clock>,
    secrets: Arc<dyn SecretProtector>,
    config_locks: Arc<dyn ConfigFileLockProvider>,
    session_secret: Option<SessionSecret>,
    gen: u64,
    requested: bool,
    diagnostic: bool,
    password_prompt: bool,
    handle: Option<VinteoHandle>,
    rx: Option<std::sync::mpsc::Receiver<VinteoEvent>>,
    avail: Availability,
    avail_note: String,
    confirmed: bool,
    hardware_tested: bool,
    auth_required: bool,
    auth: AuthState,
    auth_note: String,
    params: Option<CallParams>,
    call: CallState,
    call_peer: String,
    call_note: String,
    call_protocol: String,
    call_participant: String,
    participants: usize,
    call_fresh: Freshness,
    call_ok_text: String,
    call_confirmed_at: Option<Instant>,
    call_at: Option<(Instant, bool)>,
    last_ok_text: String,
    last_check_ok: Option<bool>,
    last_check_text: String,
    pending: PendingOp,
    pending_id: u64,
    pending_at: Option<Instant>,
    pending_what: VinteoWhat,
    unresolved: HashMap<String, UnresolvedOp>,
    op_seq: u64,
    check_at: Option<Instant>,
    next_start: Option<Instant>,
    active_key: Option<String>,
    closing: Vec<Arc<AtomicBool>>,
    status: String,
    error: Option<String>,
    lifecycle: VinteoLifecycle,
    shutdown_was_running: bool,
    revision: u64,
    dirty: bool,
    wake: Arc<dyn Fn() + Send + Sync>,
    #[cfg(debug_assertions)]
    test_api: Option<Arc<dyn Fn(&VinteoConfig, Arc<AtomicBool>) -> Result<Box<dyn VinteoApi>, String> + Send + Sync>>,
}

impl VinteoService {
    pub fn new(
        clock: Arc<dyn Clock>,
        secrets: Arc<dyn SecretProtector>,
        config_locks: Arc<dyn ConfigFileLockProvider>,
        cfg_path: std::path::PathBuf,
    ) -> Self {
        let cfg = config::load_from(&cfg_path);
        Self {
            cfg,
            cfg_path,
            clock,
            secrets,
            config_locks,
            session_secret: None,
            gen: 0,
            requested: false,
            diagnostic: false,
            password_prompt: false,
            handle: None,
            rx: None,
            avail: Availability::Disabled,
            avail_note: String::new(),
            confirmed: false,
            hardware_tested: false,
            auth_required: true,
            auth: AuthState::Unknown,
            auth_note: String::new(),
            params: None,
            call: CallState::Unknown,
            call_peer: String::new(),
            call_note: String::new(),
            call_protocol: String::new(),
            call_participant: String::new(),
            participants: 0,
            call_fresh: Freshness::Unknown,
            call_ok_text: String::new(),
            call_confirmed_at: None,
            call_at: None,
            last_ok_text: String::new(),
            last_check_ok: None,
            last_check_text: String::new(),
            pending: PendingOp::None,
            pending_id: 0,
            pending_at: None,
            pending_what: VinteoWhat::Call,
            unresolved: HashMap::new(),
            op_seq: 0,
            check_at: None,
            next_start: None,
            active_key: None,
            closing: Vec::new(),
            status: String::new(),
            error: None,
            lifecycle: VinteoLifecycle::NeverStarted,
            shutdown_was_running: false,
            revision: 0,
            dirty: true,
            wake: Arc::new(|| {}),
            #[cfg(debug_assertions)]
            test_api: None,
        }
    }
}

impl VinteoService {
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn set_wake(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.wake = wake;
    }

    fn touch(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.dirty = true;
    }

    fn device_key(cfg: &VinteoConfig) -> Option<String> {
        let origin = client::origin_key(&cfg.base_url)?;
        Some(format!("{origin}|{}", cfg.username.trim()))
    }

    fn secret_for_start(&mut self) -> Option<String> {
        let key = Self::device_key(&self.cfg);
        if let Some(s) = &self.session_secret {
            if key.as_deref() == Some(s.key.as_str()) {
                return Some(s.secret.clone());
            }
            self.session_secret = None;
        }
        let blob = self.cfg.credential.as_deref()?;
        let current_origin = client::origin_key(&self.cfg.base_url).unwrap_or_default();
        if (!self.cfg.credential_origin.is_empty() && self.cfg.credential_origin != current_origin)
            || (!self.cfg.credential_username.is_empty()
                && self.cfg.credential_username != self.cfg.username.trim())
        {
            self.status = "Vinteo: сохранённый пароль относится к другому устройству или логину — введите пароль заново".into();
            return None;
        }
        match self.secrets.unprotect(blob) {
            Ok(secret) => {
                if let Some(k) = key {
                    self.session_secret = Some(SessionSecret { key: k, secret: secret.clone() });
                }
                Some(secret)
            }
            Err(e) => {
                self.status = format!("Vinteo: сохранённый пароль не удалось расшифровать: {e} — введите пароль в настройках");
                None
            }
        }
    }

    pub fn can_dial(&self) -> Result<(), &'static str> {
        self.common_ready()?;
        if self.pending.busy() {
            return Err("предыдущая команда ещё выполняется или не подтверждена");
        }
        if !self.call_fresh.is_fresh() || self.call == CallState::Unknown {
            return Err("состояние кодека не подтверждено — нажмите «Проверить подключение»");
        }
        if self.call.active() {
            return Err("на кодеке уже идёт вызов");
        }
        Ok(())
    }

    pub fn can_hangup(&self) -> Result<(), &'static str> {
        self.common_ready()?;
        if self.pending.busy() {
            return Err("предыдущая команда ещё выполняется или не подтверждена");
        }
        if !self.call_fresh.is_fresh() || self.call == CallState::Unknown {
            return Err("состояние вызова не подтверждено");
        }
        if !self.call.active() {
            return Err("активного вызова нет");
        }
        if self.participants > 1 {
            return Err("в конференции несколько участников — выберите завершение вручную на кодеке");
        }
        if self.call_participant.is_empty() {
            return Err("участник завершения не определён");
        }
        Ok(())
    }

    pub fn can_check(&self) -> Result<(), &'static str> {
        if !self.cfg.enabled {
            return Err("интеграция выключена");
        }
        if self.diagnostic {
            return Err("проверка уже выполняется");
        }
        if self.requested && self.handle.is_none() {
            return Err("идёт подключение");
        }
        if self.check_at.is_some_and(|t| t.elapsed() < CHECK_COOLDOWN) {
            return Err("проверка только что выполнялась");
        }
        Ok(())
    }

    pub fn can_acknowledge(&self) -> bool {
        self.pending == PendingOp::Reconcile && self.handle.is_some()
    }

    fn common_ready(&self) -> Result<(), &'static str> {
        if !self.cfg.enabled {
            return Err("интеграция выключена");
        }
        if !self.requested || self.diagnostic {
            return Err("нет подключения к Vinteo — нажмите «Подключиться»");
        }
        if self.handle.is_none() {
            return Err("исполнитель не запущен");
        }
        if !self.confirmed {
            return Err("протокол вызова не подтверждён");
        }
        if self.avail != Availability::Online {
            return Err("кодек недоступен");
        }
        if self.auth_required && !matches!(self.auth, AuthState::Authenticated | AuthState::NotRequired) {
            return Err("авторизация на кодеке не выполнена");
        }
        Ok(())
    }

    fn active(&self) -> bool {
        self.requested && self.handle.is_some() && !self.diagnostic
    }

    fn connected(&self) -> bool {
        self.active()
            && matches!(self.auth, AuthState::Authenticated | AuthState::NotRequired)
            && self.call_fresh.is_fresh()
            && self.avail == Availability::Online
    }

    fn next_op(&mut self) -> u64 {
        self.op_seq = self.op_seq.wrapping_add(1).max(1);
        self.op_seq
    }

    fn path(&self) -> std::path::PathBuf {
        self.cfg_path.clone()
    }

    fn update_config(&mut self, change: impl FnOnce(&mut VinteoConfig)) -> Result<(), String> {
        let old_key = Self::device_key(&self.cfg);
        let path = self.path();
        match config::update(&path, self.config_locks.as_ref(), change) {
            Ok(cfg) => {
                self.cfg = cfg;
                if old_key != Self::device_key(&self.cfg) {
                    self.session_secret = None;
                    self.requested = false;
                    self.diagnostic = false;
                    self.stop_worker();
                }
                self.touch();
                Ok(())
            }
            Err(e) => {
                self.status = format!("Vinteo: настройки не сохранены: {e}");
                self.error = Some(e.clone());
                self.touch();
                Err(e)
            }
        }
    }

    /// Проверить намерение до его исполнения. Возвращает причину отказа, не
    /// меняя состояние; Runtime публикует её в snapshot как Rejected.
    pub fn validate_command(
        &self,
        command: &VinteoCommand,
        controller: bool,
    ) -> Result<(), String> {
        let connection_command = matches!(
            command,
            VinteoCommand::Connect
                | VinteoCommand::ConnectWithPassword(_)
                | VinteoCommand::CheckOnce
        );
        if connection_command && !controller {
            return Err("управление Vinteo доступно только на машине Controller".into());
        }
        match command {
            VinteoCommand::Connect | VinteoCommand::ConnectWithPassword(_) => {
                if !self.cfg.enabled {
                    return Err("интеграция выключена".into());
                }
                client::validate_base_url(&self.cfg.base_url)?;
                if !self.closing.is_empty()
                    || (self.requested && self.handle.is_some())
                {
                    return Err("подключение уже выполняется или кодек занят".into());
                }
                if let VinteoCommand::ConnectWithPassword(password) = command {
                    if password.expose().is_empty() {
                        return Err("пароль не введён".into());
                    }
                }
                Ok(())
            }
            VinteoCommand::CheckOnce => self.can_check().map_err(str::to_string),
            VinteoCommand::Call { address } => {
                self.can_dial().map_err(str::to_string)?;
                if address.trim().is_empty() {
                    return Err("укажите адрес абонента".into());
                }
                Ok(())
            }
            VinteoCommand::HangUp => self.can_hangup().map_err(str::to_string),
            VinteoCommand::Acknowledge => {
                if self.can_acknowledge() {
                    Ok(())
                } else {
                    Err("подтверждать нечего".into())
                }
            }
            VinteoCommand::Disconnect
            | VinteoCommand::SetEnabled(_)
            | VinteoCommand::ApplyConfig(_)
            | VinteoCommand::SetProtocol(_)
            | VinteoCommand::SaveFavorite { .. }
            | VinteoCommand::RemoveFavorite(_)
            | VinteoCommand::ClearCredentials => Ok(()),
            #[cfg(debug_assertions)]
            VinteoCommand::TestApi(_)
            | VinteoCommand::TestConfigPath(_)
            | VinteoCommand::TestProbe(_) => Ok(()),
            #[cfg(any(test, debug_assertions))]
            VinteoCommand::Test(_) => Ok(()),
        }
    }

    pub fn reject(&mut self, reason: String) {
        self.status = format!("Vinteo: {reason}");
        self.touch();
    }

    pub fn handle(&mut self, command: VinteoCommand, controller: bool) {
        match command {
            VinteoCommand::Connect => self.connect(controller),
            VinteoCommand::ConnectWithPassword(password) => self.connect_with_password(password, controller),
            VinteoCommand::Disconnect => self.disconnect(),
            VinteoCommand::CheckOnce => self.check_once(controller),
            VinteoCommand::Call { address } => self.call(address),
            VinteoCommand::HangUp => self.hangup(),
            VinteoCommand::Acknowledge => self.acknowledge(),
            VinteoCommand::SetEnabled(enabled) => self.set_enabled(enabled, controller),
            VinteoCommand::ApplyConfig(input) => self.apply_config(input, controller),
            VinteoCommand::SetProtocol(protocol) => self.set_protocol(protocol),
            VinteoCommand::SaveFavorite { original, favorite } => {
                self.save_favorite(original, favorite);
            }
            VinteoCommand::RemoveFavorite(favorite) => {
                self.remove_favorite(favorite);
            }
            VinteoCommand::ClearCredentials => self.clear_credentials(),
            #[cfg(debug_assertions)]
            VinteoCommand::TestApi(factory) => {
                self.set_test_api(factory);
            }
            #[cfg(debug_assertions)]
            VinteoCommand::TestConfigPath(path) => {
                self.cfg_path = path;
            }
            #[cfg(any(test, debug_assertions))]
            VinteoCommand::Test(action) => action(self),
            #[cfg(debug_assertions)]
            VinteoCommand::TestProbe(action) => {
                if let Err(error) = action(self) {
                    self.status = format!("Vinteo probe: {error}");
                }
            }
        }
        // Даже отказ валидации меняет статус/ошибку, который GUI обязан
        // увидеть в snapshot. Команда не является длительной операцией.
        self.touch();
    }

    fn connect(&mut self, controller: bool) {
        if !self.cfg.enabled {
            self.status = "Vinteo: интеграция выключена — включите её в настройках".into();
            return;
        }
        if let Err(e) = client::validate_base_url(&self.cfg.base_url) {
            self.status = format!("Vinteo: {e}");
            return;
        }
        if self.requested && (self.handle.is_some() || !self.closing.is_empty()) {
            return;
        }
        if !self.closing.is_empty() || self.handle.is_some() {
            self.status = "Vinteo: дождитесь завершения текущей проверки или отключения".into();
            return;
        }
        if self.secret_for_start().is_none() {
            self.password_prompt = true;
            self.status = "Vinteo: для подключения нужен пароль".into();
            self.touch();
            return;
        }
        self.password_prompt = false;
        self.requested = true;
        self.diagnostic = false;
        self.next_start = None;
        self.status = "Vinteo: подключение…".into();
        self.start_worker(controller);
    }

    fn connect_with_password(&mut self, password: VinteoPassword, controller: bool) {
        let password = password.expose().to_string();
        if password.is_empty() {
            self.status = "Vinteo: пароль не введён".into();
            return;
        }
        if self.cfg.save_password {
            match self.secrets.protect(&password) {
                Ok(blob) => {
                    let origin = client::origin_key(&self.cfg.base_url).unwrap_or_default();
                    let username = self.cfg.username.trim().to_string();
                    if self
                        .update_config(|disk| {
                            disk.credential = Some(blob.clone());
                            disk.credential_origin = origin.clone();
                            disk.credential_username = username.clone();
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                Err(e) => {
                    self.status = format!("Vinteo: пароль не сохранён: {e}");
                    return;
                }
            }
        }
        let Some(key) = Self::device_key(&self.cfg) else {
            self.status = "Vinteo: адрес кодека не задан".into();
            return;
        };
        self.session_secret = Some(SessionSecret { key, secret: password });
        self.password_prompt = false;
        self.requested = true;
        self.diagnostic = false;
        self.next_start = None;
        self.status = "Vinteo: подключение…".into();
        self.start_worker(controller);
    }

    fn disconnect(&mut self) {
        let was = self.requested || self.diagnostic;
        self.requested = false;
        self.diagnostic = false;
        self.password_prompt = false;
        self.stop_worker();
        self.avail = Availability::Unknown;
        self.avail_note = "не подключено".into();
        self.auth = AuthState::Unknown;
        self.auth_note.clear();
        self.params = None;
        self.call = CallState::Unknown;
        self.call_peer.clear();
        self.call_note.clear();
        self.call_protocol.clear();
        self.call_participant.clear();
        self.participants = 0;
        self.call_fresh = Freshness::Unknown;
        self.call_at = None;
        self.call_confirmed_at = None;
        self.call_ok_text.clear();
        self.last_ok_text.clear();
        self.status = "Vinteo: отключено от кодека (разговор не тронут)".into();
        if was {
            presentator_diagnostics::jlog!("[Vinteo] Оператор отключился — фоновый опрос остановлен, конференция не затронута");
        }
        self.touch();
    }

    fn check_once(&mut self, controller: bool) {
        if !controller {
            self.status = "Vinteo: управление доступно только на машине Controller".into();
            self.touch();
            return;
        }
        if let Err(reason) = self.can_check() {
            self.status = format!("Vinteo: {reason}");
            return;
        }
        if !self.closing.is_empty() {
            self.status = "Vinteo: дождитесь завершения предыдущего подключения".into();
            return;
        }
        if self.handle.is_some() {
            self.check();
            return;
        }
        let secret = self.secret_for_start();
        self.gen = self.gen.wrapping_add(1);
        let gen = self.gen;
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = self.wake.clone();
        let cfg = self.cfg.clone();
        #[cfg(debug_assertions)]
        let started = if let Some(factory) = self.test_api.clone() {
            match factory(&cfg, Arc::new(AtomicBool::new(false))) {
                Ok(api) => Ok(spawn(gen, cfg, secret, true, None, move |_, _| Ok(api), tx, wake)),
                Err(e) => Err(e),
            }
        } else {
            start_diagnostic(gen, cfg, secret, tx, wake)
        };
        #[cfg(not(debug_assertions))]
        let started = start_diagnostic(gen, cfg, secret, tx, wake);
        match started {
            Ok(h) => {
                self.handle = Some(h);
                self.rx = Some(rx);
                self.diagnostic = true;
                self.lifecycle = VinteoLifecycle::Running;
                self.check_at = Some(Instant::now());
                self.avail = Availability::Connecting;
                self.avail_note.clear();
                self.status = "Vinteo: разовая проверка…".into();
                self.touch();
            }
            Err(e) => self.status = format!("Vinteo: {e}"),
        }
    }

    fn start_worker(&mut self, controller: bool) {
        if !controller {
            self.requested = false;
            self.diagnostic = false;
            self.status = "Vinteo: управление доступно только на машине Controller".into();
            self.touch();
            return;
        }
        self.gen = self.gen.wrapping_add(1);
        let gen = self.gen;
        let (tx, rx) = std::sync::mpsc::channel();
        let wake = self.wake.clone();
        let secret = self.secret_for_start();
        let key = Self::device_key(&self.cfg);
        let cfg = self.cfg.clone();
        let origin = client::origin_key(&cfg.base_url).unwrap_or_default();
        let restored = self.unresolved.get(&origin).map(|u| (u.op, u.what, u.at));
        let unresolved = restored.map(|(op, what, _)| (op, what));
        #[cfg(debug_assertions)]
        let started = if let Some(factory) = self.test_api.clone() {
            match factory(&cfg, Arc::new(AtomicBool::new(false))) {
                Ok(api) => Ok(spawn(gen, cfg, secret, false, unresolved, move |_, _| Ok(api), tx, wake)),
                Err(e) => Err(e),
            }
        } else {
            start(gen, cfg, secret, unresolved, tx, wake)
        };
        #[cfg(not(debug_assertions))]
        let started = start(gen, cfg, secret, unresolved, tx, wake);
        match started {
            Ok(h) => {
                self.handle = Some(h);
                self.rx = Some(rx);
                self.next_start = None;
                self.active_key = key;
                self.lifecycle = VinteoLifecycle::Running;
                self.avail = Availability::Connecting;
                self.avail_note.clear();
                self.confirmed = false;
                self.auth_required = true;
                self.auth = AuthState::Unknown;
                self.auth_note.clear();
                self.params = None;
                self.call = CallState::Unknown;
                self.call_note.clear();
                self.call_peer.clear();
                self.call_protocol.clear();
                self.call_participant.clear();
                self.participants = 0;
                self.call_fresh = Freshness::Unknown;
                self.call_ok_text.clear();
                self.call_confirmed_at = None;
                self.call_at = None;
                self.pending = PendingOp::None;
                self.pending_at = None;
                self.check_at = None;
                self.last_check_ok = None;
                self.last_check_text.clear();
                if let Some((op, what, at)) = restored {
                    self.pending = PendingOp::Reconcile;
                    self.pending_id = op;
                    self.pending_what = what;
                    self.pending_at = Some(at);
                    self.status = "Vinteo: есть неподтверждённая операция — проверьте состояние и нажмите «Подтвердить состояние»".into();
                }
                self.touch();
            }
            Err(e) => {
                self.status = format!("Vinteo: {e}");
                self.requested = false;
                self.pending = PendingOp::None;
                self.next_start = Some(Instant::now() + START_RETRY);
                self.touch();
            }
        }
    }

    fn check(&mut self) {
        if let Err(reason) = self.can_check() {
            self.status = format!("Vinteo: {reason}");
            return;
        }
        let Some(h) = &self.handle else {
            self.status = "Vinteo: исполнитель не запущен".into();
            return;
        };
        match h.send(VinteoRequest::Check) {
            Ok(()) => {
                self.check_at = Some(Instant::now());
                self.status = "Vinteo: проверяем подключение…".into();
                self.touch();
            }
            Err(e) => self.status = format!("Vinteo: {e}"),
        }
    }

    fn call(&mut self, address: String) {
        let address = address.trim().to_string();
        if let Err(reason) = self.can_dial() {
            self.status = format!("Vinteo: {reason}");
            return;
        }
        if address.is_empty() {
            self.status = "Vinteo: укажите адрес абонента".into();
            return;
        }
        let op = self.next_op();
        let protocol = CallProtocol::from_config(&self.cfg.call_protocol);
        let Some(h) = &self.handle else {
            self.status = "Vinteo: исполнитель не запущен".into();
            return;
        };
        match h.send(VinteoRequest::Call { address: address.clone(), op, protocol }) {
            Ok(()) => {
                self.pending = PendingOp::DialRequest;
                self.pending_id = op;
                self.pending_at = Some(Instant::now());
                self.pending_what = VinteoWhat::Call;
                self.status = "Vinteo: отправляем команду вызова…".into();
                self.touch();
            }
            Err(e) => self.status = format!("Vinteo: {e}"),
        }
    }

    fn hangup(&mut self) {
        if let Err(reason) = self.can_hangup() {
            self.status = format!("Vinteo: {reason}");
            return;
        }
        let op = self.next_op();
        let participant = self.call_participant.clone();
        let Some(h) = &self.handle else {
            self.status = "Vinteo: исполнитель не запущен".into();
            return;
        };
        match h.send(VinteoRequest::HangUp { op, participant }) {
            Ok(()) => {
                self.pending = PendingOp::HangUpRequest;
                self.pending_id = op;
                self.pending_at = Some(Instant::now());
                self.pending_what = VinteoWhat::HangUp;
                self.status = "Vinteo: завершаем…".into();
                self.touch();
            }
            Err(e) => self.status = format!("Vinteo: {e}"),
        }
    }

    fn acknowledge(&mut self) {
        if !self.can_acknowledge() {
            self.status = "Vinteo: подтверждать нечего".into();
            return;
        }
        let op = self.pending_id;
        let Some(h) = &self.handle else {
            self.status = "Vinteo: исполнитель не запущен".into();
            return;
        };
        match h.send(VinteoRequest::Acknowledge { op }) {
            Ok(()) => {
                self.pending_at = Some(Instant::now());
                self.status = "Vinteo: сверяем состояние…".into();
                self.touch();
            }
            Err(e) => self.status = format!("Vinteo: {e}"),
        }
    }

    fn set_enabled(&mut self, enabled: bool, controller: bool) {
        let old = self.cfg.enabled;
        self.cfg.enabled = enabled;
        if self.update_config(|disk| disk.enabled = enabled).is_err() {
            self.cfg.enabled = old;
            return;
        }
        if !enabled {
            self.requested = false;
            self.diagnostic = false;
            self.stop_worker();
        }
        self.status = if enabled {
            "Vinteo: интеграция включена — нажмите «Подключиться»".into()
        } else {
            "Vinteo: интеграция выключена".into()
        };
        self.sync(Instant::now(), controller);
    }

    fn set_protocol(&mut self, protocol: CallProtocol) {
        let s = protocol.as_str().to_string();
        self.cfg.call_protocol = s.clone();
        if let Err(e) = self.update_config(|disk| disk.call_protocol = s) {
            self.status = format!("Vinteo: {e}");
        }
        self.touch();
    }

    fn save_favorite(&mut self, original: Option<Favorite>, favorite: Favorite) {
        let result = self.update_config(|disk| {
            if let Some(o) = &original {
                if let Some(i) = disk.favorites.iter().position(|f| f == o) {
                    disk.favorites[i] = favorite.clone();
                    return;
                }
                if let Some(i) = disk.favorites.iter().position(|f| f.address == o.address) {
                    disk.favorites[i] = favorite.clone();
                    return;
                }
            }
            disk.favorites.push(favorite.clone());
        });
        if let Err(e) = result {
            self.status = format!("Vinteo: {e}");
        }
    }

    fn remove_favorite(&mut self, target: Favorite) {
        if let Err(e) = self.update_config(|disk| disk.favorites.retain(|f| f.address != target.address)) {
            self.status = format!("Vinteo: {e}");
        }
    }

    fn clear_credentials(&mut self) {
        if self
            .update_config(|disk| {
                disk.credential = None;
                disk.credential_origin.clear();
                disk.credential_username.clear();
            })
            .is_ok()
        {
            self.session_secret = None;
            self.password_prompt = false;
            self.status = "Vinteo: сохранённый пароль удалён".into();
            self.touch();
        }
    }

    fn apply_config(&mut self, input: VinteoConfigInput, controller: bool) {
        let was_requested = self.requested;
        let url = match client::validate_base_url(&input.base_url) {
            Ok(url) => url,
            Err(e) => {
                self.status = format!("Vinteo: {e}");
                return;
            }
        };
        let connection = match parse_range(&input.connection_timeout, "тайм-аут подключения", 0.5, 120.0) {
            Ok(v) => v,
            Err(e) => {
                self.status = format!("Vinteo: {e}");
                return;
            }
        };
        let request = match parse_range(&input.request_timeout, "тайм-аут запроса", 0.5, 120.0) {
            Ok(v) => v,
            Err(e) => {
                self.status = format!("Vinteo: {e}");
                return;
            }
        };
        let poll = match parse_range(&input.poll_interval, "интервал опроса", 1.0, 600.0) {
            Ok(v) => v,
            Err(e) => {
                self.status = format!("Vinteo: {e}");
                return;
            }
        };
        let protocol = CallProtocol::from_config(&input.protocol).as_str().to_string();
        let username = input.username.trim().to_string();
        let current_url = client::validate_base_url(&self.cfg.base_url)
            .unwrap_or_else(|_| self.cfg.base_url.clone());
        let identity_changed = url != current_url || username != self.cfg.username;
        let save_password = input.save_password;
        let typed = input.typed_password.as_ref().map(|p| p.expose()).filter(|p| !p.is_empty());
        let mut blob = self.cfg.credential.clone();
        let mut session = self.session_secret.as_ref().map(|s| s.secret.clone());
        let mut warning = String::new();
        let session_key = format!(
            "{}|{}",
            client::origin_key(&url).unwrap_or_else(|| url.clone()),
            username
        );
        if save_password {
            if let Some(password) = typed {
                match self.secrets.protect(password) {
                    Ok(b) => {
                        blob = Some(b);
                        session = Some(password.to_string());
                    }
                    Err(e) => {
                        self.status = format!("Vinteo: пароль не сохранён: {e}");
                        return;
                    }
                }
            } else if identity_changed {
                blob = None;
                session = None;
                warning = "для нового кодека пароль не задан — укажите его в настройках".into();
            } else if blob.is_none() {
                if let Some(secret) = &session {
                    match self.secrets.protect(secret) {
                        Ok(b) => blob = Some(b),
                        Err(e) => {
                            self.status = format!("Vinteo: пароль не сохранён: {e}");
                            return;
                        }
                    }
                }
            } else if session.is_none() {
                match self.secrets.unprotect(blob.as_deref().unwrap_or_default()) {
                    Ok(p) => session = Some(p),
                    Err(e) => {
                        self.status = format!("Vinteo: сохранённый пароль не удалось расшифровать: {e} — введите пароль заново");
                        return;
                    }
                }
            }
        } else {
            blob = None;
            if let Some(password) = typed {
                session = Some(password.to_string());
            } else if identity_changed {
                session = None;
                warning = "для нового кодека пароль не задан — укажите его в настройках".into();
            }
        }
        let insecure = input.insecure;
        let credential_origin = client::origin_key(&url).unwrap_or_default();
        let res = self.update_config(|disk| {
            disk.base_url = url.clone();
            disk.username = username.clone();
            disk.save_password = save_password;
            disk.connection_timeout = connection;
            disk.request_timeout = request;
            disk.poll_interval = poll;
            disk.insecure_skip_tls_verify = insecure;
            disk.call_protocol = protocol.clone();
            disk.credential = blob.clone();
            disk.credential_origin = if blob.is_some() { credential_origin.clone() } else { String::new() };
            disk.credential_username = if blob.is_some() { username.clone() } else { String::new() };
        });
        if res.is_err() {
            return;
        }
        self.session_secret = session.map(|secret| SessionSecret { key: session_key, secret });
        self.stop_worker();
        if was_requested && !identity_changed {
            self.requested = true;
            self.sync(Instant::now(), controller);
            self.status = if warning.is_empty() {
                "Vinteo: настройки применены".into()
            } else {
                format!("Vinteo: настройки применены; {warning}")
            };
        } else {
            self.requested = false;
            self.diagnostic = false;
            self.status = if identity_changed && was_requested {
                "Vinteo: настройки применены; устройство изменилось — нажмите «Подключиться»".into()
            } else if warning.is_empty() {
                "Vinteo: настройки применены (подключение не запускалось)".into()
            } else {
                format!("Vinteo: настройки применены; {warning}")
            };
        }
        self.touch();
    }

    fn stop_worker(&mut self) {
        if self.pending.busy() {
            let origin = self
                .active_key
                .as_deref()
                .and_then(|k| k.split('|').next())
                .map(|s| s.to_string())
                .unwrap_or_else(|| client::origin_key(&self.cfg.base_url).unwrap_or_default());
            let op = self.pending_id;
            let newer = self.unresolved.get(&origin).is_some_and(|u| u.op > op);
            if !newer {
                self.unresolved.insert(
                    origin,
                    UnresolvedOp {
                        op,
                        what: self.pending_what,
                        at: Instant::now(),
                    },
                );
            }
        }
        if let Some(h) = self.handle.take() {
            h.stop();
            self.closing.push(h.done_flag());
            self.lifecycle = VinteoLifecycle::StopPending;
        }
        self.rx = None;
        self.active_key = None;
        self.pending = PendingOp::None;
        self.pending_at = None;
        if self.call != CallState::Unknown {
            self.call_fresh = Freshness::Stale;
        }
        self.touch();
    }

    pub fn tick(&mut self, now: Instant, controller: bool) {
        let was_closing = !self.closing.is_empty();
        self.closing.retain(|d| !d.load(Ordering::SeqCst));
        if was_closing && self.closing.is_empty() && !self.requested && !self.diagnostic {
            self.lifecycle = VinteoLifecycle::ConfirmedStopped;
            self.touch();
            presentator_diagnostics::jlog!("[Vinteo] Исполнитель остановлен — конференция не затронута");
        }
        let gen = self.gen;
        let mut processed = 0;
        while processed < MAX_EVENTS_PER_TICK {
            let Some(ev) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) else { break };
            processed += 1;
            self.apply_event(ev, gen, now);
        }
        self.sync(now, controller);
    }

    fn apply_event(&mut self, ev: VinteoEvent, gen: u64, now: Instant) {
        match ev {
            VinteoEvent::Availability { gen: g, state, note, confirmed, auth_required, hardware_tested } if g == gen => {
                self.avail = state;
                self.avail_note = note;
                self.confirmed = confirmed;
                self.auth_required = auth_required;
                self.hardware_tested = hardware_tested;
                if state == Availability::Online {
                    self.last_ok_text = self.now_text(now);
                }
                self.touch();
            }
            VinteoEvent::Auth { gen: g, state, note } if g == gen => {
                self.auth = state;
                self.auth_note = note;
                if matches!(state, AuthState::Expired | AuthState::Failed | AuthState::Unknown)
                    && self.call_fresh == Freshness::Fresh
                {
                    self.call_fresh = Freshness::Stale;
                }
                if state == AuthState::Authenticated {
                    self.params = None;
                }
                self.touch();
            }
            VinteoEvent::Params { gen: g, params } if g == gen => {
                self.params = Some(params);
                self.touch();
            }
            VinteoEvent::StateOk { gen: g } if g == gen => {
                if self.call_fresh.is_fresh() {
                    self.call_confirmed_at = Some(now);
                    self.call_ok_text = self.now_text(now);
                }
                self.touch();
            }
            VinteoEvent::Operation { gen: g, op, state } if g == gen => {
                if op == self.pending_id {
                    self.pending = state;
                    if state == PendingOp::None {
                        self.pending_at = None;
                    }
                }
                let origin = client::origin_key(&self.cfg.base_url).unwrap_or_default();
                match state {
                    PendingOp::Reconcile => {
                        let newer = self.unresolved.get(&origin).is_some_and(|u| u.op > op);
                        if !newer {
                            self.unresolved.insert(
                                origin,
                                UnresolvedOp {
                                    op,
                                    what: self.pending_what,
                                    at: now,
                                },
                            );
                        }
                    }
                    PendingOp::None => {
                        if self.unresolved.get(&origin).is_some_and(|u| u.op == op) {
                            self.unresolved.remove(&origin);
                        }
                    }
                    _ => {}
                }
                self.touch();
            }
            VinteoEvent::Call { gen: g, state, peer, started, fresh, note, protocol, participant, participants } if g == gen => {
                self.call = state;
                self.call_peer = peer;
                self.call_note = note;
                self.call_fresh = fresh;
                self.call_protocol = protocol;
                self.call_participant = participant;
                self.participants = participants;
                if fresh == Freshness::Fresh {
                    self.call_confirmed_at = Some(now);
                    self.call_ok_text = self.now_text(now);
                    if state == CallState::Connected && self.call_at.is_none() {
                        self.call_at = Some(match started.and_then(|d| now.checked_sub(d)) {
                            Some(at) => (at, true),
                            None => (now, false),
                        });
                    } else if !state.active() && state != CallState::Unknown {
                        self.call_at = None;
                    }
                }
                self.touch();
            }
            VinteoEvent::CommandDone { gen: g, op, what, ok, uncertain, note } if g == gen => {
                self.command_done(op, what, ok, uncertain, &note, now);
            }
            VinteoEvent::Stopped { gen: g } if g == gen => {
                self.handle = None;
                self.rx = None;
                self.pending = PendingOp::None;
                self.pending_at = None;
                self.lifecycle = if self.closing.is_empty() {
                    VinteoLifecycle::ConfirmedStopped
                } else {
                    VinteoLifecycle::StopPending
                };
                if self.diagnostic {
                    self.diagnostic = false;
                    if self.call != CallState::Unknown {
                        self.call_fresh = Freshness::Stale;
                    }
                    self.last_check_text = self.now_text(now);
                    let auth_ok = matches!(self.auth, AuthState::Authenticated | AuthState::NotRequired);
                    let state_ok = self.call != CallState::Unknown && self.call_note.is_empty();
                    self.last_check_ok = Some(auth_ok && state_ok);
                    self.status = if self.auth == AuthState::Failed {
                        format!("Vinteo: проверка завершена — авторизация не пройдена ({})", self.auth_note)
                    } else if self.call == CallState::Unknown && !self.call_note.is_empty() {
                        format!("Vinteo: проверка завершена — {}", self.call_note)
                    } else {
                        "Vinteo: проверка завершена".into()
                    };
                } else if !self.requested && self.call != CallState::Unknown {
                    self.call_fresh = Freshness::Stale;
                }
                self.touch();
            }
            VinteoEvent::StartFailed { gen: g, note } if g == gen => {
                self.handle = None;
                self.rx = None;
                self.requested = false;
                self.diagnostic = false;
                self.lifecycle = VinteoLifecycle::Unconfirmed;
                self.next_start = Some(now + START_RETRY);
                self.status = format!("Vinteo: {note}");
                self.touch();
            }
            _ => {}
        }
    }

    fn command_done(&mut self, op: u64, what: VinteoWhat, ok: bool, uncertain: bool, note: &str, now: Instant) {
        if what == VinteoWhat::Check {
            if !self.pending.busy() {
                self.status = if ok { "Vinteo: кодек отвечает".into() } else { format!("Vinteo: {note}") };
                self.touch();
            }
            return;
        }
        if op != self.pending_id {
            return;
        }
        if what == VinteoWhat::Reconcile {
            self.status = if ok { "Vinteo: состояние сверено".into() } else { format!("Vinteo: {note}") };
            self.touch();
            return;
        }
        if !self.pending.busy() {
            return;
        }
        self.pending_at = Some(now);
        match (what, ok, uncertain) {
            (VinteoWhat::Call, true, _) => self.status = "Vinteo: команда вызова принята, ждём соединения".into(),
            (VinteoWhat::Call, false, true) => self.status = format!("Vinteo: вызов не подтверждён: {note}"),
            (VinteoWhat::Call, false, false) => self.status = format!("Vinteo: вызов не выполнен: {note}"),
            (VinteoWhat::HangUp, true, _) => self.status = "Vinteo: завершение принято, ждём подтверждения".into(),
            (VinteoWhat::HangUp, false, true) => self.status = format!("Vinteo: завершение не подтверждено: {note}"),
            (VinteoWhat::HangUp, false, false) => self.status = format!("Vinteo: завершить не удалось: {note}"),
            (VinteoWhat::Check | VinteoWhat::Reconcile, _, _) => {}
        }
        self.touch();
    }

    fn sync(&mut self, now: Instant, controller: bool) {
        let cfg_ok = self.cfg.enabled
            && controller
            && client::validate_base_url(&self.cfg.base_url).is_ok();
        if self.diagnostic {
            if !cfg_ok {
                self.diagnostic = false;
                self.stop_worker();
            }
            return;
        }
        if !self.requested {
            if self.handle.is_some() {
                self.stop_worker();
            }
            return;
        }
        if !cfg_ok {
            self.requested = false;
            self.stop_worker();
            self.avail = Availability::Disabled;
            self.avail_note = "отключено: интеграция выключена или роль машины показа".into();
            self.touch();
            return;
        }
        let key = Self::device_key(&self.cfg);
        if self.handle.is_some() && key.as_deref() != self.active_key.as_deref() {
            self.requested = false;
            self.stop_worker();
            self.status = "Vinteo: устройство или логин изменились — нажмите «Подключиться»".into();
            self.touch();
            return;
        }
        if self.handle.is_none() {
            if !self.closing.is_empty() {
                return;
            }
            if self.next_start.is_some_and(|t| now < t) {
                return;
            }
            self.start_worker(controller);
        }
    }

    pub fn snapshot(&self) -> VinteoSnapshot {
        let can_dial = self.can_dial().err().map(str::to_string);
        let can_hangup = self.can_hangup().err().map(str::to_string);
        let can_check = self.can_check().err().map(str::to_string);
        VinteoSnapshot {
            revision: self.revision,
            generation: self.gen,
            enabled: self.cfg.enabled,
            base_url: self.cfg.base_url.clone(),
            username: self.cfg.username.clone(),
            insecure: self.cfg.insecure_skip_tls_verify,
            connection_timeout: self.cfg.connection_timeout.to_string(),
            request_timeout: self.cfg.request_timeout.to_string(),
            poll_interval: self.cfg.poll_interval.to_string(),
            call_protocol: self.cfg.call_protocol.clone(),
            favorites: self.cfg.favorites.clone(),
            has_password: self.cfg.credential.is_some() || self.session_secret.is_some(),
            has_stored_password: self.cfg.credential.is_some(),
            has_session_password: self.session_secret.is_some(),
            save_password: self.cfg.save_password,
            password_prompt: self.password_prompt,
            requested: self.requested,
            diagnostic: self.diagnostic,
            active: self.active(),
            connected: self.connected(),
            closing: !self.closing.is_empty(),
            worker_present: self.handle.is_some() || !self.closing.is_empty(),
            avail: self.avail,
            avail_note: self.avail_note.clone(),
            confirmed: self.confirmed,
            hardware_tested: self.hardware_tested,
            auth_required: self.auth_required,
            auth: self.auth,
            auth_note: self.auth_note.clone(),
            params: self.params.clone(),
            call: self.call,
            call_peer: self.call_peer.clone(),
            call_note: self.call_note.clone(),
            call_protocol_state: self.call_protocol.clone(),
            call_participant: self.call_participant.clone(),
            participants: self.participants,
            call_fresh: self.call_fresh,
            call_ok_text: self.call_ok_text.clone(),
            call_confirmed_at: self.call_confirmed_at,
            call_at: self.call_at,
            last_ok_text: self.last_ok_text.clone(),
            last_check_ok: self.last_check_ok,
            last_check_text: self.last_check_text.clone(),
            pending: self.pending,
            pending_id: self.pending_id,
            pending_at: self.pending_at,
            status: self.status.clone(),
            error: self.error.clone().map(|text| VinteoErrorInfo { text }),
            can_dial,
            can_hangup,
            can_check,
            can_acknowledge: self.can_acknowledge(),
            unresolved_origins: self.unresolved.len(),
            lifecycle: self.lifecycle,
        }
    }

    /// Начать shutdown без ожидания worker. Ожидание выполняется в
    /// `finish_shutdown` после остальных прикладных результатов.
    pub fn begin_shutdown(&mut self) {
        self.shutdown_was_running = self.handle.is_some() || !self.closing.is_empty();
        self.requested = false;
        self.diagnostic = false;
        // Shutdown не отправляет HangUp: физический разговор на кодеке не трогаем.
        self.stop_worker();
    }

    pub fn finish_shutdown(&mut self) -> VinteoShutdownReport {
        let was_running = self.shutdown_was_running;
        // Ограниченное ожидание фактического завершения worker'ов.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.closing.is_empty() && Instant::now() < deadline {
            self.closing.retain(|d| !d.load(Ordering::SeqCst));
            if !self.closing.is_empty() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let previously_confirmed = self.lifecycle == VinteoLifecycle::ConfirmedStopped;
        let previously_unconfirmed = self.lifecycle == VinteoLifecycle::Unconfirmed;
        self.lifecycle = if !self.closing.is_empty() {
            VinteoLifecycle::Unconfirmed
        } else if was_running || previously_confirmed {
            VinteoLifecycle::ConfirmedStopped
        } else if previously_unconfirmed {
            VinteoLifecycle::Unconfirmed
        } else {
            VinteoLifecycle::NeverStarted
        };
        let release_confirmed = self.lifecycle == VinteoLifecycle::ConfirmedStopped;
        VinteoShutdownReport {
            lifecycle: self.lifecycle,
            stop_posted: was_running,
            release_confirmed,
            unresolved_operations: self.unresolved.len(),
            pending_operation: self.pending.busy(),
            last_error: if release_confirmed || self.lifecycle == VinteoLifecycle::NeverStarted {
                None
            } else {
                Some("Vinteo worker не подтвердил остановку".into())
            },
        }
    }

    #[cfg(debug_assertions)]
    pub fn shutdown(&mut self) -> VinteoShutdownReport {
        self.begin_shutdown();
        self.finish_shutdown()
    }

    #[cfg(debug_assertions)]
    pub fn set_test_api(
        &mut self,
        factory: Arc<dyn Fn(&VinteoConfig, Arc<AtomicBool>) -> Result<Box<dyn VinteoApi>, String> + Send + Sync>,
    ) {
        self.test_api = Some(factory);
    }

    fn now_text(&self, now: Instant) -> String {
        let _ = now;
        let t = self.clock.now();
        format!("{:02}:{:02}:{:02}", t.h, t.m, t.s)
    }

    // ---- Unit-test hooks -------------------------------------------------
    // Тесты Vinteo исторически подготавливали состояния напрямую. После
    // переноса они делают это через runtime-поток, чтобы не появлялся второй
    // изменяемый источник истины.

    #[cfg(debug_assertions)]
    pub fn test_never_started_shutdown(
        clock: Arc<dyn Clock>,
        secrets: Arc<dyn SecretProtector>,
        config_locks: Arc<dyn ConfigFileLockProvider>,
        path: std::path::PathBuf,
    ) -> Result<(), String> {
        let mut service = VinteoService::new(clock, secrets, config_locks, path);
        let report = service.shutdown();
        if report.lifecycle != VinteoLifecycle::NeverStarted
            || report.stop_posted
            || report.release_confirmed
            || report.last_error.is_some()
        {
            return Err(format!("never-started shutdown: {report:?}"));
        }
        Ok(())
    }

    #[cfg(debug_assertions)]
    pub fn test_clock_text(&self) -> String {
        self.now_text(Instant::now())
    }

    #[cfg(debug_assertions)]
    pub fn test_stale_generation_events(&mut self) -> Result<(), String> {
        let gen = self.gen;
        let stale = gen.wrapping_add(1);
        let before = (
            self.auth,
            self.call,
            self.call_fresh,
            self.pending,
            self.pending_id,
        );
        self.apply_event(
            VinteoEvent::Auth {
                gen: stale,
                state: AuthState::Failed,
                note: "stale auth".into(),
            },
            gen,
            Instant::now(),
        );
        self.apply_event(
            VinteoEvent::Call {
                gen: stale,
                state: CallState::Connected,
                peer: "stale-peer".into(),
                started: None,
                fresh: Freshness::Fresh,
                note: "stale call".into(),
                protocol: "stale".into(),
                participant: "stale".into(),
                participants: 9,
            },
            gen,
            Instant::now(),
        );
        self.apply_event(
            VinteoEvent::Operation {
                gen: stale,
                op: self.pending_id.saturating_add(1),
                state: PendingOp::Reconcile,
            },
            gen,
            Instant::now(),
        );
        self.apply_event(
            VinteoEvent::CommandDone {
                gen: stale,
                op: self.pending_id.saturating_add(1),
                what: VinteoWhat::Call,
                ok: true,
                uncertain: false,
                note: "stale done".into(),
            },
            gen,
            Instant::now(),
        );
        let after = (
            self.auth,
            self.call,
            self.call_fresh,
            self.pending,
            self.pending_id,
        );
        if before != after {
            return Err("stale generation изменила прикладное состояние".into());
        }
        Ok(())
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_config(&mut self, cfg: VinteoConfig) {
        self.cfg = cfg;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_config(&self) -> &VinteoConfig {
        &self.cfg
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_config_mut(&mut self, change: impl FnOnce(&mut VinteoConfig)) {
        change(&mut self.cfg);
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_cfg_path(&mut self, path: std::path::PathBuf) {
        self.cfg_path = path;
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_requested(&mut self, requested: bool) {
        self.requested = requested;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_generation(&mut self, generation: u64) {
        self.gen = generation;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_session_secret(&mut self, secret: &str) {
        if let Some(key) = Self::device_key(&self.cfg) {
            self.session_secret = Some(SessionSecret {
                key,
                secret: secret.to_string(),
            });
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_secret_for_start(&mut self) -> Option<String> {
        self.secret_for_start()
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_install_worker(
        &mut self,
        handle: VinteoHandle,
        rx: std::sync::mpsc::Receiver<VinteoEvent>,
    ) {
        self.active_key = Self::device_key(&self.cfg);
        self.handle = Some(handle);
        self.rx = Some(rx);
        self.lifecycle = VinteoLifecycle::Running;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_api(
        &mut self,
        factory: Arc<dyn Fn(&VinteoConfig, Arc<AtomicBool>) -> Result<Box<dyn VinteoApi>, String> + Send + Sync>,
    ) {
        self.test_api = Some(factory);
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_unresolved_len(&self) -> usize {
        self.unresolved.len()
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_unresolved_op(&self, origin: &str) -> Option<u64> {
        self.unresolved.get(origin).map(|entry| entry.op)
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_has_unresolved(&self, origin: &str) -> bool {
        self.unresolved.contains_key(origin)
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_enabled(&mut self, enabled: bool) {
        self.cfg.enabled = enabled;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_call(&mut self, call: CallState) {
        self.call = call;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_call_fresh(&mut self, fresh: Freshness) {
        self.call_fresh = fresh;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_participants(&mut self, participants: usize) {
        self.participants = participants;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_call_participant(&mut self, participant: String) {
        self.call_participant = participant;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_auth(&mut self, auth: AuthState) {
        self.auth = auth;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_auth_required(&mut self, required: bool) {
        self.auth_required = required;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_confirmed(&mut self, confirmed: bool) {
        self.confirmed = confirmed;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_avail(&mut self, avail: Availability) {
        self.avail = avail;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_pending(&mut self, pending: PendingOp) {
        self.pending = pending;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_pending_id(&mut self, id: u64) {
        self.pending_id = id;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_call_at(&mut self, at: Option<(Instant, bool)>) {
        self.call_at = at;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_set_call_confirmed_at(&mut self, at: Option<Instant>) {
        self.call_confirmed_at = at;
        self.touch();
    }

    #[cfg(any(test, debug_assertions))]
    pub fn test_tick(&mut self) {
        self.tick(Instant::now(), true);
    }
}

fn parse_range(value: &str, name: &str, min: f64, max: f64) -> Result<f64, String> {
    let v = value.trim().parse::<f64>().map_err(|_| format!("{name}: нужно число от {min} до {max}"))?;
    if !v.is_finite() || v < min || v > max {
        return Err(format!("{name}: допустимо от {min} до {max}"));
    }
    Ok(v)
}

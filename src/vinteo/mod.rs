//! ВКС Vinteo: управление аппаратным кодеком через подтверждённый веб-протокол.
//! Подсистема отдельная: не связана с показом и WebSocket-протоколом Presentator.
//!
//! Протокол Vinteo ГТ2-1080 (ПО 2.9.7.1) реализован в `client.rs` по обезличенным
//! HAR-записям: вход, параметры, вызов, состояние, завершение. Эта сборка ещё не
//! проходила испытание на физическом кодеке — `hardware_tested == false`.
//!
//! Потоки: исполнитель — свой поток с reqwest::blocking, с GUI — только каналы.
//! Все изменения состояния — только в GUI-потоке. Vinteo не выставляет
//! `session.dirty`, не трогает показ и не рассылается клиентам.

pub(crate) mod client;
pub(crate) mod config;
pub(crate) mod credentials;
pub(crate) mod models;
pub(crate) mod protocol;
pub(crate) mod wire;
#[cfg(test)]
mod http_tests;
#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;
pub(crate) mod worker;

pub(crate) use config::VinteoConfig;

use super::*;
use models::{AuthState, Availability, CallState, Favorite, Freshness, PendingOp};
use protocol::{CallParams, CallProtocol, VinteoApi};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_EVENTS_PER_FRAME: usize = 256;
const START_RETRY: Duration = Duration::from_secs(5);
const CHECK_COOLDOWN: Duration = Duration::from_millis(500);

/// Действия оператора — отдельно от `App::act`/`apply` показа.
#[derive(Clone)]
pub(crate) enum VinteoAction {
    Check,
    Call { address: String },
    HangUp,
    /// Явное подтверждение оператором после неоднозначного результата: кодек
    /// опрашивается ещё раз, и только безопасное состояние снимает блокировку.
    Acknowledge,
}

/// Запросы в исполнитель.
#[derive(Clone)]
pub(crate) enum VinteoRequest {
    Check,
    Call { address: String, op: u64, protocol: CallProtocol },
    HangUp { op: u64, participant: String },
    Acknowledge { op: u64 },
    /// Только для тестов: перевести операцию в неопределённое состояние без
    /// 30-секундного ожидания.
    #[cfg(test)]
    ForceReconcile { op: u64 },
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum VinteoWhat {
    Check,
    Call,
    HangUp,
    Reconcile,
}

/// События исполнителя → GUI. `gen` — поколение подключения.
pub(crate) enum VinteoEvent {
    Availability { gen: u64, state: Availability, note: String, confirmed: bool, auth_required: bool, hardware_tested: bool },
    Auth { gen: u64, state: AuthState, note: String },
    Params { gen: u64, params: CallParams },
    /// Успешный опрос состояния: обновляет время данных, даже если само состояние
    /// не изменилось (14.3). Отправляется не чаще интервала опроса.
    StateOk { gen: u64 },
    /// Авторитетное состояние управляющей операции от исполнителя (6).
    Operation { gen: u64, op: u64, state: PendingOp },
    Call {
        gen: u64,
        state: CallState,
        peer: String,
        started: Option<Duration>,
        fresh: Freshness,
        note: String,
        protocol: String,
        participant: String,
        participants: usize,
    },
    CommandDone { gen: u64, op: u64, what: VinteoWhat, ok: bool, uncertain: bool, note: String },
    StartFailed { gen: u64, note: String },
    Stopped { gen: u64 },
}

/// Ручка исполнителя: приоритетная отмена и признак фактического выхода потока.
pub(crate) struct VinteoHandle {
    tx: std::sync::mpsc::SyncSender<VinteoRequest>,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl VinteoHandle {
    pub(crate) fn send(&self, req: VinteoRequest) -> Result<(), &'static str> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err("исполнитель остановлен");
        }
        self.tx.try_send(req).map_err(|_| "исполнитель занят, команда не отправлена")
    }

    pub(crate) fn stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let _ = self.tx.try_send(VinteoRequest::Stop);
    }
}

impl Drop for VinteoHandle {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

fn spawn<F>(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, once: bool, unresolved: Option<(u64, VinteoWhat)>, make_api: F, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> VinteoHandle
where
    F: FnOnce(&config::VinteoConfig, Arc<AtomicBool>) -> Result<Box<dyn VinteoApi>, String> + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::sync_channel(16);
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let worker_cancel = cancel.clone();
    let api_cancel = cancel.clone();
    let worker_done = done.clone();
    std::thread::spawn(move || {
        match make_api(&cfg, api_cancel) {
            Ok(api) => worker::run(gen, cfg, secret, api, rx, ev, wake, worker_cancel, once, unresolved),
            Err(e) => {
                jlog!("[Vinteo] Не удалось создать HTTP-клиент: {e}");
                let _ = ev.send(VinteoEvent::StartFailed { gen, note: format!("не удалось создать HTTP-клиент: {e}") });
                (wake)();
            }
        }
        worker_done.store(true, Ordering::SeqCst);
    });
    VinteoHandle { tx, cancel, done }
}

#[cfg(test)]
pub(crate) fn start_with(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, api: Box<dyn VinteoApi>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> VinteoHandle {
    spawn(gen, cfg, secret, false, None, move |_, _| Ok(api), ev, wake)
}

pub(crate) fn start(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, unresolved: Option<(u64, VinteoWhat)>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> Result<VinteoHandle, String> {
    client::validate_base_url(&cfg.base_url)?;
    Ok(spawn(gen, cfg, secret, false, unresolved, |c, cancel| client::HttpApi::new_with_cancel(c, cancel).map(|a| Box::new(a) as Box<dyn VinteoApi>), ev, wake))
}

/// Разовая диагностическая проверка: один цикл (доступность, вход, параметры,
/// состояние) и остановка. Постоянный опрос не запускается.
pub(crate) fn start_diagnostic(gen: u64, cfg: config::VinteoConfig, secret: Option<String>, ev: Sender<VinteoEvent>, wake: Arc<dyn Fn() + Send + Sync>) -> Result<VinteoHandle, String> {
    client::validate_base_url(&cfg.base_url)?;
    Ok(spawn(gen, cfg, secret, true, None, |c, cancel| client::HttpApi::new_with_cancel(c, cancel).map(|a| Box::new(a) as Box<dyn VinteoApi>), ev, wake))
}

/// Форма настроек в интерфейсе.
#[derive(Clone)]
pub(crate) struct VinteoForm {
    pub(crate) base_url: String,
    pub(crate) username: String,
    pub(crate) password: String,
    pub(crate) save_password: bool,
    pub(crate) insecure: bool,
    pub(crate) connection_timeout: String,
    pub(crate) request_timeout: String,
    pub(crate) poll_interval: String,
    pub(crate) protocol: String,
}

impl VinteoForm {
    fn from_cfg(cfg: &config::VinteoConfig) -> Self {
        Self {
            base_url: cfg.base_url.clone(),
            username: cfg.username.clone(),
            password: String::new(),
            save_password: cfg.save_password,
            insecure: cfg.insecure_skip_tls_verify,
            connection_timeout: format!("{}", cfg.connection_timeout),
            request_timeout: format!("{}", cfg.request_timeout),
            poll_interval: format!("{}", cfg.poll_interval),
            protocol: cfg.call_protocol.clone(),
        }
    }
}

/// Пароль текущего сеанса, привязанный к origin и логину (VK-02/14.1).
struct SessionSecret {
    /// `origin|username` — тот же ключ, что у текущего устройства.
    key: String,
    secret: String,
}

/// Неподтверждённая управляющая команда, переживающая смену Worker/Disconnect
/// в рамках запуска Presentator (P1 №2). В JSON не пишется.
#[derive(Clone)]
struct UnresolvedOp {
    op: u64,
    what: VinteoWhat,
    #[allow(dead_code)] // сохраняется для диагностики/тестов
    peer: String,
    at: Instant,
}

/// Состояние подсистемы в GUI-потоке.
pub(crate) struct VinteoState {
    pub(crate) cfg: config::VinteoConfig,
    pub(crate) form: VinteoForm,
    pub(crate) cfg_path: Option<std::path::PathBuf>,
    session_secret: Option<SessionSecret>,
    pub(crate) gen: u64,
    /// Оператор явно запросил подключение. Только память, не JSON; при запуске false.
    pub(crate) requested: bool,
    /// Разовая диагностическая проверка (без постоянного опроса).
    pub(crate) diagnostic: bool,
    /// Компактный запрос пароля при подключении.
    pub(crate) password_prompt: bool,
    pub(crate) password_input: String,
    pub(crate) handle: Option<VinteoHandle>,
    pub(crate) rx: Option<Receiver<VinteoEvent>>,
    pub(crate) avail: Availability,
    pub(crate) avail_note: String,
    pub(crate) confirmed: bool,
    pub(crate) hardware_tested: bool,
    pub(crate) auth_required: bool,
    pub(crate) auth: AuthState,
    pub(crate) auth_note: String,
    pub(crate) params: Option<CallParams>,
    pub(crate) call: CallState,
    pub(crate) call_peer: String,
    pub(crate) call_note: String,
    pub(crate) call_protocol: String,
    pub(crate) call_participant: String,
    pub(crate) participants: usize,
    pub(crate) call_fresh: Freshness,
    pub(crate) call_ok_text: String,
    pub(crate) call_confirmed_at: Option<Instant>,
    pub(crate) call_at: Option<(Instant, bool)>,
    pub(crate) last_ok_text: String,
    /// Результат последней разовой проверки (историческая справка, не сессия).
    pub(crate) last_check_ok: Option<bool>,
    pub(crate) last_check_text: String,
    pub(crate) pending: PendingOp,
    pub(crate) pending_id: u64,
    pub(crate) pending_at: Option<Instant>,
    pub(crate) pending_peer: String,
    /// Тип текущей операции (Call/HangUp) для сохранения неопределённости.
    pending_what: VinteoWhat,
    /// Неопределённые операции по нормализованному origin: переживают
    /// Disconnect/Connect и не перезаписывают друг друга у разных кодеков.
    unresolved: HashMap<String, UnresolvedOp>,
    pub(crate) op_seq: u64,
    pub(crate) check_at: Option<Instant>,
    pub(crate) next_start: Option<Instant>,
    /// Ключ device+login, с которым запущен текущий исполнитель.
    active_key: Option<String>,
    closing: Vec<Arc<AtomicBool>>,
    pub(crate) dial_edit: String,
    pub(crate) fav_edit: Option<(Option<Favorite>, String, String)>,
    pub(crate) status: String,
    /// Только тесты: подменить боевой HTTP-клиент MockApi без сети.
    #[cfg(test)]
    pub(crate) test_api: Option<Arc<dyn Fn(&VinteoConfig, Arc<AtomicBool>) -> Result<Box<dyn VinteoApi>, String> + Send + Sync>>,
}

impl VinteoState {
    pub(crate) fn new() -> Self {
        Self::with_cfg(config::load())
    }

    fn with_cfg(cfg: config::VinteoConfig) -> Self {
        Self {
            form: VinteoForm::from_cfg(&cfg),
            cfg,
            cfg_path: None,
            session_secret: None,
            gen: 0,
            requested: false,
            diagnostic: false,
            password_prompt: false,
            password_input: String::new(),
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
            pending_peer: String::new(),
            pending_what: VinteoWhat::Call,
            unresolved: HashMap::new(),
            op_seq: 0,
            check_at: None,
            next_start: None,
            active_key: None,
            closing: Vec::new(),
            dial_edit: String::new(),
            fav_edit: None,
            status: String::new(),
            #[cfg(test)]
            test_api: None,
        }
    }

    fn device_key(cfg: &VinteoConfig) -> Option<String> {
        let origin = client::origin_key(&cfg.base_url)?;
        Some(format!("{origin}|{}", cfg.username.trim()))
    }

    /// Пароль сеанса, если он всё ещё относится к текущему устройству и логину.
    fn secret_for_start(&mut self) -> Option<String> {
        let key = Self::device_key(&self.cfg);
        if let Some(s) = &self.session_secret {
            if key.as_deref() == Some(s.key.as_str()) {
                return Some(s.secret.clone());
            }
            // Устройство или логин сменились — старый пароль не переносим.
            self.session_secret = None;
        }
        let blob = self.cfg.credential.as_deref()?;
        // Сохранённый blob тоже привязан к устройству: иначе смена адреса другой
        // копией программы отправила бы старый пароль новому кодеку (14.1).
        let current_origin = client::origin_key(&self.cfg.base_url).unwrap_or_default();
        if (!self.cfg.credential_origin.is_empty() && self.cfg.credential_origin != current_origin)
            || (!self.cfg.credential_username.is_empty() && self.cfg.credential_username != self.cfg.username.trim())
        {
            self.status = "Vinteo: сохранённый пароль относится к другому устройству или логину — введите пароль заново".into();
            return None;
        }
        match credentials::unprotect(blob) {
            Ok(secret) => {
                if let Some(k) = key {
                    self.session_secret = Some(SessionSecret { key: k, secret: secret.clone() });
                }
                Some(secret)
            }
            Err(e) => {
                self.status = format!("Vinteo: сохранённый пароль не удалось расшифровать: {e} — введите пароль в настройках");
                jlog!("[Vinteo] Не удалось расшифровать сохранённый пароль: {e}");
                None
            }
        }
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

    pub(crate) fn can_dial(&self) -> Result<(), &'static str> {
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

    pub(crate) fn can_hangup(&self) -> Result<(), &'static str> {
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

    pub(crate) fn can_check(&self) -> Result<(), &'static str> {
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

    pub(crate) fn can_acknowledge(&self) -> bool {
        self.pending == PendingOp::Reconcile && self.handle.is_some()
    }

    /// Есть ли активное (запрошенное оператором) подключение.
    pub(crate) fn active(&self) -> bool {
        self.requested && self.handle.is_some() && !self.diagnostic
    }

    /// Успешно ли завершились вход и получение состояния.
    pub(crate) fn connected(&self) -> bool {
        self.active()
            && matches!(self.auth, AuthState::Authenticated | AuthState::NotRequired)
            && self.call_fresh.is_fresh()
            && self.avail == Availability::Online
    }
}

impl Default for VinteoState {
    fn default() -> Self {
        Self::with_cfg(VinteoConfig::default())
    }
}

fn now_text() -> String {
    let t = screen::local_time();
    format!("{:02}:{:02}:{:02}", t.h, t.m, t.s)
}

impl App {
    pub(crate) fn act_vinteo(&mut self, action: VinteoAction) {
        match action {
            VinteoAction::Check => {
                if let Err(reason) = self.vinteo.can_check() {
                    self.vinteo.status = format!("Vinteo: {reason}");
                    return;
                }
                let Some(h) = &self.vinteo.handle else {
                    self.vinteo.status = "Vinteo: исполнитель не запущен".into();
                    return;
                };
                match h.send(VinteoRequest::Check) {
                    Ok(()) => {
                        self.vinteo.check_at = Some(Instant::now());
                        self.vinteo.status = "Vinteo: проверяем подключение…".into();
                    }
                    Err(e) => self.vinteo.status = format!("Vinteo: {e}"),
                }
            }
            VinteoAction::Call { address } => {
                let address = address.trim().to_string();
                if let Err(reason) = self.vinteo.can_dial() {
                    self.vinteo.status = format!("Vinteo: {reason}");
                    return;
                }
                if address.is_empty() {
                    self.vinteo.status = "Vinteo: укажите адрес абонента".into();
                    return;
                }
                let op = self.next_vinteo_op();
                let protocol = CallProtocol::from_config(&self.vinteo.cfg.call_protocol);
                let Some(h) = &self.vinteo.handle else {
                    self.vinteo.status = "Vinteo: исполнитель не запущен".into();
                    return;
                };
                match h.send(VinteoRequest::Call { address: address.clone(), op, protocol }) {
                    Ok(()) => {
                        self.vinteo.pending = PendingOp::DialRequest;
                        self.vinteo.pending_id = op;
                        self.vinteo.pending_at = Some(Instant::now());
                        self.vinteo.pending_peer = address;
                        self.vinteo.pending_what = VinteoWhat::Call;
                        self.vinteo.status = "Vinteo: отправляем команду вызова…".into();
                    }
                    Err(e) => self.vinteo.status = format!("Vinteo: {e}"),
                }
            }
            VinteoAction::HangUp => {
                if let Err(reason) = self.vinteo.can_hangup() {
                    self.vinteo.status = format!("Vinteo: {reason}");
                    return;
                }
                let op = self.next_vinteo_op();
                let participant = self.vinteo.call_participant.clone();
                let Some(h) = &self.vinteo.handle else {
                    self.vinteo.status = "Vinteo: исполнитель не запущен".into();
                    return;
                };
                match h.send(VinteoRequest::HangUp { op, participant }) {
                    Ok(()) => {
                        self.vinteo.pending = PendingOp::HangUpRequest;
                        self.vinteo.pending_id = op;
                        self.vinteo.pending_at = Some(Instant::now());
                        self.vinteo.pending_what = VinteoWhat::HangUp;
                        self.vinteo.status = "Vinteo: завершаем…".into();
                    }
                    Err(e) => self.vinteo.status = format!("Vinteo: {e}"),
                }
            }
            VinteoAction::Acknowledge => {
                if !self.vinteo.can_acknowledge() {
                    self.vinteo.status = "Vinteo: подтверждать нечего".into();
                    return;
                }
                let op = self.vinteo.pending_id;
                let Some(h) = &self.vinteo.handle else {
                    self.vinteo.status = "Vinteo: исполнитель не запущен".into();
                    return;
                };
                match h.send(VinteoRequest::Acknowledge { op }) {
                    Ok(()) => {
                        self.vinteo.pending_at = Some(Instant::now());
                        self.vinteo.status = "Vinteo: сверяем состояние…".into();
                    }
                    Err(e) => self.vinteo.status = format!("Vinteo: {e}"),
                }
            }
        }
    }

    fn next_vinteo_op(&mut self) -> u64 {
        self.vinteo.op_seq = self.vinteo.op_seq.wrapping_add(1).max(1);
        self.vinteo.op_seq
    }

    pub(crate) fn poll_vinteo(&mut self, ctx: &egui::Context) {
        let gen = self.vinteo.gen;
        let mut processed = 0;
        while processed < MAX_EVENTS_PER_FRAME {
            let Some(ev) = self.vinteo.rx.as_ref().and_then(|r| r.try_recv().ok()) else { break };
            processed += 1;
            match ev {
                VinteoEvent::Availability { gen: g, state, note, confirmed, auth_required, hardware_tested } if g == gen => {
                    self.vinteo.avail = state;
                    self.vinteo.avail_note = note;
                    self.vinteo.confirmed = confirmed;
                    self.vinteo.auth_required = auth_required;
                    self.vinteo.hardware_tested = hardware_tested;
                    if state == Availability::Online {
                        self.vinteo.last_ok_text = now_text();
                    }
                }
                VinteoEvent::Auth { gen: g, state, note } if g == gen => {
                    self.vinteo.auth = state;
                    self.vinteo.auth_note = note;
                    if matches!(state, AuthState::Expired | AuthState::Failed | AuthState::Unknown) && self.vinteo.call_fresh == Freshness::Fresh {
                        self.vinteo.call_fresh = Freshness::Stale;
                    }
                    if state == AuthState::Authenticated {
                        self.vinteo.params = None;
                    }
                }
                VinteoEvent::Params { gen: g, params } if g == gen => {
                    self.vinteo.params = Some(params);
                }
                VinteoEvent::StateOk { gen: g } if g == gen => {
                    if self.vinteo.call_fresh.is_fresh() {
                        self.vinteo.call_confirmed_at = Some(Instant::now());
                        self.vinteo.call_ok_text = now_text();
                    }
                }
                VinteoEvent::Operation { gen: g, op, state } if g == gen => {
                    // Worker — источник истины: GUI только применяет его состояние.
                    if op == self.vinteo.pending_id {
                        self.vinteo.pending = state;
                        if state == PendingOp::None {
                            self.vinteo.pending_at = None;
                        }
                    }
                    let origin = client::origin_key(&self.vinteo.cfg.base_url).unwrap_or_default();
                    match state {
                        PendingOp::Reconcile => {
                            // Запись своя для каждого origin; более новая операция
                            // того же устройства не затирается запоздалым событием.
                            let newer = self.vinteo.unresolved.get(&origin).is_some_and(|u| u.op > op);
                            if !newer {
                                let entry = UnresolvedOp {
                                    op,
                                    what: self.vinteo.pending_what,
                                    peer: self.vinteo.pending_peer.clone(),
                                    at: Instant::now(),
                                };
                                self.vinteo.unresolved.insert(origin, entry);
                            }
                        }
                        PendingOp::None => {
                            if self.vinteo.unresolved.get(&origin).is_some_and(|u| u.op == op) {
                                self.vinteo.unresolved.remove(&origin);
                            }
                        }
                        _ => {}
                    }
                }
                VinteoEvent::Call { gen: g, state, peer, started, fresh, note, protocol, participant, participants } if g == gen => {
                    self.vinteo.call = state;
                    self.vinteo.call_peer = peer;
                    self.vinteo.call_note = note;
                    self.vinteo.call_fresh = fresh;
                    self.vinteo.call_protocol = protocol;
                    self.vinteo.call_participant = participant;
                    self.vinteo.participants = participants;
                    if fresh == Freshness::Fresh {
                        self.vinteo.call_confirmed_at = Some(Instant::now());
                        self.vinteo.call_ok_text = now_text();
                        if state == CallState::Connected && self.vinteo.call_at.is_none() {
                            self.vinteo.call_at = Some(match started.and_then(|d| Instant::now().checked_sub(d)) {
                                Some(at) => (at, true),
                                None => (Instant::now(), false),
                            });
                        } else if !state.active() && state != CallState::Unknown {
                            self.vinteo.call_at = None;
                        }
                    }
                    // Блокировку операции снимает только событие Operation от worker.
                }
                VinteoEvent::CommandDone { gen: g, op, what, ok, uncertain, note } if g == gen => {
                    self.vinteo_command_done(op, what, ok, uncertain, &note);
                }
                VinteoEvent::Stopped { gen: g } if g == gen => {
                    self.vinteo.handle = None;
                    self.vinteo.rx = None;
                    self.vinteo.pending = PendingOp::None;
                    self.vinteo.pending_at = None;
                    if self.vinteo.diagnostic {
                        self.vinteo.diagnostic = false;
                        // После проверки нет живой сессии: снимок — исторический,
                        // таймер разговора замирает (P2 №6).
                        if self.vinteo.call != CallState::Unknown {
                            self.vinteo.call_fresh = Freshness::Stale;
                        }
                        self.vinteo.last_check_text = now_text();
                        let auth_ok = matches!(self.vinteo.auth, AuthState::Authenticated | AuthState::NotRequired);
                        let state_ok = self.vinteo.call != CallState::Unknown && self.vinteo.call_note.is_empty();
                        self.vinteo.last_check_ok = Some(auth_ok && state_ok);
                        self.vinteo.status = if self.vinteo.auth == AuthState::Failed {
                            format!("Vinteo: проверка завершена — авторизация не пройдена ({})", self.vinteo.auth_note)
                        } else if self.vinteo.call == CallState::Unknown && !self.vinteo.call_note.is_empty() {
                            format!("Vinteo: проверка завершена — {}", self.vinteo.call_note)
                        } else {
                            "Vinteo: проверка завершена".into()
                        };
                        jlog!("[Vinteo] Разовая проверка завершена");
                    } else if !self.vinteo.requested && self.vinteo.call != CallState::Unknown {
                        self.vinteo.call_fresh = Freshness::Stale;
                    }
                }
                VinteoEvent::StartFailed { gen: g, note } if g == gen => {
                    self.vinteo.handle = None;
                    self.vinteo.rx = None;
                    self.vinteo.requested = false;
                    self.vinteo.diagnostic = false;
                    self.vinteo.next_start = Some(Instant::now() + START_RETRY);
                    self.vinteo.status = format!("Vinteo: {note}");
                }
                _ => {}
            }
        }
        if processed == MAX_EVENTS_PER_FRAME {
            ctx.request_repaint();
        }
        if self.vinteo.call.active() && self.vinteo.call_fresh.is_fresh() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn vinteo_command_done(&mut self, op: u64, what: VinteoWhat, ok: bool, uncertain: bool, note: &str) {
        if what == VinteoWhat::Check {
            if !self.vinteo.pending.busy() {
                self.vinteo.status = if ok { "Vinteo: кодек отвечает".into() } else { format!("Vinteo: {note}") };
            }
            return;
        }
        if op != self.vinteo.pending_id {
            return; // запоздалое событие прежней операции
        }
        // CommandDone только показывает сообщение. Состояние операции меняет
        // исключительно событие Operation от worker (18).
        if what == VinteoWhat::Reconcile {
            self.vinteo.status = if ok {
                "Vinteo: состояние сверено".into()
            } else {
                format!("Vinteo: {note}")
            };
            return;
        }
        if !self.vinteo.pending.busy() {
            return;
        }
        self.vinteo.pending_at = Some(Instant::now());
        match (what, ok, uncertain) {
            (VinteoWhat::Call, true, _) => self.vinteo.status = "Vinteo: команда вызова принята, ждём соединения".into(),
            (VinteoWhat::Call, false, true) => self.vinteo.status = format!("Vinteo: вызов не подтверждён: {note}"),
            (VinteoWhat::Call, false, false) => self.vinteo.status = format!("Vinteo: вызов не выполнен: {note}"),
            (VinteoWhat::HangUp, true, _) => self.vinteo.status = "Vinteo: завершение принято, ждём подтверждения".into(),
            (VinteoWhat::HangUp, false, true) => self.vinteo.status = format!("Vinteo: завершение не подтверждено: {note}"),
            (VinteoWhat::HangUp, false, false) => self.vinteo.status = format!("Vinteo: завершить не удалось: {note}"),
            (VinteoWhat::Check | VinteoWhat::Reconcile, _, _) => {}
        }
    }

    /// Синхронизация жизненного цикла. Сеть к кодеку не создаётся, пока оператор
    /// явно не нажал «Подключиться»; сохранённая конфигурация сама не подключает.
    pub(crate) fn vinteo_sync(&mut self, ctx: &egui::Context) {
        let was_closing = !self.vinteo.closing.is_empty();
        self.vinteo.closing.retain(|d| !d.load(Ordering::SeqCst));
        if was_closing && self.vinteo.closing.is_empty() && !self.vinteo.requested && !self.vinteo.diagnostic {
            jlog!("[Vinteo] Исполнитель остановлен — конференция не затронута");
        }
        let cfg_ok = self.vinteo.cfg.enabled
            && self.net.server.is_none()
            && client::validate_base_url(&self.vinteo.cfg.base_url).is_ok();
        if self.vinteo.diagnostic {
            if !cfg_ok {
                self.vinteo.diagnostic = false;
                self.vinteo_stop();
            }
            return;
        }
        if !self.vinteo.requested {
            if self.vinteo.handle.is_some() {
                self.vinteo_stop();
            }
            return;
        }
        if !cfg_ok {
            // Интеграция выключена или окно стало машиной показа: отключаемся.
            self.vinteo.requested = false;
            self.vinteo_stop();
            self.vinteo.avail = Availability::Disabled;
            self.vinteo.avail_note = "отключено: интеграция выключена или роль машины показа".into();
            jlog!("[Vinteo] Подключение остановлено: настройки или роль окна изменились");
            return;
        }
        let key = Self::vinteo_device_key(&self.vinteo.cfg);
        if self.vinteo.handle.is_some() && key.as_deref() != self.vinteo.active_key.as_deref() {
            // Адрес/логин изменились (в т.ч. другой копией) — прежняя сессия не
            // должна управлять новым устройством; нужно подключиться заново.
            self.vinteo.requested = false;
            self.vinteo_stop();
            self.vinteo.status = "Vinteo: устройство или логин изменились — нажмите «Подключиться»".into();
            jlog!("[Vinteo] Устройство или логин изменились — подключение остановлено");
            return;
        }
        if self.vinteo.handle.is_none() {
            if !self.vinteo.closing.is_empty() {
                return;
            }
            if self.vinteo.next_start.is_some_and(|t| Instant::now() < t) {
                return;
            }
            self.vinteo_start(ctx);
        }
    }

    fn vinteo_device_key(cfg: &VinteoConfig) -> Option<String> {
        VinteoState::device_key(cfg)
    }

    /// Оператор нажал «Подключиться».
    pub(crate) fn vinteo_connect(&mut self, ctx: &egui::Context) {
        if !self.vinteo.cfg.enabled {
            self.vinteo.status = "Vinteo: интеграция выключена — включите её в настройках".into();
            return;
        }
        if let Err(e) = client::validate_base_url(&self.vinteo.cfg.base_url) {
            self.vinteo.status = format!("Vinteo: {e}");
            return;
        }
        if self.vinteo.requested && (self.vinteo.handle.is_some() || !self.vinteo.closing.is_empty()) {
            return; // повторное нажатие не создаёт второй исполнитель
        }
        if !self.vinteo.closing.is_empty() || self.vinteo.handle.is_some() {
            self.vinteo.status = "Vinteo: дождитесь завершения текущей проверки или отключения".into();
            return;
        }
        if self.vinteo.secret_for_start().is_none() {
            self.vinteo.password_prompt = true;
            self.vinteo.status = "Vinteo: для подключения нужен пароль".into();
            return;
        }
        self.vinteo.password_prompt = false;
        self.vinteo.requested = true;
        self.vinteo.diagnostic = false;
        self.vinteo.next_start = None;
        self.vinteo.status = "Vinteo: подключение…".into();
        jlog!("[Vinteo] Оператор запросил подключение");
        self.vinteo_start(ctx);
    }

    /// Пароль, введённый в компактном диалоге подключения.
    pub(crate) fn vinteo_connect_with_password(&mut self, ctx: &egui::Context) {
        let password = std::mem::take(&mut self.vinteo.password_input);
        if password.is_empty() {
            self.vinteo.status = "Vinteo: пароль не введён".into();
            return;
        }
        if self.vinteo.cfg.save_password {
            match credentials::protect(&password) {
                Ok(blob) => {
                    let origin = client::origin_key(&self.vinteo.cfg.base_url).unwrap_or_default();
                    let username = self.vinteo.cfg.username.trim().to_string();
                    if self
                        .vinteo_update(|disk| {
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
                    self.vinteo.status = format!("Vinteo: пароль не сохранён: {e}");
                    return;
                }
            }
        }
        let Some(key) = Self::vinteo_device_key(&self.vinteo.cfg) else {
            self.vinteo.status = "Vinteo: адрес кодека не задан".into();
            return;
        };
        self.vinteo.session_secret = Some(SessionSecret { key, secret: password });
        self.vinteo.password_prompt = false;
        self.vinteo.requested = true;
        self.vinteo.diagnostic = false;
        self.vinteo.next_start = None;
        self.vinteo.status = "Vinteo: подключение…".into();
        jlog!("[Vinteo] Оператор запросил подключение (пароль введён в диалоге)");
        self.vinteo_start(ctx);
    }

    /// Оператор нажал «Отключиться». Конференцию не трогаем: только прекращаем
    /// локальное управление и освобождаем HTTP-сессию.
    pub(crate) fn vinteo_disconnect(&mut self) {
        let was = self.vinteo.requested || self.vinteo.diagnostic;
        self.vinteo.requested = false;
        self.vinteo.diagnostic = false;
        self.vinteo.password_prompt = false;
        self.vinteo_stop();
        self.vinteo.avail = Availability::Unknown;
        self.vinteo.avail_note = "не подключено".into();
        self.vinteo.auth = AuthState::Unknown;
        self.vinteo.auth_note.clear();
        self.vinteo.params = None;
        self.vinteo.call = CallState::Unknown;
        self.vinteo.call_peer.clear();
        self.vinteo.call_note.clear();
        self.vinteo.call_protocol.clear();
        self.vinteo.call_participant.clear();
        self.vinteo.participants = 0;
        self.vinteo.call_fresh = Freshness::Unknown;
        self.vinteo.call_at = None;
        self.vinteo.call_confirmed_at = None;
        self.vinteo.call_ok_text.clear();
        self.vinteo.last_ok_text.clear();
        self.vinteo.status = "Vinteo: отключено от кодека (разговор не тронут)".into();
        if was {
            jlog!("[Vinteo] Оператор отключился — фоновый опрос остановлен, конференция не затронута");
        }
    }

    /// Разовая диагностическая проверка без постоянного опроса.
    pub(crate) fn vinteo_check_once(&mut self, ctx: &egui::Context) {
        if let Err(reason) = self.vinteo.can_check() {
            self.vinteo.status = format!("Vinteo: {reason}");
            return;
        }
        if !self.vinteo.closing.is_empty() {
            self.vinteo.status = "Vinteo: дождитесь завершения предыдущего подключения".into();
            return;
        }
        if self.vinteo.handle.is_some() {
            // Уже подключены — используем существующий исполнитель.
            self.act_vinteo(VinteoAction::Check);
            return;
        }
        let secret = self.vinteo.secret_for_start();
        self.vinteo.gen = self.vinteo.gen.wrapping_add(1);
        let gen = self.vinteo.gen;
        let (tx, rx) = channel();
        let c = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c.request_repaint());
        let cfg = self.vinteo.cfg.clone();
        #[cfg(test)]
        let started = if let Some(factory) = self.vinteo.test_api.clone() {
            match factory(&cfg, Arc::new(AtomicBool::new(false))) {
                Ok(api) => Ok(spawn(gen, cfg, secret, true, None, move |_, _| Ok(api), tx, wake)),
                Err(e) => Err(e),
            }
        } else {
            start_diagnostic(gen, cfg, secret, tx, wake)
        };
        #[cfg(not(test))]
        let started = start_diagnostic(gen, cfg, secret, tx, wake);
        match started {
            Ok(h) => {
                self.vinteo.handle = Some(h);
                self.vinteo.rx = Some(rx);
                self.vinteo.diagnostic = true;
                self.vinteo.check_at = Some(Instant::now());
                self.vinteo.avail = Availability::Connecting;
                self.vinteo.avail_note.clear();
                self.vinteo.status = "Vinteo: разовая проверка…".into();
                jlog!("[Vinteo] Разовая проверка начата");
            }
            Err(e) => self.vinteo.status = format!("Vinteo: {e}"),
        }
    }

    fn vinteo_start(&mut self, ctx: &egui::Context) {
        self.vinteo.gen = self.vinteo.gen.wrapping_add(1);
        let gen = self.vinteo.gen;
        let (tx, rx) = channel();
        let c = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c.request_repaint());
        let secret = self.vinteo.secret_for_start();
        let key = Self::vinteo_device_key(&self.vinteo.cfg);
        let cfg = self.vinteo.cfg.clone();
        // Неопределённая операция восстанавливается только для того же кодекa
        // (origin), даже если логин сменился.
        let origin = client::origin_key(&cfg.base_url).unwrap_or_default();
        let restored = self.vinteo.unresolved.get(&origin).map(|u| (u.op, u.what, u.at));
        let unresolved = restored.map(|(op, what, _)| (op, what));
        #[cfg(test)]
        let started = if let Some(factory) = self.vinteo.test_api.clone() {
            match factory(&cfg, Arc::new(AtomicBool::new(false))) {
                Ok(api) => Ok(spawn(gen, cfg, secret, false, unresolved, move |_, _| Ok(api), tx, wake)),
                Err(e) => Err(e),
            }
        } else {
            start(gen, cfg, secret, unresolved, tx, wake)
        };
        #[cfg(not(test))]
        let started = start(gen, cfg, secret, unresolved, tx, wake);
        match started {
            Ok(h) => {
                self.vinteo.handle = Some(h);
                self.vinteo.rx = Some(rx);
                self.vinteo.next_start = None;
                self.vinteo.active_key = key;
                self.vinteo.avail = Availability::Connecting;
                self.vinteo.avail_note.clear();
                self.vinteo.confirmed = false;
                self.vinteo.auth_required = true;
                self.vinteo.auth = AuthState::Unknown;
                self.vinteo.auth_note.clear();
                self.vinteo.params = None;
                self.vinteo.call = CallState::Unknown;
                self.vinteo.call_note.clear();
                self.vinteo.call_peer.clear();
                self.vinteo.call_protocol.clear();
                self.vinteo.call_participant.clear();
                self.vinteo.participants = 0;
                self.vinteo.call_fresh = Freshness::Unknown;
                self.vinteo.call_ok_text.clear();
                self.vinteo.call_confirmed_at = None;
                self.vinteo.call_at = None;
                self.vinteo.pending = PendingOp::None;
                self.vinteo.pending_at = None;
                self.vinteo.check_at = None;
                self.vinteo.last_check_ok = None;
                self.vinteo.last_check_text.clear();
                if let Some((op, what, at)) = restored {
                    // Прежняя команда остаётся неопределённой: новый Worker тоже
                    // начнёт с Reconcile, пока оператор не подтвердит сверку.
                    self.vinteo.pending = PendingOp::Reconcile;
                    self.vinteo.pending_id = op;
                    self.vinteo.pending_what = what;
                    self.vinteo.pending_at = Some(at);
                    self.vinteo.status = "Vinteo: есть неподтверждённая операция — проверьте состояние и нажмите «Подтвердить состояние»".into();
                }
            }
            Err(e) => {
                self.vinteo.status = format!("Vinteo: {e}");
                self.vinteo.requested = false;
                self.vinteo.pending = PendingOp::None;
                self.vinteo.next_start = Some(Instant::now() + START_RETRY);
            }
        }
    }

    /// Идёт остановка прежнего исполнителя (UI: «Отключение…»).
    pub(crate) fn vinteo_is_closing(&self) -> bool {
        !self.vinteo.closing.is_empty()
    }

    /// Забрать флаги завершения остановленных исполнителей (неблокирующее ожидание).
    pub(crate) fn take_vinteo_closing_flags(&mut self) -> Vec<std::sync::Arc<std::sync::atomic::AtomicBool>> {
        std::mem::take(&mut self.vinteo.closing)
    }

    pub(crate) fn vinteo_stop(&mut self) {        // Отправленная, но не подтверждённая команда не должна потеряться при
        // остановке Worker: сохраняем минимум для сверки (P1 №2).
        if self.vinteo.pending.busy() {
            // Origin берём у фактически запущенного исполнителя: при смене адреса
            // cfg уже может содержать новый кодек, а команда ушла старому.
            let origin = self
                .vinteo
                .active_key
                .as_deref()
                .and_then(|k| k.split('|').next())
                .map(|s| s.to_string())
                .unwrap_or_else(|| client::origin_key(&self.vinteo.cfg.base_url).unwrap_or_default());
            let op = self.vinteo.pending_id;
            let newer = self.vinteo.unresolved.get(&origin).is_some_and(|u| u.op > op);
            if !newer {
                self.vinteo.unresolved.insert(
                    origin.clone(),
                    UnresolvedOp {
                        op,
                        what: self.vinteo.pending_what,
                        peer: self.vinteo.pending_peer.clone(),
                        at: Instant::now(),
                    },
                );
            }
        }
        if let Some(h) = self.vinteo.handle.take() {
            h.stop();
            self.vinteo.closing.push(h.done.clone());
        }
        self.vinteo.rx = None;
        self.vinteo.active_key = None;
        self.vinteo.pending = PendingOp::None;
        self.vinteo.pending_at = None;
        if self.vinteo.call != CallState::Unknown {
            self.vinteo.call_fresh = Freshness::Stale;
        }
    }

    fn vinteo_path(&self) -> std::path::PathBuf {
        self.vinteo.cfg_path.clone().unwrap_or_else(config::settings_path)
    }

    /// Изменение настроек под межпроцессной блокировкой. Если другой экземпляр
    /// сменил устройство/логин, временный пароль и исполнитель сбрасываются.
    fn vinteo_update(&mut self, change: impl FnOnce(&mut VinteoConfig)) -> Result<(), String> {
        let old_key = Self::vinteo_device_key(&self.vinteo.cfg);
        let path = self.vinteo_path();
        match config::update(&path, change) {
            Ok(cfg) => {
                self.vinteo.cfg = cfg;
                let new_key = Self::vinteo_device_key(&self.vinteo.cfg);
                if old_key != new_key {
                    self.vinteo.session_secret = None;
                    self.vinteo.requested = false;
                    self.vinteo.diagnostic = false;
                    self.vinteo_stop();
                }
                Ok(())
            }
            Err(e) => {
                jlog!("[Vinteo] Не удалось сохранить настройки: {e}");
                self.vinteo.status = format!("Vinteo: настройки не сохранены: {e}");
                Err(e)
            }
        }
    }

    pub(crate) fn vinteo_set_enabled(&mut self, enabled: bool, ctx: &egui::Context) {
        let old = self.vinteo.cfg.enabled;
        self.vinteo.cfg.enabled = enabled;
        if self.vinteo_update(|disk| disk.enabled = enabled).is_err() {
            self.vinteo.cfg.enabled = old;
            return;
        }
        if !enabled {
            // Выключение интеграции останавливает активное подключение.
            self.vinteo.requested = false;
            self.vinteo.diagnostic = false;
            self.vinteo_stop();
        }
        // Включение само не подключает: оператор нажимает «Подключиться».
        self.vinteo.status = if enabled {
            "Vinteo: интеграция включена — нажмите «Подключиться»".into()
        } else {
            "Vinteo: интеграция выключена".into()
        };
        self.vinteo_sync(ctx);
    }

    pub(crate) fn vinteo_fav_save(&mut self, original: Option<&Favorite>, fav: Favorite) -> Result<(), String> {
        let orig = original.cloned();
        self.vinteo_update(|disk| {
            if let Some(o) = &orig {
                if let Some(i) = disk.favorites.iter().position(|f| f == o) {
                    disk.favorites[i] = fav.clone();
                    return;
                }
                if let Some(i) = disk.favorites.iter().position(|f| f.address == o.address) {
                    disk.favorites[i] = fav.clone();
                    return;
                }
            }
            disk.favorites.push(fav.clone());
        })
    }

    pub(crate) fn vinteo_fav_remove(&mut self, target: &Favorite) -> Result<(), String> {
        self.vinteo_update(|disk| disk.favorites.retain(|f| f.address != target.address))
    }

    pub(crate) fn vinteo_has_password(&self) -> bool {
        self.vinteo.cfg.credential.is_some() || self.vinteo.session_secret.is_some()
    }

    pub(crate) fn vinteo_clear_credentials(&mut self) -> Result<(), String> {
        self.vinteo_update(|disk| {
            disk.credential = None;
            disk.credential_origin.clear();
            disk.credential_username.clear();
        })?;
        self.vinteo.session_secret = None;
        self.vinteo.form.password.clear();
        Ok(())
    }

    /// Зафиксировать выбор протокола вызова (без перезапуска исполнителя).
    pub(crate) fn vinteo_set_protocol(&mut self, protocol: CallProtocol) {
        let s = protocol.as_str().to_string();
        self.vinteo.form.protocol = s.clone();
        self.vinteo.cfg.call_protocol = s.clone();
        if let Err(e) = self.vinteo_update(|disk| disk.call_protocol = s) {
            self.vinteo.status = format!("Vinteo: {e}");
        }
    }

    /// Применение настроек: валидация -> подготовка -> запись -> память -> перезапуск.
    pub(crate) fn vinteo_apply(&mut self, ctx: &egui::Context) {
        let was_requested = self.vinteo.requested;
        let url = match client::validate_base_url(&self.vinteo.form.base_url) {
            Ok(url) => url,
            Err(e) => {
                self.vinteo.status = format!("Vinteo: {e}");
                return;
            }
        };
        let connection = match parse_range(&self.vinteo.form.connection_timeout, "тайм-аут подключения", 0.5, 120.0) {
            Ok(v) => v,
            Err(e) => {
                self.vinteo.status = format!("Vinteo: {e}");
                return;
            }
        };
        let request = match parse_range(&self.vinteo.form.request_timeout, "тайм-аут запроса", 0.5, 120.0) {
            Ok(v) => v,
            Err(e) => {
                self.vinteo.status = format!("Vinteo: {e}");
                return;
            }
        };
        let poll = match parse_range(&self.vinteo.form.poll_interval, "интервал опроса", 1.0, 600.0) {
            Ok(v) => v,
            Err(e) => {
                self.vinteo.status = format!("Vinteo: {e}");
                return;
            }
        };
        let protocol = CallProtocol::from_config(&self.vinteo.form.protocol).as_str().to_string();
        let username = self.vinteo.form.username.trim().to_string();
        let current_url = client::validate_base_url(&self.vinteo.cfg.base_url).unwrap_or_else(|_| self.vinteo.cfg.base_url.clone());
        let identity_changed = url != current_url || username != self.vinteo.cfg.username;
        let save_password = self.vinteo.form.save_password;
        let typed = !self.vinteo.form.password.is_empty();
        let mut blob = self.vinteo.cfg.credential.clone();
        let mut session = self.vinteo.session_secret.as_ref().map(|s| s.secret.clone());
        let mut warning = String::new();
        let session_key = format!("{}|{}", client::origin_key(&url).unwrap_or_else(|| url.clone()), username);
        if save_password {
            if typed {
                match credentials::protect(&self.vinteo.form.password) {
                    Ok(b) => {
                        blob = Some(b);
                        session = Some(self.vinteo.form.password.clone());
                    }
                    Err(e) => {
                        self.vinteo.status = format!("Vinteo: пароль не сохранён: {e}");
                        return;
                    }
                }
            } else if identity_changed {
                blob = None;
                session = None;
                warning = "для нового кодека пароль не задан — укажите его в настройках".into();
            } else if blob.is_none() {
                if let Some(secret) = &session {
                    match credentials::protect(secret) {
                        Ok(b) => blob = Some(b),
                        Err(e) => {
                            self.vinteo.status = format!("Vinteo: пароль не сохранён: {e}");
                            return;
                        }
                    }
                }
            } else if session.is_none() {
                match credentials::unprotect(blob.as_deref().unwrap_or_default()) {
                    Ok(p) => session = Some(p),
                    Err(e) => {
                        self.vinteo.status = format!("Vinteo: сохранённый пароль не удалось расшифровать: {e} — введите пароль заново");
                        return;
                    }
                }
            }
        } else {
            blob = None;
            if typed {
                session = Some(self.vinteo.form.password.clone());
            } else if identity_changed {
                session = None;
                warning = "для нового кодека пароль не задан — укажите его в настройках".into();
            }
        }
        let insecure = self.vinteo.form.insecure;
        let credential_origin = client::origin_key(&url).unwrap_or_default();
        let res = self.vinteo_update(|disk| {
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
        self.vinteo.session_secret = session.map(|secret| SessionSecret { key: session_key, secret });
        self.vinteo.form = VinteoForm::from_cfg(&self.vinteo.cfg);
        self.vinteo.form.password.clear();
        self.vinteo_stop();
        if was_requested && !identity_changed {
            // Настройки того же устройства: возобновляем по прежнему намерению.
            self.vinteo.requested = true;
            self.vinteo_sync(ctx);
            self.vinteo.status = if warning.is_empty() { "Vinteo: настройки применены".into() } else { format!("Vinteo: настройки применены; {warning}") };
        } else {
            // В отключённом состоянии сохранение не запускает исполнителя.
            self.vinteo.requested = false;
            self.vinteo.diagnostic = false;
            self.vinteo.status = if identity_changed && was_requested {
                "Vinteo: настройки применены; устройство изменилось — нажмите «Подключиться»".into()
            } else if warning.is_empty() {
                "Vinteo: настройки применены (подключение не запускалось)".into()
            } else {
                format!("Vinteo: настройки применены; {warning}")
            };
        }
    }

    pub(crate) fn vinteo_duration(&self) -> Option<String> {
        let (at, from_device) = self.vinteo.call_at?;
        let (elapsed, fresh) = if self.vinteo.call_fresh.is_fresh() {
            (at.elapsed(), true)
        } else {
            (self.vinteo.call_confirmed_at?.saturating_duration_since(at), false)
        };
        let s = elapsed.as_secs();
        let text = if s >= 3600 {
            format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
        } else {
            format!("{:02}:{:02}", s / 60, s % 60)
        };
        let text = if from_device { text } else { format!("примерно {text}") };
        Some(if fresh { text } else { format!("по последним данным {text}") })
    }
}

fn parse_range(value: &str, name: &str, min: f64, max: f64) -> Result<f64, String> {
    let v = value.trim().parse::<f64>().map_err(|_| format!("{name}: нужно число от {min} до {max}"))?;
    if !v.is_finite() || v < min || v > max {
        return Err(format!("{name}: допустимо от {min} до {max}"));
    }
    Ok(v)
}

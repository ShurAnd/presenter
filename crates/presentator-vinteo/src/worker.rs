//! Фоновый исполнитель ВКС: единственный поток, который ходит в веб-интерфейс кодека.
//!
//! Реальный протокол (Vinteo ГТ2-1080, ПО 2.9.7.1) реализован в `client.rs`.
//! Здесь — опрос, вход, параметры, управляющие операции, отмена, свежесть и
//! backoff. Успешный HTTP-ответ на вызов не считается установленным соединением:
//! подтверждение — только активный terminal и участник, соответствующий адресу.
//! Неоднозначный результат (`Reconcile`) не снимается автоматически: нужна
//! явная сверка оператором.

use super::models::{AuthState, Availability, CallState, Freshness, PendingOp};
use super::protocol::{AuthOutcome, CallParams, CallProtocol, DeviceParticipant, DeviceSnapshot, VinteoApi, VinteoError};
use super::{VinteoConfig, VinteoEvent, VinteoRequest, VinteoWhat};
use presentator_diagnostics::jlog;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MIN_POLL: f64 = 0.1;
pub const MAX_BACKOFF_STEPS: u32 = 5;
const CANCEL_WAKE: Duration = Duration::from_millis(200);
const CHECK_COOLDOWN: Duration = Duration::from_millis(500);
/// Реальный кодек поднимает соединение за секунды (наблюдение: 1,5-5,5 с).
const DIAL_CONFIRM: Duration = Duration::from_secs(30);
const HANGUP_CONFIRM: Duration = Duration::from_secs(15);

pub fn confirm_timeout(poll_interval: f64) -> Duration {
    Duration::from_secs_f64((poll_interval * 3.0).clamp(2.0, 15.0))
}

pub fn backoff_steps(probe_fails: u32, auth_fails: u32, state_fails: u32) -> u32 {
    probe_fails.max(auth_fails).max(state_fails).min(MAX_BACKOFF_STEPS)
}

pub fn poll_delay(poll: Duration, steps: u32) -> Duration {
    poll * (1 + steps.min(MAX_BACKOFF_STEPS))
}

fn clamp_poll(secs: f64) -> Duration {
    Duration::from_secs_f64(if secs.is_finite() { secs.clamp(MIN_POLL, 3600.0) } else { 2.0 })
}

// Параметры запуска передаются явно: исполнитель — единственная точка, где они нужны.
#[allow(clippy::too_many_arguments)]
pub fn run(
    gen: u64,
    cfg: VinteoConfig,
    secret: Option<String>,
    mut api: Box<dyn VinteoApi>,
    rx: Receiver<VinteoRequest>,
    ev: Sender<VinteoEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    cancel: Arc<AtomicBool>,
    once: bool,
    unresolved: Option<(u64, VinteoWhat)>,
) {
    jlog!("[Vinteo] Исполнитель запущен: {}", cfg.base_url);
    let poll = clamp_poll(cfg.poll_interval);
    let mut s = Worker {
        gen,
        cfg,
        secret,
        api: api.as_mut(),
        ev,
        wake,
        cancel,
        poll,
        avail: Availability::Unknown,
        avail_note: String::new(),
        auth: AuthState::Unknown,
        auth_note: String::new(),
        call: CallState::Unknown,
        peer: String::new(),
        call_note: String::new(),
        protocol: String::new(),
        participants: 0,
        sole_participant: String::new(),
        last_participants: Vec::new(),
        started: None,
        freshness: Freshness::Unknown,
        poll_err: String::new(),
        probe_fails: 0,
        auth_fails: 0,
        state_fails: 0,
        our_call: false,
        confirmed: false,
        auth_required: true,
        hardware_tested: false,
        params: None,
        params_attempted: false,
        op: OpState::None,
        op_id: 0,
        op_since: None,
        expect_peer: String::new(),
        logged_state_ok: false,
        last_check: None,
        last_avail: None,
        last_auth: None,
        last_call: None,
    };
    s.emit_avail();
    if let Some((op, what)) = unresolved {
        // После повторного подключения блокировка прежней неопределённой команды
        // восстанавливается в новом Worker (P1 №2).
        s.op = OpState::Reconcile(op, what);
        s.op_id = op;
        s.op_since = Some(Instant::now());
        s.publish_op();
        jlog!("[Vinteo] Восстановлена неподтверждённая операция — требуется сверка");
    }
    if once {
        // Диагностика: один полный цикл и остановка, без периодического опроса.
        s.cycle(true);
        jlog!("[Vinteo] Разовая проверка завершена — исполнитель остановлен");
        s.emit(VinteoEvent::Stopped { gen });
        return;
    }
    let mut next = Instant::now();
    loop {
        if s.cancelled() {
            break;
        }
        s.expire_operation(Instant::now());
        let wait = next.saturating_duration_since(Instant::now()).min(CANCEL_WAKE);
        let got = rx.recv_timeout(wait);
        if s.cancelled() {
            break;
        }
        match got {
            Ok(VinteoRequest::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(VinteoRequest::Check) => {
                s.check();
                next = s.next_deadline();
            }
            Ok(VinteoRequest::Call { address, op, protocol }) => {
                s.call(address, op, protocol);
                next = s.next_deadline();
            }
            Ok(VinteoRequest::HangUp { op, participant }) => {
                s.hangup(op, participant);
                next = s.next_deadline();
            }
            Ok(VinteoRequest::Acknowledge { op }) => {
                s.acknowledge(op);
                next = s.next_deadline();
            }
            #[cfg(any(test, debug_assertions))]
            Ok(VinteoRequest::ForceReconcile { op }) => {
                s.op = OpState::Reconcile(op, VinteoWhat::Call);
                s.op_id = op;
                s.op_since = Some(Instant::now());
                s.publish_op();
                next = s.next_deadline();
            }
            Err(RecvTimeoutError::Timeout) => {
                if Instant::now() < next {
                    continue;
                }
                s.cycle(false);
                next = s.next_deadline();
            }
        }
    }
    jlog!("[Vinteo] Исполнитель остановлен — разговор на кодеке не тронут");
    s.emit(VinteoEvent::Stopped { gen });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OpState {
    None,
    AwaitDial(u64),
    AwaitHangUp(u64),
    /// Результат неоднозначен: снимается только явным подтверждением оператора.
    Reconcile(u64, VinteoWhat),
}

impl OpState {
    fn busy(self) -> bool {
        self != OpState::None
    }
}

struct Worker<'a> {
    gen: u64,
    cfg: VinteoConfig,
    secret: Option<String>,
    api: &'a mut dyn VinteoApi,
    ev: Sender<VinteoEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    cancel: Arc<AtomicBool>,
    poll: Duration,
    avail: Availability,
    avail_note: String,
    auth: AuthState,
    auth_note: String,
    call: CallState,
    peer: String,
    call_note: String,
    protocol: String,
    participants: usize,
    /// Номер единственного участника (для завершения) или пусто при конференции.
    sole_participant: String,
    last_participants: Vec<DeviceParticipant>,
    started: Option<Duration>,
    freshness: Freshness,
    poll_err: String,
    probe_fails: u32,
    auth_fails: u32,
    state_fails: u32,
    our_call: bool,
    confirmed: bool,
    auth_required: bool,
    hardware_tested: bool,
    params: Option<CallParams>,
    /// /terminal/params запрашиваем один раз на сессию (не каждый опрос).
    params_attempted: bool,
    op: OpState,
    /// Номер текущей/последней операции — для события Operation в GUI.
    op_id: u64,
    op_since: Option<Instant>,
    /// Адрес, который мы набрали: подтверждение вызова сверяется с участником.
    expect_peer: String,
    logged_state_ok: bool,
    last_check: Option<Instant>,
    last_avail: Option<(Availability, String, bool, bool, bool)>,
    last_auth: Option<(AuthState, String)>,
    last_call: Option<CallKey>,
}

/// Ключ последнего отправленного события вызова (без лишних повторов в GUI).
type CallKey = (CallState, String, Option<Duration>, Freshness, String, String, String, usize);

impl Worker<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn emit(&self, e: VinteoEvent) {
        let _ = self.ev.send(e);
        (self.wake)();
    }

    fn emit_avail(&mut self) {
        let key = (self.avail, self.avail_note.clone(), self.confirmed, self.auth_required, self.hardware_tested);
        if self.last_avail.as_ref() == Some(&key) {
            return;
        }
        self.last_avail = Some(key);
        self.emit(VinteoEvent::Availability {
            gen: self.gen,
            state: self.avail,
            note: self.avail_note.clone(),
            confirmed: self.confirmed,
            auth_required: self.auth_required,
            hardware_tested: self.hardware_tested,
        });
    }

    fn emit_auth(&mut self) {
        let key = (self.auth, self.auth_note.clone());
        if self.last_auth.as_ref() == Some(&key) {
            return;
        }
        self.last_auth = Some(key);
        self.emit(VinteoEvent::Auth { gen: self.gen, state: self.auth, note: self.auth_note.clone() });
    }

    fn emit_call(&mut self) {
        let participant = if self.participants == 1 { self.sole_participant.clone() } else { String::new() };
        let key = (self.call, self.peer.clone(), self.started, self.freshness, self.call_note.clone(), self.protocol.clone(), participant, self.participants);
        if self.last_call.as_ref() == Some(&key) {
            return;
        }
        self.last_call = Some(key);
        self.emit(VinteoEvent::Call {
            gen: self.gen,
            state: self.call,
            peer: self.peer.clone(),
            started: self.started,
            fresh: self.freshness,
            note: self.call_note.clone(),
            protocol: self.protocol.clone(),
            participant: if self.participants == 1 { self.sole_participant.clone() } else { String::new() },
            participants: self.participants,
        });
    }

    fn done(&self, op: u64, what: VinteoWhat, ok: bool, uncertain: bool, note: &str) {
        self.emit(VinteoEvent::CommandDone { gen: self.gen, op, what, ok, uncertain, note: note.to_string() });
    }

    fn current_op_id(&self) -> u64 {
        match self.op {
            OpState::None => self.op_id,
            OpState::AwaitDial(o) | OpState::AwaitHangUp(o) | OpState::Reconcile(o, _) => o,
        }
    }

    /// Команда отклонена до отправки POST: у неё свой идентификатор, поэтому GUI
    /// разблокирует именно её и не тронет другую выполняющуюся операцию.
    fn reject(&mut self, op: u64, what: VinteoWhat, note: &str) {
        self.done(op, what, false, false, note);
        if self.current_op_id() != op {
            self.emit(VinteoEvent::Operation { gen: self.gen, op, state: PendingOp::None });
        }
    }

    /// Worker — авторитетный источник состояния операции: GUI не разблокирует
    /// команду сам, а применяет это событие (6).
    fn publish_op(&mut self) {
        let (id, state) = match self.op {
            OpState::None => (self.op_id, PendingOp::None),
            OpState::AwaitDial(o) => (o, PendingOp::AwaitDial),
            OpState::AwaitHangUp(o) => (o, PendingOp::AwaitHangUp),
            OpState::Reconcile(o, _) => (o, PendingOp::Reconcile),
        };
        if id != 0 {
            self.op_id = id;
        }
        self.emit(VinteoEvent::Operation { gen: self.gen, op: id, state });
    }

    fn next_deadline(&self) -> Instant {
        Instant::now() + poll_delay(self.poll, backoff_steps(self.probe_fails, self.auth_fails, self.state_fails))
    }

    fn check(&mut self) {
        let now = Instant::now();
        if let Some(prev) = self.last_check {
            if now.duration_since(prev) < CHECK_COOLDOWN {
                self.done(0, VinteoWhat::Check, false, false, "проверка уже выполнялась только что");
                return;
            }
        }
        self.last_check = Some(now);
        self.cycle(true);
    }

    fn cycle(&mut self, check: bool) {
        if self.cancelled() {
            return;
        }
        let prev_avail = self.avail;
        let authenticated = self.confirmed && matches!(self.auth, AuthState::Authenticated | AuthState::NotRequired);
        // После входа страницу /auth/login не загружаем: доступность и сессию
        // подтверждает успешный /terminal/participants (8).
        if !authenticated {
            match self.api.probe() {
                Ok(out) => {
                    self.avail = Availability::Online;
                    self.avail_note.clear();
                    if prev_avail != Availability::Online {
                        jlog!("[Vinteo] Кодек отвечает: HTTP {}, {} мс", out.status, out.elapsed_ms);
                    }
                    self.probe_fails = 0;
                }
                Err(e) => {
                    self.avail = Availability::Offline;
                    self.avail_note = e.describe();
                    if prev_avail != Availability::Offline {
                        jlog!("[Vinteo] Кодек недоступен: {}", self.avail_note);
                    }
                    self.probe_fails = self.probe_fails.saturating_add(1);
                }
            }
            self.emit_avail();
            if self.avail != Availability::Online {
                if check {
                    self.done(0, VinteoWhat::Check, false, false, &self.avail_note);
                }
                self.mark_stale("связь с кодеком потеряна");
                return;
            }
        }
        let caps = self.api.capabilities();
        self.confirmed = caps.confirmed;
        self.auth_required = caps.auth_required;
        self.hardware_tested = caps.hardware_tested;
        if !caps.confirmed {
            self.auth = AuthState::Unknown;
            self.auth_note = "протокол управления не реализован".into();
            self.emit_auth();
            self.set_call_unknown("управление вызовами не подтверждено адаптером");
            if check {
                self.done(0, VinteoWhat::Check, false, false, "протокол управления не реализован");
            }
            return;
        }
        if !caps.auth_required {
            self.auth_fails = 0;
            if self.auth != AuthState::NotRequired {
                self.auth = AuthState::NotRequired;
                self.auth_note.clear();
                self.emit_auth();
            }
        } else if matches!(self.auth, AuthState::Unknown | AuthState::Expired) {
            if self.cancelled() {
                return;
            }
            self.auth = AuthState::Authenticating;
            self.auth_note.clear();
            self.emit_auth();
            match self.secret.clone() {
                None => {
                    self.auth = AuthState::Failed;
                    self.auth_note = "нет сохранённого пароля — откройте настройки ВКС".into();
                }
                Some(secret) => {
                    let user = self.cfg.username.clone();
                    let outcome = self.api.authenticate(&user, &secret);
                    self.apply_auth(outcome);
                }
            }
            if self.cancelled() {
                return;
            }
            self.emit_auth();
        }
        if caps.auth_required && !matches!(self.auth, AuthState::Authenticated | AuthState::NotRequired) {
            self.auth_fails = self.auth_fails.saturating_add(1);
            self.mark_stale("авторизация не выполнена — состояние вызова недоступно");
            if check {
                self.done(0, VinteoWhat::Check, false, false, &self.auth_note);
            }
            return;
        }
        // Параметры вызова — один раз на сессию, не каждый опрос.
        if self.params.is_none() && !self.params_attempted {
            self.params_attempted = true;
            match self.api.call_params() {
                Ok(p) => {
                    self.params = Some(p.clone());
                    jlog!("[Vinteo] Параметры вызова получены");
                    self.emit(VinteoEvent::Params { gen: self.gen, params: p });
                }
                Err(VinteoError::Cancelled) => return,
                Err(e) if e.is_unauthorized() => {
                    self.params_attempted = false;
                    self.auth = AuthState::Expired;
                    self.auth_note = "сессия истекла, входим заново".into();
                    self.emit_auth();
                }
                Err(e) => {
                    let d = e.describe();
                    if d != self.poll_err {
                        self.poll_err = d;
                        jlog!("[Vinteo] Параметры вызова недоступны: {}", self.poll_err);
                    }
                }
            }
        }
        if self.cancelled() {
            return;
        }
        let mut state_ok = false;
        match self.api.call_state() {
            Ok(snap) => {
                state_ok = true;
                self.state_fails = 0;
                if prev_avail == Availability::Offline {
                    jlog!("[Vinteo] Связь восстановлена");
                }
                self.avail = Availability::Online;
                self.avail_note.clear();
                if !self.poll_err.is_empty() {
                    self.poll_err.clear();
                    jlog!("[Vinteo] Опрос состояния восстановлен");
                }
                if !self.logged_state_ok {
                    self.logged_state_ok = true;
                    jlog!("[Vinteo] Первое состояние вызова получено");
                }
                self.freshness = Freshness::Fresh;
                self.on_snapshot(snap);
                self.settle_operation();
                self.publish_op();
                self.emit(VinteoEvent::StateOk { gen: self.gen });
            }
            Err(VinteoError::Cancelled) => {
                // Оператор отключился — следующий опрос не выполняется.
            }
            Err(VinteoError::Unauthorized) => {
                self.auth = AuthState::Expired;
                self.auth_note = "сессия истекла, входим заново".into();
                self.emit_auth();
                jlog!("[Vinteo] Сессия авторизации истекла — возобновляем");
                self.state_fails = self.state_fails.saturating_add(1);
                self.mark_stale("сессия авторизации истекла");
            }
            Err(e) => {
                let d = e.describe();
                if d != self.poll_err {
                    self.poll_err = d.clone();
                    jlog!("[Vinteo] Опрос состояния не удался: {d}");
                }
                if matches!(e, VinteoError::Network(_) | VinteoError::Timeout) {
                    self.avail = Availability::Offline;
                    self.avail_note = d.clone();
                }
                self.state_fails = self.state_fails.saturating_add(1);
                self.mark_stale(&format!("состояние неизвестно: {d}"));
            }
        }
        self.emit_avail();
        if check {
            self.done(0, VinteoWhat::Check, state_ok, false, if state_ok { "" } else { &self.avail_note });
        }
    }

    fn apply_auth(&mut self, outcome: Result<AuthOutcome, VinteoError>) {
        match outcome {
            Ok(AuthOutcome::Ok) => {
                self.auth = AuthState::Authenticated;
                self.auth_note.clear();
                self.auth_fails = 0;
                self.params = None;
                self.params_attempted = false;
                jlog!("[Vinteo] Авторизация выполнена");
            }
            Ok(AuthOutcome::NotRequired) => {
                self.auth = AuthState::NotRequired;
                self.auth_note.clear();
                self.auth_fails = 0;
                self.params = None;
                self.params_attempted = false;
            }
            Ok(AuthOutcome::BadCredentials(m)) => {
                jlog!("[Vinteo] Авторизация не пройдена: {m}");
                self.auth = AuthState::Failed;
                self.auth_note = "неверный логин или пароль".into();
            }
            Err(VinteoError::BadCredentials(m)) => {
                // Реальный HttpApi возвращает ошибку, а Mock — AuthOutcome; оба
                // пути означают подтверждённый отказ и повторяются только после
                // смены учётных данных.
                jlog!("[Vinteo] Авторизация не пройдена: {m}");
                self.auth = AuthState::Failed;
                self.auth_note = "неверный логин или пароль".into();
            }
            Err(VinteoError::Cancelled) => {
                // Отмена оператором — не ошибка входа и не повод для backoff.
                self.auth = AuthState::Unknown;
                self.auth_note = "подключение отменено".into();
            }
            Err(VinteoError::AuthRejected(m)) => {
                // Подтверждённый отказ входа: повторяем только после смены
                // учётных данных или явного действия оператора.
                jlog!("[Vinteo] Вход отклонён: {m}");
                self.auth = AuthState::Failed;
                self.auth_note = "кодек отклонил вход — проверьте адрес, логин и доступ".into();
            }
            Err(e) if e.is_unauthorized() => {
                self.auth = AuthState::Unknown;
                self.auth_note = "сессия не подтверждена".into();
                self.auth_fails = self.auth_fails.saturating_add(1);
            }
            Err(e) => {
                self.auth = AuthState::Unknown;
                self.auth_note = e.describe();
                self.auth_fails = self.auth_fails.saturating_add(1);
            }
        }
    }

    fn set_call_unknown(&mut self, note: &str) {
        if self.call != CallState::Unknown {
            self.call = CallState::Unknown;
            self.peer.clear();
            self.started = None;
            self.protocol.clear();
            self.participants = 0;
            self.sole_participant.clear();
            self.last_participants.clear();
        }
        self.freshness = Freshness::Unknown;
        self.call_note = note.to_string();
        self.emit_call();
    }

    fn on_snapshot(&mut self, snap: DeviceSnapshot) {
        if snap.ambiguous {
            self.call = CallState::Unknown;
            self.peer.clear();
            self.started = None;
            self.protocol.clear();
            self.participants = 0;
            self.sole_participant.clear();
            self.last_participants.clear();
            self.call_note = snap.note.unwrap_or_else(|| "состояние кодека не определено".into());
            self.emit_call();
            return;
        }
        let prev = self.call;
        let note = snap.note.unwrap_or_default();
        let Some(c) = snap.call else {
            let (state, shown) = if self.our_call && !note.is_empty() { (CallState::Failed, note) } else { (CallState::Idle, note) };
            self.our_call = false;
            if prev.active() {
                jlog!("[Vinteo] Вызов закончился: {}", if shown.is_empty() { "вызова больше нет" } else { &shown });
            }
            self.call = state;
            self.peer.clear();
            self.started = None;
            self.protocol.clear();
            self.participants = 0;
            self.sole_participant.clear();
            self.last_participants.clear();
            self.call_note = shown;
            self.emit_call();
            return;
        };
        if c.state != self.call {
            // Адрес абонента в журнал не пишем — только состояние.
            jlog!("[Vinteo] Вызов: {}", c.state.label());
        }
        if c.state == CallState::Connected {
            self.our_call = false;
        }
        self.call = c.state;
        self.started = c.started_since.map(Duration::from_secs);
        self.participants = c.participants.len();
        self.sole_participant = c.sole_participant().map(|p| p.number.clone()).unwrap_or_default();
        self.last_participants = c.participants;
        self.peer = c.peer;
        self.protocol = c.protocol;
        self.call_note.clear();
        self.emit_call();
    }

    fn mark_stale(&mut self, note: &str) {
        if self.freshness != Freshness::Stale || self.call_note != note {
            self.freshness = Freshness::Stale;
            self.call_note = note.to_string();
            self.emit_call();
        }
    }

    /// Общая обработка ошибки чтения состояния (14.4): свежесть, backoff,
    /// восстановление сессии. Используется и внеочередными сверками.
    fn note_read_error(&mut self, e: &VinteoError, context: &str) {
        if matches!(e, VinteoError::Cancelled) {
            return; // отмена — не ошибка оборудования
        }
        if e.is_unauthorized() {
            self.auth = AuthState::Expired;
            self.auth_note = "сессия истекла, входим заново".into();
            self.emit_auth();
        }
        self.state_fails = self.state_fails.saturating_add(1);
        self.mark_stale(&format!("{context}: {}", e.describe()));
    }

    /// Успешный внеочередной снимок: обновляет свежесть и время данных.
    fn note_read_ok(&mut self, snap: DeviceSnapshot) {
        self.state_fails = 0;
        self.freshness = Freshness::Fresh;
        self.on_snapshot(snap);
        self.settle_operation();
        self.publish_op();
        self.emit(VinteoEvent::StateOk { gen: self.gen });
    }

    /// Подтверждение операции. Reconcile автоматически не снимается никогда.
    fn settle_operation(&mut self) {
        match self.op {
            OpState::None => {
                self.op_since = None;
                self.expect_peer.clear();
            }
            OpState::AwaitDial(op) => {
                if self.call == CallState::Failed {
                    self.op = OpState::None;
                    self.op_since = None;
                    self.expect_peer.clear();
                    return;
                }
                if self.call != CallState::Connected {
                    return;
                }
                if self.dial_peer_matches() {
                    self.op = OpState::None;
                    self.op_since = None;
                    self.expect_peer.clear();
                } else {
                    self.op = OpState::Reconcile(op, VinteoWhat::Call);
                    self.op_since = Some(Instant::now());
                    jlog!("[Vinteo] Подключён участник, не совпадающий с набранным адресом — требуется сверка");
                    self.done(op, VinteoWhat::Call, false, true, "подключён другой абонент — результат вызова не подтверждён");
                }
            }
            OpState::AwaitHangUp(_) => {
                if self.call == CallState::Idle {
                    self.op = OpState::None;
                    self.op_since = None;
                }
            }
            OpState::Reconcile(..) => {}
        }
    }

    /// Совпадает ли участник с адресом, который мы набирали. Если протокол не
    /// позволяет отличить повторный вызов того же номера — считаем совпадением
    /// по адресу и не заявляем о полной защите от этой гонки.
    fn dial_peer_matches(&self) -> bool {
        let expected = self.expect_peer.trim().to_ascii_lowercase();
        if expected.is_empty() {
            return true;
        }
        self.last_participants.iter().any(|p| {
            let addr = p.address().trim().to_ascii_lowercase();
            addr == expected || p.number.trim().to_ascii_lowercase() == expected
        })
    }

    fn expire_operation(&mut self, now: Instant) {
        let Some(since) = self.op_since else { return };
        if !self.op.busy() {
            return;
        }
        let limit = match self.op {
            OpState::AwaitDial(_) => DIAL_CONFIRM.max(confirm_timeout(self.poll.as_secs_f64())),
            OpState::AwaitHangUp(_) => HANGUP_CONFIRM.max(confirm_timeout(self.poll.as_secs_f64())),
            OpState::Reconcile(..) => return,
            OpState::None => return,
        };
        if now.duration_since(since) < limit {
            return;
        }
        match self.op {
            OpState::AwaitDial(op) => {
                self.op = OpState::Reconcile(op, VinteoWhat::Call);
                self.op_since = Some(now);
                self.publish_op();
                jlog!("[Vinteo] Вызов не подтверждён за отведённое время — требуется сверка");
                self.done(op, VinteoWhat::Call, false, true, "соединение не подтверждено за отведённое время — проверьте кодек и подтвердите состояние");
            }
            OpState::AwaitHangUp(op) => {
                self.op = OpState::Reconcile(op, VinteoWhat::HangUp);
                self.op_since = Some(now);
                self.publish_op();
                jlog!("[Vinteo] Завершение не подтверждено за отведённое время — требуется сверка");
                self.done(op, VinteoWhat::HangUp, false, true, "завершение не подтверждено за отведённое время — проверьте кодек и подтвердите состояние");
            }
            _ => {}
        }
    }

    fn call(&mut self, address: String, op: u64, protocol: CallProtocol) {
        let address = address.trim().to_string();
        if self.cancelled() {
            self.reject(op, VinteoWhat::Call, "отменено оператором");
            return;
        }
        if address.is_empty() {
            self.reject(op, VinteoWhat::Call, "пустой адрес абонента");
            return;
        }
        if self.op.busy() {
            self.reject(op, VinteoWhat::Call, "предыдущая операция ещё не подтверждена");
            return;
        }
        if !self.confirmed {
            self.reject(op, VinteoWhat::Call, "протокол управления не подтверждён");
            return;
        }
        if self.avail != Availability::Online {
            self.reject(op, VinteoWhat::Call, "кодек недоступен");
            return;
        }
        if self.auth_required && !matches!(self.auth, AuthState::Authenticated | AuthState::NotRequired) {
            self.reject(op, VinteoWhat::Call, "авторизация на кодеке не выполнена");
            return;
        }
        // Сверка перед вызовом — через общий обработчик состояния (14.4).
        match self.api.call_state() {
            Ok(snap) => {
                self.state_fails = 0;
                self.freshness = Freshness::Fresh;
                self.on_snapshot(snap);
                if self.call.active() || self.call == CallState::Unknown {
                    self.reject(op, VinteoWhat::Call, if self.call == CallState::Unknown { "состояние кодека неизвестно" } else { "на кодеке уже идёт вызов" });
                    return;
                }
            }
            Err(e) => {
                self.note_read_error(&e, "состояние кодека неизвестно");
                self.reject(op, VinteoWhat::Call, &format!("состояние кодека неизвестно: {}", e.describe()));
                return;
            }
        }
        if self.cancelled() {
            self.reject(op, VinteoWhat::Call, "отменено оператором");
            return;
        }
        self.expect_peer = address.clone();
        match self.api.dial(&address, protocol) {
            Ok(()) => {
                self.our_call = true;
                self.op = OpState::AwaitDial(op);
                self.op_since = Some(Instant::now());
                jlog!("[Vinteo] Команда вызова принята ({})", protocol.label());
                self.publish_op();
                self.done(op, VinteoWhat::Call, true, false, "");
            }
            Err(e) if e.is_unauthorized() => {
                // Команда не отправлена (сессия истекла), но автоматического повтора
                // после восстановления входа нет — только сверка.
                self.op = OpState::Reconcile(op, VinteoWhat::Call);
                self.op_since = Some(Instant::now());
                self.publish_op();
                self.done(op, VinteoWhat::Call, false, true, "сессия истекла — вызов не подтверждён, проверьте состояние");
            }
            Err(VinteoError::Cancelled) => {
                self.expect_peer.clear();
                self.reject(op, VinteoWhat::Call, "отменено оператором");
            }
            Err(e) if e.uncertain() => {
                self.op = OpState::AwaitDial(op);
                self.op_since = Some(Instant::now());
                self.publish_op();
                self.done(op, VinteoWhat::Call, false, true, &format!("{} — результат уточняется", e.describe()));
            }
            Err(e) => {
                self.expect_peer.clear();
                self.reject(op, VinteoWhat::Call, &e.describe());
            }
        }
        if !self.cancelled() {
            match self.api.call_state() {
                Ok(snap) => self.note_read_ok(snap),
                Err(e) => self.note_read_error(&e, "состояние после вызова неизвестно"),
            }
        }
    }

    fn hangup(&mut self, op: u64, participant: String) {
        if self.cancelled() {
            self.reject(op, VinteoWhat::HangUp, "отменено оператором");
            return;
        }
        if self.op.busy() {
            self.reject(op, VinteoWhat::HangUp, "предыдущая операция ещё не подтверждена");
            return;
        }
        if !self.confirmed {
            self.reject(op, VinteoWhat::HangUp, "протокол управления не подтверждён");
            return;
        }
        if participant.trim().is_empty() {
            self.reject(op, VinteoWhat::HangUp, "не выбран участник для завершения");
            return;
        }
        // Сверка: завершаем только того участника, которого видел оператор.
        match self.api.call_state() {
            Ok(snap) => {
                self.state_fails = 0;
                self.freshness = Freshness::Fresh;
                self.on_snapshot(snap);
                if !self.call.active() {
                    self.reject(op, VinteoWhat::HangUp, "активного вызова уже нет");
                    return;
                }
                // Защита конференции не только в GUI: число участников могло
                // измениться после нажатия кнопки (7).
                if self.participants > 1 {
                    self.reject(op, VinteoWhat::HangUp, "в конференции несколько участников — завершение из Presentator запрещено");
                    return;
                }
                let same = self.last_participants.iter().any(|p| p.number == participant && p.online && !p.disconnected);
                if !same {
                    self.reject(op, VinteoWhat::HangUp, "участник изменился или исчез — команда не отправлена");
                    return;
                }
            }
            Err(e) => {
                self.note_read_error(&e, "состояние кодека неизвестно");
                self.reject(op, VinteoWhat::HangUp, &format!("состояние кодека неизвестно: {}", e.describe()));
                return;
            }
        }
        if self.cancelled() {
            self.reject(op, VinteoWhat::HangUp, "отменено оператором");
            return;
        }
        match self.api.hangup(&participant) {
            Ok(()) => {
                self.op = OpState::AwaitHangUp(op);
                self.op_since = Some(Instant::now());
                jlog!("[Vinteo] Команда завершения принята");
                self.publish_op();
                self.done(op, VinteoWhat::HangUp, true, false, "");
            }
            Err(e) if e.is_unauthorized() => {
                self.op = OpState::Reconcile(op, VinteoWhat::HangUp);
                self.op_since = Some(Instant::now());
                self.publish_op();
                self.done(op, VinteoWhat::HangUp, false, true, "сессия истекла — завершение не подтверждено, проверьте состояние");
            }
            Err(VinteoError::Cancelled) => {
                self.reject(op, VinteoWhat::HangUp, "отменено оператором");
            }
            Err(e) if e.uncertain() => {
                self.op = OpState::AwaitHangUp(op);
                self.op_since = Some(Instant::now());
                self.publish_op();
                self.done(op, VinteoWhat::HangUp, false, true, &format!("{} — результат уточняется", e.describe()));
            }
            Err(e) => {
                self.reject(op, VinteoWhat::HangUp, &e.describe());
            }
        }
        if !self.cancelled() {
            match self.api.call_state() {
                Ok(snap) => self.note_read_ok(snap),
                Err(e) => self.note_read_error(&e, "состояние после завершения неизвестно"),
            }
        }
    }

    /// Явная сверка после неоднозначного результата. Снимает блокировку только
    /// при безопасном подтверждённом состоянии (Idle или Connected).
    fn acknowledge(&mut self, op: u64) {
        if !matches!(self.op, OpState::Reconcile(id, _) if id == op) {
            self.reject(op, VinteoWhat::Reconcile, "нет неопределённой операции");
            return;
        }
        if self.cancelled() {
            return;
        }
        match self.api.call_state() {
            Ok(snap) => {
                self.state_fails = 0;
                self.freshness = Freshness::Fresh;
                self.on_snapshot(snap);
                if matches!(self.call, CallState::Idle | CallState::Connected) {
                    self.op = OpState::None;
                    self.op_since = None;
                    self.expect_peer.clear();
                    self.publish_op();
                    self.done(op, VinteoWhat::Reconcile, true, false, "");
                } else {
                    self.done(op, VinteoWhat::Reconcile, false, false, "состояние кодека не позволяет снять неопределённость");
                }
            }
            Err(VinteoError::Cancelled) => {}
            Err(e) => {
                self.note_read_error(&e, "состояние неизвестно");
                self.done(op, VinteoWhat::Reconcile, false, true, &e.describe());
            }
        }
    }
}

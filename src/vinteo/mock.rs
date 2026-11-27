//! Тестовый адаптер кодека: настоящая машина состояний (доступность, авторизация,
//! вызов), но без сети. Существует только под `cfg(test)` и в боевой режим не
//! попадает — тесты доказывают работоспособность архитектуры подсистемы, а НЕ
//! совместимость с физическим Vinteo (протокол веб-интерфейса не исследован).
//!
//! Устройством управляет сам тест: наружу торчит `Arc<Mutex<MockDevice>>`, полями
//! которого тест изображает перезапуск кодека, внешний вызов, отказ абонента,
//! задержки, ошибки этапов и счётчики запросов.

use super::models::CallState;
use super::protocol::{ApiCapabilities, AuthOutcome, CallParams, CallProtocol, DeviceCall, DeviceParticipant, DeviceSnapshot, VinteoError, VinteoApi};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Как кодек отвечает на команду вызова.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum DialScript {
    /// Команда принята; состояние идёт Dialing → Ringing → Connected по опросам.
    #[default]
    Ok,
    /// «Тайм-аут» без сна: команда не долетела, кодек её не принял.
    Timeout,
    /// Команда фактически принята (вызов начался), но клиент получил тайм-аут.
    AcceptedTimeout,
    /// Абонент не взял трубку: Ringing → Failed(«отказ»).
    Refuse,
}

/// Как кодек отвечает на команду завершения.
#[derive(Clone, Copy, PartialEq, Default)]
pub(crate) enum HangupScript {
    #[default]
    Ok,
    /// Завершение не долетело, вызов остался.
    Timeout,
    /// Завершение выполнено, но клиент получил тайм-аут.
    AcceptedTimeout,
}

#[derive(Default)]
struct MockInner {
    online: bool,
    /// Кодек перезапустили: сессия авторизации сброшена.
    session: bool,
    /// Ожидаемый пароль (пустой = не требовать входа).
    password: String,
    call: Option<(CallState, String, Option<u64>)>,
    /// Сколько шагов Dialed→Connected: 2 (Dialing, Ringing, Connected), 0/1 — быстрее.
    steps: u32,
    note: Option<String>,
    script: DialScript,
    hangup_script: HangupScript,
    last_protocol: String,
    /// Следующие N запросов состояния завершатся сетевой ошибкой (probe при этом успешен).
    state_fails_left: u32,
    state_fail_msg: String,
    /// Авторизация падает сетевой ошибкой.
    auth_network_fail: bool,
    /// В конференции второй участник (worker обязан отказать в завершении).
    two_participants: bool,
    /// Задержки этапов (сеть/медленный кодек).
    probe_delay: Duration,
    state_delay: Duration,
    auth_delay: Duration,
    dial_delay: Duration,
    hangup_delay: Duration,
    /// Счётчики — тест по ним видит, что исполнитель не слал лишнего.
    probes: AtomicU32,
    states: AtomicU32,
    dials: AtomicU32,
    hangups: AtomicU32,
    auths: AtomicU32,
}

/// «Физический» кодек: тест меняет поля напрямую, исполнитель читает через `MockApi`.
#[derive(Clone)]
pub(crate) struct MockDevice {
    inner: Arc<Mutex<MockInner>>,
}

impl MockDevice {
    pub(crate) fn online() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MockInner { online: true, steps: 2, ..Default::default() })),
        }
    }

    pub(crate) fn api(&self) -> MockApi {
        MockApi { inner: self.inner.clone() }
    }

    // --- управление «устройством» из теста ---

    pub(crate) fn set_online(&self, on: bool) {
        self.inner.lock().unwrap().online = on;
    }

    pub(crate) fn set_password(&self, p: &str) {
        let mut g = self.inner.lock().unwrap();
        g.password = p.into();
        g.session = false;
    }

    /// Перезапуск кодека: сессия потеряна, вызов сброшен (снаружи его не видно).
    pub(crate) fn restart(&self) {
        let mut g = self.inner.lock().unwrap();
        g.session = false;
        g.call = None;
        g.note = None;
    }

    /// Внешний вызов: кто-то позвонил на кодек сам.
    pub(crate) fn external_call(&self, peer: &str) {
        self.inner.lock().unwrap().call = Some((CallState::Connected, peer.into(), Some(0)));
    }

    /// Внешнее завершение разговора.
    pub(crate) fn external_hangup(&self, reason: &str) {
        let mut g = self.inner.lock().unwrap();
        g.call = None;
        g.note = Some(reason.into());
    }

    pub(crate) fn set_script(&self, s: DialScript) {
        self.inner.lock().unwrap().script = s;
    }

    pub(crate) fn set_hangup_script(&self, s: HangupScript) {
        self.inner.lock().unwrap().hangup_script = s;
    }

    /// Следующие `n` запросов состояния — ошибка (probe остаётся успешным).
    pub(crate) fn fail_state_times(&self, n: u32, msg: &str) {
        let mut g = self.inner.lock().unwrap();
        g.state_fails_left = n;
        g.state_fail_msg = msg.into();
    }

    pub(crate) fn set_auth_network_error(&self, on: bool) {
        self.inner.lock().unwrap().auth_network_fail = on;
    }

    /// Задержки этапов в миллисекундах: probe, состояние, авторизация, вызов, завершение.
    pub(crate) fn set_delays(&self, probe_ms: u64, state_ms: u64, auth_ms: u64, dial_ms: u64, hangup_ms: u64) {
        let mut g = self.inner.lock().unwrap();
        g.probe_delay = Duration::from_millis(probe_ms);
        g.state_delay = Duration::from_millis(state_ms);
        g.auth_delay = Duration::from_millis(auth_ms);
        g.dial_delay = Duration::from_millis(dial_ms);
        g.hangup_delay = Duration::from_millis(hangup_ms);
    }

    pub(crate) fn probe_count(&self) -> u32 {
        self.inner.lock().unwrap().probes.load(Ordering::SeqCst)
    }

    pub(crate) fn state_count(&self) -> u32 {
        self.inner.lock().unwrap().states.load(Ordering::SeqCst)
    }

    pub(crate) fn dial_count(&self) -> u32 {
        self.inner.lock().unwrap().dials.load(Ordering::SeqCst)
    }

    pub(crate) fn hangup_count(&self) -> u32 {
        self.inner.lock().unwrap().hangups.load(Ordering::SeqCst)
    }

    pub(crate) fn auth_count(&self) -> u32 {
        self.inner.lock().unwrap().auths.load(Ordering::SeqCst)
    }

    pub(crate) fn call_is_connected(&self) -> bool {
        self.inner.lock().unwrap().call.as_ref().is_some_and(|c| c.0 == CallState::Connected)
    }

    pub(crate) fn has_call(&self) -> bool {
        self.inner.lock().unwrap().call.is_some()
    }

    pub(crate) fn set_two_participants(&self, on: bool) {
        self.inner.lock().unwrap().two_participants = on;
    }

    /// Какой протокол был в последней команде вызова.
    pub(crate) fn last_protocol(&self) -> String {
        self.inner.lock().unwrap().last_protocol.clone()
    }
}

pub(crate) struct MockApi {
    inner: Arc<Mutex<MockInner>>,
}

impl MockApi {
    fn delay(&self, pick: impl Fn(&MockInner) -> Duration) -> Duration {
        pick(&self.inner.lock().unwrap())
    }
}

impl VinteoApi for MockApi {
    fn capabilities(&self) -> ApiCapabilities {
        let g = self.inner.lock().unwrap();
        ApiCapabilities { confirmed: true, auth_required: !g.password.is_empty(), hardware_tested: false }
    }

    fn call_params(&mut self) -> Result<CallParams, VinteoError> {
        Ok(CallParams::default())
    }

    fn probe(&mut self) -> Result<super::protocol::ProbeOutcome, VinteoError> {
        self.inner.lock().unwrap().probes.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.delay(|g| g.probe_delay));
        let g = self.inner.lock().unwrap();
        if g.online {
            Ok(super::protocol::ProbeOutcome { status: 200, elapsed_ms: 3 })
        } else {
            Err(VinteoError::Network("кодек не отвечает".into()))
        }
    }

    fn authenticate(&mut self, _user: &str, secret: &str) -> Result<AuthOutcome, VinteoError> {
        self.inner.lock().unwrap().auths.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.delay(|g| g.auth_delay));
        let mut g = self.inner.lock().unwrap();
        if g.auth_network_fail {
            return Err(VinteoError::Network("сбой авторизации".into()));
        }
        if g.password.is_empty() {
            return Ok(AuthOutcome::NotRequired);
        }
        if secret == g.password {
            g.session = true;
            Ok(AuthOutcome::Ok)
        } else {
            Ok(AuthOutcome::BadCredentials("вход отклонён".into()))
        }
    }

    fn call_state(&mut self) -> Result<DeviceSnapshot, VinteoError> {
        self.inner.lock().unwrap().states.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.delay(|g| g.state_delay));
        let mut g = self.inner.lock().unwrap();
        if !g.online {
            return Err(VinteoError::Network("кодек не отвечает".into()));
        }
        if !g.password.is_empty() && !g.session {
            return Err(VinteoError::Unauthorized);
        }
        if g.state_fails_left > 0 {
            g.state_fails_left -= 1;
            return Err(VinteoError::Network(g.state_fail_msg.clone()));
        }
        // Продвижение вызова: каждый опрос — один шаг сценария.
        if let Some((state, peer, since)) = g.call.take() {
            let (state, since) = match state {
                CallState::Dialing if g.steps >= 2 => (CallState::Ringing, None),
                CallState::Ringing => match g.script {
                    DialScript::Refuse => {
                        g.note = Some("абонент отказался от вызова".into());
                        g.call = None;
                        return Ok(DeviceSnapshot { call: None, note: g.note.take(), ambiguous: false });
                    }
                    _ => (CallState::Connected, Some(0)),
                },
                s => (s, since),
            };
            let since = since.or(if state == CallState::Connected { Some(0) } else { None });
            g.call = Some((state, peer, since));
        }
        let note = g.note.take();
        let two = g.two_participants;
        let call = g.call.clone().map(|(state, peer, since)| {
            let mut participants = vec![DeviceParticipant {
                number: format!("H323/{peer}"),
                display_name: peer.clone(),
                kind: "H323".into(),
                online: true,
                disconnected: false,
                duration_secs: since,
            }];
            if two {
                participants.push(DeviceParticipant {
                    number: "H323/10.88.88.88".into(),
                    display_name: "Second".into(),
                    kind: "H323".into(),
                    online: true,
                    disconnected: false,
                    duration_secs: since,
                });
            }
            DeviceCall { state, peer: peer.clone(), protocol: "H323".into(), started_since: since, participants }
        });
        Ok(DeviceSnapshot { call, note, ambiguous: false })
    }

    fn dial(&mut self, address: &str, protocol: CallProtocol) -> Result<(), VinteoError> {
        self.inner.lock().unwrap().dials.fetch_add(1, Ordering::SeqCst);
        self.inner.lock().unwrap().last_protocol = protocol.as_str().to_string();
        std::thread::sleep(self.delay(|g| g.dial_delay));
        let mut g = self.inner.lock().unwrap();
        if !g.online {
            return Err(VinteoError::Network("кодек не отвечает".into()));
        }
        if g.call.is_some() {
            return Err(VinteoError::Device("на кодеке уже идёт вызов".into()));
        }
        match g.script {
            DialScript::Timeout => Err(VinteoError::Timeout),
            DialScript::AcceptedTimeout => {
                let first = if g.steps >= 2 { CallState::Dialing } else { CallState::Ringing };
                g.call = Some((first, address.to_string(), None));
                Err(VinteoError::Timeout)
            }
            DialScript::Ok => {
                let first = if g.steps >= 2 { CallState::Dialing } else { CallState::Ringing };
                g.call = Some((first, address.to_string(), None));
                Ok(())
            }
            DialScript::Refuse => {
                g.call = Some((CallState::Ringing, address.to_string(), None));
                Ok(())
            }
        }
    }

    fn hangup(&mut self, participant: &str) -> Result<(), VinteoError> {
        self.inner.lock().unwrap().hangups.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.delay(|g| g.hangup_delay));
        let mut g = self.inner.lock().unwrap();
        if !g.online {
            return Err(VinteoError::Network("кодек не отвечает".into()));
        }
        // Mock сверяет участника так же, как реальный кодек: завершаем только того,
        // кого видел оператор.
        let expected = g.call.as_ref().map(|(_, peer, _)| format!("H323/{peer}"));
        if participant.is_empty() || participant.eq_ignore_ascii_case("all") {
            return Err(VinteoError::Device("не выбран участник для завершения".into()));
        }
        if expected.as_deref() != Some(participant) {
            return Err(VinteoError::Device("участник изменился или исчез".into()));
        }
        match g.hangup_script {
            HangupScript::Timeout => Err(VinteoError::Timeout),
            HangupScript::AcceptedTimeout => {
                if g.call.take().is_some() {
                    g.note = Some("завершён оператором".into());
                }
                Err(VinteoError::Timeout)
            }
            HangupScript::Ok => {
                if g.call.take().is_some() {
                    g.note = Some("завершён оператором".into());
                }
                Ok(())
            }
        }
    }
}

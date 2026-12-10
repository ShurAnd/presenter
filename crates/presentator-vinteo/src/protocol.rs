//! Стык «исполнитель — кодек». Здесь только контракт транспорта и внутренних
//! моделей: реальные HTTP-структуры — в `wire.rs`, боевой адаптер — в `client.rs`,
//! тестовый — в `mock.rs`.
//!
//! Подтверждено на Vinteo ГТ2-1080, ПО 2.9.7.1: вход через `/auth/login`,
//! параметры `/terminal/params`, вызов `/terminal/call`, состояние
//! `/terminal/participants`, завершение `/terminal/disconnect`. Протокол реализован
//! по обезличенным HAR-записям; эта сборка ещё не проходила испытание на кодеке.

use super::models::CallState;
use serde::{Deserialize, Serialize};

/// Что умеет конкретный адаптер и что подтверждено на конкретном устройстве.
#[derive(Clone, Copy, Debug)]
pub struct ApiCapabilities {
    /// Адаптер реализует управление вызовами (боевой HTTP и Mock — да).
    pub confirmed: bool,
    /// Нужен ли вход (у Vinteo — да; у Mock — по сценарию).
    pub auth_required: bool,
    /// Эта сборка проверена на физическом кодеке (не заявляем без испытаний).
    pub hardware_tested: bool,
}

/// Ошибка работы с кодеком. Ничего секретного внутри: в журнал и интерфейс
/// попадает как есть (`describe`), тексты уже очищены от URL и кусков ответов.
#[derive(Debug)]
pub enum VinteoError {
    /// Сеть: нет соединения, DNS. Текст — без учётных данных.
    Network(String),
    /// Ошибка TLS/сертификата — отдельно от обычной сети.
    Tls(String),
    Timeout,
    /// Сессия авторизации истекла — нужно войти заново.
    Unauthorized,
    /// Оператор отключил Presentator до отправки следующего запроса.
    /// Не является ошибкой сети, пароля или оборудования.
    Cancelled,
    /// Неверный логин или пароль (только по явному ответу формы входа).
    BadCredentials(String),
    /// Кодек отклонил сам вход (HTTP 4xx): пароль может быть верным (WAF/запрет
    /// клиента), но повторять вход до смены настроек бессмысленно.
    AuthRejected(String),
    /// Кодек ответил не тем, что ждём (HTTP-статус).
    BadResponse(String),
    /// Ответ не разобрать (не JSON или не та структура).
    BadJson(String),
    /// Изменяющая команда: ответ не разобрать/сервер ответил 5xx — неизвестно,
    /// выполнилась ли команда. Автоматического повтора нет.
    Ambiguous(String),
    /// Кодек отказал в операции; текст — его причина (занят, нет абонента и т.п.).
    Device(String),
}

impl VinteoError {
    /// Результат команды неоднозначен: кодек мог успеть её выполнить.
    pub fn uncertain(&self) -> bool {
        matches!(self, VinteoError::Network(_) | VinteoError::Timeout | VinteoError::Ambiguous(_))
    }

    /// Ошибка сессии (чтение можно повторить после входа).
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, VinteoError::Unauthorized)
    }

    /// Человекочитаемое описание для журнала и строки состояния. Без паролей,
    /// cookies, CSRF-токенов и полных ответов кодека.
    pub fn describe(&self) -> String {
        match self {
            VinteoError::Network(e) => format!("сеть: {e}"),
            VinteoError::Tls(e) => format!("ошибка TLS/сертификата: {e}"),
            VinteoError::Timeout => "тайм-аут запроса".into(),
            VinteoError::Unauthorized => "сессия авторизации истекла".into(),
            VinteoError::Cancelled => "отменено оператором".into(),
            VinteoError::BadCredentials(e) => format!("неверный логин или пароль: {e}"),
            VinteoError::AuthRejected(e) => format!("кодек отклонил вход: {e}"),
            VinteoError::BadResponse(e) => format!("кодек ответил иначе, чем ждали: {e}"),
            VinteoError::BadJson(e) => format!("ответ кодека не разобрать: {e}"),
            VinteoError::Ambiguous(e) => format!("результат команды не определён: {e}"),
            VinteoError::Device(e) => format!("кодек отказал: {e}"),
        }
    }
}

/// Результат проверки доступности: HTTP-статус страницы входа и время ответа.
pub struct ProbeOutcome {
    pub status: u16,
    pub elapsed_ms: u64,
}

/// Результат входа. Все варианты строит Mock (тесты); боевой адаптер — только Ok.
#[derive(Debug)]
#[allow(dead_code)]
pub enum AuthOutcome {
    Ok,
    NotRequired,
    BadCredentials(String),
}

/// Параметры вызова с кодека (`/terminal/params`), значения — строками, как их
/// отдаёт устройство. В журнал целиком не пишутся.
#[derive(Clone, Debug, PartialEq)]
pub struct CallParams {
    pub bandwidth: String,
    pub resolution: String,
    pub fps: String,
    pub default_protocol: String,
}

impl Default for CallParams {
    /// Значения из подтверждённого тестового вызова — запасной вариант, если
    /// `/terminal/params` недоступен.
    fn default() -> Self {
        Self { bandwidth: "2048".into(), resolution: "FullHD 1920x1080".into(), fps: "30".into(), default_protocol: "H323".into() }
    }
}

impl CallParams {
    /// Привести к безопасным значениям: пустое/мусорное — по умолчанию.
    pub fn sane(mut self) -> Self {
        let d = Self::default();
        if !valid_number(&self.bandwidth) {
            self.bandwidth = d.bandwidth;
        }
        if !valid_number(&self.fps) {
            self.fps = d.fps;
        }
        if self.resolution.trim().is_empty() || self.resolution.len() > 64 {
            self.resolution = d.resolution;
        }
        if self.default_protocol.trim().is_empty() {
            self.default_protocol = d.default_protocol;
        }
        self
    }
}

fn valid_number(s: &str) -> bool {
    s.trim().parse::<u32>().is_ok_and(|v| v > 0 && v < 100_000)
}

/// Протокол исходящего вызова. В интерфейсе — Auto/H.323/SIP; остальные значения
/// штатного интерфейса (SIP_TCP/SIP_TLS/LOCAL) не выставляем без испытаний.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CallProtocol {
    #[default]
    Auto,
    H323,
    Sip,
}

impl CallProtocol {
    /// Значение поля `type` в `/terminal/call` (регистр важен).
    pub fn as_str(self) -> &'static str {
        match self {
            CallProtocol::Auto => "auto",
            CallProtocol::H323 => "H323",
            CallProtocol::Sip => "SIP",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CallProtocol::Auto => "Auto",
            CallProtocol::H323 => "H.323",
            CallProtocol::Sip => "SIP",
        }
    }

    pub fn from_config(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "h323" | "h.323" => CallProtocol::H323,
            "sip" => CallProtocol::Sip,
            _ => CallProtocol::Auto,
        }
    }
}

/// Участник соединения с кодека. `number` — идентификатор для завершения
/// (`H323/192.0.2.10`), `display_name` — человекочитаемое имя.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceParticipant {
    pub number: String,
    pub display_name: String,
    pub kind: String,
    pub online: bool,
    pub disconnected: bool,
    pub duration_secs: Option<u64>,
}

impl DeviceParticipant {
    /// Адрес без префикса протокола: `H323/192.0.2.10` -> `192.0.2.10`.
    pub fn address(&self) -> &str {
        self.number.split_once('/').map(|(_, a)| a).unwrap_or(&self.number)
    }
}

/// Вызов на кодеке по данным последнего опроса.
#[derive(Clone, Debug)]
pub struct DeviceCall {
    /// Только состояния «на устройстве»: Dialing / Incoming / Connected / Failed.
    pub state: CallState,
    /// Адрес/имя вызываемого или вызывающего абонента, как его видит кодек.
    pub peer: String,
    /// Протокол соединения (`H323`, `SIP`, …) или пусто.
    pub protocol: String,
    /// Сколько секунд назад начался разговор по часам кодека.
    pub started_since: Option<u64>,
    /// Участники, которых можно завершать по `number`.
    pub participants: Vec<DeviceParticipant>,
}

impl DeviceCall {
    /// Единственный участник (для однозначного завершения).
    pub fn sole_participant(&self) -> Option<&DeviceParticipant> {
        if self.participants.len() == 1 {
            self.participants.first()
        } else {
            None
        }
    }
}

/// Снимок состояния вызова кодека.
#[derive(Clone, Debug)]
pub struct DeviceSnapshot {
    pub call: Option<DeviceCall>,
    /// Причина последнего завершения, если кодек её сообщил.
    pub note: Option<String>,
    /// Ответ получен, но состояние однозначно определить нельзя — это Unknown,
    /// а не «нет вызова» и не «разговор идёт».
    pub ambiguous: bool,
}

/// Адаптер кодека: единственное место, где знают «как разговаривать с Vinteo».
/// Реализации: боевой `client::HttpApi` и тестовый `mock::MockApi`.
/// Методы блокирующие (клиент reqwest::blocking); звать их можно только из
/// потока исполнителя, никогда — из GUI.
pub trait VinteoApi: Send {
    fn capabilities(&self) -> ApiCapabilities;

    /// Проверить, что веб-интерфейс отвечает (GET `/auth/login`).
    fn probe(&mut self) -> Result<ProbeOutcome, VinteoError>;

    /// Войти и подтвердить сессию.
    fn authenticate(&mut self, user: &str, secret: &str) -> Result<AuthOutcome, VinteoError>;

    /// Параметры вызова (`/terminal/params`); кешируются на сессию.
    fn call_params(&mut self) -> Result<CallParams, VinteoError>;

    /// Текущее состояние вызова. Не меняет состояние.
    fn call_state(&mut self) -> Result<DeviceSnapshot, VinteoError>;

    /// Исходящий вызов. Успех = команда принята кодеком; соединение подтверждает
    /// последующий `call_state`.
    fn dial(&mut self, address: &str, protocol: CallProtocol) -> Result<(), VinteoError>;

    /// Завершить конкретного участника (по `participants[].number`).
    fn hangup(&mut self, participant: &str) -> Result<(), VinteoError>;
}

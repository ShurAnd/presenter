//! Боевой адаптер Vinteo ГТ2-1080 (ПО 2.9.7.1): reqwest blocking в потоке
//! исполнителя + native-tls (schannel на Windows), cookies внутри клиента.
//!
//! Подтверждённые endpoints: `GET/POST /auth/login`, `GET /main`,
//! `GET /terminal/params`, `GET /terminal/participants`, `POST /terminal/call`,
//! `POST /terminal/disconnect`. Формат ответов — `wire.rs`; соответствие внутренним
//! состояниям — `protocol.rs`.
//!
//! Безопасность: только настроенный origin, same-origin redirects (без HTTPS->HTTP),
//! отключённый прокси, проверка TLS, тело ограничено, cookies/CSRF живут только в
//! памяти этого клиента, тексты ошибок очищены от URL. Полные ответы `/terminal/params`
//! и `/terminal/participants` никуда не журналируются.

use super::protocol::{ApiCapabilities, AuthOutcome, CallParams, CallProtocol, DeviceCall, DeviceParticipant, DeviceSnapshot, ProbeOutcome, VinteoApi, VinteoError};
use super::wire;
use super::models::CallState;
use super::VinteoConfig;
use crate::jlog;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Проверенный на физическом Vinteo User-Agent: без него веб-сервер отвечает 403
/// на страницу входа. Заголовок используется всеми запросами этого клиента.
pub(crate) const VINTEO_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/157.0.0.0 Safari/537.36";

/// Верхняя граница тела ответа. Страницы входа бывают объёмнее JSON, поэтому лимит
/// выше прежнего; превышение — явная ошибка, а не тихое обрезание.
pub(crate) const BODY_LIMIT: u64 = 512 * 1024;
const MAX_REDIRECTS: usize = 3;
const CONFERENCE: &str = "1000";

/// Origin, в пределах которого разрешены запросы и перенаправления.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Origin {
    scheme: String,
    host: String,
    port: u16,
}

impl Origin {
    fn of(url: &reqwest::Url) -> Option<Self> {
        Some(Self {
            scheme: url.scheme().to_ascii_lowercase(),
            host: url.host_str()?.to_ascii_lowercase(),
            port: url.port_or_known_default()?,
        })
    }

    fn allows(&self, url: &reqwest::Url) -> bool {
        matches!(Self::of(url), Some(other) if other == *self)
    }

    fn as_string(&self) -> String {
        let default = (self.scheme == "http" && self.port == 80) || (self.scheme == "https" && self.port == 443);
        if default {
            format!("{}://{}", self.scheme, self.host)
        } else {
            format!("{}://{}:{}", self.scheme, self.host, self.port)
        }
    }
}

/// Нормализованный ключ origin для привязки пароля к устройству.
pub(crate) fn origin_key(raw_url: &str) -> Option<String> {
    let clean = validate_base_url(raw_url).ok()?;
    let url: reqwest::Url = clean.parse().ok()?;
    Origin::of(&url).map(|o| o.as_string().to_ascii_lowercase())
}

/// Разрешено ли перенаправление (same-origin + лимит).
pub(crate) fn redirect_allowed(origin: &Origin, target: &reqwest::Url, previous: usize) -> bool {
    previous < MAX_REDIRECTS && origin.allows(target)
}

/// Проверить адрес веб-интерфейса: только http/https, с хостом.
pub(crate) fn validate_base_url(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("укажите адрес веб-интерфейса кодека".into());
    }
    let authority = raw.split("://").nth(1).unwrap_or(raw).split('/').next().unwrap_or_default();
    if authority.contains('@') {
        return Err("логин и пароль в адресе не допускаются — заполните поля ниже".into());
    }
    let has_scheme = |s: &str| {
        s.contains("://")
            && s.split("://")
                .next()
                .is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)))
    };
    let with_scheme = if has_scheme(raw) { raw.to_string() } else { format!("http://{raw}") };
    let url: reqwest::Url = with_scheme.parse().map_err(|_| "не похоже на адрес веб-интерфейса".to_string())?;
    match url.scheme() {
        "http" | "https" => {}
        s => return Err(format!("поддерживаются только http и https, а не {s}")),
    }
    if url.host_str().unwrap_or_default().is_empty() {
        return Err("в адресе нет имени кодека".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("логин и пароль в адресе не допускаются — заполните поля ниже".into());
    }
    let mut clean = reqwest::Url::parse(&format!("{}://{}", url.scheme(), url.authority())).map_err(|_| "не похоже на адрес веб-интерфейса".to_string())?;
    clean.set_path(url.path().trim_end_matches('/'));
    Ok(clean.to_string())
}

pub(crate) struct HttpApi {
    client: reqwest::blocking::Client,
    base: reqwest::Url,
    origin: Origin,
    /// CSRF текущей сессии — только память, на диск не пишется.
    csrf: Option<String>,
    authed: bool,
    params: Option<CallParams>,
    /// Общий с Worker флаг приоритетной отмены.
    cancel: Arc<AtomicBool>,
}

impl HttpApi {
    #[allow(dead_code)] // используется тестами; боевой путь — new_with_cancel
    pub(crate) fn new(cfg: &VinteoConfig) -> Result<Self, String> {
        Self::new_with_cancel(cfg, Arc::new(AtomicBool::new(false)))
    }

    pub(crate) fn new_with_cancel(cfg: &VinteoConfig, cancel: Arc<AtomicBool>) -> Result<Self, String> {
        let base = validate_base_url(&cfg.base_url)?;
        let base_url: reqwest::Url = base.parse().map_err(|_| "не похоже на адрес веб-интерфейса".to_string())?;
        let origin = Origin::of(&base_url).ok_or("в адресе нет хоста или порта")?;
        let redirect_origin = origin.clone();
        let redirect_cancel = cancel.clone();
        let builder = reqwest::blocking::ClientBuilder::new()
            // Без браузерного User-Agent кодек отвечает 403 (проверено на ГТ2-1080).
            .user_agent(VINTEO_USER_AGENT)
            .connect_timeout(std::time::Duration::from_secs_f64(cfg.connection_timeout.clamp(0.5, 120.0)))
            .timeout(std::time::Duration::from_secs_f64(cfg.request_timeout.clamp(0.5, 120.0)))
            .cookie_store(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if redirect_cancel.load(Ordering::SeqCst) {
                    // Не инициируем следующий запрос после Disconnect.
                    attempt.error("запрос отменён оператором")
                } else if redirect_allowed(&redirect_origin, attempt.url(), attempt.previous().len()) {
                    attempt.follow()
                } else {
                    attempt.error("перенаправление за пределы адреса кодека запрещено")
                }
            }));
        let builder = if cfg.insecure_skip_tls_verify { builder.danger_accept_invalid_certs(true) } else { builder };
        let client = builder.build().map_err(|e| VinteoError::Network(scrub(&e.to_string())).describe())?;
        Ok(Self { client, base: base_url, origin, csrf: None, authed: false, params: None, cancel })
    }

    fn url(&self, path: &str) -> reqwest::Url {
        let mut u = self.base.clone();
        u.set_path(path);
        u.set_query(None);
        u.set_fragment(None);
        u
    }

    fn origin_text(&self) -> String {
        self.origin.as_string()
    }

    /// Тело ответа с ограничением размера.
    fn read_text(&self, resp: reqwest::blocking::Response) -> Result<(u16, String, String), VinteoError> {
        let status = resp.status().as_u16();
        let final_path = resp.url().path().to_string();
        let text = self.read_body(resp)?;
        Ok((status, final_path, text))
    }

    fn read_body(&self, mut resp: reqwest::blocking::Response) -> Result<String, VinteoError> {
        let expected = resp.content_length();
        let mut buf = Vec::new();
        resp.by_ref().take(BODY_LIMIT + 1).read_to_end(&mut buf).map_err(|e| VinteoError::BadResponse(e.to_string()))?;
        if buf.len() as u64 > BODY_LIMIT {
            return Err(VinteoError::BadResponse(format!("ответ больше {} КБ", BODY_LIMIT / 1024)));
        }
        if expected.is_some_and(|n| (buf.len() as u64) < n) {
            // Обрыв ответа: кодек мог принять команду до того, как связь пропала.
            return Err(VinteoError::BadResponse("ответ оборван".into()));
        }
        String::from_utf8(buf).map_err(|_| VinteoError::BadResponse("ответ не в UTF-8".into()))
    }

    /// Тело ответа на изменяющую команду: любая ошибка чтения после отправки —
    /// неопределённый результат, а не гарантированный отказ (17).
    fn read_mutating_body(&self, resp: reqwest::blocking::Response) -> Result<String, VinteoError> {
        self.read_body(resp)
            .map_err(|e| VinteoError::Ambiguous(format!("ответ на команду не прочитан: {}", e.describe())))
    }

    fn req_error(&self, e: reqwest::Error) -> VinteoError {
        if self.cancel.load(Ordering::SeqCst) {
            return VinteoError::Cancelled;
        }
        // Цепочка причин помогает понять сетевую ошибку; URL вычищается ниже.
        let mut raw = e.to_string();
        let mut source = std::error::Error::source(&e);
        while let Some(s) = source {
            raw.push_str(": ");
            raw.push_str(&s.to_string());
            source = s.source();
        }
        let text = scrub(&raw);
        if e.is_timeout() {
            VinteoError::Timeout
        } else if e.is_connect() && looks_like_tls(&text) {
            VinteoError::Tls(text)
        } else {
            VinteoError::Network(text)
        }
    }

    fn send(&self, req: reqwest::blocking::RequestBuilder) -> Result<reqwest::blocking::Response, VinteoError> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err(VinteoError::Cancelled);
        }
        req.send().map_err(|e| self.req_error(e))
    }

    /// Войти: страница входа -> CSRF -> POST -> /main. Csrf старой сессии не используется.
    fn login(&mut self, user: &str, secret: &str) -> Result<(), VinteoError> {
        self.csrf = None;
        self.authed = false;
        self.params = None;
        let started = Instant::now();
        let resp = self.send(self.client.get(self.url("/auth/login")))?;
        let (status, _, html) = self.read_text(resp)?;
        if self.cancel.load(Ordering::SeqCst) {
            return Err(VinteoError::Cancelled);
        }
        jlog!("[Vinteo] GET /auth/login: HTTP {status}, {} мс", started.elapsed().as_millis());
        if !(200..300).contains(&status) {
            if (400..500).contains(&status) {
                // 403 на странице входа — подтверждённый отказ доступа (WAF/запрет
                // клиента): повторять вход до смены настроек бессмысленно.
                jlog!("[Vinteo] Страница входа недоступна: HTTP {status} — автоматических повторов не будет");
                return Err(VinteoError::AuthRejected(format!("страница входа: HTTP {status}")));
            }
            return Err(VinteoError::BadResponse(format!("страница входа ответила HTTP {status}")));
        }
        let Some(csrf) = wire::extract_csrf(&html) else {
            jlog!("[Vinteo] CSRF на странице входа не найден");
            return Err(VinteoError::BadJson("на странице входа нет CSRF-токена".into()));
        };
        jlog!("[Vinteo] CSRF на странице входа получен");
        let form = form_encode(&[
            ("method", "vinteo"),
            ("lang", "ru"),
            ("target", ""),
            ("csrf", &csrf),
            ("username", user),
            ("password", secret),
        ]);
        let origin = self.origin_text();
        let resp = self.send(
            self.client
                .post(self.url("/auth/login"))
                .header("Content-Type", "application/x-www-form-urlencoded; charset=UTF-8")
                .header("X-CSRF-TOKEN", &csrf)
                .header("X-Requested-With", "XMLHttpRequest")
                .header("Origin", &origin)
                .header("Referer", format!("{origin}/auth/login"))
                .body(form),
        )?;
        let (status, _, text) = self.read_text(resp)?;
        if self.cancel.load(Ordering::SeqCst) {
            return Err(VinteoError::Cancelled);
        }
        jlog!("[Vinteo] POST /auth/login: HTTP {status}");
        if matches!(status, 401 | 403) {
            // Не считаем произвольный 403 доказательством неверного пароля,
            // но повторять вход до смены настроек не будем.
            jlog!("[Vinteo] Вход отклонён кодеком (HTTP {status}) — автоматических повторов не будет");
            return Err(VinteoError::AuthRejected(format!("кодек отклонил вход: HTTP {status}")));
        }
        if !(200..300).contains(&status) {
            if (400..500).contains(&status) {
                return Err(VinteoError::AuthRejected(format!("вход отклонён: HTTP {status}")));
            }
            return Err(VinteoError::BadResponse(format!("вход: HTTP {status}")));
        }
        let login = wire::parse_login(&text)?;
        if login.is_error() {
            // Текст ответа не журналируем и не показываем.
            jlog!("[Vinteo] Вход не пройден: кодек сообщил об ошибке");
            return Err(VinteoError::BadCredentials("кодек отклонил логин или пароль".into()));
        }
        // Подтверждение авторизованной страницы и обновление токена.
        let resp = self.send(self.client.get(self.url("/main")))?;
        let (status, path, html) = self.read_text(resp)?;
        jlog!("[Vinteo] GET /main: HTTP {status}, путь {}", if path.is_empty() { "/" } else { &path });
        if self.cancel.load(Ordering::SeqCst) {
            return Err(VinteoError::Cancelled);
        }
        if matches!(status, 401 | 403) || path.ends_with("/auth/login") || wire::looks_like_login_page(&html) {
            return Err(VinteoError::BadCredentials("кодек вернул форму входа вместо терминала".into()));
        }
        if !(200..300).contains(&status) {
            return Err(VinteoError::BadResponse(format!("страница терминала: HTTP {status}")));
        }
        if let Some(token) = wire::extract_csrf(&html) {
            self.csrf = Some(token);
        } else if self.csrf.is_none() {
            self.csrf = Some(csrf);
        }
        self.authed = true;
        Ok(())
    }

    fn ensure_auth(&self) -> Result<(), VinteoError> {
        if self.authed {
            Ok(())
        } else {
            Err(VinteoError::Unauthorized)
        }
    }

    /// Проверить, не потеряна ли сессия по ответу чтения.
    fn check_session(&self, status: u16, final_path: &str, body: &str) -> Result<(), VinteoError> {
        if matches!(status, 401 | 403) || final_path.ends_with("/auth/login") || wire::looks_like_login_page(body) {
            Err(VinteoError::Unauthorized)
        } else if !(200..300).contains(&status) {
            Err(VinteoError::BadResponse(format!("HTTP {status}")))
        } else {
            Ok(())
        }
    }
}

/// URL-кодирование формы (application/x-www-form-urlencoded).
fn form_encode(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", percent(k), percent(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn percent(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn looks_like_tls(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.contains("certificate") || t.contains("tls") || t.contains("ssl") || t.contains("handshake")
}

/// Убрать из текста ошибки полный URL: параметры запроса могут содержать токены.
pub(crate) fn scrub(text: &str) -> String {
    text.split_whitespace()
        .map(|tok| {
            let core = tok.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | '.' | ';' | '"' | '\''));
            if core.starts_with("http://") || core.starts_with("https://") {
                match reqwest::Url::parse(core) {
                    Ok(u) => u.origin().ascii_serialization(),
                    Err(_) => "<адрес>".into(),
                }
            } else {
                tok.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Ответ кодека на команду вызова -> результат.
pub(crate) fn map_call_code(code: &str) -> Result<(), VinteoError> {
    match code.trim() {
        "" => Err(VinteoError::Ambiguous("пустой ответ вызова".into())),
        "ok" => Ok(()),
        "noanswer" => Err(VinteoError::Device("абонент не отвечает".into())),
        "wrongroute" => Err(VinteoError::Device("неправильный маршрут вызова".into())),
        "fail" => Err(VinteoError::Device("вызов не удался".into())),
        "networkerror" => Err(VinteoError::Device("сетевая ошибка на кодеке".into())),
        "licenseserror" => Err(VinteoError::Device("ошибка лицензирования кодека".into())),
        "sipisdisabled" => Err(VinteoError::Device("протокол SIP отключён на кодеке".into())),
        "h323isdisabled" => Err(VinteoError::Device("протокол H.323 отключён на кодеке".into())),
        "alldisabled" => Err(VinteoError::Device("все протоколы вызова отключены".into())),
        "cancel" => Err(VinteoError::Device("вызов отменён".into())),
        // Неизвестный код не считаем ни успехом, ни гарантированным отказом.
        other => Err(VinteoError::Ambiguous(format!("кодек вернул неизвестный ответ: {other}"))),
    }
}

fn participant_from_raw(p: &wire::ParticipantRaw) -> DeviceParticipant {
    DeviceParticipant {
        number: p.number.clone(),
        display_name: p.display_name.clone(),
        kind: p.kind.clone(),
        online: p.online,
        disconnected: p.disconnected,
        duration_secs: p.params.duration.and_then(wire::minutes_to_secs),
    }
}

/// Сырой снимок -> внутреннее состояние (не выдумываем Ringing и не считаем
/// промежуточный Idle отсутствием вызова).
fn snapshot_from_state(state: wire::RemoteState) -> DeviceSnapshot {
    let participants: Vec<DeviceParticipant> = state.participants.iter().map(participant_from_raw).collect();
    let live: Vec<&DeviceParticipant> = participants.iter().filter(|p| p.online && !p.disconnected).collect();
    if live.iter().any(|p| p.number.trim().is_empty()) {
        return DeviceSnapshot {
            call: Some(DeviceCall { state: CallState::Unknown, peer: String::new(), protocol: String::new(), started_since: None, participants }),
            note: Some("у активного участника нет идентификатора".into()),
            ambiguous: true,
        };
    }
    let terminal_online = matches!(&state.terminal, wire::TerminalRaw::Active(t) if t.is_online);
    let terminal_present = matches!(&state.terminal, wire::TerminalRaw::Active(_));
    let duration = match &state.terminal {
        wire::TerminalRaw::Active(t) => t.duration.and_then(wire::minutes_to_secs),
        wire::TerminalRaw::Empty => None,
    }
    .or_else(|| live.iter().filter_map(|p| p.duration_secs).max());

    if state.incoming.window == "show" {
        let peer = if !state.incoming.caller_id.is_empty() {
            state.incoming.caller_id.clone()
        } else if !state.incoming.number.is_empty() {
            state.incoming.number.clone()
        } else {
            state.incoming.participant.as_str().unwrap_or_default().to_string()
        };
        return DeviceSnapshot {
            call: Some(DeviceCall {
                state: CallState::Incoming,
                peer,
                protocol: String::new(),
                started_since: None,
                participants,
            }),
            note: None,
            ambiguous: false,
        };
    }
    if terminal_online && !live.is_empty() {
        let first = live[0];
        return DeviceSnapshot {
            call: Some(DeviceCall {
                state: CallState::Connected,
                peer: if first.display_name.is_empty() { first.number.clone() } else { first.display_name.clone() },
                protocol: first.kind.clone(),
                started_since: duration,
                participants,
            }),
            note: None,
            ambiguous: false,
        };
    }
    if !live.is_empty() {
        // Участник появился раньше локального terminal: вызов устанавливается.
        let first = live[0];
        return DeviceSnapshot {
            call: Some(DeviceCall {
                state: CallState::Dialing,
                peer: if first.display_name.is_empty() { first.number.clone() } else { first.display_name.clone() },
                protocol: first.kind.clone(),
                started_since: None,
                participants,
            }),
            note: None,
            ambiguous: false,
        };
    }
    if !terminal_present || !terminal_online {
        return DeviceSnapshot { call: None, note: None, ambiguous: false };
    }
    // Локальный терминал активен, но участников нет — однозначного состояния нет.
    DeviceSnapshot {
        call: Some(DeviceCall {
            state: CallState::Unknown,
            peer: String::new(),
            protocol: String::new(),
            started_since: None,
            participants,
        }),
        note: Some("терминал активен, но список участников пуст".into()),
        ambiguous: true,
    }
}

impl VinteoApi for HttpApi {
    fn capabilities(&self) -> ApiCapabilities {
        // Протокол реализован; конкретное устройство подтверждает себя входом,
        // состоянием и (для этой сборки) испытанием на оборудовании.
        // Совместимость протокола подтверждена на Vinteo ГТ2-1080, ПО 2.9.7.1.
        // Это не означает, что каждая новая сборка прошла повторное испытание.
        ApiCapabilities { confirmed: true, auth_required: true, hardware_tested: true }
    }

    fn probe(&mut self) -> Result<ProbeOutcome, VinteoError> {
        let started = Instant::now();
        let resp = self.send(self.client.get(self.url("/auth/login")))?;
        let status = resp.status().as_u16();
        // Любой HTTP-ответ подтверждает доступность веб-сервера; авторизацию — нет.
        drop(resp);
        if self.cancel.load(Ordering::SeqCst) {
            return Err(VinteoError::Cancelled);
        }
        Ok(ProbeOutcome { status, elapsed_ms: started.elapsed().as_millis() as u64 })
    }

    fn authenticate(&mut self, user: &str, secret: &str) -> Result<AuthOutcome, VinteoError> {
        self.login(user, secret)?;
        Ok(AuthOutcome::Ok)
    }

    fn call_params(&mut self) -> Result<CallParams, VinteoError> {
        if let Some(p) = &self.params {
            return Ok(p.clone());
        }
        self.ensure_auth()?;
        let resp = self.send(self.client.get(self.url("/terminal/params")))?;
        let (status, path, text) = self.read_text(resp)?;
        if self.cancel.load(Ordering::SeqCst) {
            return Err(VinteoError::Cancelled);
        }
        self.check_session(status, &path, &text)?;
        let params = wire::parse_params(&text)?;
        self.params = Some(params.clone());
        Ok(params)
    }

    fn call_state(&mut self) -> Result<DeviceSnapshot, VinteoError> {
        self.ensure_auth()?;
        let resp = self.send(self.client.get(self.url("/terminal/participants")))?;
        let (status, path, text) = self.read_text(resp)?;
        if self.cancel.load(Ordering::SeqCst) {
            return Err(VinteoError::Cancelled);
        }
        self.check_session(status, &path, &text)?;
        let state = wire::parse_state(&text)?;
        Ok(snapshot_from_state(state))
    }

    fn dial(&mut self, address: &str, protocol: CallProtocol) -> Result<(), VinteoError> {
        self.ensure_auth()?;
        let params = match self.call_params() {
            Ok(p) => p,
            Err(e) if e.is_unauthorized() => return Err(e),
            // Параметры не обязательны для команды: берём подтверждённые значения.
            Err(_) => CallParams::default(),
        };
        let form = reqwest::blocking::multipart::Form::new()
            .text("number", address.to_string())
            .text("type", protocol.as_str().to_string())
            .text("speed", params.bandwidth.clone())
            .text("resolution", params.resolution.clone())
            .text("fps", params.fps.clone());
        let origin = self.origin_text();
        let resp = self.send(
            self.client
                .post(self.url("/terminal/call"))
                .header("Origin", &origin)
                .header("Referer", format!("{origin}/main"))
                .multipart(form),
        )?;
        let status = resp.status().as_u16();
        let text = self.read_mutating_body(resp)?;
        if matches!(status, 401 | 403) {
            return Err(VinteoError::Unauthorized);
        }
        if (200..300).contains(&status) {
            return map_call_code(&wire::parse_call_response(&text)?);
        }
        // Любой другой статус после отправки команды не доказывает, что её не
        // выполнили: если кодек не прислал разобранный код результата — неоднозначно.
        match wire::parse_call_response(&text) {
            Ok(code) => map_call_code(&code),
            Err(_) => Err(VinteoError::Ambiguous(format!("вызов: неожиданный HTTP {status}"))),
        }
    }

    fn hangup(&mut self, participant: &str) -> Result<(), VinteoError> {
        let participant = participant.trim();
        if participant.is_empty() || participant.eq_ignore_ascii_case("all") {
            // Автоматическое «отключить всех» запрещено: нужен конкретный участник.
            return Err(VinteoError::Device("не выбран участник для завершения".into()));
        }
        self.ensure_auth()?;
        let form = reqwest::blocking::multipart::Form::new()
            .text("conference", CONFERENCE.to_string())
            .text("participants[]", participant.to_string());
        let origin = self.origin_text();
        let resp = self.send(
            self.client
                .post(self.url("/terminal/disconnect"))
                .header("Origin", &origin)
                .header("Referer", format!("{origin}/main"))
                .multipart(form),
        )?;
        let status = resp.status().as_u16();
        let text = self.read_mutating_body(resp)?;
        if matches!(status, 401 | 403) {
            return Err(VinteoError::Unauthorized);
        }
        if (200..300).contains(&status) {
            return wire::parse_disconnect_response(&text);
        }
        Err(VinteoError::Ambiguous(format!("завершение: неожиданный HTTP {status}")))
    }
}

#[cfg(test)]
mod tests {
    //! Проверки политики и разбора ответов; сетевой сценарий — в `http_tests.rs`.
    use super::*;

    #[test]
    fn redirect_policy_is_same_origin_only() {
        let base = reqwest::Url::parse("https://codec.local:8443/web").unwrap();
        let origin = Origin::of(&base).unwrap();
        for (target, allowed) in [
            ("https://codec.local:8443/other", true),
            ("https://codec.local:9443/other", false),
            ("https://other.local:8443/other", false),
            ("http://codec.local:8443/other", false),
            ("https://codec.local/other", false),
        ] {
            let url = reqwest::Url::parse(target).unwrap();
            assert_eq!(redirect_allowed(&origin, &url, 0), allowed, "{target}");
        }
        let same = reqwest::Url::parse("https://codec.local:8443/other").unwrap();
        assert!(!redirect_allowed(&origin, &same, MAX_REDIRECTS));
    }

    #[test]
    fn url_with_credentials_is_rejected_without_echo() {
        let e = validate_base_url("https://user:super-secret-password@codec.local").unwrap_err();
        assert!(!e.contains("super-secret-password"));
        assert!(e.contains("не допускаются"));
        let e = validate_base_url("https://user:secret@codec local").unwrap_err();
        assert!(!e.contains("secret"));
    }

    #[test]
    fn error_text_urls_are_scrubbed() {
        let cleaned = scrub("error sending request for url (https://codec.local/api?token=SECRET&x=1)");
        assert!(!cleaned.contains("SECRET"), "{cleaned}");
        assert!(!cleaned.contains("/api"), "{cleaned}");
        assert!(cleaned.contains("https://codec.local"));
        assert!(looks_like_tls("certificate verify failed"));
        assert!(!looks_like_tls("connection refused"));
    }

    #[test]
    fn form_encoding_matches_www_form_urlencoded() {
        assert_eq!(form_encode(&[("a", "1 2"), ("b", "x&y=z"), ("c", "Кириллица")]), "a=1+2&b=x%26y%3Dz&c=%D0%9A%D0%B8%D1%80%D0%B8%D0%BB%D0%BB%D0%B8%D1%86%D0%B0");
    }

    #[test]
    fn call_error_codes_are_mapped_and_unknown_is_not_success() {
        assert!(map_call_code("ok").is_ok());
        for code in ["noanswer", "wrongroute", "fail", "networkerror", "licenseserror", "sipisdisabled", "h323isdisabled", "alldisabled", "cancel"] {
            assert!(map_call_code(code).is_err(), "{code}");
        }
        assert!(map_call_code("something-new").is_err());
        assert!(map_call_code("").is_err());
    }

    #[test]
    fn origin_key_is_normalized() {
        assert_eq!(origin_key("https://Codec.Local:443/").as_deref(), Some("https://codec.local"));
        assert_eq!(origin_key("http://10.0.0.1").as_deref(), Some("http://10.0.0.1"));
        assert!(origin_key("ws://x").is_none());
    }
}

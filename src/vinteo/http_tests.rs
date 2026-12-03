//! Сетевые тесты подтверждённого протокола на локальном HTTP-сервере.
//! Сервер синтетический: cookie и CSRF — условные, реальные названия Vinteo не
//! подтверждены. Настоящее оборудование не используется.

use super::client::{map_call_code, HttpApi};
use super::models::CallState;
use super::protocol::{CallProtocol, VinteoApi};
use super::VinteoConfig;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const LOGIN_TOKEN: &str = "LOGIN-CSRF-TOKEN";
const MAIN_TOKEN: &str = "MAIN-CSRF-TOKEN";
const COOKIE_NAME: &str = "visit_session";
const COOKIE_VALUE: &str = "synthetic-session";
const PEER: &str = "192.0.2.10";
const PARTICIPANT: &str = "H323/192.0.2.10";

/// Сетевые тесты выполняются по одному: на некоторых машинах параллельные
/// loopback-серверы дают редкие «error sending request» (не связано с логикой).
static HTTP_TEST_LOCK: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    HTTP_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Idle,
    ParticipantOnly,
    Connected,
    Multi,
}

#[derive(Default)]
struct Stats {
    login_pages: u32,
    login_posts: u32,
    mains: u32,
    params: u32,
    states: u32,
    calls: u32,
    disconnects: u32,
    logouts: u32,
}

#[derive(Clone, Default)]
struct Flags {
    login_get: Arc<AtomicBool>,
    login_post: Arc<AtomicBool>,
    main: Arc<AtomicBool>,
    params: Arc<AtomicBool>,
    state: Arc<AtomicBool>,
}

struct State {
    authed: bool,
    password: String,
    stats: Stats,
    queue: Vec<Phase>,
    phase: Phase,
    /// Следующий запрос состояния «теряет сессию» (302 на вход).
    expire_once: bool,
    /// Страница входа отвечает 403 (проверка остановки повторных входов).
    login_403: bool,
    /// Принудительный HTTP-статус ответа на вызов.
    call_http_status: Option<u16>,
    /// Последний User-Agent и заголовки команд.
    last_ua: String,
    call_origin: String,
    call_referer: String,
    disconnect_origin: String,
    disconnect_referer: String,
    /// Задержки этапов для проверки отмены (мс).
    delay_login_get: u64,
    delay_login_post: u64,
    delay_main: u64,
    delay_params: u64,
    delay_state: u64,
    /// Отдать 302 на /main и сразу взвести отмену (проверка redirect).
    cancel_on_redirect: Option<Arc<AtomicBool>>,
    main_started: Option<std::sync::mpsc::Sender<()>>,
    main_release: Option<Arc<Mutex<std::sync::mpsc::Receiver<()>>>>,
    connection_errors: Vec<String>,
    /// Ответ кодека на вызов (ok/ошибка).
    call_code: String,
    /// Тело ответа вызова повреждено после фактического принятия команды.
    corrupt_call: bool,
    /// Тело ответа завершения повреждено.
    corrupt_disconnect: bool,
    /// Ответ вызова оборван после принятия команды (Content-Length больше данных).
    truncate_call: bool,
    /// Последняя multipart-форма команды.
    last_call_form: Option<String>,
    last_disconnect_form: Option<String>,
    participant: String,
    display: String,
    duration_min: f64,
    multi: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            authed: false,
            password: "pw".into(),
            stats: Stats::default(),
            queue: Vec::new(),
            phase: Phase::Idle,
            expire_once: false,
            login_403: false,
            call_http_status: None,
            last_ua: String::new(),
            delay_login_get: 0,
            delay_login_post: 0,
            delay_main: 0,
            delay_params: 0,
            delay_state: 0,
            cancel_on_redirect: None,
            main_started: None,
            main_release: None,
            connection_errors: Vec::new(),
            call_origin: String::new(),
            call_referer: String::new(),
            disconnect_origin: String::new(),
            disconnect_referer: String::new(),
            call_code: "ok".into(),
            corrupt_call: false,
            corrupt_disconnect: false,
            truncate_call: false,
            last_call_form: None,
            last_disconnect_form: None,
            participant: format!("H323/{PEER}"),
            display: "TestTerminal".into(),
            duration_min: 0.5,
            multi: false,
        }
    }
}

struct Server {
    base: String,
    state: Arc<Mutex<State>>,
    flags: Flags,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(State::default()));
        let flags = Flags::default();
        let stop = Arc::new(AtomicBool::new(false));
        let st = state.clone();
        let fl = flags.clone();
        let sp = stop.clone();
        let handle = std::thread::spawn(move || {
            while !sp.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let st = st.clone();
                        let fl = fl.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = handle_conn(stream, st.clone(), fl) {
                                st.lock().unwrap().connection_errors.push(format!("соединение: {e}"));
                            }
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(5)),
                    Err(e) => {
                        st.lock().unwrap().connection_errors.push(format!("accept: {e}"));
                        break;
                    }
                }
            }
        });
        Self { base: format!("http://127.0.0.1:{port}"), state, flags, stop, handle: Some(handle) }
    }

    fn cfg(&self) -> VinteoConfig {
        VinteoConfig {
            enabled: true,
            base_url: self.base.clone(),
            username: "op".into(),
            connection_timeout: 2.0,
            request_timeout: 5.0,
            poll_interval: 1.0,
            ..Default::default()
        }
    }

    fn api(&self) -> HttpApi {
        HttpApi::new(&self.cfg()).unwrap()
    }

    fn api_cancel(&self, cancel: Arc<AtomicBool>) -> HttpApi {
        HttpApi::new_with_cancel(&self.cfg(), cancel).unwrap()
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.state.lock().unwrap())
    }

    fn diagnostics(&self) -> String {
        let st = self.state.lock().unwrap();
        format!(
            "запросы: GET login={}, POST login={}, /main={}, /params={}; ошибки: {:?}",
            st.stats.login_pages, st.stats.login_posts, st.stats.mains, st.stats.params, st.connection_errors
        )
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn handle_conn(mut s: TcpStream, state: Arc<Mutex<State>>, flags: Flags) -> std::io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    let (method, path, headers, body) = read_request(&mut s)?;
    // Задержка и флаг «этап начался» для проверки отмены между запросами.
    let (delay, flag) = {
        let st = state.lock().unwrap();
        match (method.as_str(), path.as_str()) {
            ("GET", "/auth/login") => (st.delay_login_get, Some(flags.login_get.clone())),
            ("POST", "/auth/login") => (st.delay_login_post, Some(flags.login_post.clone())),
            ("GET", "/main") => (st.delay_main, Some(flags.main.clone())),
            ("GET", "/terminal/params") => (st.delay_params, Some(flags.params.clone())),
            ("GET", "/terminal/participants") => (st.delay_state, Some(flags.state.clone())),
            _ => (0, None),
        }
    };
    if let Some(f) = flag {
        f.store(true, Ordering::SeqCst);
    }
    if (method.as_str(), path.as_str()) == ("GET", "/main") {
        let (started, release) = {
            let st = state.lock().unwrap();
            (st.main_started.clone(), st.main_release.clone())
        };
        if let Some(started) = started {
            started.send(()).map_err(|e| std::io::Error::new(std::io::ErrorKind::BrokenPipe, format!("получатель /main: {e}")))?;
        }
        if let Some(release) = release {
            release.lock().unwrap().recv_timeout(Duration::from_secs(5)).map_err(|e| {
                std::io::Error::new(std::io::ErrorKind::TimedOut, format!("освобождение ответа /main: {e}"))
            })?;
        }
    }
    if delay > 0 {
        std::thread::sleep(Duration::from_millis(delay));
    }
    let cookie = header(&headers, "cookie").unwrap_or_default();
    let authed = cookie.contains(&format!("{COOKIE_NAME}={COOKIE_VALUE}"));
    let mut st = state.lock().unwrap();
    st.last_ua = header(&headers, "user-agent").unwrap_or_default();
    match (method.as_str(), path.as_str()) {
        ("GET", "/auth/login") => {
            st.stats.login_pages += 1;
            if let Some(cancel) = st.cancel_on_redirect.clone() {
                // Перенаправление после Disconnect не должно выполняться.
                cancel.store(true, Ordering::SeqCst);
                return respond(&mut s, 302, "text/html", b"", &["Location: /main".into()]);
            }
            if st.login_403 {
                return respond(&mut s, 403, "text/html", b"forbidden", &[]);
            }
            let html = format!(
                "<html><head><meta name=\"csrf-token\" content=\"{LOGIN_TOKEN}\"></head><body><form action=\"/auth/login\" method=\"post\"><input type=\"hidden\" name=\"csrf\" value=\"{LOGIN_TOKEN}\"><input type=\"password\" name=\"password\"></form></body></html>"
            );
            respond(&mut s, 200, "text/html; charset=UTF-8", html.as_bytes(), &[])
        }
        ("POST", "/auth/login") => {
            st.stats.login_posts += 1;
            let form = String::from_utf8_lossy(&body).to_string();
            let ok_form = form.contains("method=vinteo")
                && form.contains("lang=ru")
                && form.contains(&format!("csrf={LOGIN_TOKEN}"))
                && form.contains("username=op")
                && form.contains(&format!("password={}", st.password));
            let csrf_ok = header(&headers, "x-csrf-token").as_deref() == Some(LOGIN_TOKEN);
            if ok_form && csrf_ok {
                st.authed = true;
                let json = r#"{"error":false,"msg":"","url":"/main"}"#;
                respond(&mut s, 200, "text/html; charset=UTF-8", json.as_bytes(), &[format!("Set-Cookie: {COOKIE_NAME}={COOKIE_VALUE}; Path=/; HttpOnly")])
            } else {
                let json = r#"{"error":true,"msg":"invalid credentials","url":""}"#;
                respond(&mut s, 200, "text/html; charset=UTF-8", json.as_bytes(), &[])
            }
        }
        ("GET", "/main") if authed => {
            st.stats.mains += 1;
            let html = format!("<html><head><meta name=\"csrf-token\" content=\"{MAIN_TOKEN}\"></head><body>terminal</body></html>");
            respond(&mut s, 200, "text/html; charset=UTF-8", html.as_bytes(), &[])
        }
        ("GET", "/terminal/params") if authed => {
            st.stats.params += 1;
            let json = r#"{"status":"success","data":{"params":{"contacts":[],"connection":{"bandwidth":"2048","resolution":"FullHD 1920x1080","fps":"30","default_protocol":"H323"}}}}"#;
            respond(&mut s, 200, "application/json", json.as_bytes(), &[])
        }
        ("GET", "/terminal/participants") if authed => {
            st.stats.states += 1;
            if st.expire_once {
                st.expire_once = false;
                st.authed = false;
                return respond(&mut s, 302, "text/html", b"", &["Location: /auth/login".into()]);
            }
            if let Some(next) = st.queue.first().copied() {
                st.queue.remove(0);
                st.phase = next;
            }
            let json = state_json(&st);
            respond(&mut s, 200, "text/html; charset=UTF-8", json.as_bytes(), &[])
        }
        ("POST", "/terminal/call") if authed => {
            st.stats.calls += 1;
            st.call_origin = header(&headers, "origin").unwrap_or_default();
            st.call_referer = header(&headers, "referer").unwrap_or_default();
            if let Some(status) = st.call_http_status {
                return respond(&mut s, status, "text/plain", b"error", &[]);
            }
            let form = String::from_utf8_lossy(&body).to_string();
            let fields_ok = form.contains("number") && form.contains(PEER) && form.contains("type") && form.contains("auto")
                && form.contains("speed") && form.contains("2048") && form.contains("resolution") && form.contains("FullHD 1920x1080") && form.contains("fps") && form.contains("30");
            st.last_call_form = Some(form);
            if !fields_ok {
                return respond(&mut s, 400, "application/json", br#"{"status":"error"}"#, &[]);
            }
            // После команды: два промежуточных Idle, затем участник, затем connected.
            st.queue = if st.multi {
                vec![Phase::Multi]
            } else {
                vec![Phase::Idle, Phase::Idle, Phase::ParticipantOnly, Phase::Connected]
            };
            if st.truncate_call {
                // Заголовки обещают 100 байт, тело обрывается — чтение ответа
                // падает уже после того, как кодек принял команду.
                s.write_all(b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 100\r\nConnection: close\r\n\r\n{\"sta")?;
                return Ok(());
            }
            if st.corrupt_call {
                return respond(&mut s, 201, "application/json", br#"{"status":"success","data":{"call":"#, &[]);
            }
            let json = format!(
                r#"{{"status":"success","data":{{"call":{{"number":"{PEER}","type":"auto","resolution":"FullHD 1920x1080","speed":2048,"fps":30,"response":"{}"}}}}}}"#,
                st.call_code
            );
            respond(&mut s, 201, "application/json", json.as_bytes(), &[])
        }
        ("POST", "/terminal/disconnect") if authed => {
            st.stats.disconnects += 1;
            st.disconnect_origin = header(&headers, "origin").unwrap_or_default();
            st.disconnect_referer = header(&headers, "referer").unwrap_or_default();
            let form = String::from_utf8_lossy(&body).to_string();
            st.last_disconnect_form = Some(form.clone());
            let expects = "participants[]";
            if !form.contains(expects) || form.contains("all") || !form.contains(&st.participant) {
                return respond(&mut s, 400, "application/json", br#"{"status":"error"}"#, &[]);
            }
            st.phase = Phase::Idle;
            st.queue.clear();
            if st.corrupt_disconnect {
                return respond(&mut s, 201, "application/json", br#"{"status":"success","data":"#, &[]);
            }
            let json = format!("{{\"status\":\"success\",\"data\":{{\"disconnect\":{{\"conference\":1000,\"participants\":[\"{}\"]}}}}}}", st.participant);
            respond(&mut s, 201, "application/json", json.as_bytes(), &[])
        }
        ("GET", "/auth/logout") | ("POST", "/auth/logout") => {
            st.stats.logouts += 1;
            respond(&mut s, 200, "text/html", b"", &[])
        }
        _ => respond(&mut s, 403, "text/html", b"forbidden", &[]),
    }
}

fn state_json(st: &State) -> String {
    let (terminal, participants) = match st.phase {
        Phase::Idle => ("[]".to_string(), "[]".to_string()),
        Phase::ParticipantOnly | Phase::Connected | Phase::Multi => {
            let p = |n: &str| {
                format!(
                    r#"{{"number":"{n}","displayName":"{}","type":"H323","isOnline":true,"isDisconnected":false,"params":{{"duration":{}}}}}"#,
                    st.display, st.duration_min
                )
            };
            let involved = if st.phase == Phase::Multi {
                format!("[{},{}]", p(&st.participant), p("H323/192.0.2.11"))
            } else {
                format!("[{}]", p(&st.participant))
            };
            let term = if st.phase == Phase::Connected || st.phase == Phase::Multi {
                format!(r#"{{"isOnline":true,"duration":{},"mic":true,"camera":true}}"#, st.duration_min)
            } else {
                "[]".into()
            };
            (term, involved)
        }
    };
    format!(r#"{{"status":"success","data":{{"terminal":{terminal},"participants":{participants},"incoming":{{"window":"none"}},"presentation":false,"players":[]}}}}"#)
}

fn read_request(s: &mut TcpStream) -> std::io::Result<(String, String, String, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = s.read(&mut tmp)?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "no headers"));
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find(&buf, b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let request = lines.next().unwrap_or_default();
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().split('?').next().unwrap_or_default().to_string();
    let headers = lines.collect::<Vec<_>>().join("\r\n");
    let len = header(&headers, "content-length").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
    let mut body = buf[header_end..].to_vec();
    while body.len() < len {
        let n = s.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(len);
    Ok((method, path, headers, body))
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn header(headers: &str, name: &str) -> Option<String> {
    headers.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        if k.trim().eq_ignore_ascii_case(name) {
            Some(v.trim().to_string())
        } else {
            None
        }
    })
}

fn respond(s: &mut TcpStream, status: u16, ctype: &str, body: &[u8], extra: &[String]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        302 => "Found",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Status",
    };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    for e in extra {
        head.push_str(e);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes())?;
    s.write_all(body)
}

// ---------------------------------------------------------------- тесты

/// Вход с повтором на редкую транзиентную сетевую ошибку loopback-стека под
/// нагрузкой полного набора тестов (логика протокола не меняется).
/// Повтор безопасного чтения при редкой транзиентной ошибке loopback-стека.
fn retry<T>(mut f: impl FnMut() -> Result<T, super::protocol::VinteoError>) -> T {
    let mut last = None;
    for _ in 0..4 {
        match f() {
            Ok(v) => return v,
            Err(e) if matches!(e, super::protocol::VinteoError::Network(_) | super::protocol::VinteoError::Timeout) => {
                last = Some(e.describe());
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("чтение не удалось: {}", e.describe()),
        }
    }
    panic!("чтение не удалось после повторов: {:?}", last);
}

fn auth(api: &mut HttpApi) {
    let mut last = None;
    for _ in 0..4 {
        match api.authenticate("op", "pw") {
            Ok(_) => return,
            Err(e) if matches!(e, super::protocol::VinteoError::Network(_)) => {
                last = Some(e.describe());
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("вход не удался: {}", e.describe()),
        }
    }
    panic!("вход не удался после повторов: {:?}", last);
}

#[test]
fn full_protocol_sequence_with_real_http_client() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    assert_eq!(retry(|| api.probe()).status, 200);
    assert!(srv.state.lock().unwrap().last_ua.contains("Chrome/157"), "User-Agent Chrome обязателен: кодек иначе отвечает 403");
    auth(&mut api);
    let p = retry(|| api.call_params());
    assert_eq!((p.bandwidth.as_str(), p.fps.as_str(), p.default_protocol.as_str()), ("2048", "30", "H323"));

    let idle = retry(|| api.call_state());
    assert!(idle.call.is_none() && !idle.ambiguous, "Idle — пустые массивы");

    api.dial(PEER, CallProtocol::Auto).unwrap();
    {
        let st = srv.state.lock().unwrap();
        assert_eq!(st.stats.calls, 1);
        assert_eq!(st.call_origin, srv.base, "Origin — настроенный адрес кодека");
        assert_eq!(st.call_referer, format!("{}/main", srv.base));
        let form = st.last_call_form.as_deref().unwrap();
        for needle in ["number", PEER, "type", "auto", "speed", "2048", "resolution", "FullHD 1920x1080", "fps", "30"] {
            assert!(form.contains(needle), "multipart вызова содержит {needle}");
        }
    }

    // Два промежуточных Idle не должны выглядеть как завершённый вызов.
    for _ in 0..2 {
        let intermediate = api.call_state().unwrap();
        assert!(intermediate.call.is_none());
    }
    let participant_only = api.call_state().unwrap();
    let call = participant_only.call.expect("участник появился");
    assert_eq!(call.state, CallState::Dialing, "участник без terminal — установление");
    let connected = api.call_state().unwrap();
    let call = connected.call.expect("соединение");
    assert_eq!(call.state, CallState::Connected);
    assert_eq!(call.started_since, Some(30), "0,5 минуты = 30 секунд");
    assert_eq!(call.participants.len(), 1);
    assert_eq!(call.sole_participant().unwrap().number, PARTICIPANT);

    // Завершение идемпотентно для теста; редкий обрыв loopback повторяем.
    let mut hang = api.hangup(PARTICIPANT);
    for _ in 0..3 {
        if hang.is_ok() || srv.state.lock().unwrap().stats.disconnects > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        hang = api.hangup(PARTICIPANT);
    }
    if srv.state.lock().unwrap().stats.disconnects == 0 {
        hang.unwrap();
    }
    {
        let st = srv.state.lock().unwrap();
        assert_eq!(st.stats.disconnects, 1);
        assert_eq!(st.disconnect_origin, srv.base);
        assert_eq!(st.disconnect_referer, format!("{}/main", srv.base));
        let form = st.last_disconnect_form.as_deref().unwrap();
        assert!(form.contains("participants[]") && form.contains(PARTICIPANT));
        assert!(!form.contains("all"), "никогда не отключаем всех автоматически");
    }
    let idle = api.call_state().unwrap();
    assert!(idle.call.is_none());
}

#[test]
fn login_form_is_encoded_and_bad_password_is_reported_without_body() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    let e = api.authenticate("op", "wrong").unwrap_err();
    assert!(matches!(e, super::protocol::VinteoError::BadCredentials(_)));
    let text = e.describe();
    assert!(!text.contains("invalid credentials"), "текст ответа не утекает: {text}");
    assert_eq!(srv.state.lock().unwrap().stats.login_posts, 1);
}

#[test]
fn session_expiry_requires_reauth_and_does_not_repeat_call() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    auth(&mut api);
    api.dial(PEER, CallProtocol::Auto).unwrap();
    srv.with(|s| s.expire_once = true);
    let e = api.call_state().unwrap_err();
    assert!(e.is_unauthorized(), "потеря сессии распознана");
    auth(&mut api);
    let _ = api.call_state().unwrap();
    assert_eq!(srv.state.lock().unwrap().stats.calls, 1, "вызов после перевхода не повторяется");
}

#[test]
fn corrupt_call_response_is_ambiguous_not_failure() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    auth(&mut api);
    srv.with(|s| s.corrupt_call = true);
    let e = api.dial(PEER, CallProtocol::Auto).unwrap_err();
    assert!(e.uncertain(), "неразобранный ответ изменяющей команды неоднозначен");
}

#[test]
fn every_coded_call_error_is_reported() {
    let _guard = serial();
    for code in ["noanswer", "wrongroute", "fail", "networkerror", "licenseserror", "sipisdisabled", "h323isdisabled", "alldisabled", "cancel", "unknown-code"] {
        assert!(map_call_code(code).is_err(), "{code}");
    }
}

#[test]
fn disconnect_never_falls_back_to_all_participants() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    auth(&mut api);
    api.dial(PEER, CallProtocol::Auto).unwrap();
    for _ in 0..4 {
        let _ = api.call_state().unwrap();
    }
    let e = api.hangup("all").unwrap_err();
    assert!(e.describe().contains("участник"), "{}", e.describe());
    assert_eq!(srv.state.lock().unwrap().stats.disconnects, 0, "запрос с participants[]=all не отправлен");
    // Сверку конкретного участника перед отправкой делает worker (см. tests.rs).
}

#[test]
fn login_403_is_a_definite_rejection_not_bad_password() {
    let _guard = serial();
    let srv = Server::start();
    srv.with(|s| s.login_403 = true);
    let mut api = srv.api();
    let e = api.authenticate("op", "pw").unwrap_err();
    assert!(matches!(e, super::protocol::VinteoError::AuthRejected(_)), "{e:?}");
    assert!(!e.describe().contains("неверный пароль"), "403 не выдаётся за неверный пароль");
}

#[test]
fn http_500_after_call_is_ambiguous() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    auth(&mut api);
    srv.with(|s| s.call_http_status = Some(500));
    let e = api.dial(PEER, CallProtocol::Auto).unwrap_err();
    assert!(e.uncertain(), "5xx после команды не доказывает, что её не выполнили");
}

#[test]
fn unexpected_4xx_without_json_is_ambiguous() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    auth(&mut api);
    srv.with(|s| s.call_http_status = Some(418));
    let e = api.dial(PEER, CallProtocol::Auto).unwrap_err();
    assert!(e.uncertain(), "неожиданный статус после отправки — неопределённость");
}

#[test]
fn truncated_response_after_call_is_ambiguous() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    auth(&mut api);
    srv.with(|s| s.truncate_call = true);
    let e = api.dial(PEER, CallProtocol::Auto).unwrap_err();
    assert!(e.uncertain(), "обрыв ответа после отправки — неопределённость");
    assert_eq!(srv.state.lock().unwrap().stats.calls, 1);
}

#[test]
fn real_http_bad_password_reaches_worker_failed_once() {
    use super::models::AuthState;
    use super::{start_with, VinteoEvent, VinteoRequest};
    use std::sync::mpsc::channel;
    let _guard = serial();
    let srv = Server::start();
    let cfg = VinteoConfig {
        enabled: true,
        base_url: srv.base.clone(),
        username: "op".into(),
        connection_timeout: 2.0,
        request_timeout: 2.0,
        poll_interval: 1.0,
        ..Default::default()
    };
    let api = HttpApi::new(&cfg).unwrap();
    let (tx, rx) = channel();
    let wake: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(|| {});
    let h = start_with(1, cfg, Some("wrong".into()), Box::new(api), tx, wake);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut failed = false;
    while std::time::Instant::now() < deadline {
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(VinteoEvent::Auth { state: AuthState::Failed, .. }) => {
                failed = true;
                break;
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }
    assert!(failed, "реальный HttpApi: неверный пароль -> AuthState::Failed");
    std::thread::sleep(std::time::Duration::from_millis(600));
    assert_eq!(srv.state.lock().unwrap().stats.login_posts, 1, "повторных входов нет");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn unknown_call_code_is_ambiguous() {
    assert!(map_call_code("something-new").unwrap_err().uncertain());
    assert!(map_call_code("").unwrap_err().uncertain());
}

#[test]
fn multi_participant_state_has_no_sole_participant() {
    let _guard = serial();
    let srv = Server::start();
    let mut api = srv.api();
    auth(&mut api);
    srv.with(|s| s.multi = true);
    api.dial(PEER, CallProtocol::Auto).unwrap();
    let mut call = None;
    for _ in 0..5 {
        let snap = api.call_state().unwrap();
        if snap.call.as_ref().is_some_and(|c| c.state == CallState::Connected) {
            call = snap.call;
            break;
        }
    }
    let call = call.expect("конференция");
    assert_eq!(call.participants.len(), 2);
    assert!(call.sole_participant().is_none(), "не выбираем участника произвольно");
}

// ---------------------------------------------------------------- отмена HTTP между запросами

fn wait_flag(srv: &Server, flag: &AtomicBool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if flag.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("этап не начался; {}", srv.diagnostics());
}

fn is_cancelled(e: &super::protocol::VinteoError) -> bool {
    matches!(e, super::protocol::VinteoError::Cancelled)
}

#[test]
fn cancel_during_login_get_prevents_post() {
    let _guard = serial();
    let srv = Server::start();
    srv.with(|s| s.delay_login_get = 500);
    let cancel = Arc::new(AtomicBool::new(false));
    let mut api = srv.api_cancel(cancel.clone());
    let t = std::thread::spawn(move || api.authenticate("op", "pw"));
    wait_flag(&srv, &srv.flags.login_get);
    cancel.store(true, Ordering::SeqCst);
    let e = t.join().unwrap().unwrap_err();
    assert!(is_cancelled(&e), "{e:?}");
    assert_eq!(srv.state.lock().unwrap().stats.login_posts, 0, "POST после отмены не отправлен");
}

#[test]
fn cancel_during_login_post_prevents_main() {
    let _guard = serial();
    let srv = Server::start();
    srv.with(|s| s.delay_login_post = 500);
    let cancel = Arc::new(AtomicBool::new(false));
    let mut api = srv.api_cancel(cancel.clone());
    let t = std::thread::spawn(move || api.authenticate("op", "pw"));
    wait_flag(&srv, &srv.flags.login_post);
    cancel.store(true, Ordering::SeqCst);
    let e = t.join().unwrap().unwrap_err();
    assert!(is_cancelled(&e));
    assert_eq!(srv.state.lock().unwrap().stats.mains, 0, "/main после отмены не запрошен");
}

#[test]
fn cancel_during_main_prevents_params() {
    let _guard = serial();
    let srv = Server::start();
    let (main_started_tx, main_started_rx) = std::sync::mpsc::channel();
    let (main_release_tx, main_release_rx) = std::sync::mpsc::channel();
    srv.with(|s| {
        s.main_started = Some(main_started_tx);
        s.main_release = Some(Arc::new(Mutex::new(main_release_rx)));
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let mut api = srv.api_cancel(cancel.clone());
    let (result_tx, result_rx) = std::sync::mpsc::channel();
    let t = std::thread::spawn(move || {
        let result = api.authenticate("op", "pw").and_then(|_| api.call_params().map(|_| ()));
        let _ = result_tx.send(result);
    });
    if let Err(wait_error) = main_started_rx.recv_timeout(Duration::from_secs(5)) {
        let outcome = match result_rx.try_recv() {
            Ok(Ok(())) => "операция завершилась успешно без подтверждения /main".to_string(),
            Ok(Err(e)) => format!("операция завершилась до /main: {}", e.describe()),
            Err(std::sync::mpsc::TryRecvError::Empty) => "операция ещё выполняется".to_string(),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => "результат операции потерян".to_string(),
        };
        panic!("/main не подтверждён: {wait_error}; {outcome}; {}", srv.diagnostics());
    }
    cancel.store(true, Ordering::SeqCst);
    let _ = main_release_tx.send(());
    let result = result_rx.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|e| {
        panic!("операция не завершилась после отмены /main: {e}; {}", srv.diagnostics());
    });
    t.join().unwrap();
    let e = result.unwrap_err();
    assert!(is_cancelled(&e), "неожиданный результат: {e:?}; {}", srv.diagnostics());
    assert_eq!(srv.state.lock().unwrap().stats.mains, 1, "контрольный /main выполнен");
    assert_eq!(srv.state.lock().unwrap().stats.params, 0, "/terminal/params после отмены не отправлен");
}

#[test]
fn cancel_during_params_or_state_stops_next_poll() {
    let _guard = serial();
    let srv = Server::start();
    let cancel = Arc::new(AtomicBool::new(false));
    let api = Arc::new(Mutex::new(srv.api_cancel(cancel.clone())));
    {
        let mut a = api.lock().unwrap();
        auth(&mut a);
    }
    srv.with(|s| s.delay_params = 500);
    let a2 = api.clone();
    let t = std::thread::spawn(move || a2.lock().unwrap().call_params());
    wait_flag(&srv, &srv.flags.params);
    cancel.store(true, Ordering::SeqCst);
    assert!(is_cancelled(&t.join().unwrap().unwrap_err()));
    assert!(is_cancelled(&api.lock().unwrap().call_state().unwrap_err()));
    assert_eq!(srv.state.lock().unwrap().stats.states, 0);
}

#[test]
fn cancel_during_state_and_before_dial_prevents_post() {
    let _guard = serial();
    let srv = Server::start();
    let cancel = Arc::new(AtomicBool::new(false));
    let api = Arc::new(Mutex::new(srv.api_cancel(cancel.clone())));
    {
        let mut a = api.lock().unwrap();
        auth(&mut a);
    }
    srv.with(|s| s.delay_state = 500);
    let a2 = api.clone();
    let t = std::thread::spawn(move || a2.lock().unwrap().call_state());
    wait_flag(&srv, &srv.flags.state);
    cancel.store(true, Ordering::SeqCst);
    assert!(is_cancelled(&t.join().unwrap().unwrap_err()));
    assert!(is_cancelled(&api.lock().unwrap().dial(PEER, CallProtocol::Auto).unwrap_err()));
    assert_eq!(srv.state.lock().unwrap().stats.calls, 0);
    assert!(is_cancelled(&api.lock().unwrap().hangup(PARTICIPANT).unwrap_err()));
    assert_eq!(srv.state.lock().unwrap().stats.disconnects, 0);
}

#[test]
fn cancel_on_redirect_prevents_following_request() {
    let _guard = serial();
    let srv = Server::start();
    let cancel = Arc::new(AtomicBool::new(false));
    srv.with(|s| s.cancel_on_redirect = Some(cancel.clone()));
    let mut api = srv.api_cancel(cancel);
    let e = api.authenticate("op", "pw").unwrap_err();
    assert!(is_cancelled(&e));
    assert_eq!(srv.state.lock().unwrap().stats.mains, 0, "переход по redirect не выполнен");
}

#[test]
fn worker_cancel_during_login_prevents_post_and_stops() {
    use super::{VinteoEvent, VinteoRequest};
    use std::sync::mpsc::channel;
    let _guard = serial();
    let srv = Server::start();
    srv.with(|s| s.delay_login_get = 500);
    let cancel = Arc::new(AtomicBool::new(false));
    let cfg = srv.cfg();
    let api = HttpApi::new_with_cancel(&cfg, cancel.clone()).unwrap();
    let (req_tx, req_rx) = channel();
    let (ev_tx, ev_rx) = channel();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let c = cancel.clone();
    let h = std::thread::spawn(move || {
        super::worker::run(1, cfg, Some("pw".into()), Box::new(api), req_rx, ev_tx, wake, c, false, None);
    });
    wait_flag(&srv, &srv.flags.login_get);
    cancel.store(true, Ordering::SeqCst);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut stopped = false;
    while std::time::Instant::now() < deadline {
        match ev_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(VinteoEvent::Stopped { .. }) => {
                stopped = true;
                break;
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }
    let _ = req_tx.send(VinteoRequest::Stop);
    assert!(stopped, "исполнитель остановился по отмене");
    h.join().unwrap();
    assert_eq!(srv.state.lock().unwrap().stats.login_posts, 0, "POST входа после отмены не отправлен");
}

#[test]
fn after_cancel_new_session_can_connect() {
    let _guard = serial();
    let srv = Server::start();
    srv.with(|s| s.delay_login_get = 300);
    let cancel = Arc::new(AtomicBool::new(false));
    let mut api = srv.api_cancel(cancel.clone());
    let t = std::thread::spawn(move || api.authenticate("op", "pw"));
    wait_flag(&srv, &srv.flags.login_get);
    cancel.store(true, Ordering::SeqCst);
    let _ = t.join().unwrap();
    srv.with(|s| s.delay_login_get = 0);
    let mut api2 = srv.api();
    auth(&mut api2);
    assert_eq!(srv.state.lock().unwrap().stats.logouts, 0, "logout не вызывается");
    assert_eq!(srv.state.lock().unwrap().stats.disconnects, 0, "disconnect не вызывается");
}

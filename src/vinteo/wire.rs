//! Проводные структуры подтверждённого веб-протокола Vinteo ГТ2-1080 (ПО 2.9.7.1).
//! Всё, что приходит от кодека, разбирается здесь и только здесь; внутренние модели
//! (`models.rs`, `protocol.rs`) от формата JSON не зависят.
//!
//! Ответы намеренно терпимы к лишним полям: реальный кодек отдаёт значительно больше
//! технических данных. Неизвестная структура не должна превращаться в ложный Idle.

use super::protocol::VinteoError;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

// ---------------------------------------------------------------- CSRF и страница входа

/// Извлечь CSRF-токен из HTML страницы входа или терминала.
/// Поддерживаются оба подтверждённых варианта:
/// `<meta name="csrf-token" content="…">` и `<input type="hidden" name="csrf" value="…">`,
/// порядок атрибутов и кавычки значения не имеют. Токен живёт только в памяти.
pub(crate) fn extract_csrf(html: &str) -> Option<String> {
    for tag in html_tags(html) {
        let Some(name) = attr(&tag, "name") else { continue };
        let value = match name.as_str() {
            "csrf-token" => attr(&tag, "content"),
            "csrf" => attr(&tag, "value"),
            _ => None,
        };
        if let Some(v) = value {
            let v = v.trim();
            if !v.is_empty() && v.len() <= 512 && v.chars().all(|c| c.is_ascii_graphic()) {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// Похоже ли тело на HTML-форму входа (пришла вместо ожидаемого JSON).
pub(crate) fn looks_like_login_page(body: &str) -> bool {
    let head = body.trim_start();
    if !head.starts_with('<') {
        return false;
    }
    let low = head.to_ascii_lowercase();
    low.contains("auth/login") || (low.contains("name=\"password\"") && low.contains("csrf"))
}

fn html_tags(html: &str) -> Vec<String> {
    let bytes = html.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(end) = html[i..].find('>') {
                let tag = &html[i + 1..i + end];
                out.push(tag.to_string());
                i += end + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Значение атрибута тега (без учёта регистра имени, с любыми кавычками).
fn attr(tag: &str, key: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let key_low = key.to_ascii_lowercase();
    let mut search = 0;
    while let Some(pos) = lower[search..].find(&key_low) {
        let start = search + pos;
        let before_ok = start == 0 || !lower.as_bytes()[start - 1].is_ascii_alphanumeric();
        let mut after = start + key_low.len();
        if after < lower.len() && lower.as_bytes()[after].is_ascii_alphanumeric() {
            search = after;
            continue;
        }
        while after < lower.len() && lower.as_bytes()[after].is_ascii_whitespace() {
            after += 1;
        }
        if after < lower.len() && lower.as_bytes()[after] == b'=' {
            after += 1;
            while after < lower.len() && lower.as_bytes()[after].is_ascii_whitespace() {
                after += 1;
            }
            if before_ok && after < tag.len() {
                let quote = tag.as_bytes()[after];
                let (from, to) = if quote == b'"' || quote == b'\'' {
                    (after + 1, tag[after + 1..].find(quote as char).map(|e| after + 1 + e).unwrap_or(tag.len()))
                } else {
                    (after, tag[after..].find(|c: char| c.is_ascii_whitespace()).map(|e| after + e).unwrap_or(tag.len()))
                };
                if from <= to && to <= tag.len() {
                    return Some(decode_entities(&tag[from..to]));
                }
            }
        }
        search = after.max(start + 1);
    }
    None
}

fn decode_entities(s: &str) -> String {
    s.replace("&quot;", "\"").replace("&#34;", "\"").replace("&amp;", "&").replace("&#39;", "'")
}

// ---------------------------------------------------------------- вход и параметры

/// `POST /auth/login`: тело может быть HTML по Content-Type, но внутри JSON.
#[derive(Debug, Deserialize)]
pub(crate) struct LoginResponse {
    #[serde(default)]
    pub(crate) error: Value,
    /// Текст ответа и адрес перехода не журналируются; поля нужны для разбора.
    #[serde(default)]
    #[allow(dead_code)]
    pub(crate) msg: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub(crate) url: String,
}

impl LoginResponse {
    pub(crate) fn is_error(&self) -> bool {
        match &self.error {
            Value::Bool(b) => *b,
            Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
            Value::String(s) => matches!(s.as_str(), "1" | "true" | "True" | "error"),
            Value::Null => false,
            _ => true,
        }
    }
}

pub(crate) fn parse_login(text: &str) -> Result<LoginResponse, VinteoError> {
    serde_json::from_str(text).map_err(|_| VinteoError::BadJson("ответ входа не разобран".into()))
}

#[derive(Debug, Default, Deserialize)]
struct ParamsEnvelope {
    #[serde(default)]
    status: String,
    #[serde(default)]
    data: Option<ParamsData>,
}

#[derive(Debug, Default, Deserialize)]
struct ParamsData {
    #[serde(default)]
    params: Option<ParamsBody>,
}

#[derive(Debug, Default, Deserialize)]
struct ParamsBody {
    #[serde(default)]
    connection: Option<ConnectionBody>,
}

#[derive(Debug, Default, Deserialize)]
struct ConnectionBody {
    #[serde(default, deserialize_with = "de_string")]
    bandwidth: String,
    #[serde(default, deserialize_with = "de_string")]
    resolution: String,
    #[serde(default, deserialize_with = "de_string")]
    fps: String,
    #[serde(default, deserialize_with = "de_string")]
    default_protocol: String,
}

/// `GET /terminal/params` -> параметры соединения. Полный ответ никуда не пишется.
pub(crate) fn parse_params(text: &str) -> Result<super::protocol::CallParams, VinteoError> {
    let env: ParamsEnvelope = serde_json::from_str(text).map_err(|_| VinteoError::BadJson("параметры кодека не разобраны".into()))?;
    if !env.status.is_empty() && env.status != "success" {
        return Err(VinteoError::BadResponse("параметры кодека: статус не success".into()));
    }
    let conn = env
        .data
        .and_then(|d| d.params)
        .and_then(|p| p.connection)
        .ok_or_else(|| VinteoError::BadJson("в ответе нет параметров соединения".into()))?;
    Ok(super::protocol::CallParams {
        bandwidth: conn.bandwidth,
        resolution: conn.resolution,
        fps: conn.fps,
        default_protocol: conn.default_protocol,
    }
    .sane())
}

fn de_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(match v {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    })
}

// ---------------------------------------------------------------- команда вызова

#[derive(Debug, Default, Deserialize)]
struct CallEnvelope {
    #[serde(default)]
    status: String,
    #[serde(default)]
    data: Option<CallData>,
}

#[derive(Debug, Default, Deserialize)]
struct CallData {
    #[serde(default)]
    call: Option<CallBody>,
    #[serde(default)]
    disconnect: Option<Value>,
}

#[derive(Debug, Default, Deserialize)]
struct CallBody {
    #[serde(default)]
    response: String,
    // Поля ответа для диагностики; в решении не участвуют.
    #[serde(default)]
    #[allow(dead_code)]
    number: String,
    #[serde(default, rename = "type")]
    #[allow(dead_code)]
    kind: String,
}

/// Ответ `POST /terminal/call`: `(status_code, response_code)`.
pub(crate) fn parse_call_response(text: &str) -> Result<String, VinteoError> {
    let env: CallEnvelope = serde_json::from_str(text).map_err(|_| VinteoError::Ambiguous("ответ вызова не разобран".into()))?;
    if env.status != "success" {
        return Err(VinteoError::Ambiguous("ответ вызова: статус не success".into()));
    }
    let call = env.data.and_then(|d| d.call).ok_or_else(|| VinteoError::Ambiguous("в ответе вызова нет data.call".into()))?;
    Ok(call.response)
}

/// Проверить ответ `POST /terminal/disconnect` (успех — status success и data.disconnect).
pub(crate) fn parse_disconnect_response(text: &str) -> Result<(), VinteoError> {
    let env: CallEnvelope = serde_json::from_str(text).map_err(|_| VinteoError::Ambiguous("ответ завершения не разобран".into()))?;
    if env.status != "success" {
        return Err(VinteoError::Ambiguous("ответ завершения: статус не success".into()));
    }
    if env.data.and_then(|d| d.disconnect).is_none() {
        return Err(VinteoError::Ambiguous("в ответе завершения нет data.disconnect".into()));
    }
    Ok(())
}

// ---------------------------------------------------------------- состояние вызова

#[derive(Debug, Default, Deserialize)]
struct StateEnvelope {
    #[serde(default)]
    status: String,
    #[serde(default)]
    data: Option<StateData>,
}

#[derive(Debug, Default, Deserialize)]
struct StateData {
    /// Обязательные поля читаем как Value и проверяем тип вручную: отсутствие,
    /// null или неверный тип — не «нет вызова», а некорректный снимок.
    terminal: Value,
    participants: Value,
    #[serde(default)]
    incoming: IncomingRaw,
    /// Поля презентации/плееров для управления вызовами не нужны.
    #[serde(default)]
    #[allow(dead_code)]
    presentation: bool,
    #[serde(default)]
    #[allow(dead_code)]
    players: Vec<Value>,
}

/// `terminal` в ожидании — пустой массив, при соединении — объект.
#[derive(Debug, Default)]
pub(crate) enum TerminalRaw {
    #[default]
    Empty,
    Active(TerminalBody),
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct TerminalBody {
    /// Подтверждённое поле активного терминала; отсутствие — некорректный снимок.
    #[serde(rename = "isOnline")]
    pub(crate) is_online: bool,
    #[serde(default, deserialize_with = "de_opt_f64")]
    pub(crate) duration: Option<f64>,
}

impl<'de> Deserialize<'de> for TerminalRaw {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        Ok(match v {
            Value::Object(_) => TerminalRaw::Active(TerminalBody::deserialize(v).map_err(D::Error::custom)?),
            _ => TerminalRaw::Empty,
        })
    }
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ParticipantRaw {
    /// Идентификатор для завершения обязателен; без него участника не завершить.
    #[serde(deserialize_with = "de_string")]
    pub(crate) number: String,
    #[serde(default, rename = "displayName")]
    pub(crate) display_name: String,
    #[serde(default, rename = "type")]
    pub(crate) kind: String,
    /// Обязательные признаки участника: отсутствие не должно превращаться в
    /// «не в сети / не отключён» без проверки (16).
    #[serde(rename = "isOnline")]
    pub(crate) online: bool,
    #[serde(rename = "isDisconnected")]
    pub(crate) disconnected: bool,
    #[serde(default)]
    pub(crate) params: ParticipantParams,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct ParticipantParams {
    #[serde(default, deserialize_with = "de_opt_f64")]
    pub(crate) duration: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct IncomingRaw {
    #[serde(default)]
    pub(crate) window: String,
    #[serde(default, deserialize_with = "de_string")]
    #[allow(dead_code)]
    pub(crate) id: String,
    #[serde(default, deserialize_with = "de_string")]
    pub(crate) number: String,
    #[serde(default)]
    pub(crate) participant: Value,
    #[serde(default, rename = "callerId", deserialize_with = "de_string")]
    pub(crate) caller_id: String,
}

pub(crate) struct RemoteState {
    pub(crate) terminal: TerminalRaw,
    pub(crate) participants: Vec<ParticipantRaw>,
    pub(crate) incoming: IncomingRaw,
}

/// `GET /terminal/participants`: тело JSON (хотя Content-Type text/html).
pub(crate) fn parse_state(text: &str) -> Result<RemoteState, VinteoError> {
    let env: StateEnvelope = serde_json::from_str(text).map_err(|_| VinteoError::BadJson("состояние кодека не разобрано".into()))?;
    if env.status != "success" {
        return Err(VinteoError::BadResponse("состояние кодека: статус не success".into()));
    }
    let data = env.data.ok_or_else(|| VinteoError::BadJson("в состоянии нет data".into()))?;
    let terminal = match &data.terminal {
        Value::Array(a) if a.is_empty() => TerminalRaw::Empty,
        Value::Object(_) => {
            let body = TerminalBody::deserialize(&data.terminal).map_err(|_| VinteoError::BadJson("terminal: неверная структура".into()))?;
            TerminalRaw::Active(body)
        }
        _ => return Err(VinteoError::BadJson("terminal: ожидался пустой массив или объект".into())),
    };
    let participants = match &data.participants {
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(ParticipantRaw::deserialize(item).map_err(|_| VinteoError::BadJson("participants: неверная структура".into()))?);
            }
            out
        }
        _ => return Err(VinteoError::BadJson("participants: ожидался массив".into())),
    };
    Ok(RemoteState { terminal, participants, incoming: data.incoming })
}

fn de_opt_f64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    })
}

/// Длительность в минутах -> секунды. Дробные значения поддерживаются, мусор и
/// чрезмерные величины отбрасываются (без паники).
pub(crate) fn minutes_to_secs(minutes: f64) -> Option<u64> {
    if !minutes.is_finite() || minutes < 0.0 || minutes > 24.0 * 60.0 * 365.0 {
        return None;
    }
    Some((minutes * 60.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csrf_is_extracted_from_meta_and_input_in_any_order() {
        let a = r#"<html><head><meta content="TOKEN-A" name="csrf-token"></head></html>"#;
        assert_eq!(extract_csrf(a).as_deref(), Some("TOKEN-A"));
        let b = r#"<form><input value='TOKEN-B' type='hidden' name='csrf' /></form>"#;
        assert_eq!(extract_csrf(b).as_deref(), Some("TOKEN-B"));
        assert_eq!(extract_csrf("<html>нет токена</html>"), None);
        // Слишком длинное/непечатаемое значение не принимаем.
        let bad = format!("<meta name=\"csrf-token\" content=\"{}\">", "x".repeat(600));
        assert_eq!(extract_csrf(&bad), None);
    }

    #[test]
    fn login_error_is_parsed_regardless_of_content_type() {
        let r = parse_login(r#"{"error":false,"msg":"","url":"/main"}"#).unwrap();
        assert!(!r.is_error());
        assert_eq!(r.url, "/main");
        let r = parse_login(r#"{"error":true,"msg":"bad","url":""}"#).unwrap();
        assert!(r.is_error());
        assert!(parse_login("<html>").is_err());
    }

    #[test]
    fn params_accept_numbers_and_strings() {
        let text = r#"{"status":"success","data":{"params":{"connection":{"bandwidth":2048,"resolution":"FullHD 1920x1080","fps":"30","default_protocol":"H323"},"contacts":[]}}}"#;
        let p = parse_params(text).unwrap();
        assert_eq!(p.bandwidth, "2048");
        assert_eq!(p.fps, "30");
        assert_eq!(p.default_protocol, "H323");
        assert!(parse_params(r#"{"status":"fail"}"#).is_err());
    }

    #[test]
    fn terminal_is_empty_array_or_object() {
        let idle = r#"{"status":"success","data":{"terminal":[],"participants":[],"incoming":{"window":"none"},"presentation":false,"players":[]}}"#;
        let s = parse_state(idle).unwrap();
        assert!(matches!(s.terminal, TerminalRaw::Empty));
        let active = r#"{"status":"success","data":{"terminal":{"isOnline":true,"duration":0.5,"mic":true},"participants":[{"number":"H323/192.0.2.10","displayName":"T","type":"H323","isOnline":true,"isDisconnected":false,"params":{"duration":0.5}}],"incoming":{"window":"none"},"presentation":false,"players":[]}}"#;
        let s = parse_state(active).unwrap();
        match s.terminal {
            TerminalRaw::Active(t) => {
                assert!(t.is_online);
                assert_eq!(t.duration, Some(0.5));
            }
            TerminalRaw::Empty => panic!("объект terminal должен читаться как активный"),
        }
        assert_eq!(s.participants.len(), 1);
        assert_eq!(minutes_to_secs(0.5), Some(30));
        assert_eq!(minutes_to_secs(f64::NAN), None);
        assert_eq!(minutes_to_secs(1e18), None);

        // Входящий вызов: incoming.window = show и данные вызывающего.
        let incoming = r#"{"status":"success","data":{"terminal":[],"participants":[],"incoming":{"window":"show","id":"7","number":"H323/192.0.2.55","callerId":"Гость"},"presentation":false,"players":[]}}"#;
        let s = parse_state(incoming).unwrap();
        assert_eq!(s.incoming.window, "show");
        assert_eq!(s.incoming.caller_id, "Гость");
        assert_eq!(s.incoming.number, "H323/192.0.2.55");
    }

    #[test]
    fn incomplete_state_is_not_idle() {
        for body in [
            r#"{"status":"success","data":{}}"#,
            r#"{"status":"success","data":{"terminal":[]}}"#,
            r#"{"status":"success","data":{"participants":[]}}"#,
            r#"{"status":"success","data":{"terminal":null,"participants":[]}}"#,
            r#"{"status":"success","data":{"terminal":[],"participants":null}}"#,
            r#"{"status":"success","data":{"terminal":{},"participants":[]}}"#,
            r#"{"status":"success","data":{"terminal":"x","participants":[]}}"#,
            r#"{"status":"success","data":{"terminal":[],"participants":{}}}"#,
            r#"{"status":"success","data":{"terminal":[],"participants":[{"displayName":"x"}]}}"#,
            // Обязательные признаки участника: number, isOnline, isDisconnected.
            r#"{"status":"success","data":{"terminal":[],"participants":[{"isOnline":true,"isDisconnected":false}]}}"#,
            r#"{"status":"success","data":{"terminal":[],"participants":[{"number":"H323/x","isDisconnected":false}]}}"#,
            r#"{"status":"success","data":{"terminal":[],"participants":[{"number":"H323/x","isOnline":true}]}}"#,
            r#"{"status":"success","data":{"terminal":[],"participants":[{"number":"H323/x","isOnline":null,"isDisconnected":false}]}}"#,
            r#"{"status":"success","data":{"terminal":[],"participants":[{"number":"H323/x","isOnline":true,"isDisconnected":"no"}]}}"#,
            r#"{"status":"success","data":{"terminal":[]"#,
            r#"{"status":"success","data":null}"#,
            r#"{"status":"success"}"#,
        ] {
            assert!(parse_state(body).is_err(), "неполный снимок не должен считаться Idle: {body}");
        }
    }

    #[test]
    fn non_empty_terminal_array_is_unknown() {
        let body = r#"{"status":"success","data":{"terminal":[1],"participants":[]}}"#;
        assert!(parse_state(body).is_err());
    }
}

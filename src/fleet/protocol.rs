//! Версионируемый протокол управления агентами показа. Полностью независим от
//! классического WebSocket-протокола Presentator (`C2S`/`S2C`): другой порт,
//! другие сообщения, другая авторизация.
//!
//! Первый этап: только диагностика (Ping / Identify / RequestStatus). Никаких
//! файлов, PowerPoint и произвольного выполнения команд.

use serde::{Deserialize, Serialize};

/// Версия протокола агентов. Не зависит от версии приложения.
pub const FLEET_PROTOCOL_VERSION: u32 = 1;
/// Порт по умолчанию (классический сервер использует 14999).
pub const DEFAULT_PORT: u16 = 15900;
/// Верхний предел одного входящего сообщения.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// Сколько секунд агент шлёт heartbeat.
pub const HEARTBEAT_SECS: u64 = 5;
/// Через сколько секунд без активности агент считается потерянным.
pub const INACTIVITY_TIMEOUT_SECS: u64 = 15;
/// Тайм-аут handshake (Hello -> Authenticate).
pub const HANDSHAKE_TIMEOUT_SECS: u64 = 6;
/// Тайм-аут результата диагностической команды.
pub const COMMAND_TIMEOUT_SECS: u64 = 6;

/// Что потенциально умеет устройство. `Unknown` — достоверно не определено,
/// `Detected` — возможность найдена локально. Реализованность удалённого показа
/// этим не утверждается (первый этап его не содержит).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    #[default]
    Unknown,
    Detected,
    Unavailable,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AgentCapabilities {
    /// PowerPoint найден локально (без запуска).
    pub powerpoint: Capability,
    /// Локальный показ PDF/видео/картинок в этой сборке существует.
    pub pdf: bool,
    pub video: bool,
    pub image: bool,
    /// Удалённое управление показом ещё не реализовано — всегда false на этапе 1.
    pub remote_show: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentHello {
    pub agent_id: String,
    pub name: String,
    pub computer: String,
    pub app_version: String,
    pub protocol_version: u32,
    pub arch: String,
    pub os_version: String,
    /// Разрешение основного экрана, если удалось получить.
    pub primary_screen: Option<String>,
    pub capabilities: AgentCapabilities,
}

/// Агент → управляющий сервер.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t")]
pub enum AgentToController {
    Hello(AgentHello),
    Authenticate { agent_id: String, proof: String },
    Heartbeat { agent_id: String },
    CommandResult {
        command_id: u64,
        agent_id: String,
        status: CommandOutcome,
        message: String,
    },
}

/// Управляющий сервер → агент.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t")]
pub enum ControllerToAgent {
    HelloAck { protocol_version: u32, challenge: String },
    AuthResult { ok: bool, reason: String },
    Registered { session_id: u64, heartbeat_secs: u64 },
    HeartbeatAck,
    Command { command_id: u64, command: FleetCommand },
    Error { reason: String },
}

/// Разрешённые диагностические команды первого этапа.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "c")]
pub enum FleetCommand {
    Ping,
    Identify,
    RequestStatus,
}

impl FleetCommand {
    pub fn label(&self) -> &'static str {
        match self {
            FleetCommand::Ping => "Проверить",
            FleetCommand::Identify => "Идентифицировать",
            FleetCommand::RequestStatus => "Запросить состояние",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CommandOutcome {
    Ok,
    Error,
    Rejected,
    Timeout,
    Offline,
}

impl CommandOutcome {
    pub fn label(self) -> &'static str {
        match self {
            CommandOutcome::Ok => "выполнено",
            CommandOutcome::Error => "ошибка",
            CommandOutcome::Rejected => "отклонено",
            CommandOutcome::Timeout => "тайм-аут",
            CommandOutcome::Offline => "офлайн",
        }
    }
}

/// Разбор входящего текстового сообщения с ограничением размера.
pub fn decode_agent<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, String> {
    if text.len() > MAX_MESSAGE_BYTES {
        return Err("сообщение слишком большое".into());
    }
    serde_json::from_str(text).map_err(|_| "некорректное сообщение протокола".into())
}

pub fn decode_controller<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, String> {
    if text.len() > MAX_MESSAGE_BYTES {
        return Err("сообщение слишком большое".into());
    }
    serde_json::from_str(text).map_err(|_| "некорректное сообщение протокола".into())
}

pub fn encode<T: Serialize>(msg: &T) -> Result<String, String> {
    serde_json::to_string(msg).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_agent_messages() {
        let hello = AgentToController::Hello(AgentHello {
            agent_id: "id-1".into(),
            name: "Планшет 01".into(),
            computer: "PC".into(),
            app_version: "3.1.0".into(),
            protocol_version: FLEET_PROTOCOL_VERSION,
            arch: "x86_64".into(),
            os_version: "Windows 10".into(),
            primary_screen: Some("1920x1080".into()),
            capabilities: AgentCapabilities::default(),
        });
        let text = encode(&hello).unwrap();
        let back: AgentToController = decode_agent(&text).unwrap();
        assert_eq!(hello, back);
        let cmd = ControllerToAgent::Command { command_id: 7, command: FleetCommand::Ping };
        let text = encode(&cmd).unwrap();
        let back: ControllerToAgent = decode_controller(&text).unwrap();
        assert_eq!(cmd, back);
    }

    #[test]
    fn malformed_and_oversized_messages_are_rejected() {
        assert!(decode_agent::<AgentToController>("{").is_err());
        assert!(decode_agent::<AgentToController>(&"x".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
        assert!(decode_agent::<AgentToController>(r#"{"t":"NoSuchMessage"}"#).is_err());
    }

    #[test]
    fn unknown_command_type_is_rejected() {
        assert!(decode_controller::<ControllerToAgent>(r#"{"t":"Command","command_id":1,"command":{"c":"RunPowerShell"}}"#).is_err());
    }

    #[test]
    fn command_outcomes_are_stable() {
        assert_eq!(CommandOutcome::Ok.label(), "выполнено");
        assert_eq!(FleetCommand::Identify.label(), "Идентифицировать");
    }
}

use presentator_application::commands::AppCommand;
use presentator_application::vinteo::{VinteoCommand, VinteoPassword};
use serde::Deserialize;

use crate::commands::VinteoPublicSettings;
use crate::identity::RuntimeInstanceId;

pub struct SecretString(String);

impl SecretString {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    fn take(&mut self) -> String {
        std::mem::take(&mut self.0)
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        String::deserialize(deserializer).map(Self)
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretString(<redacted>)")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        // Очищаем собственный buffer до освобождения. VinteoPassword продолжает
        // владеть значением уже по существующему защищённому маршруту Runtime.
        unsafe {
            self.0.as_bytes_mut().fill(0);
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", content = "params", rename_all = "snake_case")]
pub enum SecretUserCommand {
    VinteoConnectWithPassword { password: SecretString },
    VinteoApplySettings {
        settings: VinteoPublicSettings,
        password: Option<SecretString>,
    },
}

impl SecretUserCommand {
    pub(crate) fn fingerprint(&self) -> String {
        match self {
            Self::VinteoConnectWithPassword { .. } => {
                "vinteo_connect_with_password".to_string()
            }
            Self::VinteoApplySettings { settings, .. } => serde_json::json!({
                "type": "vinteo_apply_settings",
                "settings": settings,
            })
            .to_string(),
        }
    }

    pub(crate) fn into_internal(self) -> AppCommand {
        match self {
            Self::VinteoConnectWithPassword { mut password } => AppCommand::Vinteo(
                VinteoCommand::ConnectWithPassword(VinteoPassword::new(password.take())),
            ),
            Self::VinteoApplySettings {
                settings,
                password,
            } => {
                let password = password.map(|mut password| VinteoPassword::new(password.take()));
                AppCommand::Vinteo(VinteoCommand::ApplyConfig(
                    settings.into_internal(password),
                ))
            }
        }
    }
}

impl std::fmt::Debug for SecretUserCommand {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::VinteoConnectWithPassword { .. } => {
                "VinteoConnectWithPassword { password: <redacted> }"
            }
            Self::VinteoApplySettings { .. } => {
                "VinteoApplySettings { settings: <public>, password: <redacted> }"
            }
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecretCommandRequest {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub request_id: String,
    #[serde(default)]
    pub frontend_session_id: Option<String>,
    #[serde(default)]
    pub client_sequence: Option<crate::identity::JsId>,
    pub command: SecretUserCommand,
}

impl std::fmt::Debug for SecretCommandRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SecretCommandRequest")
            .field("api_version", &self.api_version)
            .field("runtime_instance_id", &self.runtime_instance_id)
            .field("request_id", &self.request_id)
            .field("command", &self.command)
            .finish()
    }
}

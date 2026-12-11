use std::fmt;
use std::str::FromStr;

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{ApiError, ApiErrorCode, ApiResult};

/// u64 на frontend boundary. JSON representation — только каноническая
/// десятичная строка; промежуточное f64/JSON number не используется.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JsId(String);

impl JsId {
    pub fn from_u64(value: u64) -> Self {
        Self(value.to_string())
    }

    pub fn parse(value: impl Into<String>) -> ApiResult<Self> {
        let value = value.into();
        if value.is_empty()
            || !value.bytes().all(|byte| byte.is_ascii_digit())
            || (value.len() > 1 && value.starts_with('0'))
        {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "идентификатор должен быть канонической десятичной строкой u64",
            ));
        }
        let parsed = u64::from_str(&value).map_err(|_| {
            ApiError::new(
                ApiErrorCode::InvalidRequest,
                "идентификатор выходит за диапазон u64",
            )
        })?;
        if parsed.to_string() != value {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "идентификатор имеет неканоническое представление",
            ));
        }
        Ok(Self(value))
    }

    pub fn to_u64(&self) -> u64 {
        // JsId создаётся только через checked constructor/deserializer.
        self.0.parse().expect("validated u64 identifier")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for JsId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("JsId").field(&self.0).finish()
    }
}

impl fmt::Display for JsId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<u64> for JsId {
    fn from(value: u64) -> Self {
        Self::from_u64(value)
    }
}

impl TryFrom<String> for JsId {
    type Error = ApiError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}

impl TryFrom<&str> for JsId {
    type Error = ApiError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}

impl Serialize for JsId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for JsId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct JsIdVisitor;

        impl de::Visitor<'_> for JsIdVisitor {
            type Value = JsId;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a canonical decimal u64 string")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                JsId::parse(value).map_err(E::custom)
            }
        }

        deserializer.deserialize_str(JsIdVisitor)
    }
}

pub type RuntimeInstanceId = JsId;
pub type CommandId = JsId;
pub type EventSeq = JsId;
pub type SubscriptionId = JsId;
pub type SnapshotRevision = JsId;
pub type GroupId = JsId;
pub type ShowId = JsId;
pub type MaterialId = JsId;
pub type EngineGeneration = JsId;
pub type AuthorityEpoch = JsId;
pub type SessionId = JsId;
pub type EffectId = JsId;
pub type GenerationId = JsId;
pub type RevisionId = JsId;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationId {
    pub runtime_instance_id: RuntimeInstanceId,
    pub sequence: JsId,
}

impl OperationId {
    pub fn from_internal(value: presentator_application::commands::OperationId) -> Self {
        Self {
            runtime_instance_id: JsId::from_u64(value.instance),
            sequence: JsId::from_u64(value.sequence),
        }
    }

    pub fn to_internal(&self) -> presentator_application::commands::OperationId {
        presentator_application::commands::OperationId {
            instance: self.runtime_instance_id.to_u64(),
            sequence: self.sequence.to_u64(),
        }
    }
}

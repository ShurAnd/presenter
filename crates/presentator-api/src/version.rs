use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiErrorCode, ApiResult};
use crate::identity::RuntimeInstanceId;

/// Версия frontend contract. Не связана с версией приложения и Fleet Protocol 4.
pub const APPLICATION_API_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiVersioned<T> {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub payload: T,
}

impl<T> ApiVersioned<T> {
    pub fn validate(&self, current_instance: u64) -> ApiResult<()> {
        if self.api_version != APPLICATION_API_VERSION {
            return Err(ApiError::new(
                ApiErrorCode::InvalidVersion,
                format!(
                    "Application API {} не поддерживается; поддерживается {}",
                    self.api_version, APPLICATION_API_VERSION
                ),
            ));
        }
        if self.runtime_instance_id.to_u64() != current_instance {
            return Err(ApiError::stale(
                "запрос относится к другому экземпляру Application Runtime",
            ));
        }
        Ok(())
    }
}

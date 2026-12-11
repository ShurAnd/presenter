use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiErrorCode {
    InvalidVersion,
    InvalidRequest,
    Unsupported,
    NotReady,
    Busy,
    StaleIdentity,
    InvalidScope,
    OperationLimit,
    AccessDenied,
    Cancelled,
    Timeout,
    Unconfirmed,
    InternalError,
    RuntimeStopped,
    ResultUnavailable,
    UnknownCommand,
    UnknownSubscription,
    ResourceNotFound,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApiError {
    pub code: ApiErrorCode,
    pub message: String,
    pub retryable: bool,
}

impl ApiError {
    pub fn new(code: ApiErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retryable: false,
        }
    }

    pub fn retryable(mut self, retryable: bool) -> Self {
        self.retryable = retryable;
        self
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::InvalidRequest, message)
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::Unsupported, message)
    }

    pub fn stale(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::StaleIdentity, message)
    }

    pub fn busy(message: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::Busy, message).retryable(true)
    }

    pub fn stopped() -> Self {
        Self::new(ApiErrorCode::RuntimeStopped, "Application Runtime остановлен")
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

pub type ApiResult<T> = Result<T, ApiError>;

pub fn from_internal(error: presentator_application::commands::AppError) -> ApiError {
    let code = match error.code {
        "runtime_busy" => ApiErrorCode::Busy,
        "runtime_stopped" | "runtime_shutting_down" => ApiErrorCode::RuntimeStopped,
        "operation_limit" => ApiErrorCode::OperationLimit,
        "show_rejected" | "playback_rejected" | "material_rejected" | "event_rejected"
        | "sync_rejected" | "vinteo_rejected" | "fleet_attach_rejected" => {
            ApiErrorCode::NotReady
        }
        _ => ApiErrorCode::InternalError,
    };
    ApiError::new(code, error.message).retryable(code == ApiErrorCode::Busy)
}

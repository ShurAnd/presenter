use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, TryLockError};

use presentator_application::runtime::ApplicationHandle;
use serde::{Deserialize, Serialize};

use crate::commands::UserWorkflowAdapter;
use crate::error::{ApiError, ApiResult};
use crate::identity::RuntimeInstanceId;
use crate::snapshots::{RuntimeLifecycleDto, ShutdownDto};
use crate::submission::ApplicationApi;
use crate::version::APPLICATION_API_VERSION;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LifecycleStatusDto {
    pub api_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_instance_id: Option<RuntimeInstanceId>,
    pub lifecycle: RuntimeLifecycleDto,
    pub stop_requested: bool,
    pub confirmed_stopped: bool,
    pub unconfirmed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shutdown: Option<ShutdownDto>,
}

impl ApplicationApi {
    pub fn lifecycle_status(&self) -> LifecycleStatusDto {
        let snapshot = self.snapshot();
        let done = self.handle.done_flag().load(Ordering::SeqCst);
        let stop_requested = self.handle.shutdown_requested();
        let lifecycle = if self.handle.startup_failed().is_some() {
            RuntimeLifecycleDto::StartupFailed
        } else if done {
            RuntimeLifecycleDto::Stopped
        } else if stop_requested || snapshot.lifecycle == RuntimeLifecycleDto::ShuttingDown {
            RuntimeLifecycleDto::ShuttingDown
        } else {
            RuntimeLifecycleDto::Running
        };
        LifecycleStatusDto {
            api_version: APPLICATION_API_VERSION,
            runtime_instance_id: Some(self.runtime_instance_id()),
            lifecycle,
            stop_requested,
            confirmed_stopped: done,
            unconfirmed: stop_requested && !done,
            shutdown: snapshot.shutdown,
        }
    }

    /// Только Stop request. Подтверждение читается отдельным polling; frontend
    /// event loop не блокируется на shutdown_blocking.
    pub fn request_shutdown(&self) -> LifecycleStatusDto {
        self.handle.request_shutdown();
        self.lifecycle_status()
    }
}

#[derive(Default)]
struct RuntimeOwnerState {
    api: Option<Arc<ApplicationApi>>,
    starting: bool,
}

/// Composition owner для повторно открываемых frontend windows. Пока текущий
/// Runtime работает или останавливается, фабрика повторно не вызывается.
pub struct ApplicationRuntimeOwner {
    state: Mutex<RuntimeOwnerState>,
}

impl ApplicationRuntimeOwner {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(RuntimeOwnerState::default()),
        }
    }

    pub fn api(&self) -> Option<Arc<ApplicationApi>> {
        match self.state.lock() {
            Ok(state) => state.api.clone(),
            Err(error) => error.into_inner().api.clone(),
        }
    }

    pub fn start_with(
        &self,
        adapter: Arc<dyn UserWorkflowAdapter>,
        start: impl FnOnce() -> ApplicationHandle,
    ) -> ApiResult<Arc<ApplicationApi>> {
        let mut state = match self.state.try_lock() {
            Ok(state) => state,
            Err(TryLockError::WouldBlock) => {
                return Err(ApiError::busy("Application Runtime уже запускается"))
            }
            Err(TryLockError::Poisoned(error)) => error.into_inner(),
        };
        if state.starting {
            return Err(ApiError::busy("Application Runtime уже запускается"));
        }
        if let Some(existing) = &state.api {
            let status = existing.lifecycle_status();
            match status.lifecycle {
                RuntimeLifecycleDto::Running => return Ok(existing.clone()),
                RuntimeLifecycleDto::Starting | RuntimeLifecycleDto::ShuttingDown => {
                    return Err(ApiError::new(
                        crate::ApiErrorCode::Unconfirmed,
                        "прежний Application Runtime ещё не подтвердил остановку",
                    )
                    .retryable(true))
                }
                RuntimeLifecycleDto::Unconfirmed => {
                    return Err(ApiError::new(
                        crate::ApiErrorCode::Unconfirmed,
                        "состояние прежнего Application Runtime не подтверждено",
                    ))
                }
                RuntimeLifecycleDto::Stopped | RuntimeLifecycleDto::StartupFailed => {}
            }
        }
        state.starting = true;
        let handle = start();
        let api = Arc::new(ApplicationApi::new(Arc::new(handle), adapter));
        state.api = Some(api.clone());
        state.starting = false;
        Ok(api)
    }

    pub fn lifecycle_status(&self) -> LifecycleStatusDto {
        let state = match self.state.lock() {
            Ok(state) => state,
            Err(error) => error.into_inner(),
        };
        if state.starting {
            return LifecycleStatusDto {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: None,
                lifecycle: RuntimeLifecycleDto::Starting,
                stop_requested: false,
                confirmed_stopped: false,
                unconfirmed: false,
                shutdown: None,
            };
        }
        state.api.as_ref().map_or_else(
            || LifecycleStatusDto {
                api_version: APPLICATION_API_VERSION,
                runtime_instance_id: None,
                lifecycle: RuntimeLifecycleDto::Stopped,
                stop_requested: false,
                confirmed_stopped: false,
                unconfirmed: false,
                shutdown: None,
            },
            |api| api.lifecycle_status(),
        )
    }
}

impl Default for ApplicationRuntimeOwner {
    fn default() -> Self {
        Self::new()
    }
}

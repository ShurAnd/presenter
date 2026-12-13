use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::Manager;

use super::agent::AgentState;
use super::composition::{ControllerState, FrontendReadyReport};
use super::role_switch::{RoleSwitchRequest, RoleSwitchStatusDto, ROLE_SWITCH_API_VERSION};

enum RunningRole {
    Controller(Arc<ControllerState>),
    Agent(Arc<AgentState>),
}

enum RoleOwner {
    ControllerRunning(Arc<ControllerState>),
    AgentRunning(Arc<AgentState>),
    ControllerStarting(Arc<ControllerState>),
    AgentStarting(Arc<AgentState>),
    Switching,
    Stopping,
    Starting,
    Failed,
    Unconfirmed,
    Stopped,
}

struct ShellData {
    owner: RoleOwner,
    current_role: presentator_core::AppMode,
    target_role: Option<presentator_core::AppMode>,
    operation_id: u64,
    previous_runtime_instance_id: Option<String>,
    error: Option<String>,
    unconfirmed: Vec<String>,
}

pub struct ShellState {
    data: Mutex<ShellData>,
    transition: Mutex<()>,
    frontend_session: AtomicU64,
    next_operation: AtomicU64,
    exit_started: AtomicBool,
    exit_code: AtomicI32,
}

impl ShellState {
    pub fn start(mode: presentator_core::AppMode, app: tauri::AppHandle) -> Result<Arc<Self>, String> {
        let owner = match start_role(mode, app)? {
            RunningRole::Controller(state) => RoleOwner::ControllerStarting(state),
            RunningRole::Agent(state) => RoleOwner::AgentStarting(state),
        };
        Ok(Arc::new(Self {
            data: Mutex::new(ShellData {
                owner,
                current_role: mode,
                target_role: None,
                operation_id: 0,
                previous_runtime_instance_id: None,
                error: None,
                unconfirmed: Vec::new(),
            }),
            transition: Mutex::new(()),
            frontend_session: AtomicU64::new(1),
            next_operation: AtomicU64::new(1),
            exit_started: AtomicBool::new(false),
            exit_code: AtomicI32::new(0),
        }))
    }

    fn lock_data(&self) -> MutexGuard<'_, ShellData> {
        self.data.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn role(&self) -> &'static str {
        self.lock_data().current_role.as_str()
    }

    pub fn lifecycle(&self) -> &'static str {
        phase_name(&self.lock_data().owner)
    }

    pub fn runtime_instance_id(&self) -> Option<String> {
        runtime_id(&self.lock_data().owner)
    }

    pub fn frontend_session_id(&self) -> String {
        format!("tauri-{}", self.frontend_session.load(Ordering::SeqCst))
    }

    pub fn rotate_frontend_session(&self) {
        self.frontend_session.fetch_add(1, Ordering::SeqCst);
        self.clear_events();
    }

    pub fn controller(&self) -> presentator_api::ApiResult<Arc<ControllerState>> {
        let data = self.lock_data();
        match &data.owner {
            RoleOwner::ControllerRunning(state) | RoleOwner::ControllerStarting(state) => Ok(state.clone()),
            _ => Err(role_inactive("controller", phase_name(&data.owner))),
        }
    }

    pub fn agent(&self) -> presentator_api::ApiResult<Arc<AgentState>> {
        let data = self.lock_data();
        match &data.owner {
            RoleOwner::AgentRunning(state) | RoleOwner::AgentStarting(state) => Ok(state.clone()),
            _ => Err(role_inactive("agent", phase_name(&data.owner))),
        }
    }

    pub fn mark_controller_ready(&self, report: FrontendReadyReport) -> presentator_api::ApiResult<()> {
        let state = self.controller()?;
        let runtime = report.runtime_instance_id.clone();
        state.mark_frontend_ready(report)?;
        let mut data = self.lock_data();
        if matches!(&data.owner, RoleOwner::ControllerStarting(current) if current.api.runtime_instance_id().to_string() == runtime) {
            let RoleOwner::ControllerStarting(current) = std::mem::replace(&mut data.owner, RoleOwner::Stopped) else { unreachable!() };
            data.owner = RoleOwner::ControllerRunning(current);
            data.target_role = None;
            data.error = None;
        }
        Ok(())
    }

    pub fn mark_agent_ready(&self, report: FrontendReadyReport) -> presentator_api::ApiResult<()> {
        let state = self.agent()?;
        let runtime = report.runtime_instance_id.clone();
        state.mark_frontend_ready(report)?;
        let mut data = self.lock_data();
        if matches!(&data.owner, RoleOwner::AgentStarting(current) if current.runtime.runtime_instance_id() == runtime) {
            let RoleOwner::AgentStarting(current) = std::mem::replace(&mut data.owner, RoleOwner::Stopped) else { unreachable!() };
            data.owner = RoleOwner::AgentRunning(current);
            data.target_role = None;
            data.error = None;
        }
        Ok(())
    }

    pub fn frontend_ready(&self) -> bool {
        match &self.lock_data().owner {
            RoleOwner::ControllerRunning(state) | RoleOwner::ControllerStarting(state) => state.frontend_ready(),
            RoleOwner::AgentRunning(state) | RoleOwner::AgentStarting(state) => state.frontend_ready(),
            _ => false,
        }
    }

    pub fn frontend_report(&self) -> Option<FrontendReadyReport> {
        match &self.lock_data().owner {
            RoleOwner::ControllerRunning(state) | RoleOwner::ControllerStarting(state) => state.frontend_report(),
            RoleOwner::AgentRunning(state) | RoleOwner::AgentStarting(state) => state.frontend_report(),
            _ => None,
        }
    }

    pub fn clear_events(&self) {
        match &self.lock_data().owner {
            RoleOwner::ControllerRunning(state) | RoleOwner::ControllerStarting(state) => {
                state.events.clear();
            }
            RoleOwner::AgentRunning(state) | RoleOwner::AgentStarting(state) => state.events.clear(),
            _ => {}
        }
    }

    pub fn shutdown_started(&self) -> bool {
        self.exit_started.load(Ordering::SeqCst)
            || matches!(&self.lock_data().owner, RoleOwner::Switching | RoleOwner::Stopping | RoleOwner::Unconfirmed)
    }

    pub fn begin_exit(&self, app: tauri::AppHandle) {
        self.begin_exit_with_code(app, 0);
    }

    pub fn begin_exit_with_code(&self, app: tauri::AppHandle, code: i32) {
        self.exit_code.store(code, Ordering::SeqCst);
        if self.exit_started.swap(true, Ordering::SeqCst) {
            return;
        }
        self.rotate_frontend_session();
        let role = {
            let mut data = self.lock_data();
            let owner = std::mem::replace(&mut data.owner, RoleOwner::Stopping);
            match owner {
                RoleOwner::ControllerRunning(state) | RoleOwner::ControllerStarting(state) => Some(RunningRole::Controller(state)),
                RoleOwner::AgentRunning(state) | RoleOwner::AgentStarting(state) => Some(RunningRole::Agent(state)),
                RoleOwner::Switching | RoleOwner::Stopping | RoleOwner::Starting => {
                    data.owner = owner;
                    None
                }
                _ => None,
            }
        };
        match role {
            Some(RunningRole::Controller(state)) => state.begin_exit_with_code(app, code),
            Some(RunningRole::Agent(state)) => state.begin_exit_with_code(app, code),
            None if !matches!(&self.lock_data().owner, RoleOwner::Switching | RoleOwner::Stopping | RoleOwner::Starting) => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.destroy();
                }
                app.exit(code);
            }
            None => {}
        }
    }

    pub fn role_switch_status(&self) -> RoleSwitchStatusDto {
        let data = self.lock_data();
        RoleSwitchStatusDto {
            api_version: ROLE_SWITCH_API_VERSION,
            operation_id: data.operation_id.to_string(),
            phase: phase_name(&data.owner).into(),
            current_role: data.current_role.as_str().into(),
            target_role: data.target_role.map(|role| role.as_str().into()),
            runtime_instance_id: runtime_id(&data.owner),
            previous_runtime_instance_id: data.previous_runtime_instance_id.clone(),
            frontend_session_id: self.frontend_session_id(),
            error: data.error.clone(),
            unconfirmed: data.unconfirmed.clone(),
            cancellable: false,
        }
    }

    pub fn cancel_role_switch(&self, frontend_session_id: &str) -> presentator_api::ApiResult<bool> {
        if frontend_session_id != self.frontend_session_id() {
            return Err(presentator_api::ApiError::stale("Role Switch запрос относится к старой frontend session"));
        }
        Ok(false)
    }

    pub fn switch_role(
        self: &Arc<Self>,
        app: tauri::AppHandle,
        request: RoleSwitchRequest,
    ) -> presentator_api::ApiResult<RoleSwitchStatusDto> {
        if request.api_version != ROLE_SWITCH_API_VERSION {
            return Err(presentator_api::ApiError::new(presentator_api::ApiErrorCode::InvalidVersion, "Role Switch API version не совпадает"));
        }
        if request.frontend_session_id != self.frontend_session_id() {
            return Err(presentator_api::ApiError::stale("Role Switch запрос относится к старой frontend session"));
        }
        let _transition = self.transition.try_lock().map_err(|_| presentator_api::ApiError::busy("смена роли уже выполняется"))?;
        let target = request.target_role.mode();
        let controller = {
            let data = self.lock_data();
            match &data.owner {
                RoleOwner::ControllerRunning(state) => Some(state.clone()),
                _ => None,
            }
        };
        if let Some(controller) = controller {
            if let Some(window) = app.get_webview_window("main") {
                super::geometry::save_controller_window(&window);
            }
            controller.prepare_role_switch().map_err(|unconfirmed| {
                presentator_api::ApiError::new(
                    presentator_api::ApiErrorCode::Unconfirmed,
                    unconfirmed.join("; "),
                )
            })?;
        }
        let old_role = {
            let mut data = self.lock_data();
            if data.current_role == target {
                return Err(presentator_api::ApiError::invalid("новая роль совпадает с текущей"));
            }
            let actual_runtime = runtime_id(&data.owner).ok_or_else(|| role_inactive("current", "transition"))?;
            if actual_runtime != request.runtime_instance_id {
                return Err(presentator_api::ApiError::stale("Role Switch запрос относится к другому RuntimeInstanceId"));
            }
            let owner = std::mem::replace(&mut data.owner, RoleOwner::Switching);
            let role = match owner {
                RoleOwner::ControllerRunning(state) => RunningRole::Controller(state),
                RoleOwner::AgentRunning(state) => RunningRole::Agent(state),
                other => {
                    data.owner = other;
                    return Err(presentator_api::ApiError::new(presentator_api::ApiErrorCode::NotReady, "текущая роль ещё не готова к переключению"));
                }
            };
            data.operation_id = self.next_operation.fetch_add(1, Ordering::SeqCst);
            data.target_role = Some(target);
            data.previous_runtime_instance_id = Some(request.runtime_instance_id.clone());
            data.error = None;
            data.unconfirmed.clear();
            role
        };
        match &old_role {
            RunningRole::Controller(state) => {
                state.events.clear();
            }
            RunningRole::Agent(state) => state.events.clear(),
        }
        self.rotate_frontend_session();
        let transition_status = self.role_switch_status();
        presentator_diagnostics::jlog!(
            "[RoleSwitch] op={} from={} target={:?} phase=stopping runtime={}",
            transition_status.operation_id,
            transition_status.current_role,
            transition_status.target_role,
            transition_status.previous_runtime_instance_id.unwrap_or_default()
        );
        let stop_result = match &old_role {
            RunningRole::Controller(state) => state.stop_for_role_switch(),
            RunningRole::Agent(state) => state.stop_for_role_switch(),
        };
        if let Err(unconfirmed) = stop_result {
            let message = format!("Прежняя роль не подтвердила освобождение ресурсов: {}", unconfirmed.join("; "));
            let mut data = self.lock_data();
            data.owner = RoleOwner::Unconfirmed;
            data.unconfirmed = unconfirmed;
            data.error = Some(message.clone());
            drop(data);
            return Err(presentator_api::ApiError::new(presentator_api::ApiErrorCode::Unconfirmed, message));
        }
        let previous_mode = old_role.mode();
        drop(old_role);
        presentator_diagnostics::jlog!("[RoleSwitch] phase=resources_confirmed");
        if self.exit_started.load(Ordering::SeqCst) {
            self.lock_data().owner = RoleOwner::Stopped;
            app.exit(self.exit_code.load(Ordering::SeqCst));
            return Ok(self.role_switch_status());
        }
        if let Err(error) = crate::persist_app_mode(target) {
            let message = format!("Не удалось сохранить режим в активном профиле: {error}");
            let mut data = self.lock_data();
            data.owner = RoleOwner::Failed;
            data.error = Some(message.clone());
            drop(data);
            return Err(presentator_api::ApiError::new(presentator_api::ApiErrorCode::InternalError, message));
        }
        self.lock_data().owner = RoleOwner::Starting;
        let new_role = match start_role(target, app.clone()) {
            Ok(role) => role,
            Err(error) => {
                let rollback = crate::persist_app_mode(previous_mode).err();
                let mut data = self.lock_data();
                data.owner = RoleOwner::Failed;
                data.error = Some(format!("Не удалось запустить новую роль: {error}{}", rollback.map(|error| format!("; режим также не удалось восстановить: {error}")).unwrap_or_default()));
                return Err(presentator_api::ApiError::new(presentator_api::ApiErrorCode::NotReady, data.error.clone().unwrap_or_default()));
            }
        };
        let new_runtime = match &new_role {
            RunningRole::Controller(state) => state.api.runtime_instance_id().to_string(),
            RunningRole::Agent(state) => state.runtime.runtime_instance_id().to_string(),
        };
        {
            let mut data = self.lock_data();
            data.current_role = target;
            data.owner = match new_role {
                RunningRole::Controller(state) => RoleOwner::ControllerStarting(state),
                RunningRole::Agent(state) => RoleOwner::AgentStarting(state),
            };
        }
        presentator_diagnostics::jlog!(
            "[RoleSwitch] phase=starting target={} runtime={new_runtime}",
            target.as_str()
        );
        if self.exit_started.load(Ordering::SeqCst) {
            self.stop_started_role_and_exit(&app, &new_runtime);
            return Ok(self.role_switch_status());
        }
        let reload_result = app.get_webview_window("main")
            .ok_or_else(|| "главное WebView отсутствует".to_string())
            .and_then(|window| window.eval("window.location.reload()").map_err(|error| error.to_string()));
        if let Err(error) = reload_result {
            let unconfirmed = self.stop_starting_role();
            let rollback = crate::persist_app_mode(previous_mode).err();
            let mut data = self.lock_data();
            data.owner = if unconfirmed.is_empty() { RoleOwner::Failed } else { RoleOwner::Unconfirmed };
            data.unconfirmed = unconfirmed;
            data.error = Some(format!("Не удалось открыть frontend новой роли: {error}{}", rollback.map(|error| format!("; режим также не удалось восстановить: {error}")).unwrap_or_default()));
            return Err(presentator_api::ApiError::new(presentator_api::ApiErrorCode::InternalError, data.error.clone().unwrap_or_default()));
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        loop {
            if self.exit_started.load(Ordering::SeqCst) {
                self.stop_started_role_and_exit(&app, &new_runtime);
                return Ok(self.role_switch_status());
            }
            let ready = {
                let data = self.lock_data();
                matches!(&data.owner, RoleOwner::ControllerRunning(state) if state.api.runtime_instance_id().to_string() == new_runtime)
                    || matches!(&data.owner, RoleOwner::AgentRunning(state) if state.runtime.runtime_instance_id() == new_runtime)
            };
            if ready {
                presentator_diagnostics::jlog!(
                    "[RoleSwitch] phase=running target={} runtime={new_runtime}",
                    target.as_str()
                );
                return Ok(self.role_switch_status());
            }
            if std::time::Instant::now() >= deadline {
                let unconfirmed = self.stop_starting_role();
                let rollback = crate::persist_app_mode(previous_mode).err();
                let mut data = self.lock_data();
                data.owner = if unconfirmed.is_empty() { RoleOwner::Failed } else { RoleOwner::Unconfirmed };
                data.unconfirmed = unconfirmed;
                data.error = Some(format!("Frontend новой роли не подтвердил готовность{}", rollback.map(|error| format!("; режим также не удалось восстановить: {error}")).unwrap_or_default()));
                return Err(presentator_api::ApiError::new(presentator_api::ApiErrorCode::Timeout, data.error.clone().unwrap_or_default()));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    fn stop_starting_role(&self) -> Vec<String> {
        let controller = {
            let data = self.lock_data();
            match &data.owner {
                RoleOwner::ControllerStarting(state) | RoleOwner::ControllerRunning(state) => {
                    Some(state.clone())
                }
                _ => None,
            }
        };
        if let Some(controller) = controller {
            if let Err(unconfirmed) = controller.prepare_role_switch() {
                return unconfirmed;
            }
        }
        let role = {
            let mut data = self.lock_data();
            // frontend_ready может перевести Starting в Running до этого
            // вызова. Извлечение и замена выполняются под одной блокировкой;
            // любой неожиданный owner возвращается без потери.
            let owner = std::mem::replace(&mut data.owner, RoleOwner::Stopping);
            match owner {
                RoleOwner::ControllerStarting(state) | RoleOwner::ControllerRunning(state) => {
                    Some(RunningRole::Controller(state))
                }
                RoleOwner::AgentStarting(state) | RoleOwner::AgentRunning(state) => {
                    Some(RunningRole::Agent(state))
                }
                other => {
                    data.owner = other;
                    None
                }
            }
        };
        match role {
            Some(RunningRole::Controller(state)) => state.stop_for_role_switch().err().unwrap_or_default(),
            Some(RunningRole::Agent(state)) => state.stop_for_role_switch().err().unwrap_or_default(),
            None => Vec::new(),
        }
    }

    fn stop_started_role_and_exit(&self, app: &tauri::AppHandle, expected_runtime: &str) {
        let stopped = if runtime_id(&self.lock_data().owner).as_deref() == Some(expected_runtime) {
            let unconfirmed = self.stop_starting_role();
            self.lock_data().owner = if unconfirmed.is_empty() { RoleOwner::Stopped } else { RoleOwner::Unconfirmed };
            true
        } else {
            false
        };
        if stopped {
            app.exit(self.exit_code.load(Ordering::SeqCst));
        }
    }
}

impl RunningRole {
    fn mode(&self) -> presentator_core::AppMode {
        match self {
            Self::Controller(_) => presentator_core::AppMode::Controller,
            Self::Agent(_) => presentator_core::AppMode::Agent,
        }
    }
}

fn phase_name(owner: &RoleOwner) -> &'static str {
    match owner {
        RoleOwner::ControllerRunning(_) | RoleOwner::AgentRunning(_) => "running",
        RoleOwner::ControllerStarting(_) | RoleOwner::AgentStarting(_) | RoleOwner::Starting => "starting",
        RoleOwner::Switching | RoleOwner::Stopping => "stopping",
        RoleOwner::Failed => "failed",
        RoleOwner::Unconfirmed => "unconfirmed",
        RoleOwner::Stopped => "stopped",
    }
}

fn runtime_id(owner: &RoleOwner) -> Option<String> {
    match owner {
        RoleOwner::ControllerRunning(state) | RoleOwner::ControllerStarting(state) => Some(state.api.runtime_instance_id().to_string()),
        RoleOwner::AgentRunning(state) | RoleOwner::AgentStarting(state) => Some(state.runtime.runtime_instance_id().to_string()),
        _ => None,
    }
}

fn role_inactive(role: &str, lifecycle: &str) -> presentator_api::ApiError {
    presentator_api::ApiError::new(
        presentator_api::ApiErrorCode::NotReady,
        format!("{role} API неактивен: lifecycle={lifecycle}"),
    )
}

fn start_role(mode: presentator_core::AppMode, app: tauri::AppHandle) -> Result<RunningRole, String> {
    match mode {
        presentator_core::AppMode::Controller => ControllerState::start(app).map(RunningRole::Controller),
        presentator_core::AppMode::Agent => AgentState::start(app).map(RunningRole::Agent),
    }
}

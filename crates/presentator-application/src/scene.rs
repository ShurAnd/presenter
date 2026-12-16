//! Прикладной владелец сцен показа Controller.
//!
//! Здесь живут desired/confirmed состояние сцены, зафиксированная область
//! Agent, подтверждения, reconnect-reconciliation и локальный таймер. GUI
//! получает read-only `SceneSnapshot` и отправляет `SceneCommand`; платформенные
//! окна, текстуры и Win32 остаются в существующих adapter'ах.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::show::ShowSnapshot;
use presentator_fleet::protocol::{SceneKind, SceneState, SceneTimer};
use presentator_fleet::registry::{AgentConnectionState, AgentRegistry};
use presentator_fleet::{ControllerHandle, FleetEvent};
use presentator_core::{Screen, Timer, TimerInfo};

/// Допустимое расхождение накопленного времени при сверке таймера после
/// reconnect. Секундная рассылка ради отрисовки не нужна.
pub const SCENE_TIMER_TOLERANCE_MS: u64 = 1_500;
const RECONNECT_DELAY: Duration = Duration::from_millis(300);
/// Верхняя граница ожидания Applied. По истечении намерение становится
/// Unconfirmed и больше не повторяется автоматически.
const APPLIED_DEADLINE: Duration = Duration::from_secs(5);

/// Транспорт сцены. Production-реализация использует существующий
/// `ControllerHandle`; probe/test подставляют recording adapter.
pub trait SceneTransport: Send + Sync {
    fn send_scene(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        scene: SceneState,
    ) -> Result<(), String>;

    fn actual_scene(&self, agent_id: &str) -> Option<(u64, SceneState)>;
}

pub struct ControllerSceneTransport {
    handle: Arc<ControllerHandle>,
}

impl ControllerSceneTransport {
    pub fn new(handle: Arc<ControllerHandle>) -> Self {
        Self { handle }
    }
}

impl SceneTransport for ControllerSceneTransport {
    fn send_scene(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        scene: SceneState,
    ) -> Result<(), String> {
        self.handle.send_scene(targets, operation_id, scene)
    }

    fn actual_scene(&self, agent_id: &str) -> Option<(u64, SceneState)> {
        self.handle
            .snapshot()
            .scenes
            .get(agent_id)
            .cloned()
    }
}

/// Diagnostics/test transport: записывает отправленные сцены и позволяет
/// задать фактическое состояние Agent. Не участвует в production attach.
#[cfg(debug_assertions)]
#[derive(Clone, Debug, Default)]
pub struct RecordingSceneState {
    pub sent: Vec<(Vec<(String, u64)>, u64, SceneState)>,
    pub actual: BTreeMap<String, (u64, SceneState)>,
}

#[cfg(debug_assertions)]
#[derive(Clone)]
pub struct RecordingSceneTransport {
    state: Arc<std::sync::Mutex<RecordingSceneState>>,
}

#[cfg(debug_assertions)]
impl RecordingSceneTransport {
    pub fn new() -> (Self, Arc<std::sync::Mutex<RecordingSceneState>>) {
        let state = Arc::new(std::sync::Mutex::new(RecordingSceneState::default()));
        (
            Self {
                state: state.clone(),
            },
            state,
        )
    }

}

#[cfg(debug_assertions)]
impl SceneTransport for RecordingSceneTransport {
    fn send_scene(
        &self,
        targets: Vec<(String, u64)>,
        operation_id: u64,
        scene: SceneState,
    ) -> Result<(), String> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .sent
            .push((targets, operation_id, scene));
        Ok(())
    }

    fn actual_scene(&self, agent_id: &str) -> Option<(u64, SceneState)> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .actual
            .get(agent_id)
            .cloned()
    }
}

pub enum SceneCommand {
    /// Показать удалённую/локальную сцену. При активном показе Runtime сам
    /// фиксирует scope и выполняет Close -> Scene.
    Show { kind: SceneKind },
    /// Закрыть материал с возвратом к фону либо вернуть фон без показа.
    Close,
    /// Только локальный экран Classic/Agent; удалённая сцена не меняется.
    SetLocal { screen: Screen },
    SetTimer { countdown: bool, secs: u32 },
    RunTimer { run: bool },
    ResetTimer,
    /// Diagnostics: подменить сетевой транспорт recording adapter'ом.
    #[cfg(debug_assertions)]
    TestTransport(Arc<dyn SceneTransport>),
    /// Diagnostics/probe: выполнить подготовку/проверку в runtime-потоке.
    #[cfg(debug_assertions)]
    Test(Box<dyn FnOnce(&mut SceneService) + Send>),
}

impl std::fmt::Debug for SceneCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Show { .. } => "Show",
            Self::Close => "Close",
            Self::SetLocal { .. } => "SetLocal",
            Self::SetTimer { .. } => "SetTimer",
            Self::RunTimer { .. } => "RunTimer",
            Self::ResetTimer => "ResetTimer",
            #[cfg(debug_assertions)]
            Self::TestTransport(_) => "TestTransport",
            #[cfg(debug_assertions)]
            Self::Test(_) => "Test",
        })
    }
}

#[derive(Clone, Debug)]
pub struct SceneTarget {
    pub session_id: u64,
    pub desired: SceneState,
    pub desired_at: Instant,
    pub operation_id: u64,
    pub confirmed: Option<SceneState>,
    pub pending: bool,
    pub locally_closed: bool,
    pub error: Option<String>,
    pub reconnect_at: Option<Instant>,
    pub online: bool,
    pub pending_deadline: Option<Instant>,
    pub unconfirmed: bool,
}

#[derive(Clone, Debug)]
pub struct RemoteScene {
    pub scene: SceneState,
    pub targets: BTreeMap<String, SceneTarget>,
}

impl RemoteScene {
    pub fn kind(&self) -> SceneKind {
        self.scene.kind
    }

    fn label(&self) -> &'static str {
        match self.scene.kind {
            SceneKind::Background => "Фон",
            SceneKind::Timer => "Таймер",
            SceneKind::Clock => "Часы",
        }
    }

    fn summary(&self) -> String {
        let confirmed = self
            .targets
            .values()
            .filter(|target| target.confirmed.is_some() && target.error.is_none())
            .count();
        let pending = self.targets.values().filter(|target| target.pending).count();
        let errors = self
            .targets
            .values()
            .filter(|target| target.error.is_some())
            .count();
        let mut text = format!("{}: {confirmed}/{}", self.label(), self.targets.len());
        if pending > 0 {
            text.push_str(&format!("; выполняется {pending}"));
        }
        if errors > 0 {
            text.push_str(&format!("; ошибок {errors}"));
        }
        text
    }
}

#[derive(Clone, Debug)]
pub struct SceneTargetView {
    pub confirmed: Option<SceneState>,
    pub pending: bool,
    pub locally_closed: bool,
    pub unconfirmed: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SceneSnapshot {
    pub revision: u64,
    pub kind: Option<SceneKind>,
    pub targets: BTreeMap<String, SceneTargetView>,
    pub summary: String,
    pub message: String,
    pub local_screen: Screen,
    pub local_timer: TimerInfo,
    pub pending: usize,
    pub unconfirmed: usize,
    pub errors: usize,
}

impl Default for SceneSnapshot {
    fn default() -> Self {
        Self {
            revision: 0,
            kind: None,
            targets: BTreeMap::new(),
            summary: String::new(),
            message: String::new(),
            local_screen: Screen::Background,
            local_timer: Timer::default().info(),
            pending: 0,
            unconfirmed: 0,
            errors: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SceneShutdownReport {
    pub had_remote_scene: bool,
    pub targets: usize,
    pub pending_targets: usize,
    pub unconfirmed_targets: usize,
    pub locally_closed: usize,
    pub message: String,
}

impl Default for SceneShutdownReport {
    fn default() -> Self {
        Self {
            had_remote_scene: false,
            targets: 0,
            pending_targets: 0,
            unconfirmed_targets: 0,
            locally_closed: 0,
            message: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
struct ObservedShow {
    group_id: u64,
    material_sha256: String,
    scope: Vec<(String, u64)>,
}

pub struct SceneService {
    local_screen: Screen,
    local_timer: Timer,
    remote: Option<RemoteScene>,
    observed: Option<ObservedShow>,
    transport: Option<Arc<dyn SceneTransport>>,
    revision: u64,
    dirty: bool,
    message: String,
    shutting_down: bool,
}

impl Default for SceneService {
    fn default() -> Self {
        Self {
            local_screen: Screen::Background,
            local_timer: Timer::default(),
            remote: None,
            observed: None,
            transport: None,
            revision: 0,
            dirty: true,
            message: String::new(),
            shutting_down: false,
        }
    }
}

impl SceneService {
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn set_transport(&mut self, transport: Option<Arc<dyn SceneTransport>>) {
        self.transport = transport;
        self.dirty = true;
    }

    fn touch(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.dirty = true;
    }

    fn set_message(&mut self, message: String) {
        if self.message != message {
            self.message = message;
            self.dirty = true;
        }
    }

    pub fn set_local(&mut self, screen: Screen) {
        if self.local_screen != screen {
            self.local_screen = screen;
            self.touch();
        }
    }

    pub fn set_timer(&mut self, countdown: bool, secs: u32) {
        self.local_timer.set(countdown, secs);
        self.touch();
    }

    pub fn run_timer(&mut self, run: bool) {
        self.local_timer.run(run);
        self.touch();
    }

    pub fn reset_timer(&mut self) {
        self.local_timer.reset();
        self.touch();
    }

    fn timer_info(&self) -> TimerInfo {
        self.local_timer.info()
    }

    /// Область действия фиксируется по участникам активного показа. Без показа
    /// используется текущий selected set ShowCoordinator.
    pub fn scope(
        &self,
        show: &ShowSnapshot,
        registry: &AgentRegistry,
    ) -> Vec<(String, u64)> {
        if let Some(active) = show.active() {
            return active
                .participants
                .values()
                .filter(|participant| {
                    participant.agent_id != crate::show_coordinator::LOCAL_TARGET
                })
                .map(|participant| {
                    let session = registry
                        .get(&participant.agent_id)
                        .map_or(participant.session_id, |record| record.session_id);
                    (participant.agent_id.clone(), session)
                })
                .collect();
        }
        show.selected_targets()
            .iter()
            .map(|agent_id| {
                let session = registry.get(agent_id).map_or(0, |record| record.session_id);
                (agent_id.clone(), session)
            })
            .collect()
    }

    pub fn scope_with_enabled(
        &self,
        show: &ShowSnapshot,
        registry: &AgentRegistry,
        enabled: impl Fn(&str) -> bool,
    ) -> Vec<(String, u64)> {
        let mut scope = self.scope(show, registry);
        if show.active().is_none() && show.selected_targets.is_empty() {
            scope = registry
                .agents()
                .iter()
                .map(|record| (record.agent_id.clone(), record.session_id))
                .collect();
        }
        scope.retain(|(agent_id, _)| enabled(agent_id));
        scope
    }

    fn scene_state(&self, kind: SceneKind) -> SceneState {
        let revision = crate::show::next_presentation_id();
        SceneState {
            kind,
            timer: (kind == SceneKind::Timer).then(|| SceneTimer {
                countdown: self.local_timer.info().countdown,
                total: self.local_timer.info().total,
                elapsed_ms: self.local_timer.info().elapsed,
                running: self.local_timer.info().running,
                revision,
            }),
            revision,
        }
    }

    fn target_state(
        &self,
        agent_id: &str,
        requested_session: u64,
        scene: &SceneState,
        registry: &AgentRegistry,
        now: Instant,
    ) -> (SceneTarget, bool) {
        let record = registry.get(agent_id);
        let session_id = record
            .map(|record| record.session_id)
            .filter(|session| *session > 0)
            .unwrap_or(requested_session);
        let online = record.is_some_and(|record| {
            record.state == AgentConnectionState::Online && record.session_id == session_id
        });
        let capable = online
            && record.is_some_and(|record| record.capabilities.supports_scene_control());
        let error = if capable {
            None
        } else if !online {
            Some("устройство офлайн; сцена будет восстановлена после подключения".to_string())
        } else {
            Some("эта сборка Agent не поддерживает удалённое управление сценой".to_string())
        };
        (
            SceneTarget {
                session_id,
                desired: scene.clone(),
                desired_at: now,
                operation_id: scene.revision,
                confirmed: None,
                pending: capable,
                locally_closed: false,
                error,
                reconnect_at: None,
                online,
                pending_deadline: capable.then(|| now + APPLIED_DEADLINE),
                unconfirmed: false,
            },
            capable,
        )
    }

    /// Обновить только адресный набор, сохраняя per-target намерения других
    /// Agent. `send=false` используется для намерения фона после Close.
    fn update_targets(
        &mut self,
        scene: SceneState,
        scope: Vec<(String, u64)>,
        registry: &AgentRegistry,
        now: Instant,
        send: bool,
    ) -> usize {
        if scope.is_empty() {
            if self.remote.is_none() {
                self.set_message(String::new());
            }
            return 0;
        }
        let mut remote = self.remote.take().unwrap_or_else(|| RemoteScene {
            scene: scene.clone(),
            targets: BTreeMap::new(),
        });
        let mut supported = Vec::new();
        for (agent_id, session_id) in scope {
            let (mut target, capable) =
                self.target_state(&agent_id, session_id, &scene, registry, now);
            target.pending = send && capable;
            target.pending_deadline = target.pending.then(|| now + APPLIED_DEADLINE);
            if send && capable {
                supported.push((agent_id.clone(), target.session_id));
            }
            remote.targets.insert(agent_id, target);
        }
        remote.scene = scene.clone();
        let mut send_error = None;
        let sent = if !send || supported.is_empty() {
            0
        } else {
            let result = self.transport.as_ref().map_or_else(
                || Err("Fleet-сервер не запущен".to_string()),
                |transport| transport.send_scene(supported.clone(), scene.revision, scene.clone()),
            );
            match result {
                Ok(()) => supported.len(),
                Err(error) => {
                    send_error = Some(error.clone());
                    for (agent_id, _) in &supported {
                        if let Some(target) = remote.targets.get_mut(agent_id) {
                            target.pending = false;
                            target.pending_deadline = None;
                            target.error = Some(error.clone());
                        }
                    }
                    0
                }
            }
        };
        let summary = remote.summary();
        self.message = if let Some(error) = send_error {
            format!("{summary}: {error}")
        } else if sent > 0 {
            format!("{summary}; команда отправлена")
        } else {
            summary
        };
        self.remote = Some(remote);
        self.touch();
        sent
    }

    /// Отправить сцену строго зафиксированному набору устройств, не затрагивая
    /// намерения Agent вне scope.
    pub fn dispatch(
        &mut self,
        scene: SceneState,
        scope: Vec<(String, u64)>,
        registry: &AgentRegistry,
        now: Instant,
    ) -> usize {
        self.update_targets(scene, scope, registry, now, true)
    }

    pub fn show_scene(
        &mut self,
        kind: SceneKind,
        scope: Vec<(String, u64)>,
        registry: &AgentRegistry,
        now: Instant,
    ) -> usize {
        self.set_local(match kind {
            SceneKind::Background => Screen::Background,
            SceneKind::Clock => Screen::Clock,
            SceneKind::Timer => Screen::Timer,
        });
        // Явное намерение снимает поздний fallback закрытия старой группы.
        self.observed = None;
        let scene = self.scene_state(kind);
        self.dispatch(scene, scope, registry, now)
    }

    /// Записать намерение фона без немедленной сетевой команды: штатный Close
    /// уже оставляет Agent на фоне, а reconnect сверит цель. Обновляются только
    /// Agent исходного scope; остальные per-target сцены сохраняются.
    pub fn on_group_closed(
        &mut self,
        scope: &[(String, u64)],
        registry: &AgentRegistry,
        now: Instant,
    ) {
        self.observed = None;
        let scene = self.scene_state(SceneKind::Background);
        self.update_targets(scene, scope.to_vec(), registry, now, false);
    }

    /// Новый материал получает приоритет только на своих устройствах; сцена
    /// на остальных Agent сохраняется.
    pub fn on_material_started(
        &mut self,
        show: &ShowSnapshot,
        registry: &AgentRegistry,
        _now: Instant,
    ) {
        let Some(active) = show.active() else {
            return;
        };
        let scope = self.scope(show, registry);
        self.on_material_started_scope(&scope);
        self.observed = Some(ObservedShow {
            group_id: active.group_id,
            material_sha256: active.material.sha256.clone(),
            scope,
        });
    }

    /// Прикладная часть SceneMaterialStarted по уже зафиксированному scope.
    pub fn on_material_started_scope(&mut self, scope: &[(String, u64)]) {
        let Some(remote) = self.remote.as_mut() else {
            return;
        };
        let ids: std::collections::HashSet<&str> = scope
            .iter()
            .map(|(agent_id, _)| agent_id.as_str())
            .collect();
        remote
            .targets
            .retain(|agent_id, _| !ids.contains(agent_id.as_str()));
        if remote.targets.is_empty() {
            self.remote = None;
        } else {
            // Глобальный kind — только UI-проекция; per-target desired остаётся
            // авторитетным для каждого Agent.
            if let Some(target) = remote.targets.values().next() {
                remote.scene = target.desired.clone();
            }
            self.message = remote.summary();
        }
        self.touch();
    }

    fn reconcile_transport_target(
        &mut self,
        agent_id: &str,
        session_id: u64,
        active_participant: bool,
        now: Instant,
    ) {
        let Some(target) = self
            .remote
            .as_ref()
            .and_then(|remote| remote.targets.get(agent_id).cloned())
        else {
            return;
        };
        if let Some(target) = self
            .remote
            .as_mut()
            .and_then(|remote| remote.targets.get_mut(agent_id))
        {
            target.reconnect_at = None;
        }
        if target.locally_closed {
            return;
        }
        if active_participant {
            return;
        }
        let mut desired = refreshed_scene(&target, now);
        let actual = self
            .transport
            .as_ref()
            .and_then(|transport| transport.actual_scene(agent_id))
            .filter(|(scene_session, _)| *scene_session == session_id)
            .map(|(_, scene)| scene);
        if let Some(actual) = actual
            .as_ref()
            .filter(|actual| scene_matches(target.operation_id, &desired, actual))
        {
            if let Some(remote) = self.remote.as_mut() {
                if let Some(target) = remote.targets.get_mut(agent_id) {
                    target.session_id = session_id;
                    target.confirmed = Some(actual.clone());
                    target.pending = false;
                    target.pending_deadline = None;
                    target.unconfirmed = false;
                    target.error = None;
                }
                self.message = remote.summary();
            }
            self.touch();
            return;
        }
        desired.revision = crate::show::next_presentation_id();
        if let Some(timer) = desired.timer.as_mut() {
            timer.revision = desired.revision;
        }
        let operation_id = desired.revision;
        let sent = self.transport.as_ref().is_some_and(|transport| {
            transport
                .send_scene(
                    vec![(agent_id.to_string(), session_id)],
                    operation_id,
                    desired.clone(),
                )
                .is_ok()
        });
        if let Some(remote) = self.remote.as_mut() {
            if let Some(target) = remote.targets.get_mut(agent_id) {
                target.session_id = session_id;
                target.desired = desired;
                target.desired_at = now;
                target.operation_id = operation_id;
                target.pending = sent;
                target.pending_deadline = sent.then(|| now + APPLIED_DEADLINE);
                target.unconfirmed = false;
                target.error = (!sent).then(|| "не удалось отправить сцену после reconnect".into());
            }
            let summary = remote.summary();
            self.message = if sent {
                format!("{summary}; сверка после reconnect отправлена")
            } else {
                format!("{summary}; сцену после reconnect отправить не удалось")
            };
        }
        self.touch();
    }

    /// Применить подтверждение сцены. Фактический статус не меняет цель;
    /// устаревшие session/operation отбрасываются.
    pub fn apply_scene_status(
        &mut self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        accepted: bool,
        applied: bool,
        scene: SceneState,
        error: Option<String>,
    ) {
        let Some(remote) = self.remote.as_mut() else {
            return;
        };
        let Some(target) = remote.targets.get_mut(agent_id) else {
            presentator_diagnostics::jlog!(
                "[SceneService] SCENE_STATUS_OUTSIDE_SCOPE agent={agent_id} session={session_id} operation={operation_id}"
            );
            return;
        };
        if operation_id != 0 && operation_id > target.operation_id {
            presentator_diagnostics::jlog!(
                "[SceneService] UNKNOWN_FUTURE_SCENE_REVISION agent={agent_id} operation={operation_id} current={}",
                target.operation_id
            );
            return;
        }
        if operation_id != 0 && operation_id < target.operation_id {
            presentator_diagnostics::jlog!(
                "[SceneService] STALE_SCENE_REVISION agent={agent_id} operation={operation_id} current={}",
                target.operation_id
            );
            return;
        }
        if target.session_id != 0 && target.session_id != session_id {
            presentator_diagnostics::jlog!(
                "[SceneService] STALE_SCENE_SESSION agent={agent_id} event={session_id} target={} operation={operation_id}",
                target.session_id
            );
            return;
        }
        target.session_id = session_id;
        target.reconnect_at = None;
        if operation_id == 0 && !accepted && !applied && error.is_none() {
            // Совместимое уведомление Agent: фон закрыт локально. Оно не
            // отменяет более новое ожидающее/неподтверждённое намерение.
            if target.pending || target.unconfirmed {
                presentator_diagnostics::jlog!(
                    "[SceneService] STALE_LOCAL_CLOSE agent={agent_id} session={session_id}"
                );
                return;
            }
            target.confirmed = None;
            target.pending = false;
            target.pending_deadline = None;
            target.error = None;
            target.locally_closed = true;
            let summary = remote.summary();
            self.message = summary;
            self.touch();
            presentator_diagnostics::jlog!(
                "[SceneService] SCENE_LOCAL_CLOSED agent={agent_id} session={session_id} operation={operation_id}"
            );
            return;
        }
        if let Some(error) = error {
            target.error = Some(error);
            target.pending = false;
            target.pending_deadline = None;
            target.unconfirmed = false;
        } else if applied && accepted {
            if scene.revision == target.operation_id
                && scene_matches(target.operation_id, &target.desired, &scene)
            {
                target.confirmed = Some(scene);
                target.error = None;
                target.pending = false;
                target.pending_deadline = None;
                target.unconfirmed = false;
            }
        } else if accepted {
            // Duplicate Accepted после Applied не возвращает операцию в Pending.
            let already_applied = target
                .confirmed
                .as_ref()
                .is_some_and(|confirmed| confirmed.revision >= target.operation_id);
            if !already_applied {
                target.error = None;
                target.pending = true;
                target.unconfirmed = false;
                target
                    .pending_deadline
                    .get_or_insert_with(|| Instant::now() + APPLIED_DEADLINE);
            }
        }
        let summary = remote.summary();
        self.message = summary;
        self.touch();
    }

    pub fn handle_fleet_event(
        &mut self,
        event: &FleetEvent,
        registry: &AgentRegistry,
        _now: Instant,
    ) {
        if let FleetEvent::SceneStatus {
            agent_id,
            session_id,
            operation_id,
            accepted,
            applied,
            scene,
            error,
        } = event
        {
            if let Some(record) = registry.get(agent_id) {
                if record.session_id != 0 && record.session_id != *session_id {
                    presentator_diagnostics::jlog!(
                        "[SceneService] STALE_SCENE_REGISTRY_SESSION agent={agent_id} event={session_id} current={}",
                        record.session_id
                    );
                    return;
                }
            }
            self.apply_scene_status(
                agent_id,
                *session_id,
                *operation_id,
                *accepted,
                *applied,
                scene.clone(),
                error.clone(),
            );
        }
    }

    fn observe_show(
        &mut self,
        show: &ShowSnapshot,
        registry: &AgentRegistry,
        now: Instant,
    ) {
        let Some(active) = show.active() else {
            if let Some(observed) = self.observed.take() {
                self.on_group_closed(&observed.scope, registry, now);
            }
            return;
        };
        // Closing — ещё не новый материал и не повод снимать более новое
        // намерение Clock/Timer/Background. Ждём фактического завершения Close.
        if active.closing {
            return;
        }
        let same = self.observed.as_ref().is_some_and(|observed| {
            observed.group_id == active.group_id
                && observed.material_sha256 == active.material.sha256
        });
        if !same {
            self.on_material_started(show, registry, now);
        }
    }

    fn reconcile_registry(
        &mut self,
        registry: &AgentRegistry,
        now: Instant,
    ) {
        let Some(remote) = self.remote.as_mut() else {
            return;
        };
        let mut changed = false;
        for (agent_id, target) in &mut remote.targets {
            let record = registry.get(agent_id);
            let online = record.is_some_and(|record| {
                record.state == AgentConnectionState::Online && record.session_id > 0
            });
            let capable = record
                .is_some_and(|record| record.capabilities.supports_scene_control());
            if online
                && (!target.online
                    || record.is_some_and(|record| record.session_id != target.session_id))
            {
                let session_changed = record
                    .is_some_and(|record| record.session_id != target.session_id);
                if let Some(record) = record {
                    target.session_id = record.session_id;
                }
                if session_changed {
                    target.confirmed = None;
                    target.pending = false;
                    target.pending_deadline = None;
                    target.unconfirmed = false;
                }
                if target.error.is_some() {
                    target.error = None;
                }
                if capable {
                    target.reconnect_at = Some(now + RECONNECT_DELAY);
                }
                target.online = online;
                changed = true;
            } else if !online {
                if target.online || target.pending || target.error.is_none() {
                    changed = true;
                }
                target.online = false;
                target.pending = false;
                if target.error.is_none() {
                    target.error = Some(
                        "устройство офлайн; сцена будет восстановлена после подключения".into(),
                    );
                }
            } else if !target.online {
                target.online = true;
                changed = true;
            }
        }
        if changed {
            if let Some(remote) = self.remote.as_ref() {
                self.message = remote.summary();
            }
            self.dirty = true;
        }
    }

    pub fn tick(
        &mut self,
        now: Instant,
        show: &ShowSnapshot,
        registry: &AgentRegistry,
        controller: bool,
    ) {
        if self.shutting_down || !controller {
            return;
        }
        self.observe_show(show, registry, now);
        self.reconcile_registry(registry, now);
        let mut expired = false;
        if let Some(remote) = self.remote.as_mut() {
            for target in remote.targets.values_mut() {
                if target.pending
                    && target.pending_deadline.is_some_and(|deadline| deadline <= now)
                {
                    target.pending = false;
                    target.pending_deadline = None;
                    target.unconfirmed = true;
                    target.error = Some(
                        "Agent не подтвердил применение сцены; результат не подтверждён"
                            .into(),
                    );
                    expired = true;
                }
            }
        }
        if expired {
            if let Some(remote) = self.remote.as_ref() {
                self.message = remote.summary();
            }
            self.touch();
        }
        let due = self.remote.as_ref().and_then(|remote| {
            remote.targets.iter().find_map(|(agent_id, target)| {
                target
                    .reconnect_at
                    .filter(|at| *at <= now)
                    .map(|_| (agent_id.clone(), target.session_id))
            })
        });
        if let Some((agent_id, session_id)) = due {
            let active_participant = show
                .active()
                .is_some_and(|active| active.participants.contains_key(&agent_id));
            self.reconcile_transport_target(&agent_id, session_id, active_participant, now);
        }
    }

    #[cfg(debug_assertions)]
    pub fn probe_set_observed(
        &mut self,
        group_id: u64,
        material_sha256: String,
        scope: Vec<(String, u64)>,
    ) {
        self.observed = Some(ObservedShow {
            group_id,
            material_sha256,
            scope,
        });
    }

    #[cfg(debug_assertions)]
    pub fn reconcile_for_probe(
        &mut self,
        agent_id: &str,
        session_id: u64,
        active_participant: bool,
        now: Instant,
    ) {
        self.reconcile_transport_target(agent_id, session_id, active_participant, now);
    }

    /// Применить изменение локального таймера к уже зафиксированной удалённой
    /// сцене Timer. Новый набор Agent не вычисляется.
    pub fn timer_changed(
        &mut self,
        registry: &AgentRegistry,
        now: Instant,
    ) {
        let Some(targets) = self.remote.as_ref().and_then(|remote| {
            let targets: Vec<(String, u64)> = remote
                .targets
                .iter()
                .filter(|(_, target)| target.desired.kind == SceneKind::Timer)
                .map(|(agent_id, target)| (agent_id.clone(), target.session_id))
                .collect();
            (!targets.is_empty()).then_some(targets)
        }) else {
            return;
        };
        self.observed = None;
        let scene = self.scene_state(SceneKind::Timer);
        self.dispatch(scene, targets, registry, now);
    }

    pub fn snapshot(&self) -> SceneSnapshot {
        let targets: BTreeMap<String, SceneTargetView> = self
            .remote
            .as_ref()
            .map(|remote| {
                remote
                    .targets
                    .iter()
                    .map(|(agent_id, target)| {
                        (
                            agent_id.clone(),
                            SceneTargetView {
                                confirmed: target.confirmed.clone(),
                                pending: target.pending,
                                locally_closed: target.locally_closed,
                                unconfirmed: target.unconfirmed,
                                error: target.error.clone(),
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let summary = self
            .remote
            .as_ref()
            .map(RemoteScene::summary)
            .unwrap_or_default();
        let pending = targets.values().filter(|target| target.pending).count();
        let unconfirmed = targets.values().filter(|target| target.unconfirmed).count();
        let errors = targets.values().filter(|target| target.error.is_some()).count();
        SceneSnapshot {
            revision: self.revision,
            kind: self.remote.as_ref().map(RemoteScene::kind),
            targets,
            summary,
            message: self.message.clone(),
            local_screen: self.local_screen,
            local_timer: self.timer_info(),
            pending,
            unconfirmed,
            errors,
        }
    }

    pub fn shutdown(&mut self) -> SceneShutdownReport {
        self.shutting_down = true;
        let report = SceneShutdownReport {
            had_remote_scene: self.remote.is_some(),
            targets: self.remote.as_ref().map_or(0, |remote| remote.targets.len()),
            pending_targets: self
                .remote
                .as_ref()
                .map_or(0, |remote| {
                    remote.targets.values().filter(|target| target.pending).count()
                }),
            unconfirmed_targets: self.remote.as_ref().map_or(0, |remote| {
                remote
                    .targets
                    .values()
                    .filter(|target| target.unconfirmed)
                    .count()
            }),
            locally_closed: self
                .remote
                .as_ref()
                .map_or(0, |remote| {
                    remote
                        .targets
                        .values()
                        .filter(|target| target.locally_closed)
                        .count()
                }),
            message: self.message.clone(),
        };
        // Shutdown не отправляет дополнительные Scene-команды: неподтверждённое
        // намерение остаётся видимым в отчёте, а не выдаётся за применение.
        self.transport = None;
        report
    }

    #[cfg(any(test, debug_assertions))]
    pub fn remote_scene_for_test(&self) -> Option<&RemoteScene> {
        self.remote.as_ref()
    }
}

/// Восстановить актуальное накопленное время таймера на момент reconnect.
pub fn refreshed_scene(target: &SceneTarget, now: Instant) -> SceneState {
    let mut scene = target.desired.clone();
    if let Some(timer) = scene.timer.as_mut() {
        if timer.running {
            let extra = now
                .saturating_duration_since(target.desired_at)
                .as_millis() as u64;
            timer.elapsed_ms = timer.elapsed_ms.saturating_add(extra);
        }
    }
    scene
}

/// Совпадает ли фактическое состояние сцены с целью. Работающий таймер Agent
/// ведёт сам, поэтому elapsed не требует равенства; для паузы допускается
/// небольшое расхождение.
pub fn scene_matches(
    target_revision: u64,
    desired: &SceneState,
    actual: &SceneState,
) -> bool {
    if actual.revision < target_revision || actual.kind != desired.kind {
        return false;
    }
    match (&desired.timer, &actual.timer) {
        (None, None) => true,
        (Some(desired), Some(actual)) => {
            if desired.countdown != actual.countdown
                || desired.total != actual.total
                || desired.running != actual.running
            {
                return false;
            }
            if desired.running {
                true
            } else {
                desired.elapsed_ms.abs_diff(actual.elapsed_ms) <= SCENE_TIMER_TOLERANCE_MS
            }
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene_timer(revision: u64, elapsed_ms: u64, running: bool) -> SceneState {
        SceneState {
            kind: SceneKind::Timer,
            timer: Some(SceneTimer {
                countdown: true,
                total: 300,
                elapsed_ms,
                running,
                revision,
            }),
            revision,
        }
    }

    #[test]
    fn scope_with_enabled_uses_automatic_policy_and_manual_exclusion() {
        let service = SceneService::default();
        let show = ShowSnapshot::default();
        let mut registry = AgentRegistry::default();
        for (id, session) in [("a", 1), ("b", 2)] {
            let mut record = presentator_fleet::registry::AgentRecord::new(id, id);
            record.state = AgentConnectionState::Online;
            record.session_id = session;
            registry.upsert(record);
        }
        let scope = service.scope_with_enabled(&show, &registry, |_| true);
        assert_eq!(scope, vec![("a".into(), 1), ("b".into(), 2)]);
        let scope = service.scope_with_enabled(&show, &registry, |id| id != "b");
        assert_eq!(scope, vec![("a".into(), 1)]);

        let mut selected = ShowSnapshot::default();
        selected.selected_targets.insert("b".into());
        let scope = service.scope_with_enabled(&selected, &registry, |_| true);
        assert_eq!(scope, vec![("b".into(), 2)]);
    }

    #[test]
    fn scene_targets_freeze_scope_and_ignore_stale_confirmations() {
        let mut service = SceneService::default();
        let registry = AgentRegistry::default();
        let first = scene_timer(100, 1_000, true);
        assert_eq!(
            service.dispatch(
                first.clone(),
                vec![("a".into(), 2), ("b".into(), 1)],
                &registry,
                Instant::now()
            ),
            0,
            "без Fleet-сервера команда не отправлена, но цель зафиксирована"
        );
        let remote = service.remote_scene_for_test().expect("scene intent");
        assert_eq!(remote.targets.len(), 2);
        assert_eq!(remote.targets["a"].session_id, 2);
        assert_eq!(remote.targets["b"].session_id, 1);
        assert!(remote.targets["a"].error.is_some(), "офлайн виден как ошибка");

        // Новый выбор устройств не расширяет область действия.
        let second = scene_timer(200, 2_000, true);
        service.dispatch(
            second.clone(),
            vec![("a".into(), 2)],
            &registry,
            Instant::now(),
        );
        let remote = service.remote_scene_for_test().expect("scene intent");
        assert!(remote.targets.contains_key("a"));
        assert!(
            remote.targets.contains_key("b"),
            "per-target намерение B вне scope сохраняется"
        );
        assert_eq!(remote.targets["b"].desired.revision, 100);
        assert_eq!(remote.targets["a"].desired.revision, 200);

        service.apply_scene_status("a", 2, 200, true, false, second.clone(), None);
        let target = &service.remote_scene_for_test().unwrap().targets["a"];
        assert!(target.confirmed.is_none());
        assert!(target.pending);

        let old = scene_timer(100, 1_000, true);
        service.apply_scene_status("a", 2, 100, true, true, old.clone(), None);
        assert!(service.remote_scene_for_test().unwrap().targets["a"]
            .confirmed
            .is_none());
        service.apply_scene_status("a", 1, 200, true, true, second.clone(), None);
        assert!(service.remote_scene_for_test().unwrap().targets["a"]
            .confirmed
            .is_none());
        service.apply_scene_status("a", 3, 200, true, true, second.clone(), None);
        assert!(
            service.remote_scene_for_test().unwrap().targets["a"]
                .confirmed
                .is_none(),
            "другая session identity не принимается"
        );

        service.apply_scene_status("a", 2, 200, true, true, second.clone(), None);
        let target = &service.remote_scene_for_test().unwrap().targets["a"];
        assert_eq!(target.confirmed.as_ref().unwrap().revision, 200);
        assert_eq!(service.remote_scene_for_test().unwrap().scene.revision, 200);
        assert!(!target.pending);

        // Duplicate Accepted после Applied не возвращает Pending.
        service.apply_scene_status("a", 2, 200, true, false, second.clone(), None);
        assert!(!service.remote_scene_for_test().unwrap().targets["a"].pending);

        // Неизвестный будущий operation_id не подтверждает текущую операцию.
        service.apply_scene_status("a", 2, 300, true, true, scene_timer(300, 0, false), None);
        assert_eq!(
            service.remote_scene_for_test().unwrap().targets["a"]
                .confirmed
                .as_ref()
                .unwrap()
                .revision,
            200
        );

        service.apply_scene_status("a", 2, 200, false, false, old, None);
        assert_eq!(
            service.remote_scene_for_test().unwrap().targets["a"]
                .confirmed
                .as_ref()
                .unwrap()
                .revision,
            200
        );
    }

    #[test]
    fn local_background_close_clears_confirmation_and_is_not_reconciled() {
        let mut service = SceneService::default();
        let registry = AgentRegistry::default();
        let scene = scene_timer(100, 1_000, false);
        service.dispatch(scene.clone(), vec![("a".into(), 2)], &registry, Instant::now());
        service.apply_scene_status("a", 2, 100, true, true, scene.clone(), None);
        assert!(service
            .remote_scene_for_test()
            .unwrap()
            .targets["a"]
            .confirmed
            .is_some());

        service.apply_scene_status("a", 2, 0, false, false, scene.clone(), None);
        let target = &service.remote_scene_for_test().unwrap().targets["a"];
        assert!(target.confirmed.is_none());
        assert!(target.locally_closed);
        assert!(!target.pending);
        assert_eq!(service.snapshot().summary, "Таймер: 0/1");

        // Новая явная команда снова разрешает показ фона.
        let next = scene_timer(101, 1_000, false);
        service.dispatch(next, vec![("a".into(), 2)], &registry, Instant::now());
        assert!(!service
            .remote_scene_for_test()
            .unwrap()
            .targets["a"]
            .locally_closed);
    }

    #[test]
    fn scene_scope_handles_24_agents_and_ignores_outside_status() {
        let mut service = SceneService::default();
        let registry = AgentRegistry::default();
        let scene = SceneState {
            kind: SceneKind::Clock,
            timer: None,
            revision: 500,
        };
        let scope: Vec<(String, u64)> = (0..24)
            .map(|index| (format!("agent-{index:02}"), index as u64 + 1))
            .collect();
        service.dispatch(scene.clone(), scope, &registry, Instant::now());
        assert_eq!(
            service.remote_scene_for_test().unwrap().targets.len(),
            24,
            "область действия хранится по каждому Agent"
        );
        service.apply_scene_status("agent-00", 1, 500, true, true, scene.clone(), None);
        assert_eq!(
            service.remote_scene_for_test().unwrap().targets["agent-00"]
                .confirmed
                .as_ref()
                .unwrap()
                .kind,
            SceneKind::Clock
        );
        service.apply_scene_status("agent-outside", 3, 500, true, true, scene, None);
        assert_eq!(
            service.remote_scene_for_test().unwrap().targets.len(),
            24,
            "подтверждение устройства вне области не добавляет его"
        );
    }

    fn online_registry(agents: &[(&str, u64)]) -> AgentRegistry {
        let mut registry = AgentRegistry::default();
        for (agent_id, session_id) in agents {
            let mut record = presentator_fleet::registry::AgentRecord::new(agent_id, agent_id);
            record.state = AgentConnectionState::Online;
            record.session_id = *session_id;
            record.capabilities.scene_control = true;
            registry.upsert(record);
        }
        registry
    }

    #[test]
    fn per_target_scenes_survive_group_close_and_timer_updates() {
        let mut service = SceneService::default();
        let (transport, recording) = RecordingSceneTransport::new();
        service.set_transport(Some(Arc::new(transport)));
        let registry = online_registry(&[("a", 1), ("b", 2)]);
        let now = Instant::now();
        service.dispatch(
            scene_timer(100, 1_000, false),
            vec![("a".into(), 1), ("b".into(), 2)],
            &registry,
            now,
        );
        let clock = SceneState {
            kind: SceneKind::Clock,
            timer: None,
            revision: 200,
        };
        service.dispatch(clock.clone(), vec![("a".into(), 1)], &registry, now);
        let snap = service.snapshot();
        assert_eq!(snap.targets["a"].confirmed.as_ref().map(|s| s.kind), None);
        assert_eq!(service.remote_scene_for_test().unwrap().targets["a"].desired.kind, SceneKind::Clock);
        assert_eq!(service.remote_scene_for_test().unwrap().targets["b"].desired.kind, SceneKind::Timer);

        let sent_before = recording.lock().unwrap().sent.len();
        service.timer_changed(&registry, now);
        let sent = recording.lock().unwrap();
        assert_eq!(sent.sent.len(), sent_before + 1);
        assert_eq!(sent.sent.last().unwrap().0, vec![("b".to_string(), 2)]);
        drop(sent);
        let remote = service.remote_scene_for_test().unwrap();
        assert_eq!(remote.targets["a"].desired.kind, SceneKind::Clock);
        assert_eq!(remote.targets["b"].desired.kind, SceneKind::Timer);

        service.on_group_closed(&[("a".into(), 1)], &registry, now);
        let remote = service.remote_scene_for_test().unwrap();
        assert_eq!(remote.targets["a"].desired.kind, SceneKind::Background);
        assert_eq!(remote.targets["b"].desired.kind, SceneKind::Timer);
    }

    #[test]
    fn late_close_does_not_overwrite_newer_scene_and_applied_has_deadline() {
        let mut service = SceneService::default();
        let (transport, recording) = RecordingSceneTransport::new();
        service.set_transport(Some(Arc::new(transport)));
        let registry = online_registry(&[("a", 1)]);
        let now = Instant::now();
        service.observed = Some(ObservedShow {
            group_id: 10,
            material_sha256: "a".repeat(64),
            scope: vec![("a".into(), 1)],
        });
        service.show_scene(SceneKind::Clock, vec![("a".into(), 1)], &registry, now);
        let sent = recording.lock().unwrap().sent.len();
        service.tick(now + Duration::from_millis(1), &ShowSnapshot::default(), &registry, true);
        let snap = service.snapshot();
        assert_eq!(snap.kind, Some(SceneKind::Clock));
        assert_eq!(recording.lock().unwrap().sent.len(), sent);

        let pending = service.snapshot().targets["a"].pending;
        assert!(pending);
        service.tick(now + Duration::from_secs(6), &ShowSnapshot::default(), &registry, true);
        let target = service.snapshot().targets["a"].clone();
        assert!(!target.pending);
        assert!(target.unconfirmed);
        assert!(target.error.is_some());
    }

    #[test]
    fn scene_timer_reconnect_uses_elapsed_and_revision_tolerance() {
        let at = Instant::now();
        let desired = scene_timer(300, 1_000, true);
        let target = SceneTarget {
            session_id: 4,
            desired: desired.clone(),
            desired_at: at,
            operation_id: 300,
            confirmed: None,
            pending: false,
            locally_closed: false,
            error: None,
            reconnect_at: None,
            online: true,
            pending_deadline: None,
            unconfirmed: false,
        };
        let refreshed = refreshed_scene(&target, at + Duration::from_secs(2));
        assert_eq!(refreshed.timer.as_ref().unwrap().elapsed_ms, 3_000);
        assert!(scene_matches(300, &refreshed, &desired));

        let mut paused = refreshed_scene(&target, at + Duration::from_secs(2));
        paused.timer.as_mut().unwrap().running = false;
        paused.timer.as_mut().unwrap().elapsed_ms = 5_000;
        let mut actual = paused.clone();
        actual.timer.as_mut().unwrap().elapsed_ms = 5_500;
        assert!(scene_matches(300, &paused, &actual));
        actual.timer.as_mut().unwrap().elapsed_ms = 9_000;
        assert!(!scene_matches(300, &paused, &actual));
        actual.revision = 299;
        assert!(!scene_matches(300, &paused, &actual));
    }
}

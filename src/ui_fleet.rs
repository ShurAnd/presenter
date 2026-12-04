//! Интерфейс подсистемы агентов: вкладка «Агенты» в Controller и компактное
//! окно Agent. Стиль — существующие карточки/кнопки Presentator; тяжёлых
//! анимаций и фоновых перерисовок нет.

use super::*;
use std::collections::BTreeMap;
use fleet::protocol::{
    FleetCommand, SceneKind, SceneState, SceneTimer, FLEET_PROTOCOL_VERSION, HEARTBEAT_SECS,
};
use fleet::registry::{AgentConnectionState, AgentRecord};
use fleet::{AgentEvent, AgentLinkState, FleetEvent};

const PRESENTATION_ACK_TIMEOUT: Duration = Duration::from_secs(5);
const PRESENTATION_OPEN_TIMEOUT: Duration = Duration::from_secs(120);
const PRESENTATION_CLOSE_TIMEOUT: Duration = Duration::from_secs(45);
/// Допустимое расхождение накопленного времени при сверке таймера после
/// reconnect. Отправлять сообщения каждую секунду ради отрисовки не нужно.
const SCENE_TIMER_TOLERANCE_MS: u64 = 1_500;

/// Целевое и подтверждённое состояние сцены конкретного Agent. Набор таких
/// записей фиксирует область действия команды и не зависит от последующего
/// выбора устройств.
#[derive(Clone, Debug)]
pub(crate) struct RemoteSceneTarget {
    pub session_id: u64,
    pub desired: SceneState,
    /// Когда сформировано накопленное время; после reconnect отсчёт
    /// восстанавливается как `elapsed_ms + прошедшее время`.
    pub desired_at: Instant,
    pub operation_id: u64,
    pub confirmed: Option<SceneState>,
    pub pending: bool,
    /// Фон закрыт локально на Agent; новая явная команда сцены снимает флаг.
    pub locally_closed: bool,
    pub error: Option<String>,
    /// Отложенная сверка после reconnect: даёт Agent время сообщить своё
    /// фактическое состояние до лишней команды.
    pub reconnect_at: Option<Instant>,
}

#[derive(Clone, Debug)]
pub(crate) struct RemoteScene {
    pub scene: SceneState,
    pub targets: BTreeMap<String, RemoteSceneTarget>,
}

/// Восстановить актуальное накопленное время таймера на момент reconnect.
fn refreshed_scene(target: &RemoteSceneTarget, now: Instant) -> SceneState {
    let mut scene = target.desired.clone();
    if let Some(timer) = scene.timer.as_mut() {
        if timer.running {
            let extra = now.saturating_duration_since(target.desired_at).as_millis() as u64;
            timer.elapsed_ms = timer.elapsed_ms.saturating_add(extra);
        }
    }
    scene
}

/// Совпадает ли фактическое состояние сцены с целью. Для работающего таймера
/// Agent ведёт отсчёт самостоятельно, поэтому elapsed не требует равенства;
/// для паузы допускается только небольшое расхождение.
fn scene_matches(target_revision: u64, desired: &SceneState, actual: &SceneState) -> bool {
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

impl RemoteScene {
    pub(crate) fn kind(&self) -> SceneKind {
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

fn pending_matches(pending: &fleet::PendingPresentation, session_id: u64, operation_id: u64, show_id: u64) -> bool {
    pending.session_id == session_id
        && pending.operation_id == operation_id
        && pending.show_id == show_id
}

/// Результат отправки Close: уникальные Agent отдельно от числа операций
/// закрытия (активный показ + retired-показы одного Agent).
#[derive(Default)]
struct CloseDispatch {
    agents: std::collections::HashSet<String>,
    sent: usize,
    failed: usize,
}

impl CloseDispatch {
    fn details(&self) -> String {
        if self.sent > self.agents.len() {
            format!(
                ", операций закрытия: {}, включая прежние показы",
                self.sent
            )
        } else if self.sent > 0 {
            format!(", операций закрытия: {}", self.sent)
        } else {
            String::new()
        }
    }
}

/// Точная запись списка по сохранённому item_id; SHA-256 используется только
/// для проверки содержимого. При двух одинаковых файлах активная запись не
/// угадывается по SHA.
fn active_item_from_materials(
    candidate: Option<u64>,
    sha256: &str,
    size: u64,
    materials: &std::collections::HashMap<String, fleet::sync::MaterialStatus>,
) -> Option<u64> {
    let matches = |file: Option<&fleet::protocol::FileMeta>| {
        file.is_some_and(|file| {
            file.sha256.eq_ignore_ascii_case(sha256) && file.size == size
        })
    };
    if let Some(candidate) = candidate {
        if matches(
            materials
                .get(&format!("i:{candidate}"))
                .and_then(|material| material.file.as_ref()),
        ) {
            return Some(candidate);
        }
    }
    let mut matching = materials.iter().filter_map(|(key, material)| {
        matches(material.file.as_ref())
            .then(|| key.strip_prefix("i:")?.parse::<u64>().ok())
            .flatten()
    });
    let first = matching.next()?;
    matching.next().is_none().then_some(first)
}

fn pending_completed(kind: fleet::PendingPresentationKind, phase: fleet::protocol::PresentationPhase) -> bool {
    match kind {
        fleet::PendingPresentationKind::Open => matches!(
            phase,
            fleet::protocol::PresentationPhase::Shown
                | fleet::protocol::PresentationPhase::Failed
                | fleet::protocol::PresentationPhase::Idle
        ),
        fleet::PendingPresentationKind::Close => matches!(
            phase,
            fleet::protocol::PresentationPhase::Idle | fleet::protocol::PresentationPhase::Failed
        ),
    }
}

fn preserves_shown_state(
    previous: Option<&fleet::protocol::PresentationStatus>,
    incoming: &fleet::protocol::PresentationStatus,
) -> bool {
    previous.is_some_and(|previous| {
        previous.confirmed
            && previous.phase == fleet::protocol::PresentationPhase::Shown
            && previous.show_id != incoming.show_id
            && incoming.phase == fleet::protocol::PresentationPhase::Failed
    })
}

#[cfg(test)]
fn close_presentation_target(
    status: Option<&fleet::protocol::PresentationStatus>,
    pending: Option<&fleet::PendingPresentation>,
) -> Option<(u64, u64)> {
    if let Some(pending) = pending.filter(|pending| {
        pending.kind == fleet::PendingPresentationKind::Open && pending.show_id != 0 && pending.error.is_none()
    }) {
        // A → Open B → Close должен отменить ожидающий B, а не закрывать только A.
        return Some((pending.session_id, pending.show_id));
    }
    if let Some(status) = status {
        if status.phase.is_active()
            || status.phase == fleet::protocol::PresentationPhase::Failed
        {
            return Some((status.session_id, status.show_id));
        }
    }
    pending
        .filter(|pending| pending.show_id != 0)
        .map(|pending| (pending.session_id, pending.show_id))
}

fn pending_timeout_error(pending: &fleet::PendingPresentation, now: Instant) -> Option<&'static str> {
    if pending.error.is_some() {
        return None;
    }
    if !pending.accepted && now >= pending.ack_deadline {
        Some("команда доставлена, но Agent не подтвердил приём")
    } else if now >= pending.result_deadline {
        Some("истёк срок подтверждения результата показа")
    } else {
        None
    }
}

static NEXT_PRESENTATION_ID: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

fn next_presentation_id() -> u64 {
    use std::sync::atomic::Ordering;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(1);
    let mut prev = NEXT_PRESENTATION_ID.load(Ordering::SeqCst);
    loop {
        let next = now.max(prev.saturating_add(1)).max(1);
        match NEXT_PRESENTATION_ID.compare_exchange(prev, next, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => return next,
            Err(actual) => prev = actual,
        }
    }
}

/// Не выдавать новые идентификаторы ниже сохранённых, даже если часы
/// компьютера откатились назад.
pub(crate) fn reserve_presentation_id_above(id: u64) {
    use std::sync::atomic::Ordering;
    let mut prev = NEXT_PRESENTATION_ID.load(Ordering::SeqCst);
    while prev < id {
        match NEXT_PRESENTATION_ID.compare_exchange(
            prev,
            id,
            Ordering::SeqCst,
            Ordering::SeqCst
        ) {
            Ok(_) => break,
            Err(actual) => prev = actual
        }
    }
}

impl App {
    // ------------------------------------------------------------ события

    fn fleet_apply_control_result(&mut self, agent_id: &str, action: &str, ok: bool, message: String) {
        self.fleet
            .controller
            .control_pending
            .remove(&format!("{action}:{agent_id}"));
        self.fleet.controller.security_message = if ok {
            message
        } else {
            format!("Ошибка операции «{action}» ({agent_id}): {message}")
        };
    }

    pub(crate) fn fleet_poll(&mut self, ctx: &egui::Context) {
        self.fleet_lab_poll();
        self.fleet_lab_accept_spawned();
        self.fleet.controller.closing.retain(|h| !h.finished());
        self.fleet
            .controller
            .sync_closing
            .retain(|f| !f.load(std::sync::atomic::Ordering::SeqCst));
        self.fleet.agent.closing.retain(|h| !h.finished());
        if !self.fleet.controller.closing.is_empty() && self.fleet.controller.handle.is_none() {
            self.fleet.controller.status = "остановка сервера…".into();
        }
        if self.fleet.controller.closing.is_empty() && self.fleet.controller.status == "остановка сервера…" {
            self.fleet.controller.status = "сервер остановлен".into();
        }
        // Отдельная очередь подтверждений не зависит от переполнения общего
        // канала событий: результат принятой операции всегда доходит до GUI.
        let ready: Vec<fleet::controller::ControlResultRecord> = self
            .fleet
            .controller
            .handle
            .as_ref()
            .map(|h| h.drain_control_results())
            .unwrap_or_default();
        for r in ready {
            jlog!(
                "[FleetController] CONTROL_RESULT op={} action={} agent={} ok={}",
                r.op_id,
                r.action,
                r.agent_id,
                r.ok
            );
            self.fleet_apply_control_result(&r.agent_id, &r.action, r.ok, r.message);
        }
        let mut n = 0;
        let mut spawn_after_events = 0usize;
        while n < 128 {
            let ev = self.fleet.controller.rx.as_ref().and_then(|r| r.try_recv().ok());
            let Some(ev) = ev else { break };
            n += 1;
            match ev {
                FleetEvent::ServerStarted { address } => {
                    self.fleet.controller.status = "сервер работает".into();
                    self.fleet.controller.address = address;
                    if self.fleet.controller.lab_pending_spawn > 0 {
                        spawn_after_events = std::mem::take(&mut self.fleet.controller.lab_pending_spawn);
                    }
                }
                FleetEvent::ServerError { message } => {
                    self.fleet.controller.status = format!("ошибка: {message}");
                    self.fleet.registry.mark_all_offline("сервер недоступен");
                    self.fleet.controller.control_pending.clear();
                    self.fleet.controller.pending_presentations.clear();
                    self.fleet.controller.chairman_states.clear();
                    self.fleet.controller.chairman_deliveries.clear();
                    self.show_control.revoke_sessions();
                    self.fleet.controller.handle = None;
                    self.fleet.controller.rx = None;
                }
                FleetEvent::ServerStopped => {
                    self.fleet.controller.status = "сервер остановлен".into();
                    self.fleet.registry.mark_all_offline("сервер остановлен");
                    self.fleet.controller.control_pending.clear();
                    self.fleet.controller.pending_presentations.clear();
                    self.fleet.controller.chairman_states.clear();
                    self.fleet.controller.chairman_deliveries.clear();
                    self.show_control.revoke_sessions();
                    self.fleet.controller.handle = None;
                    self.fleet.controller.rx = None;
                }
                FleetEvent::AgentUpsert(rec) => {
                    let was_online = self.fleet.registry.get(&rec.agent_id).is_some_and(|old| {
                        old.state == AgentConnectionState::Online
                            && old.session_id == rec.session_id
                    });
                    if self.fleet.controller.chairman_states.get(&rec.agent_id).is_some_and(|(session, _)| *session != rec.session_id) {
                        self.fleet.controller.chairman_states.remove(&rec.agent_id);
                    }
                    if self.fleet.controller.chairman_deliveries.get(&rec.agent_id).is_some_and(|pending| pending.session_id != rec.session_id) {
                        self.fleet.controller.chairman_deliveries.remove(&rec.agent_id);
                    }
                    self.show_control.authorize_session(&rec.agent_id, rec.session_id);
                    self.show_control.update_remote_capabilities(
                        &rec.agent_id,
                        rec.capabilities.slide_sync,
                        rec.capabilities.supports_chairman_control(),
                        rec.capabilities.supports_raster_show(),
                        rec.capabilities.supports_chairman_ack()
                    );
                    self.show_control.update_video_chairman_capability(
                        &rec.agent_id,
                        rec.capabilities.supports_video_chairman(),
                    );
                    self.show_control.update_slide_animation_capability(
                        &rec.agent_id,
                        rec.capabilities.supports_slide_animations(),
                    );
                    self.show_control.update_absolute_click_capability(
                        &rec.agent_id,
                        rec.capabilities.absolute_click,
                    );
                    self.show_control.update_embedded_media_capability(
                        &rec.agent_id,
                        rec.capabilities.supports_embedded_media(),
                    );
                    // Ожидание прошлой сессии не должно перекрывать фактическое
                    // состояние после reconnect; ожидания новой сессии сохраняются.
                    self.fleet.controller.pending_presentations.retain(|(agent_id, _), pending| {
                        agent_id != &rec.agent_id || pending.session_id == rec.session_id
                    });
                    let (agent_id, session_id, online, scene_capable) = (
                        rec.agent_id.clone(),
                        rec.session_id,
                        rec.state == AgentConnectionState::Online,
                        rec.capabilities.supports_scene_control(),
                    );
                    self.fleet.registry.upsert(rec);
                    if online && !was_online && scene_capable {
                        self.scene_reconcile_agent(&agent_id, session_id);
                    }
                }
                FleetEvent::AgentActivity { agent_id, session_id, heartbeat } => {
                    self.show_control.authorize_session(&agent_id, session_id);
                    self.fleet.registry.apply_activity(&agent_id, session_id, heartbeat);
                }
                FleetEvent::AgentOffline { agent_id, session_id, error } => {
                    self.fleet.registry.offline(&agent_id, session_id, &error);
                    self.fleet.controller.control_pending.remove(&format!("disconnect:{agent_id}"));
                    if let Some(status) = self.fleet.controller.presentations.get_mut(&agent_id) {
                        status.confirmed = false;
                    }
                    for ((id, _), pending) in self.fleet.controller.pending_presentations.iter_mut() {
                        if id == &agent_id && pending.session_id == session_id {
                            pending.error.get_or_insert_with(|| "соединение прервано до подтверждения".into());
                        }
                    }
                    self.show_control.on_offline(&agent_id, session_id);
                    self.fleet.controller.chairman_states.remove(&agent_id);
                    self.fleet.controller.chairman_deliveries.remove(&agent_id);
                    jlog!("[FleetController] REGISTRY_OFFLINE id={agent_id} session={session_id} reason={error}");
                }
                FleetEvent::AgentRejected { agent_id, name, address, reason, incompatible } => {
                    // История отказов остаётся только для диагностики и журнала;
                    // в основном списке агентов она не отображается.
                    self.fleet.registry.note_rejection_history(&agent_id, &name, &address, &reason);
                    let _ = incompatible;
                    jlog!("[FleetController] Отклонено подключение {agent_id}: {reason}");
                }
                FleetEvent::AgentRemoved { agent_id } => {
                    self.show_control.remove_agent(&agent_id);
                    self.fleet.registry.remove(&agent_id);
                    self.fleet.controller.selected.remove(&agent_id);
                    self.fleet.controller.presentations.remove(&agent_id);
                    self.fleet.controller.pending_presentations.retain(|(id, _), _| id != &agent_id);
                    self.fleet.controller.chairman_states.remove(&agent_id);
                    self.fleet.controller.chairman_deliveries.remove(&agent_id);
                    self.fleet.controller.control_pending.retain(|key| !key.ends_with(&format!(":{agent_id}")));
                    jlog!("[FleetController] Устройство удалено из реестра: {agent_id}");
                }
                FleetEvent::PresentationRejected { agent_id, session_id, operation_id, show_id, error } => {
                    let current = self
                        .fleet
                        .registry
                        .agents()
                        .iter()
                        .find(|a| a.agent_id == agent_id)
                        .map(|a| a.session_id);
                    if current == Some(session_id) {
                        let mut open_rejected = false;
                        let key = (agent_id.clone(), operation_id);
                        if let Some(pending) = self.fleet.controller.pending_presentations.get_mut(&key) {
                            if pending_matches(pending, session_id, operation_id, show_id) {
                                open_rejected = pending.kind == fleet::PendingPresentationKind::Open;
                                pending.accepted = false;
                                pending.error = Some(error.clone());
                            }
                        }
                        if open_rejected {
                            self.show_control.on_recovery_open_error(&agent_id, session_id, show_id, operation_id, error.clone());
                        }
                        let transition_open = self.show_control.active().is_some_and(|active| {
                            active.participants.get(&agent_id).is_some_and(|participant| {
                                participant.display_transition.as_ref().is_some_and(|transition| {
                                    transition.phase == show_coordinator::DisplayTransitionPhase::OpeningNew
                                        && transition.open_operation == operation_id
                                })
                            })
                        });
                        if transition_open {
                            self.show_control.fail_transition(&agent_id, error.clone());
                        }
                        let transition_close = self.show_control.active().is_some_and(|active| {
                            active.participants.get(&agent_id).is_some_and(|participant| {
                                participant.display_transition.as_ref().is_some_and(|transition| {
                                    transition.phase == show_coordinator::DisplayTransitionPhase::ClosingOld
                                        && transition.close_operation == operation_id
                                })
                            })
                        });
                        if transition_close {
                            self.show_control.transition_close_failed(&agent_id, error.clone());
                        }
                        self.show_control.video_command_rejected(&agent_id, operation_id, error.clone());
                        self.show_control.on_reject(&agent_id, session_id, operation_id, error.clone());
                        jlog!(
                            "[FleetController] PRESENTATION_REJECTED_UI agent={agent_id} operation={operation_id} show={show_id} reason={error}"
                        );
                    }
                }
                FleetEvent::ShowReturnRequest { agent_id, session_id, show_id, intent_seq } => {
                    match self.show_control.request_return(&agent_id, session_id, show_id, intent_seq) {
                        Ok(plan) => {
                            self.dispatch_navigation_plan(plan);
                            self.ui.status = format!("Возврат в активный показ запрошен: {agent_id}");
                        }
                        Err(error) => {
                            self.ui.status = format!("Возврат отклонён: {error}");
                            jlog!("[FleetController] SHOW_RETURN_REJECTED agent={agent_id} session={session_id} show={show_id} intent={intent_seq} reason={error}");
                        }
                    }
                }
                FleetEvent::ChairmanNavigation { agent_id, session_id, event } => {
                    let current = self
                        .fleet
                        .registry
                        .agents()
                        .iter()
                        .find(|agent| agent.agent_id == agent_id)
                        .map(|agent| agent.session_id);
                    if current == Some(session_id) {
                        let now = Instant::now();
                        let mut next = || next_presentation_id();
                        match self.show_control.on_chairman_navigation(
                            &agent_id,
                            session_id,
                            &event,
                            now,
                            &mut next
                        ) {
                            Ok(plan) => {
                                self.dispatch_navigation_plan(plan);
                                self.ui.status = format!(
                                    "Председатель: слайд {}",
                                    event.slide
                                );
                            }
                            Err(error) => {
                                jlog!(
                                    "[FleetController] CHAIRMAN_NAV_REJECTED agent={agent_id} session={session_id} show={} slide={} epoch={} seq={} reason={error}",
                                    event.show_id,
                                    event.slide,
                                    event.authority_epoch,
                                    event.sequence
                                );
                                self.ui.status = format!("Навигация председателя отклонена: {error}");
                            }
                        }
                    } else {
                        jlog!(
                            "[FleetController] STALE_CHAIRMAN_NAV agent={agent_id} session={session_id} current={current:?}"
                        );
                    }
                }
                FleetEvent::ChairmanVideoCommand { agent_id, session_id, command } => {
                    let current = self
                        .fleet
                        .registry
                        .agents()
                        .iter()
                        .find(|agent| agent.agent_id == agent_id)
                        .map(|agent| agent.session_id);
                    if current == Some(session_id) {
                        let mut next = || next_presentation_id();
                        match self.show_control.on_chairman_video_command(
                            &agent_id,
                            session_id,
                            &command,
                            &mut next
                        ) {
                            Ok(plan) => {
                                let sent = plan.video.len();
                                self.dispatch_navigation_plan(plan);
                                self.ui.status = format!(
                                    "Председатель видео: {:?}; команд отправлено: {sent}",
                                    command.control
                                );
                            }
                            Err(error) => {
                                jlog!(
                                    "[FleetController] CHAIRMAN_VIDEO_REJECTED agent={agent_id} session={session_id} show={} epoch={} seq={} reason={error}",
                                    command.show_id,
                                    command.authority_epoch,
                                    command.sequence
                                );
                                self.ui.status =
                                    format!("Команда председателя видео отклонена: {error}");
                            }
                        }
                    } else {
                        jlog!(
                            "[FleetController] STALE_CHAIRMAN_VIDEO agent={agent_id} session={session_id} current={current:?}"
                        );
                    }
                }
                FleetEvent::ChairmanMediaCommand { agent_id, session_id, command } => {
                    let current = self
                        .fleet
                        .registry
                        .agents()
                        .iter()
                        .find(|agent| agent.agent_id == agent_id)
                        .map(|agent| agent.session_id);
                    if current == Some(session_id) {
                        let mut next = || next_presentation_id();
                        match self.show_control.on_chairman_media_command(
                            &agent_id,
                            session_id,
                            &command,
                            &mut next
                        ) {
                            Ok(plan) => {
                                let sent = plan.media.len() + usize::from(plan.local_media.is_some());
                                self.dispatch_navigation_plan(plan);
                                self.ui.status = format!(
                                    "Председатель: медиа {:?}; команд отправлено: {sent}",
                                    command.control
                                );
                            }
                            Err(error) => {
                                jlog!(
                                    "[FleetController] CHAIRMAN_MEDIA_REJECTED agent={agent_id} session={session_id} show={} slide={} shape={} seq={} reason={error}",
                                    command.show_id,
                                    command.slide,
                                    command.shape_id,
                                    command.sequence
                                );
                                self.ui.status =
                                    format!("Команда медиа председателя отклонена: {error}");
                            }
                        }
                    } else {
                        jlog!(
                            "[FleetController] STALE_CHAIRMAN_MEDIA agent={agent_id} session={session_id} current={current:?}"
                        );
                    }
                }
                FleetEvent::ChairmanAuthorityDelivery { agent_id, session_id, state, result } => {
                    let current = self
                        .fleet
                        .registry
                        .agents()
                        .iter()
                        .find(|agent| agent.agent_id == agent_id)
                        .map(|agent| agent.session_id);
                    if current == Some(session_id) {
                        let now = Instant::now();
                        match &result {
                            Ok(()) => {
                                self.fleet.controller.chairman_deliveries.remove(&agent_id);
                                self.fleet.controller.chairman_states.insert(
                                    agent_id.clone(),
                                    (session_id, state.clone()),
                                );
                                self.show_control.on_chairman_authority_delivered(
                                    &agent_id,
                                    session_id,
                                    &state,
                                    &Ok(()),
                                    now
                                );
                            }
                            Err(error) => {
                                self.show_control.on_chairman_authority_delivered(
                                    &agent_id,
                                    session_id,
                                    &state,
                                    &Err(error.clone()),
                                    now
                                );
                                self.ui.status = format!("Доставка полномочий: {error}");
                                if let Some(pending) =
                                    self.fleet.controller.chairman_deliveries.get_mut(&agent_id)
                                {
                                    if pending.session_id == session_id && pending.state == state {
                                        pending.attempts = pending.attempts.saturating_add(1);
                                        pending.retry_at = now + Duration::from_millis(300);
                                    }
                                }
                                jlog!(
                                    "[FleetController] CHAIRMAN_DELIVERY_FAILED agent={agent_id} session={session_id} reason={error}"
                                );
                            }
                        }
                    }
                }
                FleetEvent::ChairmanAuthorityAck { agent_id, session_id, ack } => {
                    let current = self
                        .fleet
                        .registry
                        .agents()
                        .iter()
                        .find(|agent| agent.agent_id == agent_id)
                        .map(|agent| agent.session_id);
                    if current == Some(session_id) {
                        let now = Instant::now();
                        let mut next = || next_presentation_id();
                        match self.show_control.on_chairman_ack_reconciled(
                            &agent_id,
                            session_id,
                            &ack,
                            now,
                            &mut next
                        ) {
                            Ok((true, plan)) => {
                                if let Some(state) = &ack.state {
                                    self.fleet.controller.chairman_states.insert(
                                        agent_id.clone(),
                                        (session_id, Some(state.clone())),
                                    );
                                    self.fleet.controller.chairman_deliveries.remove(&agent_id);
                                }
                                self.dispatch_navigation_plan(plan);
                                self.ui.status =
                                    "Председатель подтвердил управление показом".into();
                            }
                            Ok((false, plan)) => {
                                self.dispatch_navigation_plan(plan);
                            }
                            Err(error) => {
                                self.ui.status = format!("Подтверждение председателя: {error}");
                            }
                        }
                        self.fleet_chairman_tick();
                    }
                }
                FleetEvent::SceneStatus {
                    agent_id,
                    session_id,
                    operation_id,
                    accepted,
                    applied,
                    scene,
                    error,
                } => {
                    self.apply_scene_status(
                        &agent_id,
                        session_id,
                        operation_id,
                        accepted,
                        applied,
                        scene,
                        error,
                    );
                }
                FleetEvent::PresentationState { agent_id, status } => {
                    let current = self
                        .fleet
                        .registry
                        .agents()
                        .iter()
                        .find(|a| a.agent_id == agent_id)
                        .map(|a| a.session_id);
                    if current == Some(status.session_id) {
                        let now = Instant::now();
                        let mut next = || next_presentation_id();
                        let navigation = self.show_control.on_status_reconciled(&agent_id, &status, now, &mut next);
                        self.dispatch_navigation_plan(navigation);
                        let pending_key = (agent_id.clone(), status.operation_id);
                        let mut resolve_pending = false;
                        if let Some(pending) = self.fleet.controller.pending_presentations.get_mut(&pending_key) {
                            if pending_matches(pending, status.session_id, status.operation_id, status.show_id) {
                                pending.accepted = true;
                                pending.error = None;
                                resolve_pending = pending_completed(pending.kind, status.phase);
                            }
                        }
                        let previous = self.fleet.controller.presentations.get(&agent_id);
                        let release_of_other = fleet::protocol::is_release_of_other_show(previous, &status);
                        if preserves_shown_state(previous, &status) {
                            // Ошибка новой операции не подменяет фактический Shown A.
                            if let Some(pending) = self.fleet.controller.pending_presentations.get_mut(&pending_key) {
                                pending.accepted = false;
                                pending.error = Some(
                                    status
                                        .error
                                        .clone()
                                        .unwrap_or_else(|| "новая операция отклонена; прежний показ сохранён".into()),
                                );
                            }
                        }
                        if release_of_other {
                            // Idle/Failed A подтверждает освобождение retired, но
                            // текущий B остаётся в snapshot и GUI.
                            jlog!(
                                "[FleetController] RELEASE_OF_OTHER_SHOW agent={agent_id} operation={} show={} current_show={}",
                                status.operation_id,
                                status.show_id,
                                previous.map_or(0, |p| p.show_id)
                            );
                        } else {
                            self.fleet.controller.presentations.insert(agent_id.clone(), status);
                        }
                        if resolve_pending {
                            self.fleet.controller.pending_presentations.remove(&pending_key);
                        }
                    } else {
                        jlog!(
                            "[FleetController] STALE_PRESENTATION_STATE agent={agent_id} session={} current={current:?}",
                            status.session_id
                        );
                    }
                }
                FleetEvent::ControlResult { op_id, agent_id, action, ok, message } => {
                    jlog!("[FleetController] CONTROL_RESULT op={op_id} action={action} agent={agent_id} ok={ok}");
                    self.fleet_apply_control_result(&agent_id, &action, ok, message);
                }
                FleetEvent::CommandResult { command_id, agent_id, session_id, command, outcome, message, rtt_ms } => {
                    let text = if message.is_empty() {
                        format!("{}: {}", command.label(), outcome.label())
                    } else {
                        format!("{}: {} — {message}", command.label(), outcome.label())
                    };
                    // Результат прежней сессии не должен менять текущий статус,
                    // время активности и отображаемый результат новой команды.
                    let current = self.fleet.registry.get(&agent_id).map(|a| a.session_id);
                    let valid = session_id == 0 || current == Some(session_id);
                    if valid {
                        self.fleet.controller.results.insert(agent_id.clone(), text.clone());
                        if self.fleet.controller.results.len() > fleet::registry::MAX_KNOWN_AGENTS {
                            let known: std::collections::HashSet<String> =
                                self.fleet.registry.agents().iter().map(|a| a.agent_id.clone()).collect();
                            self.fleet.controller.results.retain(|id, _| known.contains(id));
                        }
                    }
                    self.fleet.registry.apply_result(&agent_id, session_id, command_id, &text, outcome, rtt_ms);
                }
            }
        }
        if spawn_after_events > 0 {
            self.fleet_lab_spawn(spawn_after_events);
        }
        // Авторитетная сверка: даже если ограниченная очередь событий потеряла
        // промежуточное событие, итоговый статус устройства берётся из снимка.
        let snap = self
            .fleet
            .controller
            .handle
            .as_ref()
            .map(|h| (h.snapshot(), h.finished()));
        if let Some((snap, finished)) = snap {
            self.fleet.registry.reconcile(snap.agents.into_values().collect());
            self.fleet.controller.results = snap.results;
            self.fleet.controller.presentations = snap.presentations;
            if snap.running {
                if self.fleet.controller.status != "сервер работает" {
                    jlog!("[FleetController] Состояние сервера восстановлено из снимка");
                }
                self.fleet.controller.status = "сервер работает".into();
                self.fleet.controller.address = snap.address;
            } else if !snap.server_error.is_empty() {
                self.fleet.controller.status = format!("ошибка: {}", snap.server_error);
            }
            if finished {
                self.fleet.controller.handle = None;
                self.fleet.controller.rx = None;
                if snap.server_error.is_empty() {
                    self.fleet.controller.status = "сервер остановлен".into();
                }
            }
        }
        self.fleet_recovery_tick();
        self.fleet_presentation_pending_tick();
        self.fleet_return_tick();
        self.fleet_chairman_tick();
        self.scene_reconcile_tick(Instant::now());
        if self.fleet.controller.handle.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

        let mut m = 0;
        while m < 64 {
            let ev = self.fleet.agent.rx.as_ref().and_then(|r| r.try_recv().ok());
            let Some(ev) = ev else { break };
            m += 1;
            match ev {
                AgentEvent::State { state, note } => {
                    self.fleet.agent.state = state;
                    self.fleet.agent.note = note;
                    if state == AgentLinkState::Connected {
                        self.fleet.agent.last_activity = Some(Instant::now());
                    }
                }
                AgentEvent::HeartbeatAck => {
                    // Подтверждение от сервера — доказательство, что удалённая
                    // сторона жива (в отличие от нашей отправки heartbeat).
                    self.fleet.agent.last_activity = Some(Instant::now());
                }
                AgentEvent::Activity => {
                    self.fleet.agent.last_activity = Some(Instant::now());
                }
                AgentEvent::EnrollmentTrusted { .. } => {
                    self.fleet.agent.cfg.trusted = true;
                    let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                }
                AgentEvent::TrustChanged { trusted } => {
                    self.fleet.agent.cfg.trusted = trusted;
                    let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                }
                AgentEvent::SecretRotated { secret_blob } => {
                    self.fleet.agent.cfg.agent_secret_blob = Some(secret_blob);
                    self.fleet.agent.cfg.trusted = false;
                    let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                }
                AgentEvent::RemoteStop { reason } => {
                    if reason == fleet::protocol::DisconnectReason::DeviceRemoved {
                        self.fleet.agent.cfg.trusted = false;
                        let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                    }
                    self.fleet.agent.status = reason.label().into();
                }
                AgentEvent::Identify { name } => {
                    self.fleet.agent.identify_name = if name.trim().is_empty() { "Агент".into() } else { name };
                    self.fleet.agent.identify_until = Some(Instant::now() + Duration::from_secs(4));
                }
                AgentEvent::Transfer { .. }
                | AgentEvent::TransferDone { .. }
                | AgentEvent::TransferCancelled
                | AgentEvent::TransferFailed { .. }
                | AgentEvent::CacheStats { .. } => {}
            }
        }
        if self.fleet.agent.identify_until.is_some_and(|t| Instant::now() >= t) {
            self.fleet.agent.identify_until = None;
        }
        if let Some(until) = self.fleet.agent.identify_until {
            ctx.request_repaint_after(until.saturating_duration_since(Instant::now()).min(Duration::from_secs(1)));
        }
        // Состояние Agent восстанавливается из снимка, даже если событие
        // потерялось в ограниченной очереди.
        if let Some((s, finished)) = self.fleet.agent.handle.as_ref().map(|h| (h.snapshot(), h.finished())) {
            self.fleet.agent.state = s.state;
            self.fleet.agent.note = s.note;
            self.fleet.agent.last_activity = s.last_activity;
            if self.fleet.agent.cfg.trusted != s.trusted {
                self.fleet.agent.cfg.trusted = s.trusted;
                let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
            }
            if let Some((name, until)) = s.identify {
                if until > Instant::now() {
                    self.fleet.agent.identify_name = name;
                    self.fleet.agent.identify_until = Some(until);
                }
            }
            if finished {
                self.fleet.agent.handle = None;
                self.fleet.agent.rx = None;
            }
        }
        if self.fleet.agent.handle.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    /// Флаги завершения всех Fleet-потоков: активных и уже останавливающихся.
    pub(crate) fn fleet_stop_done_flags(&self) -> Vec<(&'static str, std::sync::Arc<std::sync::atomic::AtomicBool>)> {
        let mut flags = Vec::new();
        if let Some(h) = &self.fleet.controller.handle {
            flags.push(("FleetController", h.done_flag()));
        }
        for h in &self.fleet.controller.closing {
            flags.push(("FleetController", h.done_flag()));
        }
        if let Some(h) = &self.fleet.controller.sync {
            flags.push(("FleetSync", h.done_flag()));
        }
        for flag in &self.fleet.controller.sync_closing {
            flags.push(("FleetSync", flag.clone()));
        }
        if let Some(h) = &self.fleet.agent.handle {
            flags.push(("FleetAgent", h.done_flag()));
        }
        for h in &self.fleet.agent.closing {
            flags.push(("FleetAgent", h.done_flag()));
        }
        flags
    }

    /// Остановить менеджер синхронизации и запомнить флаг фактического завершения.
    fn fleet_sync_stop(&mut self) {
        if let Some(sync) = self.fleet.controller.sync.take() {
            let done = sync.done_flag();
            self.fleet.controller.sync_closing.push(done);
            let _ = sync.stop_async();
        }
    }

    pub(crate) fn fleet_stop_all(&mut self) {
        self.fleet_sync_stop();
        if let Some(h) = self.fleet.controller.handle.take() {
            h.stop();
            for r in h.drain_control_results() {
                self.fleet_apply_control_result(&r.agent_id, &r.action, r.ok, r.message);
            }
        }
        self.fleet.controller.rx = None;
        if let Some(h) = self.fleet.agent.handle.take() {
            h.stop();
        }
        self.fleet.agent.rx = None;
    }

    /// Опубликовать актуальный набор материалов Controller менеджеру синхронизации.
    /// Списки презентаций и аудио остаются единственным источником истины.
    pub(crate) fn fleet_publish_materials(&mut self) {
        let Some(sync) = &self.fleet.controller.sync else { return };
        let mut materials: Vec<fleet::sync::MaterialSource> = Vec::new();
        for it in &self.session.items {
            let Some(name) = material_name(&it.name, &it.src) else { continue };
            materials.push(fleet::sync::MaterialSource {
                key: format!("i:{}", it.id),
                name,
                path: it.src.clone(),
            });
        }
        for t in &self.player.engine.tracks {
            let Some(name) = material_name(&t.name, &t.src) else { continue };
            materials.push(fleet::sync::MaterialSource {
                key: format!("a:{}", t.id),
                name,
                path: t.src.clone(),
            });
        }
        if materials != self.fleet_last_materials {
            sync.set_materials(materials.clone());
            self.fleet_last_materials = materials;
        }
    }

    /// Компактное верхнее уведомление об ошибках передачи и повторная отправка
    /// только неудачных материалов. Обычный прогресс ошибкой не считается.
    pub(crate) fn fleet_sync_notice(&mut self, ui: &mut egui::Ui) {
        let Some(sync) = &self.fleet.controller.sync else { return };
        let snap = sync.snapshot();
        let failed_files = snap
            .files
            .values()
            .filter(|s| s.failed > 0 || s.local_error)
            .count();
        if failed_files == 0 {
            if snap.unsupported_agents > 0 {
                ui.label(
                    RichText::new(format!(
                        "{} не поддерживают передачу файлов (старая сборка Agent)",
                        devices_phrase(snap.unsupported_agents)
                    ))
                    .size(11.0)
                    .color(INSERT),
                );
                ui.add_space(2.0);
            }
            return;
        }
        egui::Frame::new()
            .fill(egui::Color32::from_rgb(82, 32, 32))
            .stroke(egui::Stroke::new(1.0_f32, RED))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let text = if snap.error_agents > 0 {
                        format!(
                            "Не удалось передать {} на {}",
                            files_phrase(failed_files),
                            devices_phrase(snap.error_agents)
                        )
                    } else {
                        format!("Не удалось подготовить {} к отправке", files_phrase(failed_files))
                    };
                    ui.label(RichText::new(text).size(12.0).color(egui::Color32::WHITE))
                        .on_hover_text(
                            "Подробные причины — в журнале. Повторная отправка затрагивает \
                             только неудачные материалы и не дублирует активные передачи.",
                        );
                    if btn(ui, "Отправить повторно", RED).clicked() {
                        sync.retry();
                    }
                });
            });
        ui.add_space(4.0);
    }

    // ------------------------------------------------------------ Controller

    pub(crate) fn fleet_controller_start(&mut self, ctx: &egui::Context) {
        if self.recovery_prompt.is_some() || self.recovery_load_error.is_some() {
            self.ui.status =
                "Сначала продолжите или завершите обнаруженное незавершённое мероприятие".into();
            return;
        }
        self.fleet.controller.closing.retain(|h| !h.finished());
        self.fleet
            .controller
            .sync_closing
            .retain(|f| !f.load(std::sync::atomic::Ordering::SeqCst));
        if self.fleet.controller.handle.is_some() {
            return;
        }
        if !self.fleet.controller.closing.is_empty() || !self.fleet.controller.sync_closing.is_empty() {
            self.fleet.controller.status = "дождитесь остановки предыдущего сервера".into();
            return;
        }
        if self.fleet.controller.port_ok().is_err() {
            self.fleet.controller.status = self.fleet.controller.port_ok().unwrap_err();
            return;
        }
        let Some(identity) = self.fleet.controller.identity.clone() else {
            self.fleet.controller.status = if self.fleet.controller.identity_error.is_empty() {
                "TLS-идентичность Controller не готова".into()
            } else {
                format!("TLS-идентичность: {}", self.fleet.controller.identity_error)
            };
            return;
        };
        let Some(security) = self.fleet.controller.security.clone() else {
            self.fleet.controller.status = if self.fleet.controller.security_error.is_empty() {
                "реестр доверия не загружен".into()
            } else {
                format!("реестр доверия: {}", self.fleet.controller.security_error)
            };
            return;
        };
        // Лабораторный профиль всегда слушает loopback, даже если в файле
        // осталось пустое значение от ранней сборки. Обычный Controller не
        // затрагивается.
        if profile::is_lab() && self.mode == fleet::AppMode::Controller {
            self.fleet.controller.cfg.listen = "127.0.0.1".into();
        }
        self.fleet.cfg.controller = self.fleet.controller.cfg.clone();
        if let Err(e) = self.fleet.save_section(fleet::config::FleetSection::Controller) {
            self.fleet.controller.status = format!("настройки не сохранены: {e}");
            return;
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(fleet::controller::EVENT_QUEUE);
        let c = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c.request_repaint());
        self.fleet.registry.clear();
        self.fleet.controller.results.clear();
        self.fleet.controller.selected.clear();
        let sync = fleet::sync::Handle::start_with_limits(
            wake.clone(),
            self.fleet.controller.cfg.max_parallel_transfers,
            self.fleet.controller.cfg.transfer_rate_limit_mbit,
        );
        let sync_tx = sync.sender();
        self.fleet.controller.sync = Some(sync);
        self.raster.reset_transport();
        self.fleet.controller.handle = Some(fleet::controller::start_with_sync(
            self.fleet.controller.cfg.clone(),
            identity,
            security,
            tx,
            wake,
            Some(sync_tx),
        ));
        self.fleet.controller.rx = Some(rx);
        self.fleet.controller.status = "запуск WSS-сервера…".into();
        // Списки Controller — источник истины; менеджер сразу получает их.
        self.fleet_last_materials.clear();
        self.fleet_publish_materials();
        jlog!("[FleetController] Оператор запустил WSS-сервер");
    }

    pub(crate) fn fleet_controller_stop(&mut self) {
        self.fleet_sync_stop();
        if let Some(h) = self.fleet.controller.handle.take() {
            h.stop();
            for r in h.drain_control_results() {
                self.fleet_apply_control_result(&r.agent_id, &r.action, r.ok, r.message);
            }
            self.fleet.controller.closing.push(h);
        }
        self.fleet.controller.rx = None;
        self.fleet.registry.clear();
        self.fleet.controller.status = "остановка сервера…".into();
        jlog!("[FleetController] Оператор остановил сервер");
    }

    pub(crate) fn fleet_send(&mut self, agents: Vec<String>, command: FleetCommand) {
        if agents.is_empty() {
            self.fleet.controller.status = "не выбрано ни одного агента".into();
            return;
        }
        let Some(h) = &self.fleet.controller.handle else {
            self.fleet.controller.status = "сервер не запущен".into();
            return;
        };
        for id in &agents {
            self.fleet.controller.results.insert(id.clone(), "отправлено…".into());
        }
        match h.send_command(agents, command) {
            Ok(()) => {}
            Err(e) => self.fleet.controller.status = format!("команда не отправлена: {e}"),
        }
    }

    // ---------------------------------------------------------- 7.4 recovery

    /// Загрузить сохранённое мероприятие. До решения оператора команды не
    /// отправляются. Повреждённый файл не удаляется автоматически.
    pub(crate) fn fleet_recovery_load_prompt(&mut self) {
        let path = self.active_show_store.path().to_path_buf();
        if self.active_show_store.write_disabled() {
            self.recovery_load_error = self
                .active_show_store
                .last_error()
                .map(|error| format!("состояние недоступно: {error}"))
                .or_else(|| Some("состояние используется другим Controller".into()));
            self.recovery_enabled = false;
            return;
        }
        match fleet::recovery::load(&path) {
            fleet::recovery::LoadOutcome::Missing => {
                self.recovery_enabled = true;
            }
            fleet::recovery::LoadOutcome::Loaded(saved) => {
                self.recovery_material_source = saved.material.source.clone();
                self.recovery_material_item_id = saved.material.item_id;
                self.recovery_prompt = Some(*saved);
                self.recovery_enabled = false;
            }
            fleet::recovery::LoadOutcome::Completed => {
                let _ = self.active_show_store.clear_completed();
                self.recovery_enabled = true;
            }
            fleet::recovery::LoadOutcome::Unsupported(version) => {
                self.recovery_load_error = Some(format!(
                    "Файл состояния создан другой версией (формат {version}); восстановление не выполнено"
                ));
                self.recovery_enabled = false;
            }
            fleet::recovery::LoadOutcome::Invalid(error) => {
                self.recovery_load_error = Some(format!(
                    "Не удалось прочитать состояние мероприятия: {error}"
                ));
                self.recovery_enabled = false;
            }
        }
    }

    fn fleet_recovery_item_by_saved(
        &self,
        material: &fleet::recovery::SavedMaterial
    ) -> Option<&Item> {
        if let Some(id) = material.item_id {
            if let Some(item) = self.session.items.iter().find(|item| item.id == id) {
                let same_name = material_name(&item.name, &item.src).as_deref()
                    == Some(material.name.as_str())
                    || item.src.file_name().and_then(|name| name.to_str())
                        == Some(material.name.as_str());
                if same_name {
                    return Some(item);
                }
            }
        }
        self.session.items.iter().find(|item| {
            material_name(&item.name, &item.src).as_deref() == Some(material.name.as_str())
                || item.src.file_name().and_then(|name| name.to_str())
                    == Some(material.name.as_str())
        })
    }

    fn fleet_recovery_item_for(&self, material: &fleet::protocol::FileMeta) -> Option<&Item> {
        if let Some(id) = self.active_material_item_id() {
            if let Some(item) = self.session.items.iter().find(|item| item.id == id) {
                return Some(item);
            }
        }
        self.session
            .items
            .iter()
            .find(|item| {
                material_name(&item.name, &item.src).as_deref() == Some(material.name.as_str())
            })
    }

    fn fleet_recovery_material_state(
        &self,
        material: &fleet::recovery::SavedMaterial
    ) -> String {
        let Some(path) = self
            .fleet_recovery_item_by_saved(material)
            .map(|item| item.src.clone())
            .or_else(|| material.source_path())
        else {
            return "локальный источник неизвестен; удалённые показы могут продолжиться из кэша Agent"
                .into();
        };
        match std::fs::metadata(&path) {
            Ok(meta) if meta.len() == material.size => {
                "источник найден, размер совпадает; SHA-256 проверяется при продолжении".into()
            }
            Ok(meta) => format!(
                "источник изменён: размер {} вместо {}; локальный показ не будет открыт",
                meta.len(),
                material.size
            ),
            Err(_) => "источник не найден; локальный показ не будет открыт".into()
        }
    }

    fn fleet_recovery_snapshot(
        &self,
        force_closing: bool
    ) -> Option<fleet::recovery::SavedActiveShow> {
        let Some(active) = self.show_control.active() else {
            return self.fleet_cleanup_snapshot();
        };
        let kind = active
            .kind
            .or_else(|| crate::material::MaterialKind::from_name(&active.material.name))?;
        if !matches!(
            kind,
            crate::material::MaterialKind::PowerPoint
                | crate::material::MaterialKind::Pdf
                | crate::material::MaterialKind::Image
                | crate::material::MaterialKind::Video
        ) {
            return None;
        }
        let item = self.fleet_recovery_item_for(&active.material);
        let total = if kind == crate::material::MaterialKind::Video {
            None
        } else {
            active
                .total_slides
                .or_else(|| {
                    item.and_then(|item| u32::try_from(item.pages).ok().filter(|pages| *pages > 0))
                })
                .or(if kind == crate::material::MaterialKind::Image {
                    Some(1)
                } else {
                    None
                })
        };
        let position = match active.target_slide {
            crate::material::ShowPosition::Indexed(slide) => Some(slide.max(1)),
            crate::material::ShowPosition::Single
            | crate::material::ShowPosition::NotApplicable => None
        };
        let saved_started = self.show_control.started_elapsed(Instant::now()).map(|elapsed| {
            fleet::recovery::now_unix_ms()
                .saturating_sub(elapsed.as_millis().min(u128::from(u64::MAX)) as u64)
        });
        let material = fleet::recovery::SavedMaterial {
            sha256: active.material.sha256.clone(),
            size: active.material.size,
            name: active.material.name.clone(),
            kind,
            source: item
                .map(|item| item.src.to_string_lossy().into_owned())
                .or_else(|| self.recovery_material_source.clone()),
            item_id: item.map(|item| item.id).or(self.recovery_material_item_id)
        };
        let participants: Vec<fleet::recovery::SavedParticipant> = active
            .participants
            .values()
            .map(|participant| fleet::recovery::SavedParticipant {
                agent_id: participant.agent_id.clone(),
                show_id: participant.show_id,
                display_mode: participant.display_mode,
                locally_closed: participant.locally_closed,
                muted: (kind == crate::material::MaterialKind::Video)
                    .then_some(participant.video.desired_muted)
            })
            .collect();
        if participants.is_empty() {
            return None;
        }
        let retired: Vec<fleet::recovery::SavedRetired> = self
            .show_control
            .retired()
            .filter_map(|retired| {
                let kind = crate::material::MaterialKind::from_name(&retired.material.name)?;
                if !matches!(
                    kind,
                    crate::material::MaterialKind::PowerPoint
                        | crate::material::MaterialKind::Pdf
                        | crate::material::MaterialKind::Image
                        | crate::material::MaterialKind::Video
                ) {
                    return None;
                }
                Some(fleet::recovery::SavedRetired {
                    agent_id: retired.participant.agent_id.clone(),
                    show_id: retired.participant.show_id,
                    material: fleet::recovery::SavedMaterial {
                        sha256: retired.material.sha256.clone(),
                        size: retired.material.size,
                        name: retired.material.name.clone(),
                        kind,
                        source: None,
                        item_id: None
                    }
                })
            })
            .collect();
        Some(fleet::recovery::SavedActiveShow {
            version: fleet::recovery::STATE_VERSION,
            phase: if force_closing || active.closing {
                fleet::recovery::SavedPhase::Closing
            } else {
                fleet::recovery::SavedPhase::Active
            },
            group_id: active.group_id,
            material,
            position,
            single: kind == crate::material::MaterialKind::Image,
            total,
            click_index: active.target_click.or(active.restore_click),
            click_count: active.target_click_count,
            participants,
            retired,
            started_at_unix_ms: saved_started,
            saved_at_unix_ms: fleet::recovery::now_unix_ms(),
            chairman_appointment: self
                .show_control
                .chairman_appointment()
                .map(str::to_string)
                .or_else(|| self.recovery_chairman_hint.clone())
        })
    }

    /// 7.6.3: после принудительного завершения мероприятия в памяти остаются
    /// retired-показы. Для них сохраняется отдельная запись Cleanup: она не
    /// восстанавливает показ, а только позволяет отправить Close известным
    /// show_id после перезапуска Controller.
    fn fleet_cleanup_snapshot(&self) -> Option<fleet::recovery::SavedActiveShow> {
        let retired: Vec<fleet::recovery::SavedRetired> = self
            .show_control
            .retired()
            .filter_map(|retired| {
                let kind = crate::material::MaterialKind::from_name(&retired.material.name)?;
                if !matches!(
                    kind,
                    crate::material::MaterialKind::PowerPoint
                        | crate::material::MaterialKind::Pdf
                        | crate::material::MaterialKind::Image
                        | crate::material::MaterialKind::Video
                ) || retired.participant.agent_id == show_coordinator::LOCAL_TARGET
                {
                    return None;
                }
                Some(fleet::recovery::SavedRetired {
                    agent_id: retired.participant.agent_id.clone(),
                    show_id: retired.participant.show_id,
                    material: fleet::recovery::SavedMaterial {
                        sha256: retired.material.sha256.clone(),
                        size: retired.material.size,
                        name: retired.material.name.clone(),
                        kind,
                        source: None,
                        item_id: None
                    }
                })
            })
            .collect();
        if retired.is_empty() {
            return None;
        }
        let group_id = retired.iter().map(|retired| retired.show_id).max().unwrap_or(1);
        Some(fleet::recovery::SavedActiveShow {
            version: fleet::recovery::STATE_VERSION,
            phase: fleet::recovery::SavedPhase::Cleanup,
            group_id,
            material: retired[0].material.clone(),
            position: None,
            single: false,
            total: None,
            click_index: None,
            click_count: None,
            participants: Vec::new(),
            retired,
            started_at_unix_ms: None,
            saved_at_unix_ms: fleet::recovery::now_unix_ms(),
            chairman_appointment: None
        })
    }

    /// Критическое сохранение до отправки Open/Close. `Ok(())` означает, что
    /// байты уже на диске; вызывающий код обязан отменить команды при ошибке.
    pub(crate) fn fleet_recovery_save_critical(
        &mut self,
        force_closing: bool
    ) -> Result<(), String> {
        if self.recovery_prompt.is_some() {
            return Err("решение о восстановлении ещё не принято".into());
        }
        if !self.recovery_enabled {
            return if self.recovery_load_error.is_some() {
                Err("сохранение состояния восстановления недоступно".into())
            } else {
                // Восстановление не инициализировано (например, в тестах):
                // отдельного сохранения нет, команды можно выполнять.
                Ok(())
            };
        }
        if let Some(snapshot) = self.fleet_recovery_snapshot(force_closing) {
            self.active_show_store.request_critical(&snapshot)
        } else if self.show_control.active().is_none() && self.active_show_store.tracking() {
            self.active_show_store.clear_completed()
        } else {
            Err("нет активного мероприятия для сохранения".into())
        }
    }

    pub(crate) fn fleet_recovery_flush(&mut self) {
        if !self.recovery_enabled || self.recovery_prompt.is_some() {
            return;
        }
        if let Some(snapshot) = self.fleet_recovery_snapshot(self.recovery_finish_pending) {
            let _ = self.active_show_store.flush(Some(&snapshot));
        } else if self.show_control.active().is_none() && self.active_show_store.tracking() {
            let _ = self.active_show_store.clear_completed();
        } else {
            let _ = self.active_show_store.flush(None);
        }
    }

    pub(crate) fn fleet_recovery_discard(&mut self) {
        if self.active_show_store.write_disabled() {
            self.ui.status =
                "Состояние занято другим экземпляром Controller; очистка не выполнена".into();
            return;
        }
        let _ = self.active_show_store.clear_completed();
        self.recovery_prompt = None;
        self.recovery_load_error = None;
        self.recovery_enabled = true;
        self.recovery_finish_pending = false;
        self.recovery_local_pending = None;
        self.recovery_local_hold = false;
        self.recovery_local_seek = None;
        self.recovery_source_error = None;
        self.recovery_chairman_hint = None;
        self.recovery_material_source = None;
        self.recovery_material_item_id = None;
        self.ui.status = "Сохранённое состояние мероприятия очищено".into();
    }

    /// 7.6.3: восстановить только обязательства закрытия, не создавая активное
    /// мероприятие. Повторная авторизация Agent обновит retired-сессии и
    /// позволит отправить Close конкретным show_id.
    fn fleet_recovery_continue_cleanup(&mut self, saved: fleet::recovery::SavedActiveShow) {
        let pending = saved.retired.len();
        // Старые show_id не должны быть переиспользованы новым мероприятием
        // даже после отката системного времени.
        let max_id = saved
            .group_id
            .max(saved.retired.iter().map(|retired| retired.show_id).max().unwrap_or(0));
        reserve_presentation_id_above(max_id);
        for retired in &saved.retired {
            self.show_control.restore_retired_show(
                &retired.agent_id,
                retired.show_id,
                retired.material.file_meta()
            );
        }
        self.recovery_enabled = true;
        self.recovery_finish_pending = false;
        self.recovery_load_error = None;
        self.recovery_material_source = None;
        self.recovery_material_item_id = None;
        self.recovery_chairman_hint = None;
        self.recovery_local_hold = false;
        self.recovery_local_pending = None;
        self.recovery_local_seek = None;
        self.ui.status = format!(
            "Мероприятие завершено; закрытие прежних показов: {pending} (ожидается подтверждение)"
        );
        for record in self.fleet.registry.agents().to_vec() {
            if record.state == AgentConnectionState::Online {
                self.show_control.authorize_session(&record.agent_id, record.session_id);
            }
        }
        let _ = self.fleet_recovery_flush();
        self.fleet_recovery_tick();
    }

    /// Восстановить желаемую группу в существующем ShowCoordinator. Никакие
    /// Open/GoTo здесь не отправляются: статусы придут после авторизации Agent.
    pub(crate) fn fleet_recovery_continue(&mut self, finish: bool) {
        let Some(saved) = self.recovery_prompt.take() else { return };
        if saved.is_cleanup() {
            self.fleet_recovery_continue_cleanup(saved);
            return;
        }
        let max_id = saved
            .group_id
            .max(saved.participants.iter().map(|p| p.show_id).max().unwrap_or(0))
            .max(saved.retired.iter().map(|r| r.show_id).max().unwrap_or(0));
        reserve_presentation_id_above(max_id);
        let item = self.fleet_recovery_item_by_saved(&saved.material);
        let item_info = item.map(|item| {
            (
                item.id,
                item.src.clone(),
                u32::try_from(item.pages).ok().filter(|pages| *pages > 0)
            )
        });
        let local_saved = saved
            .participants
            .iter()
            .find(|participant| participant.agent_id == show_coordinator::LOCAL_TARGET)
            .cloned();
        let local_show_id = local_saved.as_ref().map(|_| next_presentation_id());
        let mut seeds = Vec::with_capacity(saved.participants.len());
        let mut modes = std::collections::BTreeMap::new();
        for participant in &saved.participants {
            let local = participant.agent_id == show_coordinator::LOCAL_TARGET;
            let show_id = if local {
                local_show_id.unwrap_or(participant.show_id)
            } else {
                participant.show_id
            };
            let capabilities = self
                .fleet
                .registry
                .get(&participant.agent_id)
                .map(|record| record.capabilities.clone());
            seeds.push(show_coordinator::ParticipantSeed {
                agent_id: participant.agent_id.clone(),
                session_id: 0,
                show_id,
                slide_sync: capabilities
                    .as_ref()
                    .is_none_or(|capabilities| capabilities.slide_sync),
                chairman_control: capabilities
                    .as_ref()
                    .is_some_and(|capabilities| capabilities.supports_chairman_control()),
                raster_show: participant.display_mode == crate::material::DisplayMode::Raster,
                chairman_ack: capabilities
                    .as_ref()
                    .is_some_and(|capabilities| capabilities.supports_chairman_ack())
            });
            if !local {
                modes.insert(participant.agent_id.clone(), participant.display_mode);
            }
        }
        let closing = finish || saved.is_closing();
        self.show_control.start_with_modes(
            saved.group_id,
            saved.material.file_meta(),
            seeds,
            &modes
        );
        for participant in &saved.participants {
            let local = participant.agent_id == show_coordinator::LOCAL_TARGET;
            let show_id = if local {
                local_show_id.unwrap_or(participant.show_id)
            } else {
                participant.show_id
            };
            self.show_control.restore_participant(
                &participant.agent_id,
                show_id,
                participant.locally_closed
            );
            if saved.material.kind == crate::material::MaterialKind::Video {
                self.show_control.restore_video_desired_mute(
                    &participant.agent_id,
                    participant.muted
                );
            }
        }
        for retired in &saved.retired {
            self.show_control.restore_retired_show(
                &retired.agent_id,
                retired.show_id,
                retired.material.file_meta()
            );
        }
        let total = saved
            .total
            .or_else(|| item_info.as_ref().and_then(|(_, _, pages)| *pages));
        let elapsed = saved.started_at_unix_ms.map(|started| {
            Duration::from_millis(
                fleet::recovery::now_unix_ms()
                    .saturating_sub(started)
                    .min(u64::MAX)
            )
        });
        self.show_control.restore_active_state_elapsed_click(
            saved.show_position(),
            total,
            elapsed.map(|_| Instant::now()),
            elapsed,
            closing,
            saved.click_index,
            saved.click_count
        );
        self.recovery_chairman_hint = saved.chairman_appointment.clone();
        self.recovery_material_source = saved.material.source.clone();
        self.recovery_material_item_id = saved.material.item_id;
        self.recovery_finish_pending = closing;
        self.recovery_source_error = None;
        self.recovery_local_hold = false;
        self.recovery_local_pending = None;
        self.recovery_local_seek = None;
        if let (Some(local), Some((item_id, path, _))) = (&local_saved, &item_info) {
            if !local.locally_closed && !closing {
                let size_ok = std::fs::metadata(path)
                    .is_ok_and(|meta| meta.len() == saved.material.size);
                if !size_ok {
                    self.recovery_local_hold = true;
                    self.recovery_source_error = Some(format!(
                        "Локальный источник материала изменён или отсутствует ({}). \
                         Удалённые показы продолжаются, локальный не открывается.",
                        saved.material.name
                    ));
                } else {
                    self.recovery_local_hold = true;
                    self.recovery_local_pending = Some(RecoveryLocalOpen {
                        item_id: *item_id,
                        show_id: local_show_id.unwrap_or(local.show_id),
                        sha256: saved.material.sha256.clone(),
                        target: saved.position.unwrap_or(1).max(1)
                    });
                    self.recovery_local_seek =
                        (saved.position.unwrap_or(1) > 1).then_some(saved.position.unwrap_or(1));
                }
            }
        }
        if local_saved
            .as_ref()
            .is_some_and(|local| !local.locally_closed)
            && !closing
            && item_info.is_none()
        {
            self.recovery_local_hold = true;
            self.recovery_source_error = Some(format!(
                "Локальный материал «{}» не найден в списке; удалённые показы продолжаются, локальный не открывается.",
                saved.material.name
            ));
        }
        if let Some((item_id, path, _)) = &item_info {
            self.recovery_material_item_id = Some(*item_id);
            self.recovery_material_source = Some(path.to_string_lossy().into_owned());
            if saved.material.kind == crate::material::MaterialKind::Video {
                self.preview_group_source = None;
                self.preview_material_error = None;
                self.preview_selected = None;
            } else {
                self.preview_group_source = Some(PreviewGroupSource {
                    sha256: saved.material.sha256.clone(),
                    name: saved.material.name.clone(),
                    path: path.clone()
                });
                self.preview_material_error = None;
                self.preview_selected = None;
                self.preview_select_item(*item_id);
            }
            self.ui.selected = Some(*item_id);
            if saved.material.kind == crate::material::MaterialKind::PowerPoint
                && self.show_control.active().is_some_and(|active| {
                    active.participants.values().any(|participant| {
                        participant.display_mode == crate::material::DisplayMode::Raster
                    })
                })
            {
                self.raster.prepare_all(*item_id);
            }
        }
        self.recovery_enabled = true;
        self.recovery_prompt = None;
        self.recovery_load_error = None;
        // Если сервер уже был запущен до решения (например, из CLI), текущие
        // авторизованные сессии должны быть привязаны к восстановленной группе.
        for record in self.fleet.registry.agents().to_vec() {
            if record.state == AgentConnectionState::Online {
                self.show_control.authorize_session(&record.agent_id, record.session_id);
                self.show_control.update_remote_capabilities(
                    &record.agent_id,
                    record.capabilities.slide_sync,
                    record.capabilities.supports_chairman_control(),
                    record.capabilities.supports_raster_show(),
                    record.capabilities.supports_chairman_ack()
                );
                self.show_control.update_video_chairman_capability(
                    &record.agent_id,
                    record.capabilities.supports_video_chairman(),
                );
                self.show_control.update_slide_animation_capability(
                    &record.agent_id,
                    record.capabilities.supports_slide_animations(),
                );
                self.show_control.update_absolute_click_capability(
                    &record.agent_id,
                    record.capabilities.absolute_click,
                );
                self.show_control.update_embedded_media_capability(
                    &record.agent_id,
                    record.capabilities.supports_embedded_media(),
                );
            }
        }
        let save_error = self.fleet_recovery_save_critical(closing).err();
        if save_error.is_none()
            && !closing
            && local_saved.is_none()
            && !saved.participants.is_empty()
            && saved.material.kind == crate::material::MaterialKind::PowerPoint
        {
            if let Some((item_id, _, _)) = &item_info {
                // 8.10 FIX: Controller не был participant, но операторский
                // runtime является частью восстановленного мероприятия.
                self.operator_ppt_group = Some(saved.group_id);
                self.operator_ppt_item = Some(*item_id);
                self.operator_ppt_runtime_windowed = None;
                self.act(Cmd::Open { id: *item_id });
            }
        }
        let suffix = save_error
            .as_ref()
            .map(|error| format!("; ошибка сохранения: {error}"))
            .unwrap_or_default();
        self.ui.status = if closing {
            format!("Восстановлено завершение прежнего мероприятия; ожидание Agent{suffix}")
        } else if self.fleet.controller.handle.is_some() {
            format!("Мероприятие восстановлено; согласование с Agent{suffix}")
        } else {
            format!("Мероприятие восстановлено; запустите Fleet-сервер для согласования{suffix}")
        };
        jlog!(
            "[FleetRecovery] RESTORED group={} material={} participants={} closing={closing} local={}",
            saved.group_id,
            saved.material.name,
            saved.participants.len(),
            local_saved.is_some()
        );
    }

    fn fleet_recovery_try_local(&mut self, pending: &RecoveryLocalOpen, now: Instant) -> bool {
        if let Some(show) = &self.session.show {
            if show.id != pending.item_id || show.gen != pending.show_id {
                self.recovery_source_error = Some(
                    "Локальный показ занят другим материалом; восстановление локального участия пропущено"
                        .into()
                );
                self.recovery_local_pending = None;
                self.recovery_local_hold = false;
                return true;
            }
            self.recovery_local_pending = None;
            self.recovery_local_hold = false;
            return true;
        }
        let Some(path) = self
            .session
            .items
            .iter()
            .find(|item| item.id == pending.item_id)
            .map(|item| item.src.clone())
        else {
            self.recovery_source_error =
                Some("Локальный материал исчез из списка; показ не открывается".into());
            self.recovery_local_pending = None;
            self.recovery_local_hold = false;
            return true;
        };
        let video_restore = self
            .show_control
            .active()
            .and_then(|active| active.kind)
            == Some(crate::material::MaterialKind::Video);
        if video_restore {
            let hash = crate::fleet::transfer::sha256_file_cancellable(
                &path,
                &std::sync::atomic::AtomicBool::new(false)
            );
            if !hash.is_ok_and(|hash| hash.eq_ignore_ascii_case(&pending.sha256)) {
                self.recovery_source_error = Some(
                    "SHA-256 видеофайла изменился; локальный показ не открывается, удалённые показы сохранены"
                        .into()
                );
                self.recovery_local_pending = None;
                self.recovery_local_hold = true;
                return true;
            }
        } else if let Some(verified) = &self.preview_verified {
            if verified.source_path != path {
                return false;
            }
            if !verified.sha256.eq_ignore_ascii_case(&pending.sha256) {
                self.recovery_source_error = Some(
                    "SHA-256 источника изменился; локальный показ не открывается, удалённые показы сохранены"
                        .into()
                );
                self.recovery_local_pending = None;
                self.recovery_local_hold = true;
                return true;
            }
        } else {
            if let Some(error) = self.preview_material_error.as_deref() {
                self.recovery_source_error =
                    Some(format!("Не удалось проверить локальный источник: {error}"));
                self.recovery_local_pending = None;
                self.recovery_local_hold = true;
                return true;
            }
            return false;
        }
        if !self
            .session
            .items
            .iter()
            .find(|item| item.id == pending.item_id)
            .is_some_and(|item| matches!(item.status, Status::Ready))
        {
            return false;
        }
        let show_id = if pending.show_id > self.session.show_gen {
            pending.show_id
        } else {
            next_presentation_id()
        };
        if show_id != pending.show_id {
            self.show_control.set_local_show_id(show_id);
        }
        self.session.show_gen = show_id.saturating_sub(1);
        self.act(Cmd::Open { id: pending.item_id });
        if self.session.show.as_ref().is_some_and(|show| show.gen == show_id) {
            let pages = self
                .session
                .items
                .iter()
                .find(|item| item.id == pending.item_id)
                .map(|item| item.pages.max(1) as u32);
            self.show_control.on_local_position(
                show_id,
                fleet::protocol::PresentationPhase::Preparing,
                None,
                pages,
                now
            );
            self.recovery_local_pending = None;
            self.recovery_local_hold = false;
            if pending.target > 1 {
                self.recovery_local_seek = Some(pending.target);
            }
            self.ui.status = "Локальный показ восстанавливается".into();
        } else {
            self.recovery_source_error =
                Some("Не удалось открыть локальный показ после восстановления".into());
            self.recovery_local_pending = None;
            self.recovery_local_hold = false;
        }
        true
    }

    pub(crate) fn fleet_recovery_state_tick(&mut self, now: Instant) {
        self.active_show_store.tick(now);
        let stage88_local = self.show_control.restore_result(show_coordinator::LOCAL_TARGET)
            .is_some_and(|result| result.outcome == show_coordinator::RestoreOutcome::InProgress);
        if (!self.recovery_enabled && !stage88_local)
            || self.recovery_prompt.is_some()
            || self.recovery_load_error.is_some()
        {
            return;
        }
        if self.recovery_finish_pending && self.fleet.controller.handle.is_some() {
            if self.fleet_close_presentations() {
                self.recovery_finish_pending = false;
            }
        }
        if let Some(pending) = self.recovery_local_pending.clone() {
            let _ = self.fleet_recovery_try_local(&pending, now);
        }
        if let Some(target) = self.recovery_local_seek {
            let local = self.show_control.active().and_then(|active| {
                active
                    .participants
                    .get(show_coordinator::LOCAL_TARGET)
                    .map(|local| {
                        (
                            local.phase == fleet::protocol::PresentationPhase::Shown,
                            local.current_position
                        )
                    })
            });
            if let Some((shown, current)) = local {
                if shown {
                    self.recovery_local_seek = None;
                    if current != Some(crate::material::ShowPosition::Indexed(target)) {
                        self.show_go_to(target);
                    }
                }
            }
        }
        if now.duration_since(self.recovery_snapshot_at) < Duration::from_millis(250) {
            return;
        }
        self.recovery_snapshot_at = now;
        if self.show_control.active().is_some() {
            if let Some(snapshot) = self.fleet_recovery_snapshot(self.recovery_finish_pending) {
                let _ = self.active_show_store.request(&snapshot);
            }
        } else if self.show_control.retired().next().is_some() {
            if let Some(snapshot) = self.fleet_recovery_snapshot(true) {
                let _ = self.active_show_store.request(&snapshot);
            }
        } else if self.show_control.retired().next().is_none()
            && self.active_show_store.tracking()
        {
            let _ = self.active_show_store.clear_completed();
        }
    }

    fn recovery_age_label(saved_at_unix_ms: u64) -> String {
        let age = fleet::recovery::now_unix_ms().saturating_sub(saved_at_unix_ms);
        if age < 60_000 {
            "только что".into()
        } else if age < 3_600_000 {
            format!("{} мин назад", age / 60_000)
        } else if age < 86_400_000 {
            format!("{} ч назад", age / 3_600_000)
        } else {
            format!("{} дн назад", age / 86_400_000)
        }
    }

    pub(crate) fn fleet_recovery_window(&mut self, ctx: &egui::Context) {
        if self.recovery_prompt.is_none() && self.recovery_load_error.is_none() {
            return;
        }
        let mut continue_action = None;
        let mut finish_action = false;
        let mut discard_action = false;
        egui::Window::new("Незавершённое мероприятие")
            .id(egui::Id::new("fleet-recovery-window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                if let Some(error) = &self.recovery_load_error {
                    ui.label(RichText::new(error).size(13.0).color(RED));
                    ui.label(
                        RichText::new(
                            "Повреждённое состояние не будет восстановлено. Удалённые показы могут продолжать работать."
                        )
                        .size(11.0)
                        .color(ui_muted())
                    );
                    if ui.add(cbutton("Сбросить состояние", GRAY)).clicked() {
                        discard_action = true;
                    }
                    return;
                }
                let Some(saved) = &self.recovery_prompt else { return };
                if saved.is_cleanup() {
                    ui.label(
                        RichText::new("Мероприятие завершено")
                            .size(14.0)
                            .strong()
                            .color(ui_ink())
                    );
                    ui.label(
                        RichText::new(format!(
                            "Остались незакрытые прежние показы: {}. Восстановление показа не выполняется; \
                             будут отправлены Close только известным show_id.",
                            saved.retired.len()
                        ))
                        .size(11.5)
                        .color(ui_muted())
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(cbutton("Закрыть прежние показы", GRAY)).clicked() {
                            finish_action = true;
                        }
                        if ui.add(cbutton("Сбросить сведения", GRAY)).clicked() {
                            discard_action = true;
                        }
                    });
                    return;
                }
                ui.label(
                    RichText::new(format!("Материал: {}", saved.material.name))
                        .size(14.0)
                        .strong()
                        .color(ui_ink())
                );
                let position = if saved.single {
                    "изображение".to_string()
                } else {
                    format!(
                        "слайд {} из {}",
                        saved.position.unwrap_or(1),
                        saved.total.map_or_else(|| "?".into(), |total| total.to_string())
                    )
                };
                ui.label(
                    RichText::new(format!(
                        "{position} · участников: {} · сохранено {}",
                        saved.participants.len(),
                        Self::recovery_age_label(saved.saved_at_unix_ms)
                    ))
                    .size(11.5)
                    .color(ui_muted())
                );
                let material_state = self.fleet_recovery_material_state(&saved.material);
                ui.label(
                    RichText::new(material_state.clone())
                        .size(11.0)
                        .color(if material_state.starts_with("источник найден") {
                            GREEN
                        } else if material_state.contains("изменён")
                            || material_state.contains("не найден")
                        {
                            RED
                        } else {
                            GRAY
                        })
                );
                if let Some(chairman) = &saved.chairman_appointment {
                    ui.label(
                        RichText::new(format!(
                            "Сохранённое назначение председателя: {chairman} (полномочия не восстановлены)"
                        ))
                        .size(10.5)
                        .color(ui_muted())
                    );
                }
                ui.label(
                    RichText::new(if saved.is_closing() {
                        "Прежнее мероприятие уже завершалось. Продолжить закрытие известных показов?"
                    } else {
                        "Продолжить показ или завершить прежнее мероприятие?"
                    })
                    .size(11.5)
                    .color(ui_ink())
                );
                ui.horizontal_wrapped(|ui| {
                    if !saved.is_closing()
                        && ui.add(cbutton("Продолжить мероприятие", GREEN)).clicked()
                    {
                        continue_action = Some(false);
                    }
                    let finish_label = if saved.is_closing() {
                        "Продолжить закрытие"
                    } else {
                        "Завершить прежнее мероприятие"
                    };
                    if ui.add(cbutton(finish_label, GRAY)).clicked() {
                        finish_action = true;
                        continue_action = None;
                    }
                });
            });
        if discard_action {
            self.fleet_recovery_discard();
        } else if finish_action {
            self.fleet_recovery_continue(true);
        } else if let Some(finish) = continue_action {
            self.fleet_recovery_continue(finish);
        }
    }

    pub(crate) fn fleet_open_selected_presentation(&mut self) {
        if self.recovery_prompt.is_some() || self.recovery_load_error.is_some() {
            self.ui.status =
                "Сначала продолжите или завершите обнаруженное незавершённое мероприятие".into();
            return;
        }
        let Some(id) = self.ui.selected else {
            jlog!("[FleetController] LAUNCH_REJECTED reason=no_material");
            self.ui.status = "Выберите материал для удалённого показа".into();
            return;
        };
        jlog!("[FleetController] LAUNCH_REQUEST item={id}");
        self.fleet_start_presentation(id);
    }

    /// Запуск выбранного материала на выбранных устройствах. Используется
    /// основным интерфейсом и окном оператора; отдельных Open/Close команд нет.
    pub(crate) fn fleet_start_presentation(&mut self, id: u64) {
        if self.recovery_prompt.is_some() || self.recovery_load_error.is_some() {
            self.ui.status =
                "Сначала продолжите или завершите обнаруженное незавершённое мероприятие".into();
            return;
        }
        let Some(item) = self.session.items.iter().find(|it| it.id == id) else { return };
        let kind = crate::material::MaterialKind::from_name(&item.name)
            .or_else(|| crate::material::MaterialKind::from_path(&item.src));
        let Some(kind) = kind else {
            self.ui.status = "Формат материала не распознан; удалённый запуск отклонён".into();
            return;
        };
        let raster_total = u32::try_from(item.pages).unwrap_or(0).max(1);
        if !kind.has_remote_runtime() {
            self.ui.status = format!("Удалённый показ формата «{}» пока не реализован", kind.label());
            return;
        }
        let Some(snapshot) = self.fleet.controller.sync.as_ref().map(|sync| sync.snapshot()) else {
            jlog!("[FleetController] LAUNCH_REJECTED reason=no_sync");
            self.ui.status = "Сначала запустите Fleet-сервер".into();
            return;
        };
        let selected_modes: std::collections::BTreeMap<String, crate::material::DisplayMode> = self
            .fleet
            .registry
            .agents()
            .iter()
            .filter(|agent| self.show_control.selected_targets().contains(&agent.agent_id))
            .map(|agent| {
                let mode = if kind == crate::material::MaterialKind::PowerPoint {
                    self.show_control.next_display_mode(&agent.agent_id)
                } else {
                    crate::material::DisplayMode::Native
                };
                (agent.agent_id.clone(), mode)
            })
            .collect();
        let any_raster = kind == crate::material::MaterialKind::PowerPoint
            && selected_modes
                .values()
                .any(|mode| *mode == crate::material::DisplayMode::Raster);
        if any_raster {
            // Подготовка всей выбранной презентации через 7.IMG.2. Готовность
            // не объявляется полной: отсутствующие PNG продолжают готовиться,
            // а Agent ждёт конкретный слайд.
            self.raster.prepare_all(id);
            self.preview_select_item(id);
        }
        let snapshot = snapshot;
        let material = snapshot.materials.get(&format!("i:{id}"));
        let Some(file) = material.and_then(|m| m.file.clone()) else {
            jlog!("[FleetController] LAUNCH_REJECTED reason=material_hash item={id}");
            self.ui.status = "Материал ещё не подготовлен: дождитесь вычисления SHA-256".into();
            return;
        };
        let selected = self.show_control.selected_targets().clone();
        let mut seeds = Vec::new();
        let mut modes = std::collections::BTreeMap::new();
        let mut offline_seeds = std::collections::HashSet::new();
        let mut skipped = 0usize;
        let mut raster_unsupported = 0usize;
        let mut video_unsupported = 0usize;
        let mut native_unsupported = 0usize;
        for agent in self.fleet.registry.agents() {
            if !selected.contains(&agent.agent_id) {
                continue;
            }
            let mode = selected_modes
                .get(&agent.agent_id)
                .copied()
                .unwrap_or(crate::material::DisplayMode::Native);
            let ready = material.and_then(|m| m.agents.get(&agent.agent_id)).is_some_and(|s| s.ready);
            let online = agent.state == AgentConnectionState::Online;
            let existing_offline = !online && self.show_control.active().is_some_and(|active| {
                active.participants.contains_key(&agent.agent_id)
            });
            let supported = if mode == crate::material::DisplayMode::Raster {
                agent.capabilities.supports_raster_show()
            } else {
                agent.capabilities.supports_remote_show(kind)
            };
            if !supported {
                if mode == crate::material::DisplayMode::Raster {
                    raster_unsupported += 1;
                } else if kind == crate::material::MaterialKind::Video {
                    video_unsupported += 1;
                } else if kind == crate::material::MaterialKind::PowerPoint
                    && agent.capabilities.supports_raster_show()
                {
                    native_unsupported += 1;
                }
                skipped += 1;
                continue;
            }
            if (!online && !existing_offline)
                || (online && mode == crate::material::DisplayMode::Native && !ready)
            {
                skipped += 1;
                continue;
            }
            if !online {
                offline_seeds.insert(agent.agent_id.clone());
            }
            seeds.push(show_coordinator::ParticipantSeed {
                agent_id: agent.agent_id.clone(),
                session_id: agent.session_id,
                show_id: next_presentation_id(),
                slide_sync: agent.capabilities.slide_sync,
                chairman_control: agent.capabilities.supports_chairman_control(),
                raster_show: agent.capabilities.supports_raster_show(),
                chairman_ack: agent.capabilities.supports_chairman_ack(),
            });
            modes.insert(agent.agent_id.clone(), mode);
        }
        let local = self.show_control.local_selected();
        if local {
            seeds.push(show_coordinator::ParticipantSeed {
                agent_id: show_coordinator::LOCAL_TARGET.into(),
                session_id: 0,
                show_id: self.session.show_gen.saturating_add(1),
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            });
        }
        if seeds.is_empty() {
            jlog!(
                "[FleetController] LAUNCH_REJECTED reason=no_ready_agents selected={} local={} raster={any_raster}",
                selected.len(),
                local
            );
            self.ui.status = if selected.is_empty() && !local {
                "Выберите устройства на панели «Цели показа»".into()
            } else if video_unsupported > 0 {
                "Ни одно выбранное устройство не поддерживает удалённое видео".into()
            } else if raster_unsupported > 0 {
                "Ни одно выбранное устройство не поддерживает выбранный режим Raster".into()
            } else {
                "Ни одно выбранное устройство не готово к показу".into()
            };
            return;
        }
        let remote_count = seeds.iter().filter(|seed| seed.agent_id != show_coordinator::LOCAL_TARGET).count();
        if remote_count > 0 && self.fleet.controller.handle.is_none() {
            self.ui.status = "Fleet-сервер не запущен".into();
            return;
        }
        // 8.10 FIX: операторский runtime прежнего мероприятия не должен
        // пережить смену материала/новый запуск.
        if self.operator_group_runtime_gen().is_some() {
            self.close_show();
        }
        self.operator_ppt_group = None;
        self.operator_ppt_item = None;
        let group_id = next_presentation_id();
        // Прежний локальный показ закрывается только если это действительно
        // участник прежней группы, а не независимый материал.
        let old_local_group = self.local_group_runtime_gen();
        let previous_control = self.show_control.clone();
        let previous_chairman_hint = self.recovery_chairman_hint.clone();
        let previous_material_source = self.recovery_material_source.clone();
        let previous_material_item_id = self.recovery_material_item_id;
        let previous_source_error = self.recovery_source_error.clone();
        let plan = self.show_control.start_with_modes(group_id, file.clone(), seeds.clone(), &modes);
        self.scene_material_started(&seeds);
        for seed in &seeds {
            if seed.agent_id == show_coordinator::LOCAL_TARGET {
                continue;
            }
            if let Some(record) = self.fleet.registry.get(&seed.agent_id) {
                self.show_control.update_video_chairman_capability(
                    &seed.agent_id,
                    record.capabilities.supports_video_chairman(),
                );
                self.show_control.update_slide_animation_capability(
                    &seed.agent_id,
                    record.capabilities.supports_slide_animations(),
                );
                self.show_control.update_absolute_click_capability(
                    &seed.agent_id,
                    record.capabilities.absolute_click,
                );
                self.show_control.update_embedded_media_capability(
                    &seed.agent_id,
                    record.capabilities.supports_embedded_media(),
                );
            }
        }
        self.recovery_chairman_hint = None;
        self.recovery_source_error = None;
        self.recovery_material_item_id = Some(id);
        self.recovery_material_source =
            self.session.items.iter().find(|item| item.id == id)
                .map(|item| item.src.to_string_lossy().into_owned());
        if let Err(error) = self.fleet_recovery_save_critical(false) {
            // Команды ещё не отправлены. Возвращаем координатор к прежней
            // группе, чтобы неудачная запись не потеряла её и не оставила
            // новую группу без сохранённого намерения.
            self.show_control = previous_control;
            self.recovery_chairman_hint = previous_chairman_hint;
            self.recovery_material_source = previous_material_source;
            self.recovery_material_item_id = previous_material_item_id;
            self.recovery_source_error = previous_source_error;
            self.active_show_store.cancel_pending();
            let _ = self.fleet_recovery_save_critical(false);
            self.ui.status = format!(
                "Запуск отменён: не удалось сохранить состояние восстановления ({error}); прежняя группа сохранена"
            );
            jlog!("[FleetController] LAUNCH_ABORTED reason=state_save {error}");
            return;
        }
        let operator_local = kind == crate::material::MaterialKind::PowerPoint
            && !local
            && remote_count > 0;
        self.operator_ppt_group = operator_local.then_some(group_id);
        self.operator_ppt_item = operator_local.then_some(id);
        self.operator_ppt_restore = None;
        self.operator_ppt_restore_result = None;
        if operator_local {
            self.operator_ppt_runtime_windowed = None;
        }
        if kind == crate::material::MaterialKind::PowerPoint
            && self.show_control.active().is_some_and(|active| {
                active
                    .participants
                    .values()
                    .any(|participant| participant.display_mode == crate::material::DisplayMode::Raster)
            })
        {
            self.raster.prepare_all(id);
            self.preview_select_item(id);
        }
        jlog!(
            "[FleetController] GROUP_START group={group_id} seeds={} remote={} local={local} raster={}",
            seeds.len(),
            seeds.iter().filter(|seed| seed.agent_id != show_coordinator::LOCAL_TARGET).count(),
            modes.values().filter(|mode| **mode == crate::material::DisplayMode::Raster).count()
        );
        for seed in &seeds {
            if offline_seeds.contains(&seed.agent_id) {
                self.show_control.on_offline(&seed.agent_id, seed.session_id);
            }
        }
        // Предпросмотр получает идентичность материала из проверенного FileMeta.
        // Перед экспортом SHA-256 исходника перепроверяется; если исходник
        // изменился, удалённый показ продолжается без подмены предпросмотра.
        if kind == crate::material::MaterialKind::Video {
            // Видео не имеет слайдового предпросмотра; прежний источник не
            // должен попадать в подпись или запускать COM/PDF-подготовку.
            self.preview_group_source = None;
            self.preview_material_error = None;
            self.preview_selected = None;
        } else if let Some(item) = self.session.items.iter().find(|item| item.id == id) {
            self.preview_group_source = Some(crate::PreviewGroupSource {
                sha256: file.sha256.clone(),
                name: file.name.clone(),
                path: item.src.clone(),
            });
            self.preview_material_error = None;
            self.preview_selected = None;
        }
        if plan.close_local
            && old_local_group.is_some_and(|gen| self.session.show.as_ref().is_some_and(|show| show.gen == gen))
        {
            self.close_show();
        }
        let now = Instant::now();
        let close_dispatch = self.dispatch_close_targets(plan.close, now);
        let (close_sent, close_failed) = (close_dispatch.sent, close_dispatch.failed);
        let active_modes: std::collections::BTreeMap<String, crate::material::DisplayMode> = self
            .show_control
            .active()
            .map(|active| {
                active
                    .participants
                    .values()
                    .map(|participant| (participant.agent_id.clone(), participant.display_mode))
                    .collect()
            })
            .unwrap_or_default();
        let mut sent = 0usize;
        for seed in seeds.iter().filter(|seed| {
            seed.agent_id != show_coordinator::LOCAL_TARGET && !offline_seeds.contains(&seed.agent_id)
        }) {
            let operation_id = next_presentation_id();
            let mode = active_modes
                .get(&seed.agent_id)
                .copied()
                .or_else(|| modes.get(&seed.agent_id).copied())
                .unwrap_or(crate::material::DisplayMode::Native);
            let raster = mode == crate::material::DisplayMode::Raster;
            let result = self.fleet.controller.handle.as_ref().map_or_else(
                || Err("Fleet-сервер не запущен".to_string()),
                |handle| {
                    if raster {
                        handle.open_raster_presentation(
                            vec![(seed.agent_id.clone(), seed.session_id)],
                            operation_id,
                            seed.show_id,
                            file.clone(),
                            1,
                            raster_total,
                            crate::fleet::raster::RASTER_PROFILE_1920X1080.into(),
                            crate::fleet::raster::RASTER_EXPORT_VERSION,
                        )
                    } else {
                        handle.open_presentation(
                            vec![(seed.agent_id.clone(), seed.session_id)],
                            operation_id,
                            seed.show_id,
                            file.clone(),
                        )
                    }
                },
            );
            match result {
                Ok(()) => {
                    sent += 1;
                    self.fleet.controller.pending_presentations.insert((seed.agent_id.clone(), operation_id), fleet::PendingPresentation {
                        session_id: seed.session_id,
                        operation_id,
                        show_id: seed.show_id,
                        kind: fleet::PendingPresentationKind::Open,
                        accepted: false,
                        ack_deadline: now + PRESENTATION_ACK_TIMEOUT,
                        result_deadline: now + PRESENTATION_OPEN_TIMEOUT,
                        error: None,
                    });
                }
                Err(error) => {
                    skipped += 1;
                    self.show_control.on_open_error(&seed.agent_id, seed.session_id, seed.show_id, error.clone());
                    jlog!("[FleetController] PRESENTATION_OPEN_FAILED agent={} reason={error}", seed.agent_id);
                }
            }
        }
        if local {
            self.act(Cmd::Open { id });
            if let Some(show) = &self.session.show {
                self.show_control.on_local_position(
                    show.gen,
                    fleet::protocol::PresentationPhase::Preparing,
                    None,
                    Some(show.pages.max(1) as u32),
                    now,
                );
            }
        } else if operator_local {
            // Операторский PowerPoint — не участник группы. Он открывается
            // локально и после Shown становится источником навигации.
            self.act(Cmd::Open { id });
        }
        self.ui.status = if skipped == 0 && close_failed == 0 {
            format!(
                "Группа {group_id}: запуск отправлен на {sent} Agent; локальный показ: {}; прежние закрытия: {close_sent}",
                if local {
                    "участник"
                } else if operator_local {
                    "операторский"
                } else {
                    "нет"
                }
            )
        } else if video_unsupported > 0 {
            format!(
                "Группа {group_id}: отправлено {sent} Agent; не поддерживают удалённое видео: {video_unsupported}; прочие пропуски: {}; ошибок закрытия: {close_failed}",
                skipped.saturating_sub(video_unsupported)
            )
        } else if raster_unsupported > 0 {
            format!(
                "Группа {group_id}: отправлено {sent} Agent; не поддерживают Raster: {raster_unsupported}; прочие пропуски: {}; ошибок закрытия: {close_failed}",
                skipped.saturating_sub(raster_unsupported)
            )
        } else if native_unsupported > 0 {
            format!(
                "Группа {group_id}: отправлено {sent} Agent; Native PowerPoint недоступен: {native_unsupported}; переключите эти устройства в «Картинки» вручную; прочие пропуски: {}; ошибок закрытия: {close_failed}",
                skipped.saturating_sub(native_unsupported)
            )
        } else {
            format!("Группа {group_id}: отправлено {sent} Agent; не готовы/не отправлены: {skipped}; ошибок закрытия: {close_failed}")
        };
        self.operator_auto_open_after_start(sent > 0 || local || operator_local);
    }

    pub(crate) fn apply_local_video_control(&mut self, control: fleet::protocol::VideoControl) {
        let Some(show_gen) = self.session.show.as_ref().map(|show| show.gen) else {
            self.ui.status = "Локальный видеопоказ не открыт".into();
            return;
        };
        // Команда относится только к локальному участнику актуальной группы.
        // Независимое локальное видео и чужое поколение не затрагиваются.
        if self.local_group_runtime_gen() != Some(show_gen) {
            self.ui.status = "Локальный видеопоказ не принадлежит активной группе".into();
            return;
        }
        let Some(show) = self.session.show.as_mut() else { return };
        let ShowKind::Video(video) = &mut show.kind else {
            self.ui.status = "Локальный материал не является видео".into();
            return;
        };
        // Абсолютные команды отправляются всегда: worker выполняет их в
        // порядке поступления, а проверка прежнего VideoState теряла бы
        // Start/Pause/Stop/Start до подтверждения события движка.
        match control {
            fleet::protocol::VideoControl::Start => video.player.play(),
            fleet::protocol::VideoControl::Pause => video.player.pause(),
            fleet::protocol::VideoControl::Resume => video.player.resume(),
            fleet::protocol::VideoControl::Stop => video.player.stop(),
            fleet::protocol::VideoControl::Restart => video.player.restart(),
            fleet::protocol::VideoControl::SetMuted(muted) => {
                video.muted_desired = muted;
                video.player.set_muted(muted);
            }
        }
        self.session.dirty = true;
    }

    /// Программный контракт 6.4.2; GUI 6.4.3 будет вызывать эти же методы.
    #[allow(dead_code)]
    pub(crate) fn fleet_video_control(
        &mut self,
        control: fleet::protocol::VideoControl,
        agent_id: Option<&str>
    ) -> Result<(), String> {
        let mut next = || next_presentation_id();
        let plan = match agent_id {
            Some(agent_id) => self.show_control.video_control_agent(agent_id, control, &mut next)?,
            None => self.show_control.video_control_all(control, &mut next)?,
        };
        let sent = plan.video.len();
        let local = plan.local_video.is_some();
        self.dispatch_navigation_plan(plan);
        self.ui.status = format!(
            "Видео: {}; отправлено {sent} Agent{}",
            match control {
                fleet::protocol::VideoControl::Start => "Start",
                fleet::protocol::VideoControl::Pause => "Pause",
                fleet::protocol::VideoControl::Resume => "Resume",
                fleet::protocol::VideoControl::Stop => "Stop",
                fleet::protocol::VideoControl::Restart => "Restart",
                fleet::protocol::VideoControl::SetMuted(true) => "Mute",
                fleet::protocol::VideoControl::SetMuted(false) => "Unmute",
            },
            if local { "; локальный Controller" } else { "" }
        );
        Ok(())
    }

    fn dispatch_close_targets(&mut self, targets: Vec<show_coordinator::SlideCommand>, now: Instant) -> CloseDispatch {
        let mut result = CloseDispatch::default();
        for target in targets {
            let current = self.fleet.registry.get(&target.agent_id).map(|record| record.session_id);
            if current != Some(target.session_id) {
                result.failed += 1;
                jlog!(
                    "[FleetController] STALE_CLOSE_DROPPED agent={} session={} current={current:?} show={}",
                    target.agent_id,
                    target.session_id,
                    target.show_id
                );
                continue;
            }
            let operation_id = if target.operation_id == 0 { next_presentation_id() } else { target.operation_id };
            let sent = self.fleet.controller.handle.as_ref().map_or_else(
                || Err("Fleet-сервер не запущен".to_string()),
                |handle| handle.close_presentation(
                    vec![(target.agent_id.clone(), target.session_id)],
                    operation_id,
                    target.show_id,
                ),
            );
            match sent {
                Ok(()) => {
                    result.sent += 1;
                    result.agents.insert(target.agent_id.clone());
                    self.fleet.controller.pending_presentations.insert((target.agent_id.clone(), operation_id), fleet::PendingPresentation {
                        session_id: target.session_id,
                        operation_id,
                        show_id: target.show_id,
                        kind: fleet::PendingPresentationKind::Close,
                        accepted: false,
                        ack_deadline: now + PRESENTATION_ACK_TIMEOUT,
                        result_deadline: now + PRESENTATION_CLOSE_TIMEOUT,
                        error: None,
                    });
                }
                Err(error) => {
                    result.failed += 1;
                    // Автоматическое закрытие retired-показа допускает
                    // ограниченный повтор; ручное закрытие можно повторить
                    // отдельной командой.
                    self.show_control.on_retired_close_failed(&target, now);
                    jlog!("[FleetController] PRESENTATION_CLOSE_FAILED agent={} show={} reason={error}", target.agent_id, target.show_id);
                }
            }
        }
        result
    }

    pub(crate) fn fleet_close_presentations(&mut self) -> bool {
        if self.show_control.active().is_none() && self.show_control.retired().next().is_none() {
            self.ui.status = "Нет активной группы показа".into();
            return true;
        }
        let scene_scope = self.scene_scope().0;
        let previous_control = self.show_control.clone();
        let local_group = self.local_group_runtime_gen();
        let plan = self.show_control.close_active();
        if let Err(error) = self.fleet_recovery_save_critical(true) {
            // Ни local Close, ни команды Agent не отправлены: старая группа
            // остаётся рабочей, а сохранённое состояние — прежним.
            self.show_control = previous_control;
            self.active_show_store.cancel_pending();
            let _ = self.fleet_recovery_save_critical(false);
            self.ui.status = format!(
                "Завершение мероприятия отменено: не удалось сохранить состояние ({error}); группа продолжает работу"
            );
            jlog!("[FleetController] CLOSE_ABORTED reason=state_save {error}");
            return false;
        }
        self.recovery_chairman_hint = None;
        self.recovery_local_pending = None;
        self.recovery_local_hold = false;
        self.recovery_local_seek = None;
        self.apply_group_local_close(plan.close_local, local_group);
        let now = Instant::now();
        let dispatch = self.dispatch_close_targets(plan.close, now);
        self.ui.status = if dispatch.failed == 0 {
            format!(
                "Закрытие группы отправлено: {} Agent{}; локальное закрытие: {}; неподтверждённые показы сохранены в списке",
                dispatch.agents.len(),
                dispatch.details(),
                if plan.close_local { "да" } else { "нет" }
            )
        } else {
            format!(
                "Закрытие группы: {} Agent{}; ошибок очереди: {}; повтор доступен",
                dispatch.agents.len(),
                dispatch.details(),
                dispatch.failed
            )
        };
        if self.ppt.closing.is_some() {
            self.ui.status.push_str("; PowerPoint оператора закрывается");
        }
        // Close сам оставляет Agent на фоне. Фиксируем намерение только для
        // участников завершённого мероприятия, чтобы reconnect не запустил
        // сцену на постороннем устройстве.
        let background = self.scene_state(SceneKind::Background);
        self.scene_record_intent(background, scene_scope);
        true
    }

    /// 7.6.3: освободить мероприятие, не ожидая зависших Agent. Перед
    /// отправкой Close состояние завершается на диске; при ошибке сохранения
    /// принудительное завершение отменяется и группа остаётся рабочей.
    pub(crate) fn fleet_force_finish_presentations(&mut self) -> bool {
        let Some(active) = self.show_control.active() else {
            self.ui.status = "Нет активного мероприятия для принудительного завершения".into();
            return true;
        };
        if !active.closing {
            self.ui.status = "Принудительное завершение доступно после начала закрытия".into();
            return false;
        }
        let group_id = active.group_id;
        let previous_control = self.show_control.clone();
        let local_group = self.local_group_runtime_gen();
        let plan = self.show_control.force_finish_active();
        let pending_runtime = self.show_control.retired().count();
        if let Err(error) = self.fleet_recovery_save_critical(true) {
            self.show_control = previous_control;
            self.active_show_store.cancel_pending();
            let _ = self.fleet_recovery_save_critical(true);
            self.ui.status = format!(
                "Принудительное завершение отменено: не удалось сохранить состояние ({error}); мероприятие продолжает закрываться"
            );
            jlog!("[FleetController] FORCE_FINISH_ABORTED reason=state_save {error}");
            return false;
        }
        self.recovery_chairman_hint = None;
        self.recovery_local_pending = None;
        self.recovery_local_hold = false;
        self.recovery_local_seek = None;
        self.apply_group_local_close(plan.close_local, local_group);
        let now = Instant::now();
        let dispatch = self.dispatch_close_targets(plan.close, now);
        self.ui.status = format!(
            "Мероприятие принудительно завершено; окна закрываются: {} Agent{}; ожидают подтверждения: {pending_runtime}; ошибок очереди: {}",
            dispatch.agents.len(),
            dispatch.details(),
            dispatch.failed
        );
        jlog!(
            "[FleetController] FORCE_FINISH group={group_id} agents={} sent={} pending={pending_runtime} failed={}",
            dispatch.agents.len(),
            dispatch.sent,
            dispatch.failed
        );
        true
    }

    /// Закрыть локальный runtime, принадлежащий именно активной группе.
    /// Посторонний локальный показ не затрагивается.
    fn apply_group_local_close(&mut self, close_local: bool, local_group: Option<u64>) {
        if !close_local {
            return;
        }
        if local_group.is_some_and(|gen| self.session.show.as_ref().is_some_and(|show| show.gen == gen)) {
            self.close_show();
        } else if let Some(gen) = self.show_control.local_close_target() {
            if self.ppt.closed_gens.contains(&gen) || !self.ppt.opened_gens.contains(&gen) {
                self.show_control.confirm_local_closed(gen);
            } else {
                // Повторный Close после CloseFailed: отправляем закрытие
                // конкретного поколения ещё раз, не считая его успешным.
                self.ppt.host.close_generation(gen);
                jlog!("[PptLaunch] gen={gen} LocalCloseRetry");
            }
        }
    }

    /// Поколение локального показа, который принадлежит активной группе:
    /// видео и PowerPoint. Материал сверяется по SHA-256, когда снимок
    /// синхронизации доступен; generation уникальна и не переиспользуется.
    pub(crate) fn local_group_runtime_gen(&self) -> Option<u64> {
        let show = self.session.show.as_ref()?;
        let active = self.show_control.active()?;
        let local = active.participants.get(show_coordinator::LOCAL_TARGET)?;
        if local.show_id != show.gen {
            return None;
        }
        if active.kind == Some(crate::material::MaterialKind::Video) {
            let item_kind = self
                .session
                .items
                .iter()
                .find(|item| item.id == show.id)
                .and_then(|item| {
                    crate::material::MaterialKind::from_name(&item.name)
                        .or_else(|| crate::material::MaterialKind::from_path(&item.src))
                });
            if item_kind != Some(crate::material::MaterialKind::Video)
                || !matches!(show.kind, ShowKind::Video(_))
            {
                return None;
            }
            return Some(show.gen);
        }
        // PDF/изображения сохраняют прежнюю локальную семантику; групповой
        // контракт 6.4.3 касается только видео (PowerPoint уже использовал
        // COM-переходы).
        if !show.is_ppt() {
            return None;
        }
        let Some(snapshot) = self.fleet.controller.sync.as_ref().map(|sync| sync.snapshot()) else {
            return Some(show.gen);
        };
        match snapshot.materials.get(&format!("i:{}", show.id)).and_then(|material| material.file.as_ref()) {
            Some(material) => material
                .sha256
                .eq_ignore_ascii_case(&active.material.sha256)
                .then_some(show.gen),
            None => Some(show.gen),
        }
    }

    /// Поколение локального показа, который принадлежит активной группе.
    /// Оставлено для COM-переходов PowerPoint.
    pub(crate) fn local_group_show_gen(&self) -> Option<u64> {
        self.session.show.as_ref().filter(|show| Show::is_ppt(show))?;
        self.local_group_runtime_gen()
    }

    /// Поколение локального участника группы, если это видео. Отдельная
    /// проверка не даёт ветке PowerPoint принять видео за слайд-шоу.
    pub(crate) fn local_group_video_gen(&self) -> Option<u64> {
        self.session
            .show
            .as_ref()
            .filter(|show| matches!(show.kind, ShowKind::Video(_)))?;
        self.local_group_runtime_gen()
    }

    /// Освобождение локального видео подтверждено worker-потоком.
    pub(crate) fn local_video_closed(&mut self, show_id: u64) {
        let Some(index) = self
            .local_video_closing
            .iter()
            .position(|(gen, _, _)| *gen == show_id)
        else {
            return;
        };
        let (_, _, player) = self.local_video_closing.remove(index);
        drop(player);
        let active_closing = self.show_control.active().is_some_and(|active| active.closing);
        if self
            .show_control
            .active()
            .is_some_and(|active| {
                active
                    .participants
                    .get(show_coordinator::LOCAL_TARGET)
                    .is_some_and(|local| local.show_id == show_id)
            })
        {
            if active_closing {
                self.show_control.confirm_local_closed(show_id);
            } else {
                self.show_control.local_ended(show_id);
            }
        } else if self.show_control.has_retired_local(show_id) {
            self.show_control.confirm_local_closed(show_id);
        }
    }

    /// Поколение локального участника группы независимо от текущего показа.
    pub(crate) fn local_group_participant_gen(&self) -> Option<u64> {
        self.show_control
            .active()
            .and_then(|active| active.participants.get(show_coordinator::LOCAL_TARGET))
            .map(|local| local.show_id)
    }

    /// Команда клавиатуры управляет группой, только если локальный показ не
    /// является независимым посторонним материалом.
    pub(crate) fn fleet_group_takes_input(&self) -> bool {
        if self.show_control.active().is_none() {
            return false;
        }
        match self.session.show.as_ref() {
            Some(show) => {
                self.local_group_runtime_gen() == Some(show.gen)
                    || self.operator_group_runtime_gen() == Some(show.gen)
            }
            None => true,
        }
    }

    /// Закрытие локального участника подтверждено COM-событием.
    pub(crate) fn local_group_closed(&mut self, show_id: u64) {
        if let Some(active) = self.show_control.active() {
            if let Some(local) = active.participants.get(show_coordinator::LOCAL_TARGET) {
                if local.show_id == show_id {
                    if active.closing {
                        self.show_control.confirm_local_closed(show_id);
                    } else {
                        self.show_control.local_ended(show_id);
                    }
                    return;
                }
            }
        }
        if self.show_control.has_retired_local(show_id) {
            self.show_control.confirm_local_closed(show_id);
        }
    }

    pub(crate) fn active_material_item_id(&self) -> Option<u64> {
        let active = self.show_control.active()?;
        // SHA-256 определяет содержимое, но не запись списка. Конкретный id
        // сохраняется при запуске группы/восстановлении, и проверяется по
        // точной записи i:<id>, а не поиском среди одинаковых SHA-256.
        let candidate = self
            .recovery_material_item_id
            .or_else(|| self.session.show.as_ref().map(|show| show.id));
        let snapshot = self.fleet.controller.sync.as_ref()?.snapshot();
        active_item_from_materials(
            candidate,
            &active.material.sha256,
            active.material.size,
            &snapshot.materials,
        )
    }

    fn set_agent_display_mode(
        &mut self,
        agent_id: &str,
        mode: crate::material::DisplayMode,
        active: bool,
    ) -> Result<(), String> {
        let record = self
            .fleet
            .registry
            .get(agent_id)
            .ok_or_else(|| "устройство не зарегистрировано".to_string())?;
        if mode == crate::material::DisplayMode::Raster && !record.capabilities.supports_raster_show() {
            return Err("Agent не поддерживает показ изображений слайдов".into());
        }
        if active {
            let group_kind = self.show_control.active().and_then(|group| group.kind);
            if mode == crate::material::DisplayMode::Raster && !mode.applies_to(group_kind) {
                return Err("Raster доступен только для PowerPoint".into());
            }
            let raster_item = if mode == crate::material::DisplayMode::Raster {
                Some(
                    self.active_material_item_id()
                        .ok_or_else(|| "материал текущего показа не найден в списке".to_string())?,
                )
            } else {
                None
            };
            self.show_control
                .request_display_mode(agent_id, mode, Instant::now())?;
            if let Some(item_id) = raster_item {
                self.raster_prepare_item(item_id);
            }
        } else {
            self.show_control.set_next_display_mode(agent_id, mode);
        }
        Ok(())
    }

    pub(crate) fn apply_agent_display_mode(
        &mut self,
        agent_id: &str,
        mode: crate::material::DisplayMode,
        active: bool,
    ) {
        match self.set_agent_display_mode(agent_id, mode, active) {
            Ok(()) => {
                self.ui.status = if active {
                    format!(
                        "Переключение режима участника на «{}» запущено",
                        mode.label()
                    )
                } else {
                    format!("Режим следующего запуска: {}", mode.label())
                };
                // Явный выбор оператора сохраняется и для следующей
                // презентации; автоматические переходы сюда не попадают.
                self.show_control.set_next_display_mode(agent_id, mode);
                jlog!(
                    "[FleetController] DISPLAY_MODE agent={agent_id} mode={mode:?} active={active}"
                );
            }
            Err(error) => {
                self.ui.status = error.clone();
                jlog!("[FleetController] DISPLAY_MODE_REJECTED agent={agent_id} reason={error}");
            }
        }
    }

    pub(crate) fn apply_bulk_display_mode(&mut self, mode: crate::material::DisplayMode) {
        let ids: Vec<String> = self.show_control.selected_targets().iter().cloned().collect();
        if ids.is_empty() {
            self.ui.status = "Выберите устройства для режима показа".into();
            return;
        }
        let (mut active_count, mut next_count, mut failed) = (0usize, 0usize, 0usize);
        let mut last_error = String::new();
        for agent_id in ids {
            let active = self.show_control.active().is_some_and(|group| {
                group.participants.contains_key(&agent_id)
            });
            match self.set_agent_display_mode(&agent_id, mode, active) {
                Ok(()) if active => active_count += 1,
                Ok(()) => next_count += 1,
                Err(error) => {
                    failed += 1;
                    last_error = error;
                }
            }
        }
        self.ui.status = if failed == 0 {
            format!(
                "Режим «{}»: активных переходов {active_count}, следующий запуск {next_count}",
                mode.label()
            )
        } else {
            format!(
                "Режим «{}»: переходов {active_count}, следующий запуск {next_count}, ошибок {failed}: {last_error}",
                mode.label()
            )
        };
    }

    fn send_operator_runtime_command(
        &mut self,
        gen: u64,
        command: &show_coordinator::OperatorCommand,
    ) -> bool {
        if self.ppt.closing.is_some() {
            return false;
        }
        if self.show_control.operator_has_expected(gen) {
            // Одна COM-команда уже выполняется; последняя цель остаётся
            // в pending и будет отправлена после подтверждения.
            return false;
        }
        let result = match command.click {
            Some(click) => self.ppt.host.goto_click_checked(
                gen,
                command.operation_id,
                command.slide as usize,
                click,
                command.absolute,
            ),
            None => self.ppt.host.goto_checked(
                gen,
                command.operation_id,
                command.slide as usize,
            ),
        };
        match result {
            Ok(()) => {
                self.show_control.operator_command_sent(gen, command);
                jlog!(
                    "[FleetController] OPERATOR_NAV operation={} gen={} slide={} click={:?} absolute={}",
                    command.operation_id,
                    gen,
                    command.slide,
                    command.click,
                    command.absolute
                );
                true
            }
            Err(error) => {
                self.show_control.operator_command_failed(gen, command.operation_id);
                self.ui.status = format!("Локальный PowerPoint: {error}");
                jlog!(
                    "[FleetController] OPERATOR_NAV_FAILED operation={} gen={} reason={error}",
                    command.operation_id,
                    gen
                );
                false
            }
        }
    }

    fn dispatch_navigation_plan(&mut self, plan: show_coordinator::NavigationPlan) {
        if self.ppt.closing.is_some() {
            if let Some(notice) = plan.notice {
                self.ui.status = notice;
            }
            return;
        }
        let mut failed = 0usize;
        let now = Instant::now();
        if let Some(notice) = &plan.notice {
            self.ui.status = notice.clone();
        }
        let close_dispatch = self.dispatch_close_targets(plan.close, now);
        failed += close_dispatch.failed;
        for command in plan.open {
            self.dispatch_recovery_open(command, now);
        }
        for command in plan.transition_open {
            self.dispatch_transition_open(command, now);
        }
        for command in plan.media {
            let current = self.fleet.registry.get(&command.agent_id).map(|record| record.session_id);
            if current != Some(command.session_id) {
                failed += 1;
                continue;
            }
            if let Some(handle) = &self.fleet.controller.handle {
                let result = handle.media_control(
                    vec![(command.agent_id.clone(), command.session_id)],
                    command.operation_id,
                    command.show_id,
                    command.presentation_sha256.clone(),
                    command.slide_number,
                    command.shape_id,
                    command.control
                );
                if result.is_err() {
                    failed += 1;
                }
            }
        }
        if let Some((operation_id, slide, shape_id, control)) = plan.local_media {
            let name = match control {
                crate::fleet::protocol::MediaControl::Play => "play",
                crate::fleet::protocol::MediaControl::Pause => "pause",
                crate::fleet::protocol::MediaControl::Resume => "resume",
                crate::fleet::protocol::MediaControl::Stop => "stop",
                crate::fleet::protocol::MediaControl::Restart => "restart"
            };
            let gen = self.local_group_show_gen();
            if let Some(gen) = gen {
                match self
                    .ppt
                    .host
                    .media_checked(gen, operation_id, slide as usize, shape_id, control)
                {
                    Ok(()) => {
                        jlog!(
                            "[FleetController] LOCAL_MEDIA operation={operation_id} gen={gen} slide={slide} shape={shape_id} action={name}"
                        );
                    }
                    Err(error) => {
                        failed += 1;
                        jlog!(
                            "[FleetController] LOCAL_MEDIA_DROPPED operation={operation_id} gen={gen} slide={slide} shape={shape_id} action={name} reason={error}"
                        );
                        self.ui.status = format!("Локальная команда медиа не применена: {error}");
                    }
                }
            } else {
                failed += 1;
                jlog!(
                    "[FleetController] LOCAL_MEDIA_DROPPED operation={operation_id} shape={shape_id} reason=not_active_group"
                );
                self.ui.status =
                    "Локальная команда медиа не применена: показ уже заменён или не является групповым".into();
            }
        }
        for command in plan.video {
            let current = self.fleet.registry.get(&command.agent_id).map(|record| record.session_id);
            if current != Some(command.session_id) {
                failed += 1;
                self.show_control.video_command_failed(
                    &command.agent_id,
                    "сессия Agent изменилась до отправки видео-команды".into()
                );
                jlog!(
                    "[FleetController] STALE_VIDEO_COMMAND_DROPPED agent={} session={} current={current:?}",
                    command.agent_id,
                    command.session_id
                );
                continue;
            }
            let result = self.fleet.controller.handle.as_ref().map_or_else(
                || Err("Fleet-сервер не запущен".to_string()),
                |handle| handle.video_control(
                    vec![(command.agent_id.clone(), command.session_id)],
                    command.operation_id,
                    command.show_id,
                    command.control,
                ),
            );
            if let Err(error) = result {
                failed += 1;
                self.show_control.video_command_failed(&command.agent_id, error.clone());
                jlog!(
                    "[FleetController] VIDEO_COMMAND_FAILED agent={} operation={} reason={error}",
                    command.agent_id,
                    command.operation_id
                );
            }
        }
        if let Some(control) = plan.local_video {
            self.apply_local_video_control(control);
        }
        if let Some((operation_id, slide, shape_id, control)) = plan.operator_media {
            let media_present = self.session.show.as_ref().is_some_and(|show| {
                matches!(&show.kind, ShowKind::Ppt(ppt) if ppt.media.0 == slide as usize && ppt.media.1.iter().any(|item| item.id == shape_id))
            });
            let gen = self.operator_group_runtime_gen();
            if media_present && gen.is_some() {
                if let Some(gen) = gen {
                    match self.ppt.host.media_checked(gen, operation_id, slide as usize, shape_id, control) {
                        Ok(()) => jlog!(
                            "[FleetController] OPERATOR_MEDIA operation={operation_id} gen={gen} slide={slide} shape={shape_id} action={control:?}"
                        ),
                        Err(error) => {
                            failed += 1;
                            self.ui.status = format!("Локальный PowerPoint: {error}");
                        }
                    }
                }
            }
        }
        for command in plan.commands {
            let current = self.fleet.registry.get(&command.agent_id).map(|record| record.session_id);
            if current != Some(command.session_id) {
                failed += 1;
                jlog!(
                    "[FleetController] STALE_NAVIGATION_DROPPED agent={} session={} current={current:?}",
                    command.agent_id,
                    command.session_id
                );
                continue;
            }
            let Some(position) = command.position.index() else {
                failed += 1;
                continue;
            };
            let raster_participant = self.show_control.active().is_some_and(|active| {
                active.participants.get(&command.agent_id).is_some_and(|participant| {
                    participant.online
                        && participant.display_mode == crate::material::DisplayMode::Raster
                })
            });
            if raster_participant {
                // Agent может сохранить предыдущий кадр, если файл целевого
                // PNG вытеснен или повреждён. Обычная навигация и recovery
                // заново запускают существующий Transfer до GoTo.
                self.recheck_active_raster(&command.agent_id, position);
            }
            if let Some(handle) = &self.fleet.controller.handle {
                let animation_click = command.click_index.filter(|_| {
                    self.show_control.active().is_some_and(|active| {
                        active.kind == Some(crate::material::MaterialKind::PowerPoint)
                            && active.participants.get(&command.agent_id).is_some_and(|participant| {
                                participant.animation_sync
                                    && participant.display_mode
                                        == crate::material::DisplayMode::Native
                            })
                    })
                });
                if let Some(click) = animation_click {
                    jlog!(
                        "[FleetController] GOTO_CLICK agent={} show={} slide={} click={} operation={}",
                        command.agent_id,
                        command.show_id,
                        position,
                        click,
                        command.operation_id
                    );
                }
                let result = match animation_click {
                    Some(click) => handle.go_to_click(
                        vec![(command.agent_id.clone(), command.session_id)],
                        command.operation_id,
                        command.show_id,
                        position,
                        click,
                        command.absolute_click
                    ),
                    None => handle.go_to_slide(
                        vec![(command.agent_id.clone(), command.session_id)],
                        command.operation_id,
                        command.show_id,
                        position
                    )
                };
                if result.is_err() {
                    failed += 1;
                }
            }
        }
        if let Some(command) = plan.operator {
            let ready = self.operator_group_runtime_gen().is_some_and(|gen| {
                self.session.show.as_ref().is_some_and(|show| {
                    show.gen == gen
                        && matches!(&show.kind, ShowKind::Ppt(ppt) if ppt.phase == PptPhase::Shown)
                })
            });
            if ready {
                if let Some(gen) = self.operator_group_runtime_gen() {
                    self.send_operator_runtime_command(gen, &command);
                }
            }
        }
        if plan.local_target.is_some() {
            self.pump_local_goto();
        }
        if failed > 0 {
            self.ui.status = format!("Не удалось отправить переход {failed} устройствам");
        }
    }

    fn dispatch_recovery_open(&mut self, command: show_coordinator::OpenCommand, now: Instant) {
        if !self.show_control.recovery_action_current(&command) {
            return;
        }
        let kind = crate::material::MaterialKind::from_name(&command.file.name);
        let cap_ok = |record: &AgentRecord| {
            record.state == AgentConnectionState::Online
                && record.session_id == command.session_id
                && if command.display_mode == crate::material::DisplayMode::Raster {
                    record.capabilities.supports_raster_show()
                } else {
                    kind.is_some_and(|kind| record.capabilities.supports_remote_show(kind))
                }
        };
        let capable = self.fleet.registry.get(&command.agent_id).is_some_and(cap_ok);
        let result = if !capable {
            Err("Agent не поддерживает восстановление этого формата или сессия изменилась".to_string())
        } else if let Some(handle) = &self.fleet.controller.handle {
            if command.display_mode == crate::material::DisplayMode::Raster {
                let slide = command.slide.unwrap_or(1).max(1);
                // Перед OpenRaster заново проверяем именно этот PNG через
                // существующий Transfer: Ready после вытеснения не гарантия.
                self.recheck_active_raster(&command.agent_id, slide);
                let total = command
                    .total_slides
                    .or_else(|| {
                        self.active_material_item_id()
                            .and_then(|id| self.session.items.iter().find(|item| item.id == id))
                            .map(|item| u32::try_from(item.pages).unwrap_or(1).max(1))
                    })
                    .unwrap_or(1)
                    .max(1);
                handle.open_raster_presentation(
                    vec![(command.agent_id.clone(), command.session_id)],
                    command.operation_id,
                    command.show_id,
                    command.file.clone(),
                    slide,
                    total,
                    crate::fleet::raster::RASTER_PROFILE_1920X1080.into(),
                    crate::fleet::raster::RASTER_EXPORT_VERSION,
                )
            } else {
                handle.open_presentation(
                    vec![(command.agent_id.clone(), command.session_id)],
                    command.operation_id,
                    command.show_id,
                    command.file.clone(),
                )
            }
        } else {
            Err("Fleet-сервер не запущен".to_string())
        };
        match result {
            Ok(()) => {
                self.fleet.controller.pending_presentations.insert((command.agent_id.clone(), command.operation_id), fleet::PendingPresentation {
                    session_id: command.session_id,
                    operation_id: command.operation_id,
                    show_id: command.show_id,
                    kind: fleet::PendingPresentationKind::Open,
                    accepted: false,
                    ack_deadline: now + PRESENTATION_ACK_TIMEOUT,
                    result_deadline: now + PRESENTATION_OPEN_TIMEOUT + if command.display_mode == crate::material::DisplayMode::Raster {
                        Duration::from_secs(90)
                    } else {
                        Duration::ZERO
                    },
                    error: None,
                });
                jlog!("[FleetController] RECOVERY_OPEN agent={} session={} show={} operation={} mode={:?} slide={:?} sha={}", command.agent_id, command.session_id, command.show_id, command.operation_id, command.display_mode, command.slide, command.file.sha256);
            }
            Err(error) => {
                self.show_control.on_recovery_open_error(
                    &command.agent_id,
                    command.session_id,
                    command.show_id,
                    command.operation_id,
                    error.clone(),
                );
                jlog!("[FleetController] RECOVERY_OPEN_FAILED agent={} reason={error}", command.agent_id);
            }
        }
    }

    fn dispatch_transition_open(&mut self, command: show_coordinator::OpenCommand, now: Instant) {
        let Some(handle) = self.fleet.controller.handle.as_ref() else {
            self.show_control.fail_transition(&command.agent_id, "Fleet-сервер не запущен".into());
            return;
        };
        let record = self.fleet.registry.get(&command.agent_id);
        let session_ok = record.is_some_and(|record| {
            record.state == AgentConnectionState::Online && record.session_id == command.session_id
        });
        if !session_ok {
            self.show_control.fail_transition(
                &command.agent_id,
                "Сессия Agent изменилась до открытия нового runtime".into(),
            );
            return;
        }
        if command.display_mode == crate::material::DisplayMode::Raster
            && !record.is_some_and(|record| record.capabilities.supports_raster_show())
        {
            self.show_control.fail_transition(
                &command.agent_id,
                "Agent не поддерживает RasterRuntime".into(),
            );
            return;
        }
        let result = if command.display_mode == crate::material::DisplayMode::Raster {
            let slide = command.slide.unwrap_or(1).max(1);
            self.recheck_active_raster(&command.agent_id, slide);
            let total = command
                .total_slides
                .or_else(|| {
                    self.active_material_item_id()
                        .and_then(|id| self.session.items.iter().find(|item| item.id == id))
                        .map(|item| u32::try_from(item.pages).unwrap_or(1).max(1))
                })
                .unwrap_or(1)
                .max(1);
            handle.open_raster_presentation(
                vec![(command.agent_id.clone(), command.session_id)],
                command.operation_id,
                command.show_id,
                command.file.clone(),
                slide,
                total,
                crate::fleet::raster::RASTER_PROFILE_1920X1080.into(),
                crate::fleet::raster::RASTER_EXPORT_VERSION,
            )
        } else {
            handle.open_presentation(
                vec![(command.agent_id.clone(), command.session_id)],
                command.operation_id,
                command.show_id,
                command.file.clone(),
            )
        };
        match result {
            Ok(()) => {
                self.fleet.controller.pending_presentations.insert(
                    (command.agent_id.clone(), command.operation_id),
                    fleet::PendingPresentation {
                        session_id: command.session_id,
                        operation_id: command.operation_id,
                        show_id: command.show_id,
                        kind: fleet::PendingPresentationKind::Open,
                        accepted: false,
                        ack_deadline: now + PRESENTATION_ACK_TIMEOUT,
                        result_deadline: now + PRESENTATION_OPEN_TIMEOUT,
                        error: None,
                    },
                );
                jlog!(
                    "[FleetController] DISPLAY_OPEN agent={} session={} show={} operation={} mode={:?} slide={:?}",
                    command.agent_id,
                    command.session_id,
                    command.show_id,
                    command.operation_id,
                    command.display_mode,
                    command.slide
                );
            }
            Err(error) => {
                self.show_control.fail_transition(&command.agent_id, error.clone());
                jlog!(
                    "[FleetController] DISPLAY_OPEN_FAILED agent={} reason={error}",
                    command.agent_id
                );
            }
        }
    }

    /// Проверить готовность нового режима и начать управляемое закрытие
    /// прежнего runtime. Ошибка одного Agent не блокирует остальных.
    fn fleet_display_transition_tick(&mut self) {
        let Some(active) = self.show_control.active() else { return };
        if active.closing {
            return;
        }
        let Some(target) = active.target_slide.index() else { return };
        let Some(item_id) = self.active_material_item_id() else {
            let ids: Vec<String> = active
                .participants
                .values()
                .filter(|participant| {
                    participant.display_transition.as_ref().is_some_and(|transition| {
                        transition.phase == show_coordinator::DisplayTransitionPhase::Preparing
                    })
                })
                .map(|participant| participant.agent_id.clone())
                .collect();
            for agent_id in ids {
                self.show_control.fail_transition(
                    &agent_id,
                    "Материал текущего показа не найден в списке Controller".into(),
                );
            }
            return;
        };
        let material_key = format!("i:{item_id}");
        let Some(snapshot) = self.fleet.controller.sync.as_ref().map(|sync| sync.snapshot()) else {
            return;
        };
        let records = self.fleet.registry.agents().to_vec();
        let mut ready = Vec::new();
        let mut idle = Vec::new();
        let mut failures = Vec::new();
        for participant in active.participants.values() {
            if participant.agent_id == show_coordinator::LOCAL_TARGET {
                continue;
            }
            let Some(transition) = participant.display_transition.as_ref() else { continue };
            if transition.phase != show_coordinator::DisplayTransitionPhase::Preparing {
                continue;
            }
            if participant.phase == fleet::protocol::PresentationPhase::Idle {
                idle.push(participant.agent_id.clone());
                continue;
            }
            if participant.phase != fleet::protocol::PresentationPhase::Shown {
                continue;
            }
            let Some(record) = records.iter().find(|record| record.agent_id == participant.agent_id) else {
                continue;
            };
            if record.state != AgentConnectionState::Online
                || record.session_id != participant.session_id
            {
                continue;
            }
            if transition.desired == crate::material::DisplayMode::Raster {
                if !record.capabilities.supports_raster_show() {
                    failures.push((
                        participant.agent_id.clone(),
                        "Agent не поддерживает показ изображений слайдов".to_string(),
                    ));
                    continue;
                }
                match snapshot.raster_slide_checked(
                    &material_key,
                    &active.material.sha256,
                    crate::fleet::raster::RASTER_PROFILE_1920X1080,
                    crate::fleet::raster::RASTER_EXPORT_VERSION,
                    &participant.agent_id,
                    target,
                ) {
                    Some(crate::fleet::sync::RasterSlideTransferState::Ready) => {
                        ready.push(participant.agent_id.clone());
                    }
                    Some(crate::fleet::sync::RasterSlideTransferState::Failed(error)) => {
                        failures.push((participant.agent_id.clone(), error.clone()));
                    }
                    _ => {}
                }
            } else {
                if !record.capabilities.supports_remote_show(crate::material::MaterialKind::PowerPoint) {
                    failures.push((
                        participant.agent_id.clone(),
                        "PowerPoint недоступен на Agent".to_string(),
                    ));
                    continue;
                }
                let original_ready = snapshot
                    .materials
                    .get(&material_key)
                    .filter(|material| {
                        material.file.as_ref().is_some_and(|file| {
                            file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                                && file.size == active.material.size
                        })
                    })
                    .and_then(|material| material.agents.get(&participant.agent_id))
                    .is_some_and(|status| status.ready);
                if original_ready {
                    ready.push(participant.agent_id.clone());
                }
            }
        }
        for (agent_id, error) in failures {
            self.show_control.fail_transition(&agent_id, error);
        }
        for agent_id in idle {
            let mut next = || next_presentation_id();
            match self
                .show_control
                .begin_transition_open(&agent_id, Instant::now(), &mut next)
            {
                Ok(Some(command)) => {
                    let mut plan = show_coordinator::NavigationPlan::default();
                    plan.transition_open.push(command);
                    self.dispatch_navigation_plan(plan);
                }
                Ok(None) => {}
                Err(error) => self.show_control.fail_transition(&agent_id, error),
            }
        }
        for agent_id in ready {
            let mut next = || next_presentation_id();
            match self
                .show_control
                .begin_transition_close(&agent_id, Instant::now(), &mut next)
            {
                Ok(Some(command)) => {
                    let result = self.fleet.controller.handle.as_ref().map_or_else(
                        || Err("Fleet-сервер не запущен".to_string()),
                        |handle| {
                            handle.close_presentation(
                                vec![(command.agent_id.clone(), command.session_id)],
                                command.operation_id,
                                command.show_id,
                            )
                        },
                    );
                    if let Err(error) = result {
                        self.show_control.transition_close_failed(&agent_id, error.clone());
                        jlog!(
                            "[FleetController] DISPLAY_CLOSE_FAILED agent={agent_id} reason={error}"
                        );
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    self.show_control.transition_close_failed(&agent_id, error.clone());
                    jlog!(
                        "[FleetController] DISPLAY_CLOSE_FAILED agent={agent_id} reason={error}"
                    );
                }
            }
        }
    }

    /// Один проверяемый COM-переход локального участника за раз. Новая цель
    /// остаётся в координаторе и отправляется после GotoCompleted предыдущей.
    fn pump_local_goto(&mut self) {
        let Some(show_id) = self.local_group_show_gen() else { return };
        if self.ppt.goto_in_flight.is_some() {
            return;
        }
        let restore_activation = self.show_control.restore_result(show_coordinator::LOCAL_TARGET)
            .is_some_and(|result| result.outcome == show_coordinator::RestoreOutcome::InProgress)
            && (self.ppt.activation_in_flight.is_some()
                || self.session.show.as_ref().is_some_and(|show| {
                    matches!(&show.kind, ShowKind::Ppt(ppt) if matches!(ppt.phase, PptPhase::WaitingComActivation { .. } | PptPhase::ActivatingFocus { .. }))
                }));
        if restore_activation {
            return;
        }
        let Some((operation_id, slide, click, absolute)) = self.show_control.take_local_command_clicked() else { return };
        let result = match click {
            Some(click) => self.ppt.host.goto_click_checked(
                show_id,
                operation_id,
                slide as usize,
                click,
                absolute
            ),
            None => self.ppt.host.goto_checked(show_id, operation_id, slide as usize)
        };
        match result {
            Ok(()) => self.ppt.goto_in_flight = Some((show_id, operation_id)),
            Err(error) => self.show_control.on_local_goto_result(show_id, operation_id, Err(error)),
        }
    }

    /// 8.11: область действия команд сцены. Активное мероприятие имеет
    /// приоритет над выбором следующей группы; Controller не добавляется
    /// автоматически.
    fn scene_scope(&self) -> (Vec<(String, u64)>, bool) {
        if let Some(active) = self.show_control.active() {
            // Область действия фиксируется по участникам мероприятия, а не
            // по следующему выбору устройств. Офлайн-участник остаётся в
            // наборе и получит актуальную сцену после reconnect.
            let targets = active
                .participants
                .values()
                .filter(|participant| participant.agent_id != show_coordinator::LOCAL_TARGET)
                .map(|participant| {
                    let session = self
                        .fleet
                        .registry
                        .get(&participant.agent_id)
                        .map_or(participant.session_id, |record| record.session_id);
                    (participant.agent_id.clone(), session)
                })
                .collect();
            let local = active
                .participants
                .contains_key(show_coordinator::LOCAL_TARGET);
            return (targets, local);
        }
        let targets = self
            .show_control
            .selected_targets()
            .iter()
            .map(|agent_id| {
                let session = self
                    .fleet
                    .registry
                    .get(agent_id)
                    .map_or(0, |record| record.session_id);
                (agent_id.clone(), session)
            })
            .collect();
        let local = self.show_control.local_selected()
            || self.show_control.selected_targets().is_empty();
        (targets, local)
    }

    pub(crate) fn remote_scene_kind(&self) -> Option<SceneKind> {
        self.remote_scene.as_ref().map(RemoteScene::kind)
    }

    /// Новый материал получает приоритет только на своих устройствах;
    /// сцена на остальных участниках сохраняется.
    fn scene_material_started(&mut self, seeds: &[show_coordinator::ParticipantSeed]) {
        let ids: std::collections::HashSet<&str> = seeds
            .iter()
            .map(|seed| seed.agent_id.as_str())
            .filter(|id| *id != show_coordinator::LOCAL_TARGET)
            .collect();
        let Some(remote) = self.remote_scene.as_mut() else {
            return;
        };
        remote
            .targets
            .retain(|agent_id, _| !ids.contains(agent_id.as_str()));
        if remote.targets.is_empty() {
            self.remote_scene = None;
        }
    }

    /// Зафиксировать цель для одного Agent, не отправляя команду.
    fn scene_target_state(
        &self,
        agent_id: &str,
        requested_session: u64,
        scene: &SceneState,
        now: Instant,
    ) -> (RemoteSceneTarget, bool) {
        let record = self.fleet.registry.get(agent_id);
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
            RemoteSceneTarget {
                session_id,
                desired: scene.clone(),
                desired_at: now,
                operation_id: scene.revision,
                confirmed: None,
                pending: capable,
                locally_closed: false,
                error,
                reconnect_at: None,
            },
            capable,
        )
    }

    /// Записать намерение фона без немедленной команды: штатный Close уже
    /// оставляет Agent на фоне, а reconnect сверит цель.
    fn scene_record_intent(&mut self, scene: SceneState, scope: Vec<(String, u64)>) {
        if scope.is_empty() {
            self.remote_scene = None;
            return;
        }
        let now = Instant::now();
        let mut targets = BTreeMap::new();
        for (agent_id, session_id) in scope {
            let (mut target, _) =
                self.scene_target_state(&agent_id, session_id, &scene, now);
            // Close сам оставляет фон; отдельная команда сцены не отправлена
            // и не должна выглядеть как вечно выполняющаяся.
            target.pending = false;
            targets.insert(agent_id, target);
        }
        self.remote_scene = Some(RemoteScene { scene, targets });
    }

    /// Запланировать сверку после reconnect. Небольшая задержка позволяет
    /// Agent прислать фактическое состояние сцены и избежать лишней команды.
    fn scene_reconcile_agent(&mut self, agent_id: &str, session_id: u64) {
        let Some(target) = self
            .remote_scene
            .as_mut()
            .and_then(|remote| remote.targets.get_mut(agent_id))
        else {
            return;
        };
        target.session_id = session_id;
        target.reconnect_at = Some(Instant::now() + Duration::from_millis(300));
    }

    fn scene_reconcile_tick(&mut self, now: Instant) {
        let Some((agent_id, session_id)) = self.remote_scene.as_ref().and_then(|remote| {
            remote.targets.iter().find_map(|(agent_id, target)| {
                target
                    .reconnect_at
                    .filter(|at| *at <= now)
                    .map(|_| (agent_id.clone(), target.session_id))
            })
        }) else {
            return;
        };
        self.scene_reconcile_now(&agent_id, session_id, now);
    }

    /// Сравнить фактическую сцену Agent с последней целью и при различии
    /// отправить актуальное состояние. Agent вне исходной области действия
    /// не затрагивается.
    fn scene_reconcile_now(&mut self, agent_id: &str, session_id: u64, now: Instant) {
        let Some(target) = self
            .remote_scene
            .as_ref()
            .and_then(|remote| remote.targets.get(agent_id).cloned())
        else {
            return;
        };
        if let Some(target) = self
            .remote_scene
            .as_mut()
            .and_then(|remote| remote.targets.get_mut(agent_id))
        {
            target.reconnect_at = None;
        }
        // Локально закрытый фон не воскрешаем после reconnect. Новая явная
        // команда сцены создаёт обычную цель и снимает этот запрет.
        if target.locally_closed {
            return;
        }
        // Материал имеет приоритет только для своих участников. Сцена на
        // остальных устройствах должна восстанавливаться независимо.
        if self.show_control.active().is_some_and(|active| {
            active.participants.contains_key(agent_id)
        }) {
            return;
        }
        let mut desired = refreshed_scene(&target, now);
        let actual = self
            .fleet
            .controller
            .handle
            .as_ref()
            .and_then(|handle| handle.snapshot().scenes.get(agent_id).cloned())
            .filter(|(scene_session, _)| *scene_session == session_id)
            .map(|(_, scene)| scene);
        if actual
            .as_ref()
            .is_some_and(|actual| scene_matches(target.operation_id, &desired, actual))
        {
            // Совпадение режима, длительности, running и ревизии: не шлём
            // лишнюю команду и не сбрасываем локальный отсчёт Agent.
            return;
        }
        desired.revision = next_presentation_id();
        if let Some(timer) = desired.timer.as_mut() {
            timer.revision = desired.revision;
        }
        let operation_id = desired.revision;
        let sent = self.fleet.controller.handle.as_ref().is_some_and(|handle| {
            handle
                .send_scene(
                    vec![(agent_id.to_string(), session_id)],
                    operation_id,
                    desired.clone(),
                )
                .is_ok()
        });
        if let Some(remote) = self.remote_scene.as_mut() {
            if let Some(target) = remote.targets.get_mut(agent_id) {
                target.session_id = session_id;
                target.desired = desired;
                target.desired_at = now;
                target.operation_id = operation_id;
                target.pending = sent;
                target.error = (!sent).then(|| "не удалось отправить сцену после reconnect".into());
            }
            let summary = remote.summary();
            self.ui.status = if sent {
                format!("{summary}; сверка после reconnect отправлена")
            } else {
                format!("{summary}; сцену после reconnect отправить не удалось")
            };
        }
    }

    /// Применить подтверждение сцены. Фактический статус не меняет целевое
    /// состояние; устаревшие сессия/операция отбрасываются.
    fn apply_scene_status(
        &mut self,
        agent_id: &str,
        session_id: u64,
        operation_id: u64,
        accepted: bool,
        applied: bool,
        scene: SceneState,
        error: Option<String>,
    ) {
        let Some(remote) = self.remote_scene.as_mut() else {
            return;
        };
        let Some(target) = remote.targets.get_mut(agent_id) else {
            jlog!(
                "[FleetController] SCENE_STATUS_OUTSIDE_SCOPE agent={agent_id} session={session_id} operation={operation_id}"
            );
            return;
        };
        if operation_id != 0 && operation_id < target.operation_id {
            jlog!(
                "[FleetController] STALE_SCENE_REVISION agent={agent_id} operation={operation_id} current={}",
                target.operation_id
            );
            return;
        }
        if target.session_id != 0
            && target.session_id != session_id
            && session_id < target.session_id
        {
            jlog!(
                "[FleetController] STALE_SCENE_SESSION agent={agent_id} event={session_id} target={} operation={operation_id}",
                target.session_id
            );
            return;
        }
        // Новая сессия с актуальной операцией принимается: после reconnect
        // Agent мог ответить раньше, чем Controller успел обновить target.
        target.session_id = session_id;
        target.reconnect_at = None;
        if operation_id == 0 && !accepted && !applied && error.is_none() {
            // Совместимое уведомление нового Agent: фон закрыт локально.
            // operation_id=0 не пересекается с реальными ревизиями сцены;
            // старый Controller считает его устаревшим и не меняет состояние.
            target.confirmed = None;
            target.pending = false;
            target.error = None;
            target.locally_closed = true;
            jlog!(
                "[FleetController] SCENE_LOCAL_CLOSED agent={agent_id} session={session_id} operation={operation_id}"
            );
            let summary = remote.summary();
            self.ui.status = summary;
            return;
        }
        if let Some(error) = error {
            target.error = Some(error);
            target.pending = false;
        } else if applied && accepted {
            if scene.revision >= target.operation_id {
                target.confirmed = Some(scene);
                target.error = None;
                target.pending = false;
            }
        } else if accepted {
            // Команда принята, прежний материал ещё освобождается.
            target.error = None;
            target.pending = true;
        }
        // applied=false без accepted — устаревшая/отклонённая команда:
        // целевое состояние не меняется.
        let summary = remote.summary();
        self.ui.status = summary;
    }

    /// Отправить сцену строго зафиксированному набору устройств.
    fn scene_command(&mut self, scene: SceneState, scope: Vec<(String, u64)>) -> usize {
        if scope.is_empty() {
            self.remote_scene = None;
            return 0;
        }
        let now = Instant::now();
        let mut targets = BTreeMap::new();
        let mut supported = Vec::new();
        for (agent_id, session_id) in scope {
            let (target, capable) =
                self.scene_target_state(&agent_id, session_id, &scene, now);
            if capable {
                supported.push((agent_id.clone(), target.session_id));
            }
            targets.insert(agent_id, target);
        }
        let mut send_error = None;
        let sent = if supported.is_empty() {
            0
        } else {
            let result = self.fleet.controller.handle.as_ref().map_or_else(
                || Err("Fleet-сервер не запущен".to_string()),
                |handle| handle.send_scene(supported.clone(), scene.revision, scene.clone()),
            );
            match result {
                Ok(()) => supported.len(),
                Err(error) => {
                    send_error = Some(error);
                    for (agent_id, _) in &supported {
                        if let Some(target) = targets.get_mut(agent_id) {
                            target.pending = false;
                            target.error = Some(send_error.clone().unwrap_or_default());
                        }
                    }
                    0
                }
            }
        };
        let remote = RemoteScene {
            scene,
            targets,
        };
        let summary = remote.summary();
        self.remote_scene = Some(remote);
        self.ui.status = if let Some(error) = send_error {
            format!("{summary}: {error}")
        } else if sent > 0 {
            format!("{summary}; команда отправлена")
        } else {
            summary
        };
        sent
    }

    fn scene_timer_state(&self, revision: u64) -> SceneTimer {
        let info = self.stage.timer.info();
        SceneTimer {
            countdown: info.countdown,
            total: info.total,
            elapsed_ms: info.elapsed,
            running: info.running,
            revision,
        }
    }

    fn scene_state(&self, kind: SceneKind) -> SceneState {
        let revision = next_presentation_id();
        SceneState {
            kind,
            timer: (kind == SceneKind::Timer)
                .then(|| self.scene_timer_state(revision)),
            revision,
        }
    }

    fn scene_send_kind(&mut self, kind: SceneKind) {
        // Область действия фиксируется до Close: координатор может сразу
        // очистить active, и повторный выбор устройств дал бы другую группу.
        let (scope, local) = self.scene_scope();
        if self
            .show_control
            .active()
            .is_some_and(|active| !active.closing)
            && !self.fleet_close_presentations()
        {
            return;
        }
        let scene = self.scene_state(kind);
        let sent = self.scene_command(scene, scope.clone());
        if local || (sent == 0 && scope.is_empty()) {
            match kind {
                SceneKind::Background => self.act(Cmd::Background),
                SceneKind::Clock => self.act(Cmd::Clock),
                SceneKind::Timer => self.act(Cmd::Timer),
            }
        }
    }

    pub(crate) fn scene_background(&mut self) {
        self.scene_send_kind(SceneKind::Background);
    }

    pub(crate) fn scene_clock(&mut self) {
        self.scene_send_kind(SceneKind::Clock);
    }

    pub(crate) fn scene_timer(&mut self) {
        self.scene_send_kind(SceneKind::Timer);
    }

    /// Изменение локального демонстрационного таймера применяется к уже
    /// зафиксированному набору устройств без ежесекундной рассылки.
    pub(crate) fn scene_timer_changed(&mut self) {
        let Some(targets) = self.remote_scene.as_ref().and_then(|remote| {
            (remote.kind() == SceneKind::Timer).then(|| {
                remote
                    .targets
                    .iter()
                    .map(|(agent_id, target)| (agent_id.clone(), target.session_id))
                    .collect::<Vec<_>>()
            })
        }) else {
            return;
        };
        let scene = self.scene_state(SceneKind::Timer);
        let _ = self.scene_command(scene, targets);
    }

    pub(crate) fn scene_close(&mut self) {
        if self.show_control.active().is_some()
            || self.show_control.retired().next().is_some()
        {
            self.fleet_close_presentations();
            return;
        }
        // Без активного материала «Закрыть показ» возвращает сцену в фон,
        // не создавая фиктивный show_id.
        let (scope, local) = self.scene_scope();
        let sent = self.scene_command(self.scene_state(SceneKind::Background), scope.clone());
        if local && sent == 0 {
            self.act(Cmd::Background);
        }
    }

    pub(crate) fn show_next(&mut self) {
        if self.ppt.closing.is_some() {
            self.ui.status = "PowerPoint оператора закрывается".into();
            return;
        }
        let now = Instant::now();
        let mut next = || next_presentation_id();
        match self.show_control.next(now, &mut next) {
            Ok(plan) => {
                self.ui.status.clear();
                self.dispatch_navigation_plan(plan);
            }
            Err(error) => self.ui.status = error,
        }
    }

    pub(crate) fn show_prev(&mut self) {
        if self.ppt.closing.is_some() {
            self.ui.status = "PowerPoint оператора закрывается".into();
            return;
        }
        let now = Instant::now();
        let mut next = || next_presentation_id();
        match self.show_control.prev(now, &mut next) {
            Ok(plan) => {
                self.ui.status.clear();
                self.dispatch_navigation_plan(plan);
            }
            Err(error) => self.ui.status = error,
        }
    }

    /// Единая маршрутизация шага назад для кнопок и клавиатуры.
    /// Активная группа имеет приоритет над независимым локальным показом.
    /// 8.10 FIX: операторский PowerPoint не participant, но интерфейсные
    /// стрелки должны обновлять и его. Локальный участник обрабатывается
    /// существующим dispatch, поэтому команда отправляется только для
    /// отдельного operator runtime.
    pub(crate) fn presentation_prev(&mut self) {
        if self.show_control.active().is_some() {
            self.show_prev();
        } else if self.session.show.is_some() {
            self.act(Cmd::Prev);
        }
    }

    /// Единая маршрутизация шага вперёд для кнопок и клавиатуры.
    pub(crate) fn presentation_next(&mut self) {
        if self.show_control.active().is_some() {
            self.show_next();
        } else if self.session.show.is_some() {
            self.act(Cmd::Next);
        }
    }

    /// Двойной клик по материалу: выбранные удалённые устройства запускают
    /// группу, иначе используется обычный локальный показ. Ошибка группы не
    /// откатывается скрытно в локальный запуск.
    pub(crate) fn launch_material_from_list(&mut self, id: u64) {
        self.ui.selected = Some(id);
        if self.show_control.selected_targets().is_empty() {
            self.act(Cmd::Open { id });
        } else {
            self.fleet_open_selected_presentation();
        }
    }

    pub(crate) fn show_media(
        &mut self,
        shape_id: i32,
        control: crate::fleet::protocol::MediaControl
    ) {
        let Some(slide) = self
            .show_control
            .active()
            .and_then(|active| active.target_slide.index())
        else {
            self.ui.status = "Нет активного слайда для управления медиа".into();
            return;
        };
        let mut next = || next_presentation_id();
        match self.show_control.media_control(slide, shape_id, control, &mut next) {
            Ok(plan) => {
                self.ui.status.clear();
                self.dispatch_navigation_plan(plan);
            }
            Err(error) => self.ui.status = error,
        }
    }

    pub(crate) fn show_go_to(&mut self, number: u32) {
        if self.ppt.closing.is_some() {
            self.ui.status = "PowerPoint оператора закрывается".into();
            return;
        }
        let now = Instant::now();
        let mut next = || next_presentation_id();
        match self.show_control.go_to(number, now, &mut next) {
            Ok(plan) => {
                self.ui.status.clear();
                self.dispatch_navigation_plan(plan);
            }
            Err(error) => self.ui.status = error,
        }
    }

    /// End: последний слайд известного размера группы. При неизвестном
    /// количестве слайдов переход не выдумывается.
    pub(crate) fn show_go_to_last(&mut self) {
        if self.ppt.closing.is_some() {
            self.ui.status = "PowerPoint оператора закрывается".into();
            return;
        }
        let Some(active) = self.show_control.active() else {
            self.ui.status = "Нет активной группы показа".into();
            return;
        };
        match active.total_slides {
            Some(total) if total >= 1 => self.show_go_to(total),
            _ => {
                self.ui.status = if active.kind == Some(crate::material::MaterialKind::Pdf) {
                    "Количество страниц группы ещё неизвестно; дождитесь подтверждения позиции".into()
                } else {
                    "Количество слайдов группы ещё неизвестно; дождитесь подтверждения позиции".into()
                };
            }
        }
    }

    pub(crate) fn show_synchronize(&mut self) {
        let now = Instant::now();
        let mut next = || next_presentation_id();
        match self.show_control.synchronize(now, &mut next) {
            Ok(plan) => {
                let count = plan.commands.len() + usize::from(plan.local_target.is_some());
                let notice = plan.notice.clone();
                self.dispatch_navigation_plan(plan);
                if notice.is_none() {
                    self.ui.status = if count == 0 {
                        "Синхронизация: все доступные участники уже на целевой позиции".into()
                    } else {
                        format!("Синхронизация: отправлено корректирующих команд {count}")
                    };
                }
                self.fleet_recovery_tick();
            }
            Err(error) => self.ui.status = error,
        }
    }

    pub(crate) fn show_assign_chairman(&mut self, agent_id: &str) {
        let now = Instant::now();
        match self.show_control.begin_chairman_transfer(agent_id, now) {
            Ok(false) => {
                self.ui.status = if matches!(
                    self.show_control.control_source(),
                    crate::show_coordinator::ControlSource::Chairman(_)
                ) {
                    "Это устройство уже управляет показом как председатель".into()
                } else {
                    "Подготовка этого устройства уже идёт".into()
                };
            }
            Ok(true) => {
                self.ui.status =
                    "Подготовка председателя: переключение режимов и позиции".into();
                // Raster остальным готовится существующим механизмом 7.IMG.2.
                if self
                    .show_control
                    .active()
                    .and_then(|active| active.kind)
                    == Some(crate::material::MaterialKind::PowerPoint)
                {
                    if let Some(item_id) = self.active_material_item_id() {
                        self.raster.prepare_all(item_id);
                        self.preview_select_item(item_id);
                    }
                }
                self.fleet_chairman_tick();
            }
            Err(error) => {
                self.ui.status = format!("Нельзя назначить председателя: {error}");
            }
        }
    }

    pub(crate) fn show_cancel_chairman(&mut self) {
        match self.show_control.cancel_chairman_transfer() {
            Ok(()) => {
                self.ui.status = "Назначение председателя отменено; управление у оператора".into();
                self.fleet_chairman_tick();
            }
            Err(error) => self.ui.status = error,
        }
    }

    pub(crate) fn show_capture_control(&mut self) {
        match self.show_control.capture_control() {
            Ok(()) => {
                self.ui.status = "Управление возвращено оператору".into();
                self.fleet_chairman_tick();
            }
            Err(error) => self.ui.status = error,
        }
    }

    pub(crate) fn show_restore_all(&mut self) {
        if self.ppt.closing.is_some() {
            // Restore — явное действие оператора: даём застрявшему Closing
            // ещё одну ограниченную попытку безопасно найти и отпустить
            // управляемый документ, не завершая чужие процессы. Операторский
            // runtime продолжит восстановление после подтверждения Closed.
            if self.operator_ppt_group.is_some() {
                self.show_restore_operator_runtime(Instant::now());
            } else if !self.request_ppt_runtime_recovery(true) {
                self.ui.status = "PowerPoint оператора закрывается".into();
            }
            return;
        }
        self.show_restore_targets(None);
    }

    pub(crate) fn show_restore_agent(&mut self, agent_id: &str) {
        if self.ppt.closing.is_some() {
            self.ui.status = "PowerPoint оператора закрывается".into();
            return;
        }
        self.show_restore_targets(Some(agent_id));
    }

    /// BUG-810-19: операторский PowerPoint исправен, даже если он не выбран
    /// участником группы. Проверяется именно его show_id/материал/окно.
    pub(crate) fn operator_ppt_show_healthy(&self) -> bool {
        let Some(group_id) = self.operator_ppt_group else { return false };
        let Some(item_id) = self.operator_ppt_item else { return false };
        let Some(active) = self.show_control.active() else { return false };
        if active.group_id != group_id || active.closing {
            return false;
        }
        let Some(show) = self.session.show.as_ref() else { return false };
        if show.id != item_id {
            return false;
        }
        matches!(
            &show.kind,
            ShowKind::Ppt(ppt)
                if ppt.phase == PptPhase::Shown
                    && ppt.hwnd != 0
                    && crate::ppt::slideshow_window_valid(ppt.hwnd)
        )
    }

    pub(crate) fn operator_ppt_embed_restore_needed(&self) -> bool {
        self.local_ppt_runtime_windowed()
            && !self.ppt_embed_detached
            && self.ppt_embed.as_ref().is_none_or(|embed| !embed.is_alive())
    }

    /// Запустить отдельное восстановление операторского PowerPoint. Не
    /// изменяет цель группы и не создаёт второго участника.
    fn show_restore_operator_runtime(&mut self, now: Instant) {
        let Some(active) = self.show_control.active() else { return };
        if active.closing || active.kind != Some(crate::material::MaterialKind::PowerPoint) {
            return;
        }
        let Some(group_id) = self.operator_ppt_group else { return };
        if active.group_id != group_id {
            return;
        }
        let item_id = self
            .active_material_item_id()
            .or(self.operator_ppt_item)
            .or(self.recovery_material_item_id);
        let Some(item_id) = item_id else {
            self.operator_ppt_restore = None;
            self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                outcome: show_coordinator::RestoreOutcome::Impossible,
                detail: "Операторский PowerPoint: материал группы не найден в списке".into(),
            });
            return;
        };
        if self.operator_ppt_show_healthy() {
            if self.operator_ppt_embed_restore_needed() {
                self.operator_ppt_restore = Some(crate::OperatorPptRestore {
                    group_id,
                    item_id,
                    sha256: active.material.sha256.clone(),
                    started: now,
                    attempts: 0,
                    last_request_at: Some(now),
                });
                self.ppt_embed_failed = None;
                self.ppt_embed_error = None;
                self.ctx.request_repaint();
                self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                    outcome: show_coordinator::RestoreOutcome::InProgress,
                    detail: "Окно PowerPoint оператора найдено; ожидается подтверждение встраивания"
                        .into(),
                });
                return;
            }
            self.operator_ppt_restore = None;
            self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                outcome: show_coordinator::RestoreOutcome::AlreadyHealthy,
                detail: "PowerPoint оператора уже работает; повторный запуск не нужен".into(),
            });
            return;
        }
        self.operator_ppt_restore = Some(crate::OperatorPptRestore {
            group_id,
            item_id,
            sha256: active.material.sha256.clone(),
            started: now,
            attempts: 0,
            last_request_at: None,
        });
        self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
            outcome: show_coordinator::RestoreOutcome::InProgress,
            detail: "PowerPoint оператора восстанавливается; Agent не перезапускаются".into(),
        });
        if self.ppt.closing.is_some() {
            self.request_ppt_runtime_recovery(true);
            return;
        }
        self.operator_ppt_restore_tick(now);
    }

    pub(crate) fn operator_ppt_restore_tick(&mut self, now: Instant) {
        let Some(mut pending) = self.operator_ppt_restore.clone() else { return };
        let Some(active) = self.show_control.active() else {
            self.operator_ppt_restore = None;
            self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                outcome: show_coordinator::RestoreOutcome::Unavailable,
                detail: "Групповой показ завершился; восстановление PowerPoint оператора отменено"
                    .into(),
            });
            return;
        };
        if active.group_id != pending.group_id
            || active.closing
            || active.kind != Some(crate::material::MaterialKind::PowerPoint)
            || !active.material.sha256.eq_ignore_ascii_case(&pending.sha256)
        {
            self.operator_ppt_restore = None;
            self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                outcome: show_coordinator::RestoreOutcome::Unavailable,
                detail: "Группа завершается или материал сменился; восстановление отменено".into(),
            });
            return;
        }
        if self.operator_ppt_show_healthy() {
            if self.operator_ppt_embed_restore_needed() {
                if pending.started.elapsed() > Duration::from_secs(15) {
                    self.operator_ppt_restore = None;
                    self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                        outcome: show_coordinator::RestoreOutcome::Unconfirmed,
                        detail: "Окно PowerPoint открыто, но встраивание не подтверждено за 15 с"
                            .into(),
                    });
                    return;
                }
                self.ppt_embed_failed = None;
                self.ppt_embed_error = None;
                self.ctx.request_repaint();
                self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                    outcome: show_coordinator::RestoreOutcome::InProgress,
                    detail: "PowerPoint оператора открыт; ожидается подтверждение встраивания"
                        .into(),
                });
                return;
            }
            let position_ready = self
                .operator_group_runtime_gen()
                .is_some_and(|gen| self.show_control.operator_target_reached(gen));
            if !position_ready {
                if pending.started.elapsed() > Duration::from_secs(15) {
                    self.operator_ppt_restore = None;
                    self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                        outcome: show_coordinator::RestoreOutcome::Unconfirmed,
                        detail: "PowerPoint оператора открыт, но позиция группы не подтверждена"
                            .into(),
                    });
                } else {
                    self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                        outcome: show_coordinator::RestoreOutcome::InProgress,
                        detail: "PowerPoint оператора готов; позиция группы догоняется".into(),
                    });
                }
                return;
            }
            self.operator_ppt_restore = None;
            self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                outcome: show_coordinator::RestoreOutcome::Restored,
                detail: "PowerPoint оператора восстановлен на актуальной позиции".into(),
            });
            return;
        }
        if self.ppt.closing.is_some() {
            self.request_ppt_runtime_recovery(false);
            return;
        }
        if let Some(show) = self.session.show.as_ref() {
            if show.id != pending.item_id {
                self.operator_ppt_restore = None;
                self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                    outcome: show_coordinator::RestoreOutcome::Impossible,
                    detail: "Локальный показ занят независимым материалом; он не заменён".into(),
                });
                return;
            }
            if matches!(&show.kind, ShowKind::Ppt(ppt) if ppt.phase != PptPhase::Shown) {
                if pending.started.elapsed() > Duration::from_secs(15) {
                    self.operator_ppt_restore = None;
                    self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                        outcome: show_coordinator::RestoreOutcome::Unconfirmed,
                        detail: "PowerPoint оператора не подтвердил готовность за 15 с".into(),
                    });
                }
                return;
            }
        }
        if pending.started.elapsed() > Duration::from_secs(15) || pending.attempts >= 2 {
            self.operator_ppt_restore = None;
            self.operator_ppt_restore_result = Some(show_coordinator::RestoreResult {
                outcome: show_coordinator::RestoreOutcome::Unconfirmed,
                detail: "PowerPoint оператора не удалось открыть; нужна повторная попытка".into(),
            });
            return;
        }
        if pending
            .last_request_at
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(1))
        {
            return;
        }
        pending.attempts = pending.attempts.saturating_add(1);
        pending.last_request_at = Some(now);
        let item_id = pending.item_id;
        self.operator_ppt_restore = Some(pending);
        self.act(Cmd::Open { id: item_id });
    }

    fn show_restore_targets(&mut self, agent_id: Option<&str>) {
        let now = Instant::now();
        if agent_id.is_none() {
            self.show_restore_operator_runtime(now);
        }
        let local_requested = self.show_control.active().is_some_and(|active| {
            active.participants.contains_key(show_coordinator::LOCAL_TARGET)
                && agent_id.is_none_or(|agent_id| agent_id == show_coordinator::LOCAL_TARGET)
        });
        let local_matches = self.stage88_local_show_matches();
        let local_conflict = local_requested && self.session.show.is_some() && !local_matches;
        let local_missing = local_requested && self.session.show.is_none();
        let mut next = || next_presentation_id();
        let result = match agent_id {
            Some(agent_id) => self.show_control.restore_agent_at(agent_id, now, &mut next),
            None => self.show_control.restore_all(now, &mut next)
        };
        match result {
            Ok(mut plan) => {
                if local_conflict {
                    plan.local_target = None;
                    self.show_control.cancel_local_restore(
                        "Локальный показ занят независимым материалом; он не закрыт и не заменён".into()
                    );
                } else if local_missing {
                    let local_gen = self.local_group_participant_gen();
                    let release_unconfirmed = local_gen.is_some_and(|gen| {
                        self.ppt.opened_gens.contains(&gen) && !self.ppt.closed_gens.contains(&gen)
                    });
                    if release_unconfirmed {
                        plan.local_target = None;
                        self.show_control.fail_restore(
                            show_coordinator::LOCAL_TARGET,
                            show_coordinator::RestoreOutcome::Unconfirmed,
                            "Прежний локальный runtime ещё не подтвердил освобождение; новый не создан".into()
                        );
                    } else if let Err(error) = self.stage88_schedule_local_restore() {
                        plan.local_target = None;
                        self.show_control.fail_restore(
                            show_coordinator::LOCAL_TARGET,
                            show_coordinator::RestoreOutcome::Impossible,
                            error
                        );
                    }
                } else if local_requested && local_matches {
                    self.recovery_source_error = None;
                    let video = self
                        .show_control
                        .active()
                        .is_some_and(|active| {
                            active.kind == Some(crate::material::MaterialKind::Video)
                        });
                    if !video {
                        self.show_control.on_local_focus(fleet::protocol::PresentationFocus::Unknown);
                        self.act(Cmd::RestoreFocus);
                    }
                }
                self.dispatch_navigation_plan(plan);
                self.ui.status = "Комплексное восстановление запрошено; итоги показаны по каждому устройству".into();
                self.fleet_recovery_tick();
                self.show_control.restore_tick(Instant::now());
            }
            Err(error) => self.ui.status = error,
        }
    }

    fn stage88_local_show_matches(&self) -> bool {
        let Some(show) = self.session.show.as_ref() else { return false };
        let Some(active) = self.show_control.active() else { return false };
        let Some(local) = active.participants.get(show_coordinator::LOCAL_TARGET) else { return false };
        if local.show_id != show.gen {
            return false;
        }
        if let Some(item_id) = self.recovery_material_item_id {
            if item_id != show.id {
                return false;
            }
        }
        self.fleet.controller.sync.as_ref().is_none_or(|sync| {
            let snapshot = sync.snapshot();
            snapshot.materials.get(&format!("i:{}", show.id)).and_then(|material| material.file.as_ref())
                .is_none_or(|file| {
                    file.sha256.eq_ignore_ascii_case(&active.material.sha256)
                        && file.size == active.material.size
                })
        })
    }

    fn stage88_schedule_local_restore(&mut self) -> Result<(), String> {
        let (show_id, target, sha256, kind) = {
            let active = self.show_control.active().ok_or("нет активной группы показа")?;
            let local = active.participants.get(show_coordinator::LOCAL_TARGET)
                .ok_or("локальный Controller не участвует в активном показе")?;
            (
                local.show_id,
                active.target_slide.index().unwrap_or(1),
                active.material.sha256.clone(),
                active.kind
            )
        };
        let item_id = self.active_material_item_id().or(self.recovery_material_item_id)
            .filter(|item_id| self.session.items.iter().any(|item| item.id == *item_id))
            .ok_or("Локальный материал не найден в списке; повторное открытие невозможно")?;
        self.recovery_source_error = None;
        self.recovery_local_hold = true;
        self.recovery_local_seek = None;
        self.recovery_local_pending = Some(RecoveryLocalOpen {
            item_id,
            show_id,
            sha256,
            target
        });
        if kind == Some(crate::material::MaterialKind::Video) {
            self.show_control.note_restore(
                show_coordinator::LOCAL_TARGET,
                "Локальный видеопроигрыватель будет подготовлен без запуска и без seek".into()
            );
        } else {
            self.preview_select_item(item_id);
        }
        Ok(())
    }

    fn stage88_pump_local_restore(&mut self) {
        if self.session.show.is_some() || self.recovery_local_hold {
            return;
        }
        if !self.show_control.restore_result(show_coordinator::LOCAL_TARGET)
            .is_some_and(|result| result.outcome == show_coordinator::RestoreOutcome::InProgress)
        {
            return;
        }
        let local_idle = self.show_control.active().is_some_and(|active| {
            active.participants.get(show_coordinator::LOCAL_TARGET).is_some_and(|local| {
                matches!(local.phase, fleet::protocol::PresentationPhase::Idle | fleet::protocol::PresentationPhase::Failed)
            })
        });
        if !local_idle {
            return;
        }
        let local_gen = self.local_group_participant_gen();
        let release_unconfirmed = local_gen.is_some_and(|gen| {
            self.ppt.opened_gens.contains(&gen) && !self.ppt.closed_gens.contains(&gen)
        });
        if release_unconfirmed {
            self.show_control.fail_restore(
                show_coordinator::LOCAL_TARGET,
                show_coordinator::RestoreOutcome::Unconfirmed,
                "Прежний локальный runtime ещё не подтвердил освобождение; новый не создан".into()
            );
        } else if let Err(error) = self.stage88_schedule_local_restore() {
            self.show_control.fail_restore(
                show_coordinator::LOCAL_TARGET,
                show_coordinator::RestoreOutcome::Impossible,
                error
            );
        }
    }

    pub(crate) fn show_control_tick(&mut self) {
        let now = Instant::now();
        self.operator_ppt_restore_tick(now);
        self.show_control.expire(now);
        self.show_control.expire_transitions(now);
        let local_focus = match &self.ppt.focus {
            PptFocus::Ok => fleet::protocol::PresentationFocus::Confirmed,
            PptFocus::Lost { .. } | PptFocus::RestoreFailed { .. } => {
                fleet::protocol::PresentationFocus::Unconfirmed
            }
            PptFocus::Unknown | PptFocus::Restoring { .. } => fleet::protocol::PresentationFocus::Unknown
        };
        self.show_control.on_local_focus(local_focus);
        if self.show_control.restore_result(show_coordinator::LOCAL_TARGET)
            .is_some_and(|result| result.outcome == show_coordinator::RestoreOutcome::InProgress)
        {
            if let Some(error) = self.recovery_source_error.clone() {
                self.show_control.fail_restore(
                    show_coordinator::LOCAL_TARGET,
                    show_coordinator::RestoreOutcome::Impossible,
                    error
                );
            }
        }
        self.show_control.restore_tick(now);
        self.stage88_pump_local_restore();
        if let Some(reason) = self.show_control.validate_chairman() {
            self.ui.status = format!("Управление возвращено оператору: {reason}");
        }
        let mut next = || next_presentation_id();
        let transition_nav = self.show_control.sync_transition_targets(now, &mut next);
        self.dispatch_navigation_plan(transition_nav);
        self.fleet_display_transition_tick();
        let active_closing = self.show_control.active().is_some_and(|active| active.closing);
        if let Some(gen) = self.local_group_video_gen() {
            let material_sha = self
                .show_control
                .active()
                .map(|active| active.material.sha256.clone());
            if let (Some(sha), Some(show)) = (material_sha.as_deref(), self.session.show.as_ref()) {
                if let ShowKind::Video(video) = &show.kind {
                    self.show_control
                        .on_local_video_status(gen, video.protocol_status(gen, sha));
                }
            }
            let confirmed = self
                .show_control
                .video_status(show_coordinator::LOCAL_TARGET)
                .and_then(|video| video.muted_confirmed);
            let mute_gap = self
                .show_control
                .video_desired_muted(show_coordinator::LOCAL_TARGET)
                .is_some_and(|desired| confirmed != Some(desired))
                && self
                    .show_control
                    .video_status(show_coordinator::LOCAL_TARGET)
                    .is_some()
                && self
                    .show_control
                    .active()
                    .and_then(|active| active.participants.get(show_coordinator::LOCAL_TARGET))
                    .is_some_and(|local| local.video.muted_pending.is_none());
            if mute_gap {
                let desired = self
                    .show_control
                    .video_desired_muted(show_coordinator::LOCAL_TARGET)
                    .unwrap_or(false);
                let mut next_mute = || next_presentation_id();
                if let Ok(plan) = self.show_control.video_set_muted_agent(
                    show_coordinator::LOCAL_TARGET,
                    desired,
                    &mut next_mute
                ) {
                    self.dispatch_navigation_plan(plan);
                }
            }
        } else if let Some(gen) = self.local_group_show_gen() {
            let (phase, pages) = self.session.show.as_ref().map_or(
                (fleet::protocol::PresentationPhase::Preparing, 1),
                |show| {
                    let phase = match &show.kind {
                        ShowKind::Ppt(ppt) if matches!(ppt.phase, PptPhase::Shown | PptPhase::RestoreReveal(_)) => {
                            fleet::protocol::PresentationPhase::Shown
                        }
                        ShowKind::Image(_) if self.stage.visible => fleet::protocol::PresentationPhase::Shown,
                        _ => fleet::protocol::PresentationPhase::Preparing,
                    };
                    (phase, show.pages.max(1))
                },
            );
            // Начальное Show.page = 0 не выдаётся за подтверждённый слайд 1:
            // до первого COM Pos позиция неизвестна.
            let current = if phase == fleet::protocol::PresentationPhase::Shown {
                self.ppt.pos.and_then(|(pos_gen, current, _)| {
                    (pos_gen == gen && current > 0).then_some(current)
                })
            } else {
                None
            };
            let total = self
                .ppt
                .pos
                .filter(|(pos_gen, _, total)| *pos_gen == gen && *total > 0)
                .map(|(_, _, total)| total)
                .or_else(|| u32::try_from(pages).ok());
            // Шаг анимации относится только к текущему подтверждённому
            // слайду этого поколения; иначе координатор получил бы шаг
            // предыдущего слайда после перехода.
            let (click_index, click_count) = self
                .ppt
                .click
                .filter(|click| click.gen == gen && Some(click.slide) == current)
                .map(|click| (click.index, click.count))
                .unwrap_or((None, None));
            if phase == fleet::protocol::PresentationPhase::Shown {
                if let Some(slide) = current {
                    let (presentation_sha256, authority_epoch) = self
                        .show_control
                        .active()
                        .map(|active| {
                            (
                                active.material.sha256.clone(),
                                self.show_control.authority_epoch()
                            )
                        })
                        .expect("local group has an active show");
                    let event = show_coordinator::LocalNavigationEvent {
                        show_id: gen,
                        presentation_sha256,
                        slide,
                        click_index,
                        click_count,
                        authority_epoch
                    };
                    let navigation = {
                        let mut next = || next_presentation_id();
                        self.show_control.on_local_navigation(
                            &event,
                            total,
                            now,
                            &mut next
                        )
                    };
                    self.dispatch_navigation_plan(navigation);
                } else {
                    self.show_control.on_local_position_clicked(
                        gen,
                        phase,
                        None,
                        total,
                        None,
                        None,
                        now
                    );
                }
            } else {
                self.show_control.on_local_position_clicked(
                    gen,
                    phase,
                    current,
                    total,
                    click_index,
                    click_count,
                    now
                );
            }
            if self.ppt.media_polled.elapsed() >= std::time::Duration::from_millis(500) {
                self.ppt.media_polled = now;
                self.ppt.host.media_poll();
            }
            let media = self
                .session
                .show
                .as_ref()
                .and_then(|show| match &show.kind {
                    ShowKind::Ppt(p) if p.media.0 == show.page + 1 => Some(
                        p.media
                            .1
                            .iter()
                            .map(|item| crate::fleet::protocol::MediaObjectStatus {
                                shape_id: item.id,
                                name: item.name.clone(),
                                video: item.video,
                                state: item.state_known.then_some(match item.state {
                                    0 => crate::fleet::protocol::MediaPlaybackState::Playing,
                                    1 => crate::fleet::protocol::MediaPlaybackState::Paused,
                                    2 => crate::fleet::protocol::MediaPlaybackState::Stopped,
                                    _ => crate::fleet::protocol::MediaPlaybackState::NotStarted
                                }),
                                position: item.pos_known.then_some(item.pos),
                                duration: item.dur_known.then_some(item.dur),
                                rect: item.rect
                            })
                            .collect()
                    ),
                    _ => None
                });
            if let Some(slide) = current {
                self.show_control.on_local_media(gen, slide, media);
            }
        } else if let Some(gen) = self.operator_group_runtime_gen() {
            let Some((group_id, material)) = self.show_control.active().map(|active| {
                (active.group_id, active.material.clone())
            }) else {
                return;
            };
            if !self
                .show_control
                .note_operator_runtime(group_id, gen, material.clone())
            {
                return;
            }
            let (phase, pages) = self.session.show.as_ref().map_or(
                (fleet::protocol::PresentationPhase::Preparing, 1),
                |show| {
                    let phase = match &show.kind {
                        ShowKind::Ppt(ppt) if ppt.phase == PptPhase::Shown => {
                            fleet::protocol::PresentationPhase::Shown
                        }
                        _ => fleet::protocol::PresentationPhase::Preparing,
                    };
                    (phase, show.pages.max(1))
                },
            );
            let current = if phase == fleet::protocol::PresentationPhase::Shown {
                self.ppt.pos.and_then(|(pos_gen, current, _)| {
                    (pos_gen == gen && current > 0).then_some(current)
                })
            } else {
                None
            };
            let total = self
                .ppt
                .pos
                .filter(|(pos_gen, _, total)| *pos_gen == gen && *total > 0)
                .map(|(_, _, total)| total)
                .or_else(|| u32::try_from(pages).ok());
            let (click_index, click_count) = self
                .ppt
                .click
                .filter(|click| click.gen == gen && Some(click.slide) == current)
                .map(|click| (click.index, click.count))
                .unwrap_or((None, None));
            let position_changed = self
                .show_control
                .on_operator_position(
                    gen,
                    phase,
                    current,
                    total,
                    click_index,
                    click_count,
                );
            if phase == fleet::protocol::PresentationPhase::Shown && position_changed {
                if let Some(slide) = current {
                    let event = show_coordinator::LocalNavigationEvent {
                        show_id: gen,
                        presentation_sha256: material.sha256.clone(),
                        slide,
                        click_index,
                        click_count,
                        authority_epoch: self.show_control.authority_epoch(),
                    };
                    let navigation = {
                        let mut next = || next_presentation_id();
                        self.show_control.on_operator_navigation(
                            &event,
                            total,
                            now,
                            &mut next,
                        )
                    };
                    self.dispatch_navigation_plan(navigation);
                }
            }
            if phase == fleet::protocol::PresentationPhase::Shown {
                if let Some(operation) =
                    self.show_control.operator_command_timeout(gen, now)
                {
                    // Не ждём потерянное GotoCompleted бесконечно. Снимаем
                    // только ожидание подтверждения; фактическая позиция
                    // сверяется ниже, а новая команда остаётся одной
                    // последней целью в pending. Работающий COM-вызов не
                    // прерывается.
                    self.show_control.operator_command_failed(gen, operation);
                    self.ui.status = format!(
                        "Локальный PowerPoint: переход {operation} не подтверждён; выполняется сверка позиции"
                    );
                    jlog!(
                        "[FleetController] OPERATOR_NAV_TIMEOUT_CLEARED gen={} operation={operation}",
                        gen
                    );
                }
                let mut next = || next_presentation_id();
                let _ = self.show_control.ensure_operator_target(gen, &mut next);
                if let Some(command) = self.show_control.take_operator_command(gen) {
                    self.send_operator_runtime_command(gen, &command);
                }
            }
            if self.ppt.media_polled.elapsed() >= std::time::Duration::from_millis(500) {
                self.ppt.media_polled = now;
                self.ppt.host.media_poll();
            }
        } else if self.session.show.is_some() {
            // Независимый материал заменил локального участника группы:
            // группа продолжает удалённый показ и не закрывает новый материал.
            self.show_control.local_replaced();
        } else if let Some(gen) = self.local_group_participant_gen() {
            if self.recovery_local_hold {
                // Локальный runtime ещё не открыт после восстановления; не
                // выдаём это за намеренный Escape.
                self.pump_local_goto();
                return;
            }
            let no_live_document = self.ppt.closed_gens.contains(&gen)
                || !self.ppt.opened_gens.contains(&gen);
            if no_live_document {
                if active_closing {
                    self.show_control.confirm_local_closed(gen);
                } else {
                    self.show_control.local_ended(gen);
                }
            }
        }
        self.pump_local_goto();
    }

    fn fleet_recovery_tick(&mut self) {
        // Agent, исключённый из новой группы, мог остаться offline со старым
        // показом. После reconnect закрываем именно его retired-показ, не
        // открывая на исключённом устройстве актуальный материал.
        let now = Instant::now();
        let mut close_next = || next_presentation_id();
        let retired_closes = self.show_control.retired_close_requests(now, &mut close_next);
        if !retired_closes.is_empty() {
            self.dispatch_close_targets(retired_closes, now);
        }
        // Текущий слайд Raster-recovery получает приоритет Current в подготовке
        // и передаче PNG, даже если предпросмотр открыт на другом слайде.
        if let Some((item_id, slide)) = self.recovery_raster_target() {
            self.raster.set_recovery_target(item_id, slide);
        } else {
            self.raster.clear_recovery_target();
        }
        let requests = self.show_control.recovery_requests();
        if requests.is_empty() {
            return;
        }
        let Some(snapshot) = self.fleet.controller.sync.as_ref().map(|sync| sync.snapshot()) else { return };
        let raster_slide = self
            .show_control
            .active()
            .and_then(|active| active.target_slide.index());
        for request in requests {
            if request.display_mode == crate::material::DisplayMode::Raster {
                let Some(item_id) = self.active_material_item_id() else { continue };
                let Some(slide) = raster_slide.or(request.slide) else { continue };
                let material_key = format!("i:{item_id}");
                match snapshot.raster_slide_checked(
                    &material_key,
                    &request.file.sha256,
                    crate::fleet::raster::RASTER_PROFILE_1920X1080,
                    crate::fleet::raster::RASTER_EXPORT_VERSION,
                    &request.agent_id,
                    slide,
                ) {
                    Some(crate::fleet::sync::RasterSlideTransferState::Ready) => {}
                    Some(crate::fleet::sync::RasterSlideTransferState::Failed(error)) => {
                        self.show_control.recovery_note_error(
                            &request.agent_id,
                            format!("PNG слайда {slide} не готов: {error}"),
                        );
                        if let Some(asset) = self.show_control.recovery_asset_request(&request.agent_id) {
                            if let Some(sync) = self.fleet.controller.sync.as_ref() {
                                sync.recheck_raster_slide(
                                    request.agent_id.clone(),
                                    material_key,
                                    crate::fleet::raster::RASTER_PROFILE_1920X1080.into(),
                                    crate::fleet::raster::RASTER_EXPORT_VERSION,
                                    asset.slide.unwrap_or(slide),
                                );
                            }
                        }
                        continue;
                    }
                    _ => continue,
                }
                if let Some(asset) = self.show_control.recovery_asset_request(&request.agent_id) {
                    // Ранее полученный Ready не считается вечной гарантией:
                    // существующий Transfer заново проверит файл на Agent.
                    if let Some(sync) = self.fleet.controller.sync.as_ref() {
                        sync.recheck_raster_slide(
                            request.agent_id.clone(),
                            material_key,
                            crate::fleet::raster::RASTER_PROFILE_1920X1080.into(),
                            crate::fleet::raster::RASTER_EXPORT_VERSION,
                            asset.slide.unwrap_or(slide),
                        );
                    }
                    continue;
                }
            } else {
                // Native/PDF/Image: готовность относится именно к желаемым
                // SHA-256 и размеру на этом Agent.
                let ready = snapshot.materials.values().any(|material| {
                    material.file.as_ref().is_some_and(|file| {
                        file.sha256.eq_ignore_ascii_case(&request.file.sha256) && file.size == request.file.size
                    }) && material.agents.get(&request.agent_id).is_some_and(|state| state.ready)
                });
                if !ready {
                    continue;
                }
            }
            let mut next = || next_presentation_id();
            let plan = self.show_control.recover_open(&request, Instant::now(), &mut next);
            self.dispatch_navigation_plan(plan);
        }
    }

    fn recovery_raster_target(&self) -> Option<(u64, u32)> {
        let active = self.show_control.active()?;
        if active.kind != Some(crate::material::MaterialKind::PowerPoint) {
            return None;
        }
        let recovering = active.participants.values().any(|participant| {
            if participant.display_mode != crate::material::DisplayMode::Raster {
                return false;
            }
            if participant.recovery.is_some() {
                return true;
            }
            !participant.locally_closed
                && participant.display_transition.as_ref().is_some_and(|transition| {
                    transition.desired == crate::material::DisplayMode::Raster
                        && transition.phase != show_coordinator::DisplayTransitionPhase::Failed
                })
        });
        if !recovering {
            return None;
        }
        let slide = active.target_slide.index()?;
        Some((self.active_material_item_id()?, slide))
    }

    fn recheck_active_raster(&self, agent_id: &str, slide: u32) {
        let Some(item_id) = self.active_material_item_id() else { return };
        let Some(sync) = self.fleet.controller.sync.as_ref() else { return };
        sync.recheck_raster_slide(
            agent_id.to_string(),
            format!("i:{item_id}"),
            crate::fleet::raster::RASTER_PROFILE_1920X1080.into(),
            crate::fleet::raster::RASTER_EXPORT_VERSION,
            slide,
        );
    }

    fn fleet_return_tick(&mut self) {
        let Some(handle) = self.fleet.controller.handle.as_ref() else {
            self.fleet.controller.return_states.clear();
            return;
        };
        let records = self.fleet.registry.agents().to_vec();
        let known: std::collections::HashSet<String> = records.iter().map(|record| record.agent_id.clone()).collect();
        self.fleet.controller.return_states.retain(|agent_id, _| known.contains(agent_id));
        for record in records {
            if record.state != AgentConnectionState::Online || !record.capabilities.show_return {
                self.fleet.controller.return_states.remove(&record.agent_id);
                continue;
            }
            let state = self.show_control.return_state(&record.agent_id);
            if self.fleet.controller.return_states.get(&record.agent_id)
                == Some(&(record.session_id, state.clone()))
            {
                continue;
            }
            if handle.send_show_return(record.agent_id.clone(), record.session_id, state.clone()).is_ok() {
                self.fleet.controller.return_states.insert(record.agent_id, (record.session_id, state));
            }
        }
    }

    fn fleet_chairman_tick(&mut self) {
        let now = Instant::now();
        if let Some(reason) = self.show_control.validate_chairman() {
            self.ui.status = format!("Управление возвращено оператору: {reason}");
        }
        match self.show_control.chairman_prepare_tick(now) {
            Ok(Some(_)) => {
                if let Some(transfer) = self.show_control.chairman_transfer() {
                    self.fleet.controller.chairman_states.remove(&transfer.candidate);
                    self.fleet.controller.chairman_deliveries.remove(&transfer.candidate);
                }
                self.ui.status = "Полномочия председателя отправляются Agent".into();
            }
            Ok(None) => {}
            Err(error) => {
                self.ui.status = format!("Подготовка председателя: {error}");
            }
        }
        let Some(handle) = self.fleet.controller.handle.as_ref() else {
            self.fleet.controller.chairman_states.clear();
            self.fleet.controller.chairman_deliveries.clear();
            return;
        };
        let records = self.fleet.registry.agents().to_vec();
        let known: std::collections::HashSet<String> =
            records.iter().map(|record| record.agent_id.clone()).collect();
        self.fleet
            .controller
            .chairman_states
            .retain(|agent_id, _| known.contains(agent_id));
        self.fleet
            .controller
            .chairman_deliveries
            .retain(|agent_id, _| known.contains(agent_id));
        let active_kind = self.show_control.active().and_then(|active| active.kind);
        for record in records {
            let chairman_supported = if active_kind == Some(crate::material::MaterialKind::Video) {
                record.capabilities.supports_video_chairman()
            } else {
                record.capabilities.supports_chairman_control()
            };
            if record.state != AgentConnectionState::Online || !chairman_supported {
                self.fleet.controller.chairman_states.remove(&record.agent_id);
                self.fleet.controller.chairman_deliveries.remove(&record.agent_id);
                continue;
            }
            let state = self.show_control.chairman_state_for_agent(&record.agent_id);
            if self.fleet.controller.chairman_states.get(&record.agent_id)
                == Some(&(record.session_id, state.clone()))
            {
                self.fleet.controller.chairman_deliveries.remove(&record.agent_id);
                continue;
            }
            if state.is_none()
                && !self.fleet.controller.chairman_states.contains_key(&record.agent_id)
            {
                continue;
            }
            let mut attempts = 1u8;
            if let Some(pending) = self.fleet.controller.chairman_deliveries.get(&record.agent_id) {
                if pending.session_id != record.session_id || pending.state != state {
                    self.fleet.controller.chairman_deliveries.remove(&record.agent_id);
                } else if now < pending.retry_at {
                    continue;
                } else {
                    attempts = pending.attempts.saturating_add(1);
                    self.fleet.controller.chairman_deliveries.remove(&record.agent_id);
                }
            }
            if attempts > 3 {
                self.show_control.on_chairman_authority_delivered(
                    &record.agent_id,
                    record.session_id,
                    &state,
                    &Err("нет подтверждения доставки полномочий".into()),
                    now
                );
                self.ui.status = "Нет подтверждения доставки полномочий Agent".into();
                continue;
            }
            match handle.send_chairman_authority(
                record.agent_id.clone(),
                record.session_id,
                state.clone()
            ) {
                Ok(()) => {
                    self.fleet.controller.chairman_deliveries.insert(
                        record.agent_id,
                        fleet::ChairmanDelivery {
                            session_id: record.session_id,
                            state,
                            attempts,
                            // Если событие доставки потерялось, запрос повторится.
                            retry_at: now + Duration::from_secs(2),
                        }
                    );
                }
                Err(error) => {
                    if attempts >= 3 {
                        self.show_control.on_chairman_authority_delivered(
                            &record.agent_id,
                            record.session_id,
                            &state,
                            &Err(error.clone()),
                            now
                        );
                        self.ui.status = format!("Не удалось отправить полномочия: {error}");
                    } else {
                        self.fleet.controller.chairman_deliveries.insert(
                            record.agent_id,
                            fleet::ChairmanDelivery {
                                session_id: record.session_id,
                                state,
                                attempts,
                                retry_at: now + Duration::from_millis(300),
                            }
                        );
                    }
                }
            }
        }
    }

    fn fleet_presentation_pending_tick(&mut self) {
        self.show_control.expire(Instant::now());
        let now = Instant::now();
        let mut timed_out = Vec::new();
        for ((agent_id, _), pending) in self.fleet.controller.pending_presentations.iter_mut() {
            if let Some(error) = pending_timeout_error(pending, now) {
                pending.error = Some(error.into());
                if pending.kind == fleet::PendingPresentationKind::Open {
                    timed_out.push((agent_id.clone(), pending.session_id, pending.show_id, pending.operation_id, error));
                }
            }
        }
        for (agent_id, session_id, show_id, operation_id, error) in timed_out {
            if self.show_control.recovery_open_matches(&agent_id, session_id, show_id, operation_id) {
                self.show_control.on_recovery_open_error(&agent_id, session_id, show_id, operation_id, error.into());
            }
            let transition_open = self.show_control.active().is_some_and(|active| {
                active.participants.get(&agent_id).is_some_and(|participant| {
                    participant.display_transition.as_ref().is_some_and(|transition| {
                        transition.phase == show_coordinator::DisplayTransitionPhase::OpeningNew
                            && transition.open_operation == operation_id
                    })
                })
            });
            if transition_open {
                self.show_control.fail_transition(&agent_id, error.into());
            }
        }
    }

    pub(crate) fn fleet_presentation_summary(&self) -> Option<String> {
        let mut starting = 0usize;
        let mut shown = 0usize;
        let mut failed = 0usize;
        let mut unconfirmed = 0usize;
        for status in self.fleet.controller.presentations.values() {
            match status.phase {
                fleet::protocol::PresentationPhase::Idle => continue,
                fleet::protocol::PresentationPhase::Preparing | fleet::protocol::PresentationPhase::Starting | fleet::protocol::PresentationPhase::Closing => starting += 1,
                fleet::protocol::PresentationPhase::Shown => shown += 1,
                fleet::protocol::PresentationPhase::Failed => failed += 1,
            }
            if !status.confirmed {
                unconfirmed += 1;
            }
        }
        let pending = self.fleet.controller.pending_presentations.values().filter(|p| p.error.is_none()).count();
        let pending_errors = self.fleet.controller.pending_presentations.values().filter(|p| p.error.is_some()).count();
        let mut parts = Vec::new();
        if starting > 0 { parts.push(format!("запуск/закрытие: {starting}")); }
        if shown > 0 { parts.push(format!("показ: {shown}")); }
        if failed > 0 { parts.push(format!("ошибка: {failed}")); }
        if pending > 0 { parts.push(format!("ожидает подтверждения: {pending}")); }
        if pending_errors > 0 { parts.push(format!("не подтверждено: {pending_errors}")); }
        if unconfirmed > 0 { parts.push(format!("состояние не подтверждено: {unconfirmed}")); }
        let retired = self.show_control.retired().count();
        if retired > 0 { parts.push(format!("прежние показы без подтверждённого закрытия: {retired}")); }
        if let Some((synced, total)) = self.show_control.sync_summary() {
            parts.push(format!("синхронизировано {synced} из {total}"));
        }
        let runtime = match self.show_control.active().and_then(|active| active.kind) {
            Some(crate::material::MaterialKind::Pdf) => "Agent PDF",
            Some(crate::material::MaterialKind::Image) => "Agent Image",
            _ => "Agent PowerPoint",
        };
        (!parts.is_empty()).then(|| format!("{runtime} — {}", parts.join(" · ")))
    }

    // ------------------------------------------------------------ локальный стенд

    /// Адрес, по которому дочерние агенты реально достанут этот Controller.
    /// Для прослушивания всех интерфейсов используется loopback.
    fn fleet_lab_poll(&mut self) {
        let finished = self.fleet.controller.lab.poll();
        if let Some(store) = self.fleet.controller.security.clone() {
            for invite_id in finished {
                if let Err(e) = store.delete_lab_invite(&invite_id) {
                    self.fleet.controller.lab.last_error =
                        format!("лабораторное приглашение не удалено: {e}");
                }
            }
        }
        if self.fleet.controller.lab.agents().is_empty()
            && self.fleet.controller.lab_spawn_pending.is_empty()
            && self.fleet.controller.lab_spawn_rx.is_none()
            && self.fleet.controller.status == "закрытие локальных тестовых агентов…"
        {
            self.fleet.controller.status = "Нет запущенных тестовых агентов".into();
        }
    }

    fn fleet_lab_endpoint(&self) -> Result<(String, u16), String> {
        if self.fleet.controller.handle.is_none() {
            return Err("сначала запустите управляющий сервер".into());
        }
        if self.fleet.controller.address.is_empty() {
            return Err("сервер ещё не сообщил адрес прослушивания".into());
        }
        let address = self.fleet.controller.address.as_str();
        let (host, port) = if let Some(rest) = address.strip_prefix('[') {
            let (h, p) = rest.split_once("]:").ok_or_else(|| "некорректный адрес сервера".to_string())?;
            (h.trim_matches(['[', ']']).to_string(), p.parse::<u16>().map_err(|_| "некорректный порт".to_string())?)
        } else {
            let (h, p) = address.rsplit_once(':').ok_or_else(|| "некорректный адрес сервера".to_string())?;
            (h.to_string(), p.parse::<u16>().map_err(|_| "некорректный порт".to_string())?)
        };
        let host = match host.as_str() {
            "" | "0.0.0.0" | "::" | "[::]" => "127.0.0.1".to_string(),
            other => other.to_string(),
        };
        // Убеждаемся, что локальный агент действительно сможет подключиться.
        use std::net::ToSocketAddrs;
        let target = (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|e| format!("не удалось разобрать {host}:{port}: {e}"))?
            .next()
            .ok_or_else(|| format!("адрес {host}:{port} не разрешился"))?;
        std::net::TcpStream::connect_timeout(&target, std::time::Duration::from_millis(700))
            .map_err(|e| format!("Controller недоступен по {host}:{port}: {e}"))?;
        Ok((host, port))
    }

    pub(crate) fn fleet_lab_spawn(&mut self, count: usize) -> usize {
        self.fleet_lab_start((1..=count.min(10)).collect())
    }

    pub(crate) fn fleet_lab_add(&mut self) {
        if self.fleet.controller.lab_spawn_rx.is_some() {
            self.fleet.controller.status = "подготовка агентов уже идёт".into();
            return;
        }
        self.fleet_lab_poll();
        let busy: Vec<String> = self
            .fleet
            .controller
            .lab
            .agents()
            .iter()
            .filter(|a| a.running())
            .map(|a| a.profile.clone())
            .chain(self.fleet.controller.lab_spawn_pending.iter().cloned())
            .collect();
        let index = (1..=10)
            .find(|i| !busy.contains(&crate::profile::lab_agent_profile_name(crate::profile::name(), *i)));
        match index {
            Some(i) => {
                self.fleet_lab_start(vec![i]);
            }
            None => self.fleet.controller.lab.last_error = "достигнут предел: 10 локальных агентов".into(),
        }
    }

    /// Подготовка профилей, DPAPI и запуск процессов — в фоновом потоке.
    /// GUI только отмечает pending-профили и принимает готовые процессы.
    fn fleet_lab_start(&mut self, indices: Vec<usize>) -> usize {
        self.fleet_lab_poll();
        if self.fleet.controller.lab_spawn_rx.is_some() {
            self.fleet.controller.status = "подготовка агентов уже идёт".into();
            return 0;
        }
        let (server, port) = match self.fleet_lab_endpoint() {
            Ok(v) => v,
            Err(e) => {
                self.fleet.controller.lab.last_error = e.clone();
                self.fleet.controller.status = e;
                return 0;
            }
        };
        let Some(identity) = self.fleet.controller.identity.clone() else {
            self.fleet.controller.lab.last_error = "TLS-идентичность Controller не готова".into();
            return 0;
        };
        let Some(security) = self.fleet.controller.security.clone() else {
            self.fleet.controller.lab.last_error = "реестр доверия не загружен".into();
            return 0;
        };
        let mut requests = Vec::new();
        let mut running: std::collections::HashSet<String> = self
            .fleet
            .controller
            .lab
            .agents()
            .iter()
            .filter(|a| a.running())
            .map(|a| a.profile.clone())
            .collect();
        running.extend(self.fleet.controller.lab_spawn_pending.iter().cloned());
        for index in indices {
            let profile_name = crate::profile::lab_agent_profile_name(crate::profile::name(), index);
            if running.contains(&profile_name) {
                continue;
            }
            requests.push(fleet::lab::SpawnRequest {
                index,
                controller_profile: crate::profile::name().map(str::to_string),
                server: server.clone(),
                port,
                lab_disconnect_after: crate::profile::cli().lab_disconnect_after,
            });
        }
        if requests.is_empty() {
            self.fleet.controller.status = "нет свободных тестовых профилей".into();
            return 0;
        }
        for req in &requests {
            let profile_name = crate::profile::lab_agent_profile_name(crate::profile::name(), req.index);
            self.fleet.controller.lab_spawn_pending.insert(profile_name);
        }
        let cancel = self.fleet.controller.lab_spawn_cancel.clone();
        cancel.store(false, std::sync::atomic::Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let results = fleet::lab::spawn_many(requests, running, &cancel, &identity, &security);
            let _ = tx.send(results);
        });
        let started = self.fleet.controller.lab_spawn_pending.len();
        self.fleet.controller.lab_spawn_rx = Some(rx);
        self.fleet.controller.lab.last_error.clear();
        self.fleet.controller.lab_count = self.fleet.controller.lab_count.max(started.min(10));
        self.fleet.controller.status = format!("подготовка тестовых агентов: {started}…");
        jlog!("[FleetLab] Фоновая подготовка {started} тестовых агентов");
        started
    }

    fn fleet_lab_accept_spawned(&mut self) {
        let results = self.fleet.controller.lab_spawn_rx.as_ref().and_then(|rx| rx.try_recv().ok());
        let Some(results) = results else { return };
        self.fleet.controller.lab_spawn_rx = None;
        let closing_all = self.fleet.controller.lab_spawn_cancel.load(std::sync::atomic::Ordering::SeqCst);
        let mut adopted = 0;
        for result in results {
            self.fleet.controller.lab_spawn_pending.remove(&result.profile);
            match result.result {
                Ok(spawned) => {
                    let pid = spawned.pid;
                    let profile_name = spawned.prepared.profile.clone();
                    let name = spawned.prepared.name.clone();
                    self.fleet.controller.lab.adopt(spawned);
                    adopted += 1;
                    if closing_all {
                        self.fleet.controller.lab.close_pid(pid);
                    }
                    jlog!("[FleetLab] Стенд: запущен {name} ({profile_name})");
                }
                Err(e) => {
                    self.fleet.controller.lab.last_error = format!("агент {:02}: {e}", result.index);
                    jlog!("[FleetLab] Ошибка запуска: {e}");
                }
            }
        }
        self.fleet_lab_poll();
        if !self.fleet.controller.lab.last_error.is_empty() {
            self.fleet.controller.status = format!("тестовый агент не запущен: {}", self.fleet.controller.lab.last_error);
        } else {
            self.fleet.controller.status = format!(
                "локальных агентов: {} (запущено сейчас: {adopted})",
                self.fleet.controller.lab.running_count()
            );
        }
    }

    pub(crate) fn fleet_lab_close_all(&mut self) {
        self.fleet.controller.lab_spawn_cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        self.fleet.controller.lab.close_all();
        self.fleet.controller.status = "закрытие локальных тестовых агентов…".into();
        jlog!("[FleetLab] Все локальные тестовые агенты закрываются");
        jlog!("[FleetLab] FLEET_LAB_CLOSE_ALL");
    }

    fn fleet_lab_panel(&mut self, ui: &mut egui::Ui) {
        self.fleet_lab_poll();
        egui::CollapsingHeader::new("Локальное тестирование")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Настоящие процессы Presentator Agent со своими профилями, AgentId, журналами и обычной HMAC-авторизацией. Секрет передаётся только через DPAPI-профиль.")
                        .size(11.0)
                        .color(ui_muted()),
                );
                let can_spawn = self.fleet.controller.handle.is_some() && self.fleet.controller.lab_spawn_rx.is_none();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Тестовых агентов:");
                    ui.add(egui::DragValue::new(&mut self.fleet.controller.lab_count).range(1..=10).speed(1));
                    let start = ui.add_enabled(can_spawn, cbutton("Запустить тестовых агентов", BLUE));
                    let start = if can_spawn { start } else { start.on_disabled_hover_text("сначала запустите сервер") };
                    let do_start = start.clicked();
                    let mut do_add = false;
                    let mut do_close = false;
                    if ui.add_enabled(can_spawn, cbutton("Добавить агента", GREEN)).clicked() {
                        do_add = true;
                    }
                    if ui.add_enabled(
                        !self.fleet.controller.lab.agents().is_empty() || !self.fleet.controller.lab_spawn_pending.is_empty(),
                        cbutton("Закрыть всех тестовых агентов", RED),
                    ).clicked() {
                        do_close = true;
                    }
                    if do_start {
                        let n = self.fleet.controller.lab_count;
                        self.fleet_lab_spawn(n);
                    }
                    if do_add {
                        self.fleet_lab_add();
                    }
                    if do_close {
                        self.fleet_lab_close_all();
                    }
                });
                if !self.fleet.controller.lab.last_error.is_empty() {
                    ui.label(RichText::new(&self.fleet.controller.lab.last_error).size(11.5).color(RED));
                }
                if !self.fleet.controller.lab_spawn_pending.is_empty() {
                    let names: Vec<String> = self.fleet.controller.lab_spawn_pending.iter().cloned().collect();
                    ui.label(
                        RichText::new(format!("Подготовка профилей: {}", names.join(", ")))
                            .size(11.0)
                            .color(ui_muted()),
                    );
                }
                type LabRow = (String, String, u32, String, String, bool, String, u64);
                let rows: Vec<LabRow> = self
                    .fleet
                    .controller
                    .lab
                    .agents()
                    .iter()
                    .map(|a| {
                        let link = self
                            .fleet
                            .registry
                            .get(&a.agent_id)
                            .map(|r| r.state.label().to_string())
                            .unwrap_or_else(|| "нет в реестре".into());
                        (
                            a.name.clone(),
                            a.profile.clone(),
                            a.pid,
                            a.agent_id.clone(),
                            link,
                            a.running(),
                            a.state_label(),
                            a.started_at.elapsed().as_secs(),
                        )
                    })
                    .collect();
                if rows.is_empty() {
                    ui.label(RichText::new("Нет запущенных тестовых агентов.").size(11.5).color(ui_muted()));
                }
                let mut close_pid: Option<u32> = None;
                let mut open_dir: Option<PathBuf> = None;
                for (name, profile, pid, agent_id, link, running, state, uptime) in rows {
                    ui.horizontal_wrapped(|ui| {
                        indicator(ui, if running { GREEN } else { GRAY }, &state);
                        ui.label(RichText::new(&name).strong().size(12.5));
                        ui.label(RichText::new(format!("· {profile} · PID {pid} · {uptime} с")).size(11.0).color(ui_muted()));
                        let short_id: String = agent_id.chars().take(8).collect();
                        ui.label(RichText::new(format!("· AgentId {short_id}")).size(11.0).color(ui_muted()));
                        ui.label(RichText::new(format!("· сеть: {link}")).size(11.0).color(ui_muted()));
                        if running && state == "работает" && ui.add(cbutton("Закрыть агента", RED)).clicked() {
                            close_pid = Some(pid);
                        }
                        if ui.add(cbutton("Журнал", GRAY)).clicked() {
                            if let Ok(paths) = crate::profile::paths_for(&crate::profile::base_root(), &profile) {
                                open_dir = Some(paths.dir);
                            }
                        }
                    });
                }
                if let Some(pid) = close_pid {
                    self.fleet.controller.lab.close_pid(pid);
                }
                if let Some(dir) = open_dir {
                    fleet::lab::open_profile_folder(&dir);
                }
                ui.label(
                    RichText::new("Закрытие стенда не трогает локальный показ, Controller и чужие экземпляры. При остановке только сервера агенты остаются и переподключаются.")
                        .size(10.5)
                        .color(ui_muted()),
                );
            });
    }

    fn selected_ids(&self) -> Vec<String> {
        self.fleet
            .registry
            .agents()
            .iter()
            .filter(|a| self.fleet.controller.selected.contains(&a.agent_id))
            .map(|a| a.agent_id.clone())
            .collect()
    }

    fn online_ids(&self) -> Vec<String> {
        self.fleet
            .registry
            .agents()
            .iter()
            .filter(|a| a.state == AgentConnectionState::Online)
            .map(|a| a.agent_id.clone())
            .collect()
    }

    pub(crate) fn fleet_apply_manual_policy(&mut self, manual: bool) -> Result<(), String> {
        let previous = self.fleet.controller.cfg.manual_approval;
        self.fleet.controller.cfg.manual_approval = Some(manual);
        match self.fleet.save_section(fleet::config::FleetSection::Controller) {
            Ok(()) => {
                if let Some(h) = &self.fleet.controller.handle {
                    h.set_manual_approval(manual);
                }
                Ok(())
            }
            Err(e) => {
                self.fleet.controller.cfg.manual_approval = previous;
                self.fleet.cfg.controller.manual_approval = previous;
                Err(format!("Политика не изменена: настройка не сохранена ({e})"))
            }
        }
    }

    fn fleet_replace_identity(&mut self) {
        if self.fleet.controller.handle.is_some() {
            self.fleet.controller.security_message = "Остановите сервер перед заменой сертификата".into();
            return;
        }
        let display_name = match crate::profile::name() {
            Some(p) => format!("Presentator Controller ({p})"),
            None => "Presentator Controller".into(),
        };
        let years = self.fleet.controller.cfg.certificate_validity_years;
        let old = self.fleet.controller.identity.clone();
        let generated = match &old {
            Some(identity) => fleet::tls::regenerate(identity, &display_name, years),
            None => fleet::tls::generate(&display_name, years),
        };
        let identity = match generated {
            Ok(v) => v,
            Err(e) => {
                self.fleet.controller.security_message = format!("Не удалось создать сертификат: {e}");
                return;
            }
        };
        // Резервные копии создаются до любой разрушительной операции; даже
        // повреждённый исходный файл сохраняется как есть.
        let identity_path = fleet::identity_file();
        let trust_path = fleet::trust_file();
        let had_identity = match fleet::backup_file(&identity_path) {
            Ok(v) => v,
            Err(e) => {
                self.fleet.controller.security_message = format!("Замена отменена: {e}");
                return;
            }
        };
        let had_trust = match fleet::backup_file(&trust_path) {
            Ok(v) => v,
            Err(e) => {
                self.fleet.controller.security_message = format!("Замена отменена: {e}");
                return;
            }
        };
        let rollback = |had_identity: bool, had_trust: bool| -> Result<(), String> {
            if had_identity {
                fleet::restore_file(&identity_path)?;
            } else {
                fleet::remove_file_if_exists(&identity_path)?;
            }
            if had_trust {
                fleet::restore_file(&trust_path)?;
            } else {
                fleet::remove_file_if_exists(&trust_path)?;
            }
            Ok(())
        };
        // Атомарная запись согласованной пары «сертификат + приватный ключ».
        if let Err(e) = fleet::tls::save(&identity_path, &identity) {
            let rolled = rollback(had_identity, had_trust);
            self.fleet.controller.security_message = match rolled {
                Ok(()) => format!(
                    "Сертификат не сохранён; прежняя идентичность восстановлена из резервной копии: {e}"
                ),
                Err(r) => format!("Сертификат не сохранён, откат не удался: {e}; {r}"),
            };
            return;
        }
        if old.is_none() {
            // Восстановление повреждённой идентичности: старый реестр доверия
            // принадлежит прежнему ControllerId. Резервная копия уже создана.
            if let Err(e) = fleet::trust::SecurityStore::create_empty(
                &trust_path,
                &identity.info.controller_id,
            ) {
                let rolled = rollback(had_identity, had_trust);
                self.fleet.controller.security_message = match rolled {
                    Ok(()) => format!(
                        "Новый реестр доверия не создан; идентичность и доверие восстановлены из резервных копий: {e}"
                    ),
                    Err(r) => format!("Новый реестр не создан, откат не удался: {e}; {r}"),
                };
                return;
            }
            match fleet::trust::SecurityStore::load(&trust_path, &identity.info.controller_id) {
                Ok(store) => self.fleet.controller.security = Some(store),
                Err(e) => {
                    let rolled = rollback(had_identity, had_trust);
                    self.fleet.controller.security_error = e.clone();
                    self.fleet.controller.security_message = match rolled {
                        Ok(()) => format!(
                            "Новый реестр не загружен; идентичность и доверие восстановлены из резервных копий: {e}"
                        ),
                        Err(r) => format!("Новый реестр не загружен, откат не удался: {e}; {r}"),
                    };
                    return;
                }
            }
        }
        self.fleet.controller.identity_error.clear();
        self.fleet.controller.identity = Some(identity);
        self.fleet.controller.security_error.clear();
        self.fleet.controller.replace_identity_armed = false;
        self.fleet.controller.security_message =
            "Создан новый сертификат. Ранее настроенным агентам нужно обновить файл подключения; реестр доверия сохранён. Резервные копии оставлены рядом с файлами данных."
                .into();
        jlog!("[FleetTLS] Сертификат Controller заменён по явному действию оператора");
    }

    fn fleet_export_enrollment(&mut self) {
        let Some(identity) = self.fleet.controller.identity.clone() else {
            self.fleet.controller.security_message = "TLS-идентичность Controller не готова".into();
            return;
        };
        let Some(store) = self.fleet.controller.security.clone() else {
            self.fleet.controller.security_message = "Реестр доверия не загружен".into();
            return;
        };
        let address = self.fleet.controller.export_address.trim().to_string();
        if let Err(e) = fleet::enrollment::validate_address(&address) {
            self.fleet.controller.security_message = e;
            return;
        }
        if fleet::enrollment::is_loopback_address(&address)
            && !crate::profile::is_lab()
            && !self.fleet.controller.export_loopback_ack
        {
            self.fleet.controller.security_message =
                "Loopback-адрес подходит только для локального стенда. Подтвердите явно или укажите сетевой адрес.".into();
            return;
        }
        let max = self.fleet.controller.export_max.clamp(1, 1000);
        let now = fleet::enrollment::now_unix();
        let expires = self
            .fleet
            .controller
            .export_expiry_hours
            .map(|hours| now + hours.clamp(1, 365 * 24) * 3600);
        let manual = self.fleet.controller.cfg.manual_approval();
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Presentator Fleet", &["fleet"])
            .set_file_name("Presentator.fleet")
            .set_title("Сохранить файл подключения")
            .save_file()
        else {
            return;
        };
        let (invite, token) = match store.create_invite(
            &self.fleet.controller.export_invite_name,
            expires,
            max,
            manual,
            Vec::new(),
            false,
        ) {
            Ok(v) => v,
            Err(e) => {
                self.fleet.controller.security_message = format!("Приглашение не создано: {e}");
                return;
            }
        };
        let file = match fleet::enrollment::build(
            &identity.info.controller_id,
            &self.fleet.controller.export_name,
            &address,
            self.fleet.controller.cfg.port,
            &identity.info.certificate_der,
            &invite.id,
            &invite.name,
            &token,
            now,
            expires,
            max,
            manual,
        ) {
            Ok(f) => f,
            Err(e) => {
                if let Err(cleanup) = store.remove_invite(&invite.id) {
                    jlog!("[FleetController] Не удалось удалить приглашение после ошибки экспорта: {cleanup}");
                }
                self.fleet.controller.security_message = format!("Файл не сформирован: {e}");
                return;
            }
        };
        if let Err(e) = fleet::enrollment::write(&path, &file) {
            if let Err(cleanup) = store.remove_invite(&invite.id) {
                jlog!("[FleetController] Не удалось удалить приглашение после ошибки записи: {cleanup}");
            }
            self.fleet.controller.security_message = format!("Файл не сохранён: {e}");
            return;
        }
        self.fleet.controller.security_message = format!("Файл подключения сохранён: {}", path.display());
        jlog!("[FleetController] Экспортирован файл подключения (токен не записан)");
    }

    fn fleet_pending_actions(&mut self, ui: &mut egui::Ui, store: &std::sync::Arc<fleet::trust::SecurityStore>) {
        let pending = store.pending();
        ui.add_space(8.0);
        ui.label(RichText::new(format!("Новые устройства: {}", pending.len())).strong().size(13.0));
        if pending.is_empty() {
            ui.label(RichText::new("Ожидающих запросов нет").size(11.0).color(ui_muted()));
            return;
        }
        let mut approve: Vec<(String, Option<String>)> = Vec::new();
        let mut reject: Vec<String> = Vec::new();
        for p in &pending {
            ui.add_space(3.0);
            ui_card().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut selected = self.fleet.controller.selected_pending.contains(&p.request_id);
                    if ui.checkbox(&mut selected, "").changed() {
                        if selected {
                            self.fleet.controller.selected_pending.insert(p.request_id.clone());
                        } else {
                            self.fleet.controller.selected_pending.remove(&p.request_id);
                        }
                    }
                    ui.label(RichText::new(format!("Код {} · {}", p.code, p.name)).strong());
                    ui.label(
                        RichText::new(format!(
                            "{} · {} · {} · {} · {}",
                            p.agent_id.chars().take(8).collect::<String>(),
                            p.address,
                            p.computer,
                            p.os_version,
                            if p.primary_screen.is_empty() { "экран неизвестен" } else { &p.primary_screen }
                        ))
                        .size(10.5)
                        .color(ui_muted()),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Запрос: {} · действует до: {} · PowerPoint: {} · Presentator {}",
                            p.requested_at,
                            p.expires_at,
                            capability_label(p.capabilities.powerpoint),
                            p.app_version
                        ))
                        .size(10.0)
                        .color(ui_muted()),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    let name = self
                        .fleet
                        .controller
                        .pending_names
                        .entry(p.request_id.clone())
                        .or_insert_with(|| p.name.clone());
                    ui.label("Имя:");
                    ui.add(egui::TextEdit::singleline(name).desired_width(210.0));
                    if ui.add(cbutton("Разрешить", GREEN)).clicked() {
                        approve.push((
                            p.request_id.clone(),
                            operator_name_override(name, &p.name),
                        ));
                    }
                    if ui.add(cbutton("Отклонить", RED)).clicked() {
                        reject.push(p.request_id.clone());
                    }
                    ui.label(
                        RichText::new(format!("· {} · {} · {}", p.invite_name, p.app_version, p.arch))
                            .size(10.5)
                            .color(ui_muted()),
                    );
                });
            });
        }
        let selected: Vec<String> = self
            .fleet
            .controller
            .selected_pending
            .iter()
            .filter(|id| pending.iter().any(|p| &p.request_id == *id))
            .cloned()
            .collect();
        let all_ids: Vec<String> = pending.iter().map(|p| p.request_id.clone()).collect();
        let mut allow_all_names = std::collections::HashMap::new();
        for p in &pending {
            let name = self
                .fleet
                .controller
                .pending_names
                .get(&p.request_id)
                .map(String::as_str)
                .unwrap_or(p.name.as_str());
            if let Some(custom) = operator_name_override(name, &p.name) {
                allow_all_names.insert(p.request_id.clone(), custom);
            }
        }
        let mut allow_all_clicked = false;
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!selected.is_empty(), cbutton("Разрешить выбранные", GREEN)).clicked() {
                for id in &selected {
                    let pending_name = pending
                        .iter()
                        .find(|p| &p.request_id == id)
                        .map(|p| p.name.as_str())
                        .unwrap_or("Устройство");
                    let name = self
                        .fleet
                        .controller
                        .pending_names
                        .get(id)
                        .map(String::as_str)
                        .unwrap_or(pending_name);
                    approve.push((
                        id.clone(),
                        operator_name_override(name, pending_name),
                    ));
                }
            }
            if ui.add_enabled(!selected.is_empty(), cbutton("Отклонить выбранные", RED)).clicked() {
                reject.extend(selected.iter().cloned());
            }
            if ui
                .add(cbutton(&format!("Разрешить все ({})", all_ids.len()), GREEN))
                .clicked()
            {
                allow_all_clicked = true;
            }
        });
        if allow_all_clicked {
            match store.approve_all(&all_ids, &allow_all_names) {
                Ok((approved, failed)) => {
                    self.fleet.controller.selected_pending.clear();
                    self.fleet.controller.security_message = if failed.is_empty() {
                        format!("Разрешено {approved} из {}.", all_ids.len())
                    } else {
                        format!(
                            "Разрешено {approved} из {}. Недействительных запросов: {}.",
                            all_ids.len(),
                            failed.len()
                        )
                    };
                    jlog!(
                        "[FleetController] Массовое подтверждение: {approved}/{} (ошибок {})",
                        all_ids.len(),
                        failed.len()
                    );
                }
                Err(e) => self.fleet.controller.security_message = format!("Массовое подтверждение не сохранено: {e}"),
            }
        }
        for (id, name) in approve {
            match store.approve(&id, name) {
                Ok(device) => {
                    self.fleet.controller.security_message =
                        format!("Устройство подтверждено: {}", device.name);
                    self.fleet.controller.selected_pending.remove(&id);
                    jlog!("[FleetController] Оператор подтвердил регистрацию {}", device.agent_id);
                }
                Err(e) => self.fleet.controller.security_message = e,
            }
        }
        for id in reject {
            if let Err(e) = store.reject(&id) {
                self.fleet.controller.security_message = e;
            } else {
                self.fleet.controller.selected_pending.remove(&id);
            }
        }
    }

    fn fleet_security_panel(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("Безопасность и подключение")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new("WSS/TLS с закреплённым сертификатом. Индивидуальные секреты и доверие ведутся автоматически.")
                        .size(11.0)
                        .color(ui_muted()),
                );
                if !self.fleet.controller.identity_error.is_empty() {
                    ui.label(RichText::new(&self.fleet.controller.identity_error).size(11.5).color(RED));
                    if ui.add(cbutton("Сбросить повреждённую идентичность", RED)).clicked() {
                        // Не удаляем файл до успешного создания новой пары:
                        // восстановление выполняется только явным действием.
                        self.fleet.controller.identity = None;
                        self.fleet.controller.identity_error.clear();
                        self.fleet_replace_identity();
                    }
                }
                if let Some(identity) = &self.fleet.controller.identity {
                    ui.label(RichText::new(identity.info.validity_label()).size(11.5).color(ui_ink()));
                    if !identity.info.indefinite {
                        if let Some(days) = fleet::tls::certificate_days_left(&identity.info.certificate_der) {
                            if days < 30 {
                                ui.label(
                                    RichText::new(format!("Внимание: сертификат истекает через {days} дн."))
                                        .size(11.0)
                                        .color(INSERT),
                                );
                            }
                        }
                    }
                }
                if let Some(store) = &self.fleet.controller.security {
                    ui.label(
                        RichText::new(format!(
                            "Зарегистрировано: {} · онлайн: {} · ожидают: {}",
                            store.trusted_count(),
                            self.fleet.registry.online_count(),
                            store.pending_count()
                        ))
                        .size(12.0),
                    );
                    ui.label(RichText::new(format!("Реестр: {}", store.path().display())).size(10.0).color(ui_muted()));
                }
                if !self.fleet.controller.security_error.is_empty() {
                    ui.label(RichText::new(&self.fleet.controller.security_error).size(11.5).color(RED));
                }
                if !self.fleet.controller.security_message.is_empty() {
                    ui.label(RichText::new(&self.fleet.controller.security_message).size(11.0).color(ui_ink()));
                }

                // ---- Подключение новых агентов -------------------------------
                ui.add_space(8.0);
                ui.label(RichText::new("Подключение новых агентов").strong().size(13.0));
                let mut manual = self.fleet.controller.cfg.manual_approval();
                let changed = ui
                    .checkbox(&mut manual, "Принимать приглашения вручную")
                    .on_hover_text("Выключено: действительный файл регистрирует устройство автоматически")
                    .changed();
                if changed {
                    self.fleet.controller.security_message = match self.fleet_apply_manual_policy(manual) {
                        Ok(()) if manual => {
                            "Новые устройства будут ожидать подтверждения; уже ожидающие запросы не подтверждаются автоматически.".into()
                        }
                        Ok(()) => "Новые действительные устройства будут регистрироваться автоматически.".into(),
                        Err(e) => e,
                    };
                }
                ui.label(
                    RichText::new(if manual {
                        "Текущая политика: ручное подтверждение новых запросов."
                    } else {
                        "Текущая политика: автоматическая регистрация действительных приглашений."
                    })
                    .size(11.0)
                    .color(ui_muted()),
                );

                ui.add_space(6.0);
                ui.label(RichText::new("Экспорт файла подключения").strong().size(13.0));
                egui::Grid::new("fleet_export").num_columns(2).spacing([8.0, 5.0]).show(ui, |ui| {
                    ui.label("Имя Controller:");
                    ui.add(egui::TextEdit::singleline(&mut self.fleet.controller.export_name).desired_width(260.0));
                    ui.end_row();
                    ui.label("Адрес для планшетов:");
                    ui.add(egui::TextEdit::singleline(&mut self.fleet.controller.export_address).desired_width(260.0));
                    ui.end_row();
                    ui.label("Порт:");
                    ui.label(RichText::new(self.fleet.controller.cfg.port.to_string()).monospace());
                    ui.end_row();
                    ui.label("Название приглашения:");
                    ui.add(egui::TextEdit::singleline(&mut self.fleet.controller.export_invite_name).desired_width(260.0));
                    ui.end_row();
                    ui.label("Срок действия:");
                    ui.horizontal_wrapped(|ui| {
                        for (label, value) in [
                            ("Бессрочный", None),
                            ("1 час", Some(1u64)),
                            ("24 часа", Some(24)),
                            ("7 дней", Some(168)),
                            ("30 дней", Some(720)),
                        ] {
                            if ui
                                .add_enabled(self.fleet.controller.export_expiry_hours != value, cbutton(label, GRAY))
                                .clicked()
                            {
                                self.fleet.controller.export_expiry_hours = value;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label("Свой срок, дней:");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.fleet.controller.export_custom_days).range(1..=365));
                        if ui.add(cbutton("Применить", GRAY)).clicked() {
                            self.fleet.controller.export_expiry_hours =
                                Some(self.fleet.controller.export_custom_days.clamp(1, 365) * 24);
                        }
                    });
                    ui.end_row();
                    ui.label("Максимум устройств:");
                    ui.add(egui::DragValue::new(&mut self.fleet.controller.export_max).range(1..=1000));
                    ui.end_row();
                    ui.label("Политика:");
                    ui.label(if manual { "ручное подтверждение" } else { "автоматическая регистрация" });
                    ui.end_row();
                });
                let loopback_warning = fleet::enrollment::is_loopback_address(&self.fleet.controller.export_address)
                    && !crate::profile::is_lab();
                if loopback_warning {
                    ui.label(RichText::new("Loopback-адрес не подходит для физических планшетов.").size(11.0).color(RED));
                    ui.checkbox(&mut self.fleet.controller.export_loopback_ack, "Я понимаю, что это только локальный стенд");
                }
                let indefinite_auto = self.fleet.controller.export_expiry_hours.is_none() && !manual;
                ui.label(
                    RichText::new(if indefinite_auto {
                        "Любое устройство с этим файлом сможет запросить подключение. Передавайте файл только доверенным пользователям."
                    } else {
                        "Файл позволяет запросить регистрацию устройства. Передавайте его только доверенным пользователям."
                    })
                    .size(11.0)
                    .color(INSERT),
                );
                if ui.add(cbutton("Экспортировать файл подключения", BLUE)).clicked() {
                    self.fleet_export_enrollment();
                }

                // ---- Приглашения ---------------------------------------------
                if let Some(store) = self.fleet.controller.security.clone() {
                    ui.add_space(8.0);
                    let invites = store.invites();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("Приглашения: {}", invites.len())).strong().size(13.0));
                        if ui.add(cbutton("Аннулировать все приглашения", RED)).clicked() {
                            if let Err(e) = store.revoke_all_invites() {
                                self.fleet.controller.security_message = e;
                            } else {
                                self.fleet.controller.security_message =
                                    "Все приглашения аннулированы и удалены. Зарегистрированные агенты сохранили доверие и подключение.".into();
                            }
                        }
                    });
                    for invite in invites.iter().take(30) {
                        let state = store.invite_state(invite);
                        ui.horizontal_wrapped(|ui| {
                            let expiry = invite
                                .expires_at
                                .map(relative_time)
                                .unwrap_or_else(|| "бессрочно".into());
                            ui.label(
                                RichText::new(format!(
                                    "{} · {} · занято {}/{} · ожидают {} · срок: {} · создано: {} · {} · истор. политика файла: {}",
                                    invite.name,
                                    state.label(),
                                    invite.used,
                                    invite.max_registrations,
                                    invite.pending,
                                    expiry,
                                    relative_time(invite.issued_at),
                                    if invite.lab { "лабораторное" } else { "рабочее" },
                                    if invite.require_approval { "ручная" } else { "авто" }
                                ))
                                .size(11.0)
                                .color(ui_muted()),
                            );
                            if matches!(
                                state,
                                fleet::trust::InviteState::Active | fleet::trust::InviteState::Full
                            ) && ui.add(cbutton("Аннулировать приглашение", RED)).clicked()
                            {
                                if let Err(e) = store.revoke_invite(&invite.id) {
                                    self.fleet.controller.security_message = e;
                                } else {
                                    self.fleet.controller.security_message =
                                        "Приглашение аннулировано и удалено; уже зарегистрированные агенты не отключены.".into();
                                }
                            }
                        });
                    }
                }

                // ---- Зарегистрированные агенты -------------------------------
                if let Some(store) = self.fleet.controller.security.clone() {
                    struct Row {
                        id: String,
                        name: String,
                        computer: String,
                        online: bool,
                        address: String,
                        last_activity: String,
                        details: String,
                        custom_name: bool,
                    }
                    let rows: Vec<Row> = store
                        .trusted()
                        .into_iter()
                        .map(|d| {
                            let rec = self.fleet.registry.get(&d.agent_id);
                            let online = rec.is_some_and(|r| r.state == AgentConnectionState::Online);
                            let address = rec.map(|r| r.address.clone()).unwrap_or_default();
                            let last_activity = rec
                                .and_then(|r| r.last_seen)
                                .map(|t| format!("{:.0} с назад", t.elapsed().as_secs_f32()))
                                .unwrap_or_else(|| relative_time(d.last_connected));
                            let details = format!(
                                "AgentId: {}\nИмя Agent: {}\nПользовательское имя: {}\nПриглашение: {}\nЗарегистрировано: {} ({})\nПоследнее подключение: {}\nPresentator: {}\nОС: {}\nЭкран: {}\nСостояние доверия: {}",
                                d.agent_id,
                                if d.agent_name.is_empty() { "?" } else { &d.agent_name },
                                d.operator_name.as_deref().unwrap_or("не задано"),
                                if d.enrollment_id.is_empty() { "неизвестно (миграция)" } else { &d.enrollment_id },
                                d.registered_at,
                                relative_time(d.registered_at),
                                relative_time(d.last_connected),
                                if d.app_version.is_empty() { "?" } else { &d.app_version },
                                if d.os_version.is_empty() { "?" } else { &d.os_version },
                                if d.primary_screen.is_empty() { "?" } else { &d.primary_screen },
                                if d.blocked {
                                    "заблокировано (старая запись)"
                                } else if d.operator_disconnected {
                                    "отключено оператором"
                                } else {
                                    "доверено"
                                }
                            );
                            Row {
                                id: d.agent_id,
                                name: d.name,
                                computer: d.computer,
                                online,
                                address,
                                last_activity,
                                details,
                                custom_name: d.operator_name.is_some(),
                            }
                        })
                        .collect();
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("Зарегистрированные агенты: {}", rows.len())).strong().size(13.0));
                    let mut disconnect: Option<String> = None;
                    let mut remove: Option<String> = None;
                    let mut rename: Option<(String, String)> = None;
                    let mut reset_name: Option<String> = None;
                    for row in &rows {
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            indicator(ui, if row.online { GREEN } else { GRAY }, if row.online { "онлайн" } else { "офлайн" });
                            ui.label(RichText::new(&row.name).strong().size(12.0));
                            ui.label(
                                RichText::new(format!(
                                    "· {} · {} · {}",
                                    if row.computer.is_empty() { "компьютер ?" } else { &row.computer },
                                    if row.address.is_empty() { "IP ?" } else { &row.address },
                                    row.last_activity
                                ))
                                .size(10.5)
                                .color(ui_muted()),
                            );
                            ui.label(RichText::new(format!("· {}", row.id.chars().take(8).collect::<String>())).monospace().size(10.0).color(ui_muted()))
                                .on_hover_text(&row.details);
                            if ui.add_enabled(row.online, cbutton("Отключить", GRAY)).clicked() {
                                disconnect = Some(row.id.clone());
                            }
                            let armed = self.fleet.controller.delete_armed.as_deref() == Some(row.id.as_str());
                            if armed {
                                if ui.add(cbutton("Подтвердить удаление", RED)).clicked() {
                                    remove = Some(row.id.clone());
                                }
                                if ui.add(cbutton("Отмена", GRAY)).clicked() {
                                    self.fleet.controller.delete_armed = None;
                                }
                            } else if ui.add(cbutton("Удалить", RED)).clicked() {
                                self.fleet.controller.delete_armed = Some(row.id.clone());
                                self.fleet.controller.security_message =
                                    "Удалить агента? Для следующего подключения потребуется новая регистрация.".into();
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            let name = self
                                .fleet
                                .controller
                                .rename_names
                                .entry(row.id.clone())
                                .or_insert_with(|| row.name.clone());
                            ui.label("Имя:");
                            ui.add(egui::TextEdit::singleline(name).desired_width(180.0));
                            if ui.add(cbutton("Переименовать", GRAY)).clicked() {
                                rename = Some((row.id.clone(), name.clone()));
                            }
                            if row.custom_name
                                && ui
                                    .add(cbutton("Сбросить имя", GRAY))
                                    .on_hover_text("Вернуть имя, которое сообщает сам Agent")
                                    .clicked()
                            {
                                reset_name = Some(row.id.clone());
                            }
                        });
                    }
                    if let Some(id) = disconnect {
                        let key = format!("disconnect:{id}");
                        if self.fleet.controller.control_pending.contains(&key) {
                            self.fleet.controller.security_message = "Отключение уже выполняется".into();
                        } else {
                            let via_server = self.fleet.controller.handle.is_some();
                            if via_server {
                                self.fleet.controller.control_pending.insert(key.clone());
                            }
                            let result = match &self.fleet.controller.handle {
                                Some(h) => h.disconnect(id.clone()),
                                None => store.set_operator_disconnected(&id, true),
                            };
                            self.fleet.controller.security_message = match result {
                                Ok(()) if via_server => "Отключение выполняется…".into(),
                                Ok(()) => "Отключено (сервер не запущен). Доверие сохранено.".into(),
                                Err(e) => {
                                    self.fleet.controller.control_pending.remove(&key);
                                    format!("Не удалось отключить: {e}")
                                }
                            };
                        }
                    }
                    if let Some(id) = remove {
                        self.fleet.controller.delete_armed = None;
                        let key = format!("remove:{id}");
                        if self.fleet.controller.control_pending.contains(&key) {
                            self.fleet.controller.security_message = "Удаление уже выполняется".into();
                        } else {
                            let via_server = self.fleet.controller.handle.is_some();
                            if via_server {
                                self.fleet.controller.control_pending.insert(key.clone());
                            }
                            let result = match &self.fleet.controller.handle {
                                Some(h) => h.remove(id.clone()),
                                None => store.delete_device(&id).map(|_| self.fleet.registry.remove(&id)),
                            };
                            self.fleet.controller.security_message = match result {
                                Ok(()) if via_server => "Удаление выполняется…".into(),
                                Ok(()) => "Удалено. Для подключения потребуется новая регистрация.".into(),
                                Err(e) => {
                                    self.fleet.controller.control_pending.remove(&key);
                                    format!("Не удалось удалить: {e}")
                                }
                            };
                        }
                    }
                    if let Some((id, name)) = rename {
                        let key = format!("rename:{id}");
                        if self.fleet.controller.control_pending.contains(&key) {
                            self.fleet.controller.security_message = "Переименование уже выполняется".into();
                        } else {
                            let via_server = self.fleet.controller.handle.is_some();
                            if via_server {
                                self.fleet.controller.control_pending.insert(key.clone());
                            }
                            let result = match &self.fleet.controller.handle {
                                Some(h) => h.rename(id.clone(), name.clone()),
                                None => store.rename_device(&id, &name).map(|_| self.fleet.registry.rename(&id, &name)),
                            };
                            match result {
                                Ok(()) => {
                                    self.fleet.controller.rename_names.remove(&id);
                                    if via_server {
                                        self.fleet.controller.security_message = "Переименование выполняется…".into();
                                    } else {
                                        self.fleet.controller.control_pending.remove(&key);
                                        self.fleet.controller.security_message = format!("Имя сохранено: {name}");
                                    }
                                }
                                Err(e) => {
                                    self.fleet.controller.control_pending.remove(&key);
                                    self.fleet.controller.security_message = format!("Имя не сохранено: {e}");
                                }
                            }
                        }
                    }
                    if let Some(id) = reset_name {
                        let key = format!("reset_name:{id}");
                        if self.fleet.controller.control_pending.contains(&key) {
                            self.fleet.controller.security_message = "Сброс имени уже выполняется".into();
                        } else {
                            let via_server = self.fleet.controller.handle.is_some();
                            if via_server {
                                self.fleet.controller.control_pending.insert(key.clone());
                            }
                            let result = match &self.fleet.controller.handle {
                                Some(h) => h.reset_name(id.clone()),
                                None => store
                                    .reset_device_name(&id)
                                    .map(|s| self.fleet.registry.rename(&id, &s.name)),
                            };
                            match result {
                                Ok(()) => {
                                    self.fleet.controller.rename_names.remove(&id);
                                    if via_server {
                                        self.fleet.controller.security_message = "Сброс имени выполняется…".into();
                                    } else {
                                        self.fleet.controller.control_pending.remove(&key);
                                        self.fleet.controller.security_message =
                                            "Имя сброшено к имени агента".into();
                                    }
                                }
                                Err(e) => {
                                    self.fleet.controller.control_pending.remove(&key);
                                    self.fleet.controller.security_message =
                                        format!("Имя не сброшено: {e}");
                                }
                            }
                        }
                    }
                }
                ui.add_space(8.0);
                egui::CollapsingHeader::new("Расширенные настройки сертификата")
                    .default_open(false)
                    .show(ui, |ui| {
                        if let Some(identity) = &self.fleet.controller.identity {
                            ui.label(RichText::new(format!("ControllerId: {}", identity.info.controller_id)).size(10.5).color(ui_muted()));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(format!("SHA-256: {}", identity.info.fingerprint)).monospace().size(10.0));
                                if ui.add(cbutton("Копировать fingerprint", GRAY)).clicked() {
                                    ui.ctx().copy_text(identity.info.fingerprint.clone());
                                }
                            });
                            ui.label(RichText::new(format!("Фактический notAfter: {}", identity.info.not_after)).size(10.0).color(ui_muted()));
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Срок нового сертификата:");
                            let mut years = self.fleet.controller.cfg.certificate_validity_years;
                            let mut changed = false;
                            for (label, value) in [("Бессрочный", 0u32), ("1 год", 1), ("5 лет", 5), ("10 лет", 10)] {
                                if ui.add_enabled(years != value, cbutton(label, GRAY)).clicked() {
                                    years = value;
                                    changed = true;
                                }
                            }
                            if changed {
                                self.fleet.controller.cfg.certificate_validity_years = years;
                                let _ = self.fleet.save_section(fleet::config::FleetSection::Controller);
                            }
                        });
                        let running = self.fleet.controller.handle.is_some();
                        ui.horizontal_wrapped(|ui| {
                            if ui.add(cbutton("Создать новый сертификат", RED)).clicked() {
                                if running {
                                    self.fleet.controller.security_message = "Остановите сервер перед заменой сертификата".into();
                                } else if self.fleet.controller.replace_identity_armed {
                                    self.fleet_replace_identity();
                                } else {
                                    self.fleet.controller.replace_identity_armed = true;
                                    self.fleet.controller.security_message =
                                        "После создания нового сертификата ранее настроенным агентам потребуется обновить файл подключения. Повторное нажатие подтверждает замену."
                                            .into();
                                }
                            }
                            if self.fleet.controller.replace_identity_armed {
                                ui.label(RichText::new("Подтвердите замену повторным нажатием").size(11.0).color(RED));
                            }
                        });
                    });
            });
    }

    fn fleet_recovery_diagnostics(&self, ui: &mut egui::Ui) {
        let mut shown = false;
        if let Some(error) = self.active_show_store.last_error() {
            ui.label(
                RichText::new(format!("Состояние восстановления: {error}"))
                    .size(10.5)
                    .color(RED)
            );
            shown = true;
        }
        if let Some(saved_at) = self.active_show_store.last_saved_at() {
            ui.label(
                RichText::new(format!(
                    "Состояние мероприятия сохранено {}",
                    Self::recovery_age_label(saved_at)
                ))
                .size(10.0)
                .color(ui_muted())
            );
            shown = true;
        }
        if let Some(error) = &self.recovery_source_error {
            ui.label(RichText::new(error).size(10.5).color(RED));
            shown = true;
        }
        if let Some(hint) = &self.recovery_chairman_hint {
            ui.label(
                RichText::new(format!(
                    "Прежний председатель: {hint}; полномочия не восстановлены"
                ))
                .size(10.0)
                .color(ui_muted())
            );
            shown = true;
        }
        if shown {
            ui.separator();
        }
    }

    pub(crate) fn fleet_controller_panel(&mut self, ui: &mut egui::Ui) {
        ui_card().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            self.fleet_recovery_diagnostics(ui);
            crate::ui_settings::section_tabs(ui, &mut self.ui.fleet_page, &[
                "Устройства", "Сервер", "Безопасность и подключение", "Локальное тестирование", "Диагностика",
            ]);
            egui::ScrollArea::vertical().id_salt(("fleet_scroll", self.ui.fleet_page)).auto_shrink([false, false]).show(ui, |ui| {
                if self.ui.fleet_page == 1 {
                    // Сервер.
                    ui_card().show(ui, |ui| {
                        ui.label(RichText::new("Управляющий сервер").strong().size(14.0));
                        ui.horizontal_wrapped(|ui| {
                            indicator(
                                ui,
                                if self.fleet.controller.handle.is_some() { GREEN } else { GRAY },
                                &format!("Состояние: {}", self.fleet.controller.status),
                            );
                            if !self.fleet.controller.address.is_empty() && self.fleet.controller.handle.is_some() {
                                ui.label(RichText::new(format!("· {}", self.fleet.controller.address)).size(12.0).color(ui_muted()));
                            }
                            ui.label(RichText::new(format!("· агентов онлайн: {}", self.fleet.registry.online_count())).size(12.0).color(ui_muted()));
                        });
                        let running = self.fleet.controller.handle.is_some();
                        ui.add_enabled_ui(!running, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Интерфейс:");
                                ui.add(egui::TextEdit::singleline(&mut self.fleet.controller.cfg.listen).hint_text("все интерфейсы").desired_width(130.0));
                                ui.label("Порт:");
                                ui.add(egui::DragValue::new(&mut self.fleet.controller.cfg.port).range(1..=65535).speed(1));
                            });
                        });
                        ui.horizontal_wrapped(|ui| {
                            if running {
                                if btn(ui, "Остановить сервер", RED).clicked() {
                                    self.fleet_controller_stop();
                                }
                            } else if ui.add(cbutton("Запустить сервер", BLUE)).clicked() {
                                let ctx = ui.ctx().clone();
                                self.fleet_controller_start(&ctx);
                            }
                        });
                        ui.label(
                            RichText::new("Транспорт WSS/TLS с закреплённым сертификатом Controller. Незашифрованный ws:// отклоняется.")
                                .size(11.0)
                                .color(ui_muted()),
                        );
                    });

                    ui.add_space(8.0);
                    ui_card().show(ui, |ui| {
                        ui.label(RichText::new("Сетевые ограничения передачи").strong().size(14.0));
                        ui.label(
                            RichText::new(
                                "Общий лимит Controller для всех Agent. 0 Мбит/с — без дополнительного ограничения."
                            )
                            .size(11.0)
                            .color(ui_muted()),
                        );
                        let mut parallel = self.fleet.controller.cfg.max_parallel_transfers;
                        let mut rate = self.fleet.controller.cfg.transfer_rate_limit_mbit;
                        let mut changed = false;
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Одновременных файлов на Agent:");
                            changed |= ui
                                .add(egui::DragValue::new(&mut parallel).range(1..=4).speed(1))
                                .changed();
                            ui.label("Скорость всех передач:");
                            changed |= ui
                                .add(
                                    egui::DragValue::new(&mut rate)
                                        .range(0..=100_000)
                                        .speed(1)
                                        .suffix(" Мбит/с"),
                                )
                                .changed();
                        });
                        if changed {
                            self.fleet.controller.cfg.max_parallel_transfers = parallel;
                            self.fleet.controller.cfg.transfer_rate_limit_mbit = rate;
                            if let Some(sync) = &self.fleet.controller.sync {
                                sync.set_network_limits(parallel, rate);
                            }
                        }
                        if ui.add(cbutton("Сохранить сетевые ограничения", BLUE)).clicked() {
                            self.fleet.cfg.controller = self.fleet.controller.cfg.clone();
                            match self.fleet.save_section(fleet::config::FleetSection::Controller) {
                                Ok(()) => {
                                    self.ui.status = "Сетевые ограничения сохранены".into();
                                }
                                Err(error) => {
                                    self.ui.status =
                                        format!("Не удалось сохранить сетевые ограничения: {error}");
                                }
                            }
                        }
                    });

                    ui.add_space(8.0);
                    return;
                }
                if self.ui.fleet_page == 2 {
                    self.fleet_security_panel(ui);
                    if let Some(store) = self.fleet.controller.security.clone() {
                        if !store.pending().is_empty() { self.fleet_pending_actions(ui, &store); }
                    }
                    return;
                }
                if self.ui.fleet_page == 3 {
                    self.fleet_lab_panel(ui);
                    return;
                }
                let diagnostics = self.ui.fleet_page == 4;
                ui.add_space(10.0);
                ui.label(RichText::new("Список агентов").strong().size(15.0));
                if self.fleet.registry.agents().is_empty() {
                    ui.label(RichText::new("Пока никто не подключался. Запустите сервер и настройте агент на планшете.").size(12.0).color(ui_muted()));
                }
                let mut action: Option<(Vec<String>, FleetCommand)> = None;
                let mut toggle: Option<(String, bool)> = None;
                let records: Vec<AgentRecord> = self.fleet.registry.agents().to_vec();
                let sync_snapshot = self.fleet.controller.sync.as_ref().map(|sync| sync.snapshot());
                if let Some(snapshot) = &sync_snapshot {
                    let sending = snapshot.active_transfers;
                    if sending > 0 {
                        ui.label(format!(
                            "Передача материалов: {sending} · в сети: {}/{}",
                            snapshot.online_agents, snapshot.known_agents
                        ));
                    } else if snapshot.known_agents > 0 {
                        ui.label(format!(
                            "Материалы: устройств в сети {}/{}",
                            snapshot.online_agents, snapshot.known_agents
                        ));
                    }
                }
                for rec in records {
                    ui.add_space(4.0);
                    ui_card().show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut sel = self.fleet.controller.selected.contains(&rec.agent_id);
                            if ui.checkbox(&mut sel, "").changed() {
                                toggle = Some((rec.agent_id.clone(), sel));
                            }
                            ui.label(RichText::new(if rec.name.is_empty() { "Без имени" } else { &rec.name }).strong());
                            indicator(ui, state_color(rec.state), rec.state.label());
                            ui.label(RichText::new(format!("· {} · Presentator {}", rec.address, if rec.app_version.is_empty() { "?" } else { &rec.app_version })).size(11.5).color(ui_muted()));
                            ui.label(RichText::new(format!("· ID {}", rec.short_id())).size(11.0).color(ui_muted()));
                        });
                        if let Some(snapshot) = &sync_snapshot {
                            let mut total = 0;
                            let mut ready = 0;
                            let mut errors = 0;
                            for material in snapshot.materials.values() {
                                if let Some(status) = material.agents.get(&rec.agent_id) {
                                    total += 1;
                                    if status.ready { ready += 1; }
                                    if status.error.is_some() { errors += 1; }
                                }
                            }
                            if total > 0 {
                                ui.label(format!("Готовность материалов: {ready} / {total}"));
                            }
                            if errors > 0 { ui.colored_label(RED, format!("Ошибки передачи: {errors}")); }
                        }
                        if diagnostics {
                            ui.horizontal_wrapped(|ui| {
                                if let Some(seen) = rec.last_seen {
                                    ui.label(RichText::new(format!("активность {} с назад", seen.elapsed().as_secs())).size(11.0).color(ui_muted()));
                                }
                                if let Some(ms) = rec.ping_ms {
                                    ui.label(RichText::new(format!("· ответ {ms} мс")).size(11.0).color(ui_muted()));
                                }
                                if let Some(hb) = rec.last_heartbeat {
                                    ui.label(RichText::new(format!("· heartbeat {} с назад", hb.elapsed().as_secs())).size(11.0).color(ui_muted()));
                                }
                                ui.label(RichText::new(format!("· протокол {FLEET_PROTOCOL_VERSION}")).size(11.0).color(ui_muted()));
                            });
                            ui.horizontal_wrapped(|ui| {
                                let unknown = |s: &str| if s.trim().is_empty() { "неизвестно".to_string() } else { s.to_string() };
                                ui.label(
                                    RichText::new(format!(
                                        "Компьютер: {} · ОС: {} · {} · экран: {}",
                                        unknown(&rec.computer),
                                        unknown(&rec.os_version),
                                        unknown(&rec.arch),
                                        unknown(&rec.primary_screen)
                                    ))
                                    .size(11.0)
                                    .color(ui_muted()),
                                );
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Возможности: PowerPoint {}, PDF {}, видео {}, картинки {}, удалённый показ {}",
                                        capability_label(rec.capabilities.powerpoint),
                                        yn(rec.capabilities.pdf),
                                        yn(rec.capabilities.video),
                                        yn(rec.capabilities.image),
                                        if rec.capabilities.remote_show { "да" } else { "нет" }
                                    ))
                                    .size(11.0)
                                    .color(ui_muted()),
                                );
                            });
                        }
                        if let Some(presentation) = self.fleet.controller.presentations.get(&rec.agent_id) {
                            let state = if presentation.confirmed {
                                presentation.phase.label().to_string()
                            } else {
                                format!("{} · не подтверждено", presentation.phase.label())
                            };
                            let kind = presentation.file.as_ref().and_then(|file| {
                                crate::material::MaterialKind::from_name(&file.name)
                            });
                            let pdf = kind == Some(crate::material::MaterialKind::Pdf);
                            let image = kind == Some(crate::material::MaterialKind::Image);
                            let runtime = if image { "Изображение" } else if pdf { "PDF" } else { "PowerPoint" };
                            ui.label(RichText::new(format!("{runtime}: {state}")).size(11.5).color(ui_ink()));
                            if presentation.phase == fleet::protocol::PresentationPhase::Shown {
                                let position = if image {
                                    "Изображение показано".to_string()
                                } else {
                                    format!(
                                        "{}: {} / {}",
                                        if pdf { "Страница" } else { "Слайд" },
                                        presentation.current_slide.map(|slide| slide.to_string()).unwrap_or_else(|| "?".into()),
                                        presentation.total_slides.map(|total| total.to_string()).unwrap_or_else(|| "?".into())
                                    )
                                };
                                ui.label(RichText::new(position).size(11.0).color(ui_muted()));
                            }
                            if let Some(file) = &presentation.file {
                                let ready = sync_snapshot.as_ref().is_some_and(|snapshot| {
                                    snapshot.materials.values().any(|material| {
                                        material.file.as_ref().is_some_and(|candidate| {
                                            candidate.sha256.eq_ignore_ascii_case(&file.sha256)
                                                && candidate.name == file.name
                                                && material.agents.get(&rec.agent_id).is_some_and(|agent| agent.ready)
                                        })
                                    })
                                });
                                ui.label(
                                    RichText::new(format!("Материал: {} · {}", file.name, if ready { "готов" } else { "не готов" }))
                                        .size(11.0)
                                        .color(ui_muted()),
                                );
                            }
                            if presentation.focus == fleet::protocol::PresentationFocus::Unconfirmed {
                                ui.label(RichText::new("Показ виден; клавиатурный фокус не подтверждён").size(11.0).color(INSERT));
                            }
                            if let Some(error) = &presentation.error {
                                ui.label(RichText::new(format!("Ошибка показа: {error}")).size(11.0).color(RED));
                            }
                        }
                        let mut pending_rows: Vec<&fleet::PendingPresentation> = self
                            .fleet
                            .controller
                            .pending_presentations
                            .iter()
                            .filter(|((agent_id, _), _)| agent_id == &rec.agent_id)
                            .map(|(_, pending)| pending)
                            .collect();
                        pending_rows.sort_by_key(|pending| pending.operation_id);
                        for pending in pending_rows {
                            let kind = match pending.kind {
                                fleet::PendingPresentationKind::Open => "Запуск",
                                fleet::PendingPresentationKind::Close => "Закрытие",
                            };
                            let text = if let Some(error) = &pending.error {
                                format!("{kind}: не подтверждено — {error}")
                            } else if pending.accepted {
                                format!("{kind}: команда принята, ожидается результат")
                            } else {
                                format!("{kind}: отправлено, ожидается подтверждение приёма")
                            };
                            ui.label(RichText::new(format!("{text} (показ {})", pending.show_id))
                                .size(11.0).color(INSERT));
                        }
                        if rec.capabilities.file_transfer {
                            ui.label(RichText::new("Передача файлов: поддерживается").size(11.0).color(ui_muted()));
                        } else {
                            ui.label(
                                RichText::new("Передача файлов: не поддерживается этой сборкой Agent — материалы на устройство не отправляются")
                                    .size(11.0)
                                    .color(INSERT),
                            );
                        }
                        if !rec.last_error.is_empty() {
                            ui.label(RichText::new(format!("Ошибка: {}", rec.last_error)).size(11.5).color(RED));
                        }
                        let enabled = rec.state == AgentConnectionState::Online;
                        ui.horizontal_wrapped(|ui| {
                            let mut ping = ui.add_enabled(enabled, cbutton("Проверить", GREEN));
                            if !enabled {
                                ping = ping.on_disabled_hover_text("агент офлайн");
                            }
                            if ping.clicked() {
                                action = Some((vec![rec.agent_id.clone()], FleetCommand::Ping));
                            }
                            let mut ident = ui.add_enabled(enabled, cbutton("Идентифицировать", BLUE));
                            if !enabled {
                                ident = ident.on_disabled_hover_text("агент офлайн");
                            }
                            if ident.clicked() {
                                action = Some((vec![rec.agent_id.clone()], FleetCommand::Identify));
                            }
                            let mut status = ui.add_enabled(enabled, cbutton("Запросить состояние", GRAY));
                            if !enabled {
                                status = status.on_disabled_hover_text("агент офлайн");
                            }
                            if status.clicked() {
                                action = Some((vec![rec.agent_id.clone()], FleetCommand::RequestStatus));
                            }
                        });
                        if let Some(res) = self.fleet.controller.results.get(&rec.agent_id) {
                            ui.label(RichText::new(format!("Результат: {res}")).size(11.5).color(ui_ink()));
                        }
                    });
                }
                if let Some((id, sel)) = toggle {
                    if sel {
                        self.fleet.controller.selected.insert(id);
                    } else {
                        self.fleet.controller.selected.remove(&id);
                    }
                }
                if let Some((ids, cmd)) = action {
                    self.fleet_send(ids, cmd);
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if btn(ui, "Проверить всех", GREEN).clicked() {
                        let ids = self.online_ids();
                        self.fleet_send(ids, FleetCommand::Ping);
                    }
                    let selected = self.selected_ids();
                    if ui.add_enabled(!selected.is_empty(), cbutton("Проверить выбранных", GREEN)).clicked() {
                        self.fleet_send(selected, FleetCommand::Ping);
                    }
                    let selected = self.selected_ids();
                    if ui.add_enabled(!selected.is_empty(), cbutton("Идентифицировать выбранных", BLUE)).clicked() {
                        self.fleet_send(selected, FleetCommand::Identify);
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "Heartbeat {HEARTBEAT_SECS} с, потеря — 15 с, тайм-аут команды 6 с. Реестр хранится только в памяти."
                    ))
                    .size(11.0)
                    .color(ui_muted()),
                );
            });
        });
    }

    // ------------------------------------------------------------ Agent

    fn agent_secret(&mut self) -> Option<String> {
        if let Some(s) = self.fleet.agent.cfg.agent_secret() {
            return Some(s);
        }
        if !self.fleet.agent.secret_plain.is_empty() {
            return Some(self.fleet.agent.secret_plain.clone());
        }
        None
    }

    pub(crate) fn fleet_agent_start(&mut self, ctx: &egui::Context) {
        self.fleet.agent.closing.retain(|h| !h.finished());
        if self.fleet.agent.handle.is_some() {
            return;
        }
        if !self.fleet.agent.closing.is_empty() {
            self.fleet.agent.status = "дождитесь остановки предыдущего подключения".into();
            return;
        }
        if let Some(path) = self.fleet.agent.cfg.source_path.as_deref() {
            let disk = fleet::config::load_from(path);
            if disk.agent.agent_secret_blob.is_some() {
                self.fleet.agent.cfg.agent_secret_blob = disk.agent.agent_secret_blob;
                self.fleet.agent.cfg.trusted = disk.agent.trusted;
            }
        }
        if !self.fleet.agent.cfg.has_pinned_controller() {
            self.fleet.agent.status = "импортируйте файл подключения .fleet (нужны сертификат и fingerprint)".into();
            return;
        }
        let secret = match self.agent_secret() {
            Some(s) => s,
            None => {
                self.fleet.agent.status = "нет индивидуального секрета Agent".into();
                return;
            }
        };
        if self.fleet.agent.cfg.name.trim().is_empty() {
            self.fleet.agent.cfg.name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Агент".into());
        }
        // Секрет из ручного ввода — явная операция: сохранить DPAPI-blob до
        // отправки EnrollmentRequest, а не полагаться на обычное сохранение.
        if !self.fleet.agent.secret_plain.is_empty() {
            let blob = match crate::vinteo::credentials::protect(&self.fleet.agent.secret_plain) {
                Ok(blob) => blob,
                Err(e) => {
                    self.fleet.agent.status = format!("секрет не сохранён: {e}");
                    return;
                }
            };
            let Some(path) = self.fleet.agent.cfg.source_path.clone() else {
                self.fleet.agent.status = "секрет не сохранён: профиль не найден".into();
                return;
            };
            if let Err(e) = fleet::config::persist_agent_secret(
                &path,
                &blob,
                false,
                &self.fleet.agent.cfg.controller_id,
            ) {
                self.fleet.agent.status = format!("секрет не сохранён: {e}");
                return;
            }
            self.fleet.agent.cfg.agent_secret_blob = Some(blob);
            self.fleet.agent.cfg.trusted = false;
            self.fleet.agent.secret_plain.clear();
        }
        let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
        let (tx, rx) = std::sync::mpsc::sync_channel(fleet::agent::AGENT_EVENT_QUEUE);
        let c = ctx.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || c.request_repaint());
        self.fleet.agent.handle = Some(fleet::agent::start(self.fleet.agent.cfg.clone(), secret, tx, wake));
        self.fleet.agent.rx = Some(rx);
        self.fleet.agent.state = AgentLinkState::Connecting;
        self.fleet.agent.note = "подключение…".into();
        self.fleet.agent.status.clear();
        self.fleet.agent.last_activity = Some(Instant::now());
        jlog!("[FleetAgent] Оператор запросил подключение");
    }

    pub(crate) fn fleet_agent_stop(&mut self) {
        if let Some(h) = self.fleet.agent.handle.take() {
            h.stop();
            self.fleet.agent.closing.push(h);
        }
        self.fleet.agent.rx = None;
        self.fleet.agent.state = AgentLinkState::Disconnected;
        self.fleet.agent.note = "отключено".into();
        self.fleet.agent.identify_until = None;
        jlog!("[FleetAgent] Оператор отключился");
        jlog!("[FleetAgent] AGENT_MANUAL_DISCONNECT requested");
    }

    pub(crate) fn fleet_agent_ui(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Presentator Agent").size(20.0).strong());
            ui.label(RichText::new(format!("версия {}", env!("CARGO_PKG_VERSION"))).size(11.5).color(ui_muted()));
            ui.add_space(10.0);
            let connected = self.fleet.agent.state == AgentLinkState::Connected;
            ui_card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    indicator(ui, agent_state_color(self.fleet.agent.state), &self.fleet.agent.state_label());
                    if let Some(seen) = self.fleet.agent.last_activity {
                        ui.label(RichText::new(format!("· активность {} с назад", seen.elapsed().as_secs())).size(11.5).color(ui_muted()));
                    }
                });
                if !self.fleet.agent.note.is_empty() {
                    ui.label(RichText::new(&self.fleet.agent.note).size(12.0).color(ui_muted()));
                }
                ui.add_space(6.0);
                ui.add_enabled_ui(self.fleet.agent.handle.is_none(), |ui| {
                    egui::Grid::new("agent_cfg").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                        ui.label("Имя:");
                        ui.add(egui::TextEdit::singleline(&mut self.fleet.agent.cfg.name).desired_width(260.0));
                        ui.end_row();
                        ui.label("Сервер:");
                        ui.add(egui::TextEdit::singleline(&mut self.fleet.agent.cfg.server).hint_text("192.0.2.100").desired_width(260.0));
                        ui.end_row();
                        ui.label("Порт:");
                        ui.add(egui::DragValue::new(&mut self.fleet.agent.cfg.port).range(1..=65535));
                        ui.end_row();
                        ui.label("Секрет:");
                        ui.add(egui::TextEdit::singleline(&mut self.fleet.agent.secret_plain).password(true).desired_width(260.0));
                        ui.end_row();
                    });
                    ui.label(
                        RichText::new("Секрет хранится только в защищённом виде (DPAPI); на сервере он не передаётся открытым текстом.")
                            .size(11.0)
                            .color(ui_muted()),
                    );
                    ui.checkbox(&mut self.fleet.agent.cfg.auto_reconnect, "Автоматически восстанавливать соединение");
                });
                ui.horizontal(|ui| {
                    if self.fleet.agent.handle.is_some() {
                        if btn(ui, "Отключиться", RED).clicked() {
                            self.fleet_agent_stop();
                        }
                    } else if ui.add(cbutton("Подключиться", BLUE)).clicked() {
                        let ctx = ui.ctx().clone();
                        self.fleet_agent_start(&ctx);
                    }
                    if self.fleet.agent.handle.is_none() && btn(ui, "Сохранить настройки", GRAY).clicked() {
                        if !self.fleet.agent.secret_plain.is_empty() {
                            match crate::vinteo::credentials::protect(&self.fleet.agent.secret_plain) {
                                Ok(blob) => self.fleet.agent.cfg.agent_secret_blob = Some(blob),
                                Err(e) => self.fleet.agent.status = format!("секрет не сохранён: {e}"),
                            }
                        }
                        let _ = self.fleet.save_section(fleet::config::FleetSection::Agent);
                        self.fleet.agent.status = "настройки сохранены".into();
                    }
                });
                let _ = connected;
                if !self.fleet.agent.status.is_empty() {
                    ui.label(RichText::new(&self.fleet.agent.status).size(12.0).color(ui_ink()));
                }
                ui.label(RichText::new(format!("AgentId: {}", self.fleet.agent.cfg.agent_id)).size(10.5).color(ui_muted()));
                ui.label(
                    RichText::new("Этап 3: приём и хранение материалов в локальном кэше. Показ презентаций на агенте появится на этапе 4.")
                        .size(11.0)
                        .color(ui_muted()),
                );
            });

            if let Some(until) = self.fleet.agent.identify_until {
                ui.add_space(24.0);
                let left = until.saturating_duration_since(Instant::now());
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(format!("Идентификация устройства: {}", self.fleet.agent.identify_name))
                            .size(30.0)
                            .strong()
                            .color(BLUE),
                    );
                    ui.label(RichText::new(format!("уведомление скроется через {} с", left.as_secs() + 1)).size(12.0).color(ui_muted()));
                });
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        });
    }
}

impl fleet::ControllerUi {
    fn port_ok(&self) -> Result<(), String> {
        if self.cfg.port == 0 {
            return Err("некорректный порт".into());
        }
        Ok(())
    }
}

impl fleet::AgentUi {
    fn state_label(&self) -> String {
        match self.state {
            AgentLinkState::Disconnected => "не подключено".into(),
            AgentLinkState::Connecting => "подключение…".into(),
            AgentLinkState::Connected => "подключено".into(),
            AgentLinkState::AwaitingApproval => "ожидается разрешение оператора".into(),
            AgentLinkState::StoppedByServer => "отключено управляющим сервером".into(),
            AgentLinkState::Removed => "устройство удалено".into(),
            AgentLinkState::Error => "ошибка".into(),
            AgentLinkState::Incompatible => "несовместимая версия".into(),
        }
    }
}

/// Предзаполненное имя не считается пользовательским, пока оператор не изменил
/// его относительно имени, которое прислал Agent.
fn operator_name_override(edited: &str, agent_name: &str) -> Option<String> {
    let edited = edited.trim();
    if edited.is_empty() || edited == agent_name.trim() {
        None
    } else {
        Some(edited.to_string())
    }
}

fn state_color(state: AgentConnectionState) -> egui::Color32 {
    match state {
        AgentConnectionState::Online => GREEN,
        AgentConnectionState::Offline => GRAY,
        AgentConnectionState::Incompatible | AgentConnectionState::Error => RED,
    }
}

fn agent_state_color(state: AgentLinkState) -> egui::Color32 {
    match state {
        AgentLinkState::Connected => GREEN,
        AgentLinkState::AwaitingApproval => BLUE,
        AgentLinkState::StoppedByServer | AgentLinkState::Removed => INSERT,
        AgentLinkState::Connecting | AgentLinkState::Disconnected => GRAY,
        AgentLinkState::Error | AgentLinkState::Incompatible => RED,
    }
}

fn yn(v: bool) -> &'static str {
    if v { "да" } else { "нет" }
}

fn relative_time(unix: u64) -> String {
    let now = fleet::enrollment::now_unix();
    if now <= unix {
        return "только что".into();
    }
    let secs = now - unix;
    if secs < 60 {
        format!("{secs} с назад")
    } else if secs < 3600 {
        format!("{} мин назад", secs / 60)
    } else if secs < 86_400 {
        format!("{} ч назад", secs / 3600)
    } else {
        format!("{} дн назад", secs / 86_400)
    }
}

fn capability_label(c: fleet::protocol::Capability) -> &'static str {
    match c {
        fleet::protocol::Capability::Detected => "найден",
        fleet::protocol::Capability::Unavailable => "нет",
        fleet::protocol::Capability::Unknown => "неизвестно",
    }
}

/// Исходное имя материала с поддерживаемым расширением. Отображаемое имя
/// может быть без расширения — тогда берём имя исходного файла.
fn material_name(name: &str, path: &std::path::Path) -> Option<String> {
    if fleet::transfer::is_supported_name(name) {
        return Some(name.to_string());
    }
    let file_name = path.file_name()?.to_string_lossy().to_string();
    fleet::transfer::is_supported_name(&file_name).then_some(file_name)
}

fn files_phrase(n: usize) -> String {
    let word = match n % 100 {
        11..=14 => "файлов",
        _ => match n % 10 {
            1 => "файл",
            2..=4 => "файла",
            _ => "файлов",
        },
    };
    format!("{n} {word}")
}

fn devices_phrase(n: usize) -> String {
    let word = match n % 100 {
        11..=14 => "устройств",
        _ => match n % 10 {
            1 => "устройство",
            2..=4 => "устройства",
            _ => "устройств",
        },
    };
    format!("{n} {word}")
}

#[cfg(test)]
mod tests {
    use super::{
        next_presentation_id, operator_name_override, pending_completed, pending_matches,
        pending_timeout_error, preserves_shown_state, close_presentation_target,
        refreshed_scene, reserve_presentation_id_above, scene_matches, CloseDispatch,
        RemoteSceneTarget,
    };
    use crate::fleet::protocol::{SceneKind, SceneState, SceneTimer};
    use crate::fleet::{PendingPresentation, PendingPresentationKind};
    use crate::fleet::protocol::{PresentationPhase, PresentationStatus};
    use crate::{fleet, show_coordinator};
    use std::time::{Duration, Instant};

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
    fn scene_targets_freeze_scope_and_ignore_stale_confirmations() {
        let mut app = crate::commands::flow_tests::test_app();
        let first = scene_timer(100, 1_000, true);
        assert_eq!(
            app.scene_command(first.clone(), vec![("a".into(), 2), ("b".into(), 1)]),
            0,
            "без Fleet-сервера команда не отправлена, но цель зафиксирована"
        );
        let remote = app.remote_scene.as_ref().expect("scene intent");
        assert_eq!(remote.targets.len(), 2);
        assert_eq!(remote.targets["a"].session_id, 2);
        assert_eq!(remote.targets["b"].session_id, 1);
        assert!(remote.targets["a"].error.is_some(), "офлайн/без сервера виден как ошибка");

        // Новый выбор устройств не расширяет и не подменяет область действия.
        let second = scene_timer(200, 2_000, true);
        app.scene_command(
            second.clone(),
            vec![("a".into(), 2)],
        );
        let remote = app.remote_scene.as_ref().expect("scene intent");
        assert!(remote.targets.contains_key("a"));
        assert!(!remote.targets.contains_key("b"), "B выведен из новой области");

        // accepted, но материал ещё освобождается: confirmed не появляется.
        app.apply_scene_status("a", 2, 200, true, false, second.clone(), None);
        let target = &app.remote_scene.as_ref().unwrap().targets["a"];
        assert!(target.confirmed.is_none());
        assert!(target.pending);

        // Устаревшая операция и чужая сессия не меняют новую цель.
        let old = scene_timer(100, 1_000, true);
        app.apply_scene_status("a", 2, 100, true, true, old.clone(), None);
        assert!(app.remote_scene.as_ref().unwrap().targets["a"].confirmed.is_none());
        app.apply_scene_status("a", 1, 200, true, true, second.clone(), None);
        assert!(app.remote_scene.as_ref().unwrap().targets["a"].confirmed.is_none());

        // Фактическое подтверждение сохраняется отдельно от целевой сцены.
        app.apply_scene_status("a", 2, 200, true, true, second.clone(), None);
        let target = &app.remote_scene.as_ref().unwrap().targets["a"];
        assert_eq!(target.confirmed.as_ref().unwrap().revision, 200);
        assert_eq!(app.remote_scene.as_ref().unwrap().scene.revision, 200);
        assert!(!target.pending);

        // applied=false не заменяет уже подтверждённую сцену.
        app.apply_scene_status("a", 2, 200, false, false, old, None);
        assert_eq!(
            app.remote_scene.as_ref().unwrap().targets["a"]
                .confirmed
                .as_ref()
                .unwrap()
                .revision,
            200
        );
    }

    #[test]
    fn local_background_close_clears_confirmation_and_is_not_reconciled() {
        let mut app = crate::commands::flow_tests::test_app();
        let scene = scene_timer(100, 1_000, false);
        app.scene_command(scene.clone(), vec![("a".into(), 2)]);
        app.apply_scene_status("a", 2, 100, true, true, scene.clone(), None);
        assert!(app.remote_scene.as_ref().unwrap().targets["a"].confirmed.is_some());

        // Совместимое уведомление нового Agent: accepted=false, applied=false,
        // error=None. Скрытый фон больше не считается подтверждённым.
        app.apply_scene_status("a", 2, 0, false, false, scene.clone(), None);
        let target = &app.remote_scene.as_ref().unwrap().targets["a"];
        assert!(target.confirmed.is_none());
        assert!(target.locally_closed);
        assert!(!target.pending);
        assert_eq!(app.remote_scene.as_ref().unwrap().summary(), "Таймер: 0/1");

        // Reconnect не воскрешает локально закрытый фон.
        app.scene_reconcile_agent("a", 2);
        app.scene_reconcile_tick(Instant::now() + Duration::from_secs(1));
        let target = &app.remote_scene.as_ref().unwrap().targets["a"];
        assert!(target.locally_closed);
        assert!(target.error.is_none());

        // Новая явная команда снова разрешает показ фона.
        let next = scene_timer(101, 1_000, false);
        app.scene_command(next, vec![("a".into(), 2)]);
        assert!(!app.remote_scene.as_ref().unwrap().targets["a"].locally_closed);
    }

    #[test]
    fn scene_scope_handles_24_agents_and_ignores_outside_status() {
        let mut app = crate::commands::flow_tests::test_app();
        let scene = SceneState {
            kind: SceneKind::Clock,
            timer: None,
            revision: 500,
        };
        let scope: Vec<(String, u64)> = (0..24)
            .map(|index| (format!("agent-{index:02}"), index as u64 + 1))
            .collect();
        app.scene_command(scene.clone(), scope);
        assert_eq!(
            app.remote_scene.as_ref().unwrap().targets.len(),
            24,
            "область действия хранится по каждому Agent"
        );
        app.apply_scene_status("agent-00", 1, 500, true, true, scene.clone(), None);
        assert_eq!(
            app.remote_scene.as_ref().unwrap().targets["agent-00"]
                .confirmed
                .as_ref()
                .unwrap()
                .kind,
            SceneKind::Clock
        );
        app.apply_scene_status("agent-outside", 3, 500, true, true, scene, None);
        assert_eq!(
            app.remote_scene.as_ref().unwrap().targets.len(),
            24,
            "подтверждение устройства вне области не добавляет его"
        );
    }

    #[test]
    fn scene_timer_reconnect_uses_elapsed_and_revision_tolerance() {
        let at = Instant::now();
        let desired = scene_timer(300, 1_000, true);
        let target = RemoteSceneTarget {
            session_id: 4,
            desired: desired.clone(),
            desired_at: at,
            operation_id: 300,
            confirmed: None,
            pending: false,
            locally_closed: false,
            error: None,
            reconnect_at: None,
        };
        let refreshed = refreshed_scene(&target, at + Duration::from_secs(2));
        assert_eq!(refreshed.timer.as_ref().unwrap().elapsed_ms, 3_000);
        // Работающий таймер Agent продолжает сам, поэтому старое elapsed
        // не требует повторной команды.
        assert!(scene_matches(300, &refreshed, &desired));

        let mut paused = refreshed_scene(&target, at + Duration::from_secs(2));
        paused.timer.as_mut().unwrap().running = false;
        paused.timer.as_mut().unwrap().elapsed_ms = 5_000;
        let mut actual = paused.clone();
        actual.timer.as_mut().unwrap().elapsed_ms = 5_500;
        assert!(scene_matches(300, &paused, &actual));
        actual.timer.as_mut().unwrap().elapsed_ms = 9_000;
        assert!(!scene_matches(300, &paused, &actual));
        let mut older = actual;
        older.revision = 299;
        assert!(!scene_matches(300, &paused, &older));
    }

    #[test]
    fn active_item_id_is_exact_when_two_materials_have_same_sha() {
        use super::active_item_from_materials;
        let sha = "a".repeat(64);
        let file = crate::fleet::protocol::FileMeta {
            sha256: sha.clone(),
            size: 10,
            name: "same.pptx".into(),
        };
        let material = crate::fleet::sync::MaterialStatus {
            file: Some(file),
            ..Default::default()
        };
        let mut materials = std::collections::HashMap::new();
        materials.insert("i:7".into(), material.clone());
        materials.insert("i:9".into(), material);
        assert_eq!(
            active_item_from_materials(Some(9), &sha, 10, &materials),
            Some(9),
            "сохранённый item_id важнее одинакового SHA"
        );
        assert_eq!(
            active_item_from_materials(None, &sha, 10, &materials),
            None,
            "два одинаковых файла не дают угадывать активную запись"
        );
        assert_eq!(
            active_item_from_materials(Some(42), &sha, 10, &materials),
            None,
            "несуществующий item_id не подменяется соседним"
        );
    }

    #[test]
    fn close_dispatch_counts_unique_agents_not_retired_operations() {
        let mut dispatch = CloseDispatch::default();
        dispatch.agents.insert("agent-a".into());
        dispatch.agents.insert("agent-b".into());
        dispatch.sent = 3;
        assert_eq!(dispatch.agents.len(), 2, "два физических Agent");
        assert!(dispatch.details().contains("операций закрытия: 3"));
        assert!(dispatch.details().contains("прежние показы"));
        dispatch.sent = 2;
        assert!(!dispatch.details().contains("прежние показы"));
    }

    fn pending(kind: PendingPresentationKind, session: u64, operation: u64, now: Instant) -> PendingPresentation {
        PendingPresentation {
            session_id: session,
            operation_id: operation,
            show_id: 9,
            kind,
            accepted: false,
            ack_deadline: now + Duration::from_secs(5),
            result_deadline: now + Duration::from_secs(30),
            error: None,
        }
    }

    #[test]
    fn pending_confirmation_requires_same_session_operation_and_show() {
        let now = Instant::now();
        let p = pending(PendingPresentationKind::Open, 7, 100, now);
        assert!(pending_matches(&p, 7, 100, 9));
        assert!(!pending_matches(&p, 8, 100, 9), "старая сессия не подтверждает новую операцию");
        assert!(!pending_matches(&p, 7, 99, 9), "другой operation_id не подтверждает новую операцию");
        assert!(!pending_matches(&p, 7, 100, 10), "другой show_id не подтверждает новую операцию");
    }

    fn presentation(show_id: u64, phase: PresentationPhase, confirmed: bool) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = 1;
        status.show_id = show_id;
        status.operation_id = show_id + 1000;
        status.phase = phase;
        status.confirmed = confirmed;
        status
    }

    #[test]
    fn failed_new_operation_does_not_overwrite_confirmed_shown_a() {
        let a = presentation(10, PresentationPhase::Shown, true);
        let b = presentation(11, PresentationPhase::Failed, true);
        assert!(preserves_shown_state(Some(&a), &b));
        assert!(!preserves_shown_state(Some(&a), &presentation(11, PresentationPhase::Shown, true)));
        assert!(!preserves_shown_state(Some(&a), &presentation(10, PresentationPhase::Failed, true)));
        assert!(!preserves_shown_state(Some(&presentation(10, PresentationPhase::Shown, false)), &b));
        assert!(!preserves_shown_state(None, &b));
    }

    #[test]
    fn release_of_other_show_does_not_replace_current_b() {
        let b = presentation(20, PresentationPhase::Shown, true);
        let a_idle = presentation(10, PresentationPhase::Idle, true);
        let a_failed = presentation(10, PresentationPhase::Failed, true);
        assert!(crate::fleet::protocol::is_release_of_other_show(Some(&b), &a_idle));
        assert!(crate::fleet::protocol::is_release_of_other_show(Some(&b), &a_failed));
        assert!(!crate::fleet::protocol::is_release_of_other_show(Some(&b), &presentation(20, PresentationPhase::Idle, true)),
            "Idle того же show_id — текущее состояние");
        assert!(!crate::fleet::protocol::is_release_of_other_show(Some(&b), &presentation(21, PresentationPhase::Preparing, true)),
            "подготовка нового показа заменяет текущий");
        assert!(!crate::fleet::protocol::is_release_of_other_show(None, &a_idle));
        let mut b_preparing = presentation(20, PresentationPhase::Preparing, true);
        b_preparing.confirmed = false;
        assert!(!crate::fleet::protocol::is_release_of_other_show(Some(&b_preparing), &a_idle));
    }

    #[test]
    fn lost_command_gets_ack_timeout_but_accepted_command_waits_for_result() {
        let now = Instant::now();
        let mut lost = pending(PendingPresentationKind::Open, 1, 5, now);
        assert_eq!(
            pending_timeout_error(&lost, now + Duration::from_secs(6)),
            Some("команда доставлена, но Agent не подтвердил приём")
        );
        lost.accepted = true;
        assert_eq!(
            pending_timeout_error(&lost, now + Duration::from_secs(6)),
            None,
            "принятая команда ещё имеет срок результата"
        );
        assert_eq!(
            pending_timeout_error(&lost, now + Duration::from_secs(31)),
            Some("истёк срок подтверждения результата показа")
        );
    }

    #[test]
    fn pending_close_waits_for_idle_or_failed_and_does_not_use_stale_shown() {
        assert!(!pending_completed(PendingPresentationKind::Close, PresentationPhase::Shown));
        assert!(!pending_completed(PendingPresentationKind::Close, PresentationPhase::Closing));
        assert!(pending_completed(PendingPresentationKind::Close, PresentationPhase::Idle));
        assert!(pending_completed(PendingPresentationKind::Close, PresentationPhase::Failed));
        assert!(pending_completed(PendingPresentationKind::Open, PresentationPhase::Shown));
    }

    #[test]
    fn close_during_replacement_cancels_pending_b_instead_of_leaving_it_queued() {
        let now = Instant::now();
        let a = presentation(10, PresentationPhase::Shown, true);
        let b_pending = pending(PendingPresentationKind::Open, 1, 200, now);
        assert_eq!(close_presentation_target(Some(&a), Some(&b_pending)), Some((1, 9)));
        let closing_a = presentation(10, PresentationPhase::Closing, true);
        assert_eq!(close_presentation_target(Some(&closing_a), Some(&b_pending)), Some((1, 9)));
        assert_eq!(close_presentation_target(None, Some(&b_pending)), Some((1, 9)));
    }

    #[test]
    fn partial_success_keeps_pending_per_agent() {
        let now = Instant::now();
        let mut map = std::collections::HashMap::new();
        map.insert(("a".to_string(), 10), pending(PendingPresentationKind::Open, 1, 10, now));
        map.insert(("b".to_string(), 20), pending(PendingPresentationKind::Open, 1, 20, now));
        map.remove(&("a".to_string(), 10));
        assert_eq!(map.len(), 1);
        assert!(map.contains_key(&("b".to_string(), 20)),
            "ошибка/завершение одного Agent не удаляет ожидание другого");
    }

    #[test]
    fn multiple_close_pending_for_one_agent_keep_operations_and_errors() {
        let now = Instant::now();
        let mut map = std::collections::HashMap::new();
        let mut first = pending(PendingPresentationKind::Close, 1, 10, now);
        first.show_id = 10;
        first.error = Some("Close A: ошибка отправки".into());
        let mut second = pending(PendingPresentationKind::Close, 1, 20, now);
        second.show_id = 20;
        map.insert(("a".to_string(), 10), first);
        map.insert(("a".to_string(), 20), second);

        assert_eq!(map.len(), 2, "два Close одному Agent не перезаписывают друг друга");
        assert_eq!(
            map[&("a".to_string(), 10)].error.as_deref(),
            Some("Close A: ошибка отправки")
        );
        assert_eq!(map[&("a".to_string(), 10)].show_id, 10);
        assert_eq!(map[&("a".to_string(), 20)].show_id, 20);

        map.remove(&("a".to_string(), 20));
        assert_eq!(map.len(), 1);
        assert!(map.contains_key(&("a".to_string(), 10)), "информация об ошибке Close A сохранена");
    }

    #[test]
    fn prefilled_agent_name_is_not_operator_override() {
        assert_eq!(operator_name_override("Планшет 01", "Планшет 01"), None);
        assert_eq!(operator_name_override("  Планшет 01  ", "Планшет 01"), None);
        assert_eq!(operator_name_override("", "Планшет 01"), None);
    }

    #[test]
    fn presentation_ids_do_not_restart_from_one() {
        let first = next_presentation_id();
        let second = next_presentation_id();
        assert!(first > 1 && second > first, "идентификаторы должны быть уникальны между запусками Controller");
        // Даже если часы откатились, сохранённый show_id резервирует диапазон.
        let saved = second.saturating_add(1_000_000);
        reserve_presentation_id_above(saved);
        assert!(next_presentation_id() > saved);
        // Даже при двух вызовах в одну микросекунду счётчик не повторяется.
        for _ in 0..1000 {
            let next = next_presentation_id();
            assert!(next > saved);
        }
    }

    #[test]
    fn recovery_close_aborts_without_saving_when_record_is_unavailable() {
        // Второй store удерживает writer lock в другом потоке: критическая
        // запись обязана завершиться ошибкой, а группа — остаться рабочей.
        let path = std::env::temp_dir().join(format!(
            "presentator_recovery_abort_{}.json",
            crate::net::unique_prefix()
        ));
        let (opened_tx, opened_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let holder_path = path.clone();
        let holder = std::thread::spawn(move || {
            let store = fleet::recovery::ActiveShowStore::open(holder_path);
            opened_tx.send(()).unwrap();
            let _ = release_rx.recv();
            drop(store);
        });
        opened_rx.recv().unwrap();

        let mut app = crate::commands::flow_tests::test_app();
        app.active_show_store = fleet::recovery::ActiveShowStore::open(path.clone());
        assert!(app.active_show_store.write_disabled());
        app.recovery_enabled = true;
        app.show_control.start(
            700,
            fleet::protocol::FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "deck.pptx".into()
            },
            vec![show_coordinator::ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 701,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false
            }]
        );

        assert!(
            !app.fleet_close_presentations(),
            "закрытие не должно начинаться без подтверждённой записи"
        );
        let active = app.show_control.active().expect("прежняя группа сохранена");
        assert_eq!(active.group_id, 700);
        assert!(!active.closing, "группа продолжает работу");
        assert!(
            app.ui.status.contains("Завершение мероприятия отменено"),
            "оператор должен видеть причину: {}",
            app.ui.status
        );

        drop(app);
        release_tx.send(()).unwrap();
        holder.join().unwrap();
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn recovery_finish_true_writes_closing_record() {
        let mut app = crate::commands::flow_tests::test_app();
        let path = std::env::temp_dir().join(format!(
            "presentator_recovery_finish_{}.json",
            crate::net::unique_prefix()
        ));
        app.active_show_store = fleet::recovery::ActiveShowStore::open(path.clone());
        app.recovery_enabled = true;
        let source = std::env::temp_dir().join(format!(
            "presentator_recovery_finish_{}.pptx",
            crate::net::unique_prefix()
        ));
        std::fs::write(&source, b"test-presentation").unwrap();
        let size = std::fs::metadata(&source).unwrap().len();
        app.session.items.push(crate::Item {
            id: 78,
            name: "deck.pptx".into(),
            kind: "PPTX".into(),
            src: source.clone(),
            pdf: None,
            pages: 10,
            status: crate::Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new()
        });
        app.recovery_prompt = Some(fleet::recovery::SavedActiveShow {
            version: fleet::recovery::STATE_VERSION,
            phase: fleet::recovery::SavedPhase::Active,
            group_id: 800,
            material: fleet::recovery::SavedMaterial {
                sha256: "a".repeat(64),
                size,
                name: "deck.pptx".into(),
                kind: crate::material::MaterialKind::PowerPoint,
                source: Some(source.to_string_lossy().into_owned()),
                item_id: Some(78)
            },
            position: Some(2),
            single: false,
            total: Some(10),
            click_index: None,
            click_count: None,
            participants: vec![fleet::recovery::SavedParticipant {
                agent_id: "agent-a".into(),
                show_id: 801,
                display_mode: crate::material::DisplayMode::Native,
                locally_closed: false,
                muted: None
            }],
            retired: Vec::new(),
            started_at_unix_ms: Some(fleet::recovery::now_unix_ms()),
            saved_at_unix_ms: fleet::recovery::now_unix_ms(),
            chairman_appointment: None
        });

        app.fleet_recovery_continue(true);
        assert!(app.recovery_finish_pending);
        assert!(app.show_control.active().unwrap().closing);
        match fleet::recovery::load(&path) {
            fleet::recovery::LoadOutcome::Loaded(saved) => {
                assert!(saved.is_closing(), "на диске должна быть запись Closing");
                assert_eq!(saved.group_id, 800);
            }
            other => panic!("ожидалась запись Closing: {other:?}")
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&source);
    }

    #[test]
    fn recovery_continue_restores_group_without_sending_commands() {
        let mut app = crate::commands::flow_tests::test_app();
        let path = std::env::temp_dir().join(format!(
            "presentator_recovery_ui_{}.pptx",
            crate::net::unique_prefix()
        ));
        std::fs::write(&path, b"test-presentation").unwrap();
        let size = std::fs::metadata(&path).unwrap().len();
        app.session.items.push(crate::Item {
            id: 77,
            name: "deck.pptx".into(),
            kind: "PPTX".into(),
            src: path.clone(),
            pdf: None,
            pages: 10,
            status: crate::Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new()
        });
        app.recovery_prompt = Some(fleet::recovery::SavedActiveShow {
            version: fleet::recovery::STATE_VERSION,
            phase: fleet::recovery::SavedPhase::Active,
            group_id: 700,
            material: fleet::recovery::SavedMaterial {
                sha256: "a".repeat(64),
                size,
                name: "deck.pptx".into(),
                kind: crate::material::MaterialKind::PowerPoint,
                source: Some(path.to_string_lossy().into_owned()),
                item_id: Some(77)
            },
            position: Some(4),
            single: false,
            total: Some(10),
            click_index: Some(4),
            click_count: Some(5),
            participants: vec![
                fleet::recovery::SavedParticipant {
                    agent_id: "agent-a".into(),
                    show_id: 701,
                    display_mode: crate::material::DisplayMode::Native,
                    locally_closed: false,
                    muted: None
                },
                fleet::recovery::SavedParticipant {
                    agent_id: show_coordinator::LOCAL_TARGET.into(),
                    show_id: 702,
                    display_mode: crate::material::DisplayMode::Native,
                    locally_closed: false,
                    muted: None
                }
            ],
            retired: Vec::new(),
            started_at_unix_ms: Some(fleet::recovery::now_unix_ms().saturating_sub(120_000)),
            saved_at_unix_ms: fleet::recovery::now_unix_ms(),
            chairman_appointment: Some("agent-a".into())
        });
        app.fleet_recovery_continue(false);
        let active = app.show_control.active().expect("группа восстановлена");
        assert_eq!(active.group_id, 700);
        assert_eq!(active.target_slide, crate::material::ShowPosition::Indexed(4));
        assert_eq!(active.target_click, None, "шаг не применяется автоматически");
        assert_eq!(active.restore_click, Some(4), "сохранённый шаг ждёт оператора");
        assert_eq!(active.total_slides, Some(10));
        assert_eq!(active.participants.len(), 2);
        assert_eq!(
            active.participants["agent-a"].show_id,
            701,
            "существующий runtime сохраняет show_id"
        );
        assert!(active.participants.contains_key(show_coordinator::LOCAL_TARGET));
        assert!(app.show_control.started_elapsed(Instant::now()).unwrap()
            >= Duration::from_secs(120));
        assert!(app.recovery_local_pending.is_some());
        assert!(app.fleet.controller.handle.is_none());
        assert!(app.show_control.active().is_some(), "до сервера команды не отправляются");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn video_fleet_recovery_snapshot_keeps_mute_without_slide_position() {
        let mut app = crate::commands::flow_tests::test_app();
        let file = fleet::protocol::FileMeta {
            sha256: "c".repeat(64),
            size: 4_096,
            name: "clip.mp4".into()
        };
        let handles = vec![
            show_coordinator::ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 701,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: true
            },
            show_coordinator::ParticipantSeed {
                agent_id: "agent-b".into(),
                session_id: 1,
                show_id: 702,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: true
            },
            show_coordinator::ParticipantSeed {
                agent_id: show_coordinator::LOCAL_TARGET.into(),
                session_id: 0,
                show_id: 703,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false
            }
        ];
        app.show_control.start(700, file, handles);
        let mut next = || 9000;
        app.show_control.video_set_muted_all(true, &mut next).unwrap();
        let snapshot = app.fleet_recovery_snapshot(false).expect("video snapshot");
        snapshot.validate().unwrap();
        assert_eq!(snapshot.material.kind, crate::material::MaterialKind::Video);
        assert_eq!(snapshot.position, None);
        assert!(!snapshot.single);
        assert_eq!(snapshot.total, None);
        assert_eq!(snapshot.participants.len(), 3);
        assert!(snapshot.participants.iter().all(|participant| participant.muted == Some(true)));
        assert!(snapshot
            .participants
            .iter()
            .any(|participant| participant.agent_id == show_coordinator::LOCAL_TARGET));
        assert_eq!(snapshot.show_position(), crate::material::ShowPosition::NotApplicable);
    }

    #[test]
    fn video_fleet_recovery_continue_restores_group_and_mute_without_start() {
        let mut app = crate::commands::flow_tests::test_app();
        app.recovery_prompt = Some(fleet::recovery::SavedActiveShow {
            version: fleet::recovery::STATE_VERSION,
            phase: fleet::recovery::SavedPhase::Active,
            group_id: 700,
            material: fleet::recovery::SavedMaterial {
                sha256: "d".repeat(64),
                size: 4096,
                name: "clip.mp4".into(),
                kind: crate::material::MaterialKind::Video,
                source: None,
                item_id: None
            },
            position: None,
            single: false,
            total: None,
            click_index: None,
            click_count: None,
            participants: vec![fleet::recovery::SavedParticipant {
                agent_id: "agent-a".into(),
                show_id: 701,
                display_mode: crate::material::DisplayMode::Native,
                locally_closed: false,
                muted: Some(true)
            }],
            retired: vec![fleet::recovery::SavedRetired {
                agent_id: "agent-b".into(),
                show_id: 702,
                material: fleet::recovery::SavedMaterial {
                    sha256: "e".repeat(64),
                    size: 2048,
                    name: "old.mp4".into(),
                    kind: crate::material::MaterialKind::Video,
                    source: None,
                    item_id: None
                }
            }],
            started_at_unix_ms: Some(fleet::recovery::now_unix_ms().saturating_sub(5_000)),
            saved_at_unix_ms: fleet::recovery::now_unix_ms(),
            chairman_appointment: None
        });
        app.fleet_recovery_continue(false);
        let active = app.show_control.active().expect("video group restored");
        assert_eq!(active.kind, Some(crate::material::MaterialKind::Video));
        assert_eq!(active.target_slide, crate::material::ShowPosition::NotApplicable);
        assert_eq!(active.total_slides, None);
        assert_eq!(active.participants["agent-a"].show_id, 701);
        assert!(active.participants["agent-a"].video.desired_muted);
        assert!(app.show_control.retired().any(|retired| {
            retired.participant.show_id == 702
        }));
        assert!(app.show_control.video_status("agent-a").is_none());
        assert!(app.recovery_prompt.is_none());
        assert!(!app.recovery_finish_pending);
        // Agent подключился и прислал исходный Idle: отсутствующий VideoRuntime
        // готовится заново, воспроизведение не запускается.
        app.show_control.authorize_session("agent-a", 1);
        let mut idle = fleet::protocol::PresentationStatus::idle();
        idle.session_id = 1;
        idle.confirmed = true;
        let mut id = 9000;
        let plan = app.show_control.on_status_reconciled(
            "agent-a",
            &idle,
            std::time::Instant::now(),
            &mut || {
                id += 1;
                id
            }
        );
        assert_eq!(plan.open.len(), 1, "recovery continue должен открыть VideoRuntime");
        assert!(plan.video.iter().all(|command| {
            !matches!(
                command.control,
                fleet::protocol::VideoControl::Start
                    | fleet::protocol::VideoControl::Resume
                    | fleet::protocol::VideoControl::Restart
            )
        }));
    }

    #[test]
    fn force_finish_releases_group_and_keeps_retired_runtime() {
        let mut app = crate::commands::flow_tests::test_app();
        app.recovery_enabled = false;
        app.show_control.start(
            900,
            fleet::protocol::FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "deck.pptx".into()
            },
            vec![show_coordinator::ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 901,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false
            }]
        );
        assert!(
            !app.fleet_force_finish_presentations(),
            "до Closing принудительное завершение недоступно"
        );
        assert!(app.show_control.active().is_some());
        app.show_control.close_active();
        assert!(app.fleet_force_finish_presentations());
        assert!(app.show_control.active().is_none(), "мероприятие освобождено");
        assert_eq!(app.show_control.retired().count(), 1, "старый runtime сохранён");
        assert!(app.fleet_force_finish_presentations(), "повтор безопасен");
        assert!(app.show_control.active().is_none());
    }

    #[test]
    fn force_finish_does_not_resurrect_event_after_controller_restart() {
        let path = std::env::temp_dir().join(format!(
            "presentator_force_finish_{}.json",
            crate::net::unique_prefix()
        ));
        let mut app = crate::commands::flow_tests::test_app();
        app.active_show_store = fleet::recovery::ActiveShowStore::open(path.clone());
        app.recovery_enabled = true;
        app.show_control.start(
            910,
            fleet::protocol::FileMeta {
                sha256: "a".repeat(64),
                size: 1,
                name: "deck.pptx".into()
            },
            vec![show_coordinator::ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 911,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false
            }]
        );
        app.show_control.close_active();
        app.fleet_recovery_save_critical(true).expect("Closing saved");
        assert!(app.fleet_force_finish_presentations());
        assert!(app.show_control.active().is_none());
        let saved = match fleet::recovery::load(&path) {
            fleet::recovery::LoadOutcome::Loaded(saved) => *saved,
            other => panic!("ожидалась запись Cleanup: {other:?}")
        };
        assert!(saved.is_cleanup(), "мероприятие не восстанавливается");
        assert!(saved.participants.is_empty());
        assert_eq!(saved.retired.len(), 1, "обязательство закрытия сохранено");
        app.recovery_prompt = Some(saved);
        app.recovery_enabled = false;
        let retired_show_id = app
            .recovery_prompt
            .as_ref()
            .and_then(|saved| saved.retired.first().map(|retired| retired.show_id))
            .unwrap_or(0);
        app.fleet_recovery_continue(true);
        assert!(app.show_control.active().is_none(), "Cleanup не создаёт активную группу");
        assert_eq!(app.show_control.retired().count(), 1);
        assert!(next_presentation_id() > retired_show_id, "retired show_id зарезервирован");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn edited_approval_name_becomes_operator_override() {
        assert_eq!(
            operator_name_override("Кабинет 204", "Планшет 01"),
            Some("Кабинет 204".into())
        );
        assert_eq!(
            operator_name_override("Другое имя", "Планшет 01"),
            Some("Другое имя".into())
        );
    }
}

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use presentator_core::material::{DisplayMode, MaterialKind, ShowPosition};
use presentator_diagnostics::jlog;
use presentator_fleet::protocol::{PresentationFocus, PresentationPhase, PresentationStatus};

use crate::reconciliation::{
    material_matches, reconcile, AnimationGoal, ReconciliationDecision, RecoveryContext,
    ResourceOrigin,
};

use super::retired::{RetiredObservation, RetiredObservationKind};
use super::{
    apply_status, desired_projection, ooxml_recovery_click, same_material, send_pending,
    session_matches, update_total, ActiveShow, AgentSession, DisplayTransition, NavigationPlan,
    OpenCommand, PendingSlide, SlideCommand, VideoRecoveryPhase, SLIDE_CONFIRM_TIMEOUT,
};

pub(super) const RECOVERY_RETRY_DELAY: Duration = Duration::from_secs(1);
pub(super) const RECOVERY_OPEN_TIMEOUT: Duration = Duration::from_secs(120);
pub(super) const MAX_RECOVERY_OPENS: u8 = 3;
const RECOVERY_CLOSE_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryPhase {
    AwaitingStatus,
    WaitingMaterial,
    Opening,
    Navigating,
    Closing,
    Failed,
}

/// Прикладной lifecycle восстановления одного участника. Физический ресурс
/// остаётся у Agent; RetiredShows владеет evidence и automatic Close retry.
#[derive(Clone, Debug)]
pub struct RecoveryState {
    pub session_id: u64,
    pub intent_seq: u64,
    pub phase: RecoveryPhase,
    pub open_attempts: u8,
    pub operation_id: Option<u64>,
    /// Блокирующие текущее восстановление retired ShowId и их recovery Close.
    /// Нулевой OperationId после явного Restore означает известный ресурс,
    /// для которого новый Close ещё не отправлен. Это не retry-map RetiredShows.
    pub close_operations: BTreeMap<u64, u64>,
    pub retry_at: Option<Instant>,
    /// Срок конкретного Opening или общего Closing, сохраняемый после reconnect.
    pub operation_deadline: Option<Instant>,
    /// Ownership conflict не превращается в retryable timeout.
    pub terminal_conflict: bool,
    pub error: Option<String>,
    /// Потеря связи произошла во время управляемого переключения режима.
    pub resume_transition: bool,
    /// Состояние восстановлено после перезапуска Controller.
    pub restored: bool,
    /// Явный Restore/включение разрешает один Open до первого observation.
    pub explicit: bool,
}

impl RecoveryState {
    pub(crate) fn new(session_id: u64, intent_seq: u64) -> Self {
        Self {
            session_id,
            intent_seq,
            phase: RecoveryPhase::AwaitingStatus,
            open_attempts: 0,
            operation_id: None,
            close_operations: BTreeMap::new(),
            retry_at: None,
            operation_deadline: None,
            terminal_conflict: false,
            error: None,
            resume_transition: false,
            restored: false,
            explicit: false,
        }
    }

    pub(crate) fn waiting_material(session_id: u64, intent_seq: u64, explicit: bool) -> Self {
        Self {
            phase: RecoveryPhase::WaitingMaterial,
            explicit,
            ..Self::new(session_id, intent_seq)
        }
    }

    pub(crate) fn restored(session_id: u64, intent_seq: u64) -> Self {
        Self {
            restored: true,
            ..Self::new(session_id, intent_seq)
        }
    }

    /// Reconnect меняет authority, но сохраняет retry budget, блокирующие
    /// ресурсы и deadline уже отправленной операции.
    pub(super) fn reconnect(
        previous: Option<Self>,
        session_id: u64,
        intent_seq: u64,
        interrupted_transition: bool,
    ) -> Self {
        let mut recovery = previous.unwrap_or_else(|| Self::new(session_id, intent_seq));
        recovery.session_id = session_id;
        recovery.intent_seq = intent_seq;
        recovery.resume_transition |= interrupted_transition;
        if !matches!(
            recovery.phase,
            RecoveryPhase::Opening | RecoveryPhase::Closing | RecoveryPhase::Failed
        ) {
            recovery.phase = RecoveryPhase::AwaitingStatus;
            recovery.operation_id = None;
            recovery.operation_deadline = None;
        }
        recovery
    }

    /// Явный Restore после terminal failure начинает новый Open budget, но не
    /// забывает известные блокирующие ShowId. Непосредственный late Idle может
    /// подтвердить release до нового Shown; Shown инициирует повторный Close.
    pub(super) fn explicit_restore(&mut self, session_id: u64, intent_seq: u64) {
        let has_known_resources = !self.close_operations.is_empty();
        for operation_id in self.close_operations.values_mut() {
            *operation_id = 0;
        }
        self.session_id = session_id;
        self.intent_seq = intent_seq;
        self.phase = if has_known_resources {
            RecoveryPhase::AwaitingStatus
        } else {
            RecoveryPhase::WaitingMaterial
        };
        self.open_attempts = 0;
        self.operation_id = None;
        self.retry_at = None;
        self.operation_deadline = None;
        self.terminal_conflict = false;
        self.error = None;
        self.resume_transition = false;
        self.restored = false;
        self.explicit = true;
    }

    /// Ручная синхронизация сохраняет прежний контракт повторного Open.
    pub(super) fn manual_retry(&mut self) {
        let has_known_resources = !self.close_operations.is_empty();
        for operation_id in self.close_operations.values_mut() {
            *operation_id = 0;
        }
        self.phase = if has_known_resources {
            RecoveryPhase::AwaitingStatus
        } else {
            RecoveryPhase::WaitingMaterial
        };
        self.open_attempts = 0;
        self.operation_id = None;
        self.retry_at = None;
        self.operation_deadline = None;
        self.terminal_conflict = false;
        self.error = None;
    }

    pub(super) fn begin_group_close(&mut self, intent_seq: u64) {
        self.intent_seq = intent_seq;
        self.phase = RecoveryPhase::Closing;
        self.operation_id = None;
        self.close_operations.clear();
        self.retry_at = None;
    }

    pub(super) fn begin_navigation(&mut self, operation_id: Option<u64>) {
        self.phase = RecoveryPhase::Navigating;
        if operation_id.is_some() {
            self.operation_id = operation_id;
        }
        self.error = None;
        self.retry_at = None;
    }

    pub(super) fn wait_for_material(&mut self) {
        self.phase = RecoveryPhase::WaitingMaterial;
        self.operation_id = None;
        self.operation_deadline = None;
        self.retry_at = None;
        self.error = None;
    }

    pub(super) fn fail(&mut self, error: String) {
        self.phase = RecoveryPhase::Failed;
        self.operation_id = None;
        self.operation_deadline = None;
        self.retry_at = None;
        self.error = Some(error);
    }

    pub(super) fn begin_open(&mut self, request: &OpenCommand, operation_id: u64, now: Instant) -> bool {
        if self.phase != RecoveryPhase::WaitingMaterial || self.intent_seq != request.intent_seq {
            return false;
        }
        self.phase = RecoveryPhase::Opening;
        self.operation_id = Some(operation_id);
        self.open_attempts = self.open_attempts.saturating_add(1);
        self.retry_at = None;
        self.operation_deadline = Some(now + RECOVERY_OPEN_TIMEOUT);
        self.error = None;
        self.explicit = false;
        true
    }

    pub(super) fn track_group_close(&mut self, show_id: u64) {
        self.close_operations.insert(show_id, 0);
    }

    pub(super) fn navigation_failed(&mut self, error: Option<String>) {
        self.phase = RecoveryPhase::Failed;
        self.error = error;
    }

    pub(super) fn open_failed(&mut self, error: String, now: Instant) {
        self.operation_id = None;
        self.operation_deadline = None;
        self.error = Some(error);
        if self.open_attempts < MAX_RECOVERY_OPENS {
            self.phase = RecoveryPhase::WaitingMaterial;
            self.retry_at = Some(now + RECOVERY_RETRY_DELAY);
        } else {
            self.phase = RecoveryPhase::Failed;
            self.retry_at = None;
        }
    }
}

/// Если участник уже восстанавливается, новый режим применяет его Open.
pub(super) fn display_mode_changed(participant: &mut AgentSession, intent_seq: u64) -> bool {
    let Some(recovery) = participant.recovery.as_mut() else {
        return false;
    };
    participant.display_transition = None;
    participant.pending = None;
    participant.inflight = None;
    recovery.intent_seq = intent_seq;
    recovery.error = None;
    if recovery.phase == RecoveryPhase::Failed {
        recovery.manual_retry();
    }
    participant.error = None;
    true
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RetiredRecoveryUpdate {
    pub handled: bool,
    pub released: bool,
}

/// RetiredShows только классифицирует evidence. Решение о transition текущего
/// RecoveryState принимается здесь по конкретному ShowId.
pub(super) fn apply_retired_observation(
    observation: Option<RetiredObservation>,
    participant: &mut AgentSession,
    active_intent_seq: u64,
    active_closing: bool,
    status: &PresentationStatus,
    now: Instant,
) -> RetiredRecoveryUpdate {
    let Some(observation) = observation else {
        return RetiredRecoveryUpdate::default();
    };
    if participant.show_id == status.show_id {
        return RetiredRecoveryUpdate::default();
    }
    if observation.kind == RetiredObservationKind::Ignored {
        return RetiredRecoveryUpdate { handled: true, released: false };
    }
    if observation.kind == RetiredObservationKind::AcceptedFailed && !active_closing {
        if !participant.recovery.as_ref().is_some_and(|recovery| {
            recovery.close_operations.contains_key(&status.show_id)
        }) {
            return RetiredRecoveryUpdate { handled: true, released: false };
        }
        let error = status.error.clone().unwrap_or_else(|| {
            "Recovery Close прежнего player завершился ошибкой; release не подтверждён".into()
        });
        participant.phase = PresentationPhase::Failed;
        participant.actual_show_id = Some(status.show_id);
        participant.actual_material = status.file.clone();
        participant.actual_display_mode = Some(status.display_mode);
        participant.current_position = None;
        participant.observation_confirmed = true;
        participant.error = Some(error.clone());
        if let Some(recovery) = participant.recovery.as_mut() {
            recovery.fail(error);
        }
        return RetiredRecoveryUpdate { handled: true, released: false };
    }
    if observation.kind == RetiredObservationKind::AcceptedRelease && !active_closing {
        participant.online = true;
        if let Some(recovery) = participant.recovery.as_mut() {
            if recovery.intent_seq != active_intent_seq {
                jlog!(
                    "[ShowCoordinator] RECOVERY_INTENT_ADVANCED agent={} old={} new={} source=retired_release",
                    participant.agent_id,
                    recovery.intent_seq,
                    active_intent_seq
                );
            }
            recovery.session_id = status.session_id;
            recovery.intent_seq = active_intent_seq;
            let Some(released_operation) = recovery.close_operations.remove(&status.show_id) else {
                return RetiredRecoveryUpdate { handled: true, released: true };
            };
            if !recovery.close_operations.is_empty() {
                if recovery.phase != RecoveryPhase::Failed {
                    recovery.phase = RecoveryPhase::Closing;
                    recovery.operation_deadline.get_or_insert(now + RECOVERY_CLOSE_TIMEOUT);
                }
                if recovery.operation_id == Some(released_operation) {
                    recovery.operation_id = recovery.close_operations.values().copied()
                        .find(|operation_id| *operation_id != 0);
                }
                return RetiredRecoveryUpdate { handled: true, released: true };
            }
            participant.phase = PresentationPhase::Idle;
            participant.actual_show_id = None;
            participant.actual_material = None;
            participant.actual_display_mode = None;
            participant.current_position = None;
            participant.observation_confirmed = true;
            recovery.wait_for_material();
            participant.error = None;
        }
        return RetiredRecoveryUpdate { handled: true, released: true };
    }
    if participant
        .recovery
        .as_ref()
        .is_some_and(|recovery| recovery.phase == RecoveryPhase::Failed)
    {
        return RetiredRecoveryUpdate { handled: true, released: false };
    }
    RetiredRecoveryUpdate::default()
}

/// Запланировать Close конкретного известного resource. Общий deadline не
/// продлевается дополнительными ShowId и повторной телеметрией.
pub(super) fn plan_recovery_close(
    participant: &mut AgentSession,
    status: &PresentationStatus,
    now: Instant,
    next_operation: &mut dyn FnMut() -> u64,
) -> Option<SlideCommand> {
    let recovery = participant.recovery.as_mut().expect("recovery status checked");
    let needs_dispatch = recovery.close_operations.get(&status.show_id).is_none_or(|id| *id == 0);
    let mut command = None;
    if needs_dispatch {
        let operation_id = next_operation();
        recovery.close_operations.insert(status.show_id, operation_id);
        if recovery.operation_id.is_none() {
            recovery.operation_id = Some(operation_id);
        }
        recovery.operation_deadline.get_or_insert(now + RECOVERY_CLOSE_TIMEOUT);
        command = Some(SlideCommand {
            agent_id: participant.agent_id.clone(),
            session_id: participant.session_id,
            show_id: status.show_id,
            operation_id,
            position: ShowPosition::NotApplicable,
            click_index: None,
            absolute_click: false,
        });
    }
    recovery.phase = RecoveryPhase::Closing;
    recovery.error = Some("ожидается закрытие прежнего показа".into());
    participant.error = recovery.error.clone();
    command
}

pub(super) fn begin_return(participant: &mut AgentSession, intent_seq: u64) {
    if participant
        .recovery
        .as_ref()
        .is_some_and(|recovery| recovery.phase != RecoveryPhase::Failed)
    {
        return;
    }
    participant.recovery = Some(RecoveryState::waiting_material(
        participant.session_id,
        intent_seq,
        false,
    ));
    participant.pending = None;
    participant.inflight = None;
    participant.error = None;
}


#[derive(Debug)]
pub(super) struct RecoveryStatusResult {
    pub plan: NavigationPlan,
    pub finish_active: bool,
    pub confirm_restore_click: bool,
}

/// Обработать recovery observation без доступа к остальным полям Coordinator.
/// Retired observation уже прошёл evidence guards и передаётся с ShowId.
#[allow(clippy::too_many_arguments)]
pub(super) fn on_status(
    active: &mut ActiveShow,
    agent_id: &str,
    status: &PresentationStatus,
    now: Instant,
    trusted_session: bool,
    retired_observation: Option<RetiredObservation>,
    runtime_instance: u64,
    reset_epoch: u64,
    next_operation: &mut dyn FnMut() -> u64,
) -> RecoveryStatusResult {
    let mut finish_active = false;
    let mut confirm_restore_click = false;
    let plan = (|| {
        let mut plan = NavigationPlan::default();
        let retired_known = retired_observation.is_some_and(|observation| {
            observation.kind == RetiredObservationKind::AcceptedNonTerminal
        });
        let recovery_click = active.participants.get(agent_id).and_then(|participant| {
            if active.kind != Some(MaterialKind::PowerPoint) {
                return None;
            }
            if active.local_ooxml {
                ooxml_recovery_click(active, participant)
            } else {
                active.target_click.filter(|_| {
                    participant.animation_sync && participant.display_mode == DisplayMode::Native
                })
            }
        });
        let desired_before_status = active.participants.get(agent_id).map(|participant| {
            desired_projection(runtime_instance, reset_epoch, active, participant)
        });
        let Some(participant) = active.participants.get_mut(agent_id) else {
            return plan;
        };
        if !session_matches(participant, status, trusted_session) {
            return plan;
        }
        let retired_status = participant.show_id != status.show_id && retired_observation.is_some();
        let retired_update = apply_retired_observation(
            retired_observation,
            participant,
            active.intent_seq,
            active.closing,
            status,
            now,
        );
        if retired_update.handled {
            finish_active = retired_update.released;
            return plan;
        }
        if participant.show_id != status.show_id
            && status.phase == PresentationPhase::Idle
            && status.show_id != 0
            && !retired_status
            && !active.closing
            && !participant.recovery.as_ref().is_some_and(|recovery| recovery.restored)
        {
            return plan;
        }
        let actual_kind = status
            .file
            .as_ref()
            .and_then(|file| MaterialKind::from_name(&file.name))
            .or(active.kind);
        let expected_material = (active.material.sha256.as_str(), active.material.size);
        let recovery_open_conflict = status.confirmed
            && status.phase != PresentationPhase::Idle
            && !material_matches(&active.material, status.file.as_ref())
            && participant.show_id == status.show_id
            && participant.recovery.as_ref().is_some_and(|recovery| {
                recovery.phase == RecoveryPhase::Opening
                    && recovery.operation_id == Some(status.operation_id)
            });
        if !apply_status(participant, status, actual_kind, Some(expected_material)) {
            return plan;
        }
        if !status.confirmed {
            return plan;
        }
        if recovery_open_conflict {
            participant.error = Some(
                "Agent подтвердил другой материал для recovery OperationId; желаемый Open не выполнен".into(),
            );
            participant.cancel_presentation(status.session_id, status.show_id, status.operation_id);
            if let Some(recovery) = participant.recovery.as_mut() {
                recovery.fail(participant.error.clone().expect("error assigned"));
                recovery.terminal_conflict = true;
            }
            jlog!(
                "[ShowCoordinator] RECOVERY_MATERIAL_CONFLICT agent={agent_id} show={} operation={}",
                status.show_id,
                status.operation_id
            );
            return plan;
        }
        if retired_known
            && !active.closing
            && status.phase != PresentationPhase::Idle
            && participant.show_id != status.show_id
        {
            if let Some(close) = plan_recovery_close(participant, status, now, next_operation) {
                plan.close.push(close);
            }
            return plan;
        }
        let restored = participant
            .recovery
            .as_ref()
            .is_some_and(|recovery| recovery.restored);
        if restored {
            let same = status
                .file
                .as_ref()
                .is_some_and(|file| same_material(&active.material, Some(file)));
            let foreign = status.phase != PresentationPhase::Idle
                && status.file.is_some()
                && !same;
            if foreign {
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.phase = RecoveryPhase::Failed;
                    recovery.error =
                        Some("на устройстве другой показ; требуется ручная синхронизация".into());
                }
                participant.error =
                    Some("на устройстве другой показ; требуется ручная синхронизация".into());
                jlog!(
                    "[ShowCoordinator] RESTORE_CONFLICT agent={agent_id} show={} file={}",
                    status.show_id,
                    status.file.as_ref().map_or("?", |file| file.name.as_str())
                );
                return plan;
            }
            if same && status.show_id != 0 {
                // Тот же материал уже работает: принимаем существующий runtime.
                participant.show_id = status.show_id;
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.restored = false;
                }
            } else if status.phase == PresentationPhase::Idle {
                // Новый runtime получает новое поколение ShowId.
                participant.show_id = next_operation();
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.restored = false;
                }
            }
        }
        let idle_without_file = status.phase == PresentationPhase::Idle && status.file.is_none();
        let desired = participant.show_id == status.show_id
            && (same_material(&active.material, status.file.as_ref()) || idle_without_file);
        if desired {
            update_total(&mut active.total_slides, active.kind, participant, status);
        }
        let target = active.target_slide;
        let intent_seq = active.intent_seq;
        let closing = active.closing;
        if let Some(recovery) = participant.recovery.as_mut() {
            recovery.session_id = status.session_id;
            recovery.intent_seq = intent_seq;
        }

        if closing {
            participant.pending = None;
            participant.inflight = None;
            if status.phase == PresentationPhase::Idle && (desired || status.show_id == 0) {
                participant.recovery = None;
            } else {
                let mut shows = vec![participant.show_id];
                if status.show_id != 0
                    && status.phase != PresentationPhase::Idle
                    && !shows.contains(&status.show_id)
                {
                    shows.push(status.show_id);
                }
                for show_id in shows {
                    let already_sent = participant.recovery.as_ref().is_some_and(|recovery| {
                        recovery.close_operations.contains_key(&show_id)
                    });
                    if already_sent {
                        continue;
                    }
                    let operation_id = next_operation();
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Closing;
                        recovery.operation_id = Some(operation_id);
                        recovery.close_operations.insert(show_id, operation_id);
                    }
                    plan.close.push(SlideCommand {
                        agent_id: participant.agent_id.clone(),
                        session_id: participant.session_id,
                        show_id,
                        operation_id,
                        position: ShowPosition::NotApplicable,
                        click_index: None,
                        absolute_click: false,
                    });
                }
            }
            finish_active = true;
            return plan;
        }

        let resume_transition = participant
            .recovery
            .as_ref()
            .is_some_and(|recovery| recovery.resume_transition);

        if desired && status.phase == PresentationPhase::Idle {
            if resume_transition {
                // Idle после reconnect во время перехода означает отсутствующий
                // runtime, а не намеренный локальный Escape.
                participant.locally_closed = false;
                participant.pending = None;
                participant.inflight = None;
                participant.error = None;
                if let Some(recovery) = participant.recovery.as_mut() {
                    recovery.phase = RecoveryPhase::WaitingMaterial;
                    recovery.operation_id = None;
                    recovery.retry_at = None;
                    recovery.error = None;
                }
                jlog!("[ShowCoordinator] RECOVERY_RESUME_AFTER_IDLE agent={agent_id}");
                return plan;
            }
            // Подтверждённый локальный Escape отменяет именно recovery.
            participant.locally_closed = true;
            participant.pending = None;
            participant.inflight = None;
            participant.recovery = None;
            finish_active = true;
            return plan;
        }

        if participant.recovery.as_ref().is_some_and(|recovery| recovery.terminal_conflict) {
            participant.error = participant
                .recovery
                .as_ref()
                .and_then(|recovery| recovery.error.clone());
            return plan;
        }

        if desired && status.phase == PresentationPhase::Shown {
            participant.locally_closed = false;
            active.started_at.get_or_insert(now);
            let decision = desired_before_status.as_ref().map(|desired| {
                let mut observed = participant.observed_state(true);
                let completed_operation = participant.recovery.as_ref().and_then(|recovery| {
                    (matches!(
                        recovery.phase,
                        RecoveryPhase::Opening | RecoveryPhase::Navigating
                    ) && recovery.operation_id == Some(status.operation_id))
                        .then_some(recovery.operation_id)
                        .flatten()
                });
                observed
                    .active_operations
                    .retain(|operation| Some(*operation) != completed_operation);
                let recovery = participant.recovery.as_ref();
                let context = RecoveryContext {
                    material_ready: true,
                    open_requested: false,
                    failed: recovery.is_some_and(|recovery| recovery.phase == RecoveryPhase::Failed),
                    explicit_restore: recovery.is_some_and(|recovery| recovery.explicit),
                    attempts: recovery.map_or(0, |recovery| recovery.open_attempts),
                    retry_at: None,
                    pending_operation: None,
                    resource_origin: ResourceOrigin::Desired,
                    waiting_for_resource_release: false,
                };
                reconcile(desired, &observed, &context, now).decision
            });
            if let Some(recovery) = participant.recovery.as_mut() {
                recovery.operation_deadline = None;
            }
            if status.error.is_none()
                && participant.actual_display_mode != Some(participant.display_mode)
            {
                if decision != Some(ReconciliationDecision::RestoreDisplay) {
                    participant.error =
                        Some("DisplayMode recovery не подтверждён общей policy".into());
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Failed;
                        recovery.error = participant.error.clone();
                    }
                    return plan;
                }
                // Recovery завершён до создания DisplayTransition, поэтому второй
                // Open другого владельца невозможен.
                participant.recovery = None;
                participant.pending = None;
                participant.inflight = None;
                participant.error = None;
                participant.last_status_error = None;
                participant.display_transition = Some(DisplayTransition::preparing(
                    participant.display_mode,
                    participant.show_id,
                    now,
                ));
                jlog!(
                    "[ShowCoordinator] RECOVERY_DISPLAY_MODE agent={agent_id} actual={:?} desired={:?}",
                    participant.actual_display_mode,
                    participant.display_mode
                );
                return plan;
            }
            match decision {
                Some(ReconciliationDecision::AlreadySynchronized) => {
                    participant.pending = None;
                    participant.inflight = None;
                    participant.recovery = None;
                }
                Some(ReconciliationDecision::CorrectAbsolutePosition) => {
                    if let ShowPosition::Indexed(number) = target {
                        let operation_id = next_operation();
                        participant.pending = Some(PendingSlide {
                            operation_id,
                            target_slide: number,
                            target_click: recovery_click,
                            absolute_click: recovery_click.is_some() && participant.absolute_click,
                            sent: false,
                            accepted: false,
                            deadline: now + SLIDE_CONFIRM_TIMEOUT,
                            error: None,
                            force: false,
                        });
                        if let Some(recovery) = participant.recovery.as_mut() {
                            recovery.phase = RecoveryPhase::Navigating;
                            recovery.operation_id = Some(operation_id);
                        }
                        send_pending(participant, &mut plan);
                    }
                }
                Some(ReconciliationDecision::WaitForPendingOperation) => {
                    let operation_id = participant
                        .pending
                        .as_ref()
                        .map(|pending| pending.operation_id)
                        .or_else(|| participant.inflight.map(|inflight| inflight.0));
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Navigating;
                        recovery.operation_id = operation_id;
                    }
                    send_pending(participant, &mut plan);
                }
                Some(ReconciliationDecision::Unconfirmed)
                    if desired_before_status.as_ref().is_some_and(|desired| {
                        desired.animation == AnimationGoal::Unknown
                    }) && status.error.is_none() =>
                {
                    // Слайд подтверждён, но animation mapping неизвестен.
                    participant.pending = None;
                    participant.inflight = None;
                    participant.recovery = None;
                }
                Some(
                    ReconciliationDecision::Limited
                    | ReconciliationDecision::Unconfirmed
                    | ReconciliationDecision::ManualRecoveryRequired
                    | ReconciliationDecision::RecoveryFailed,
                ) => {
                    let reason = match decision {
                        Some(ReconciliationDecision::Limited) => {
                            "Agent не поддерживает требуемую абсолютную коррекцию"
                        }
                        Some(ReconciliationDecision::Unconfirmed) => {
                            "позиция или animation phase не подтверждены"
                        }
                        Some(ReconciliationDecision::ManualRecoveryRequired) => {
                            "требуется ручное восстановление"
                        }
                        _ => "автоматическое восстановление остановлено до явного Restore",
                    };
                    let error = participant
                        .recovery
                        .as_ref()
                        .and_then(|recovery| recovery.error.clone())
                        .or_else(|| status.error.clone())
                        .unwrap_or_else(|| reason.into());
                    participant.error = Some(error.clone());
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Failed;
                        recovery.operation_id = None;
                        recovery.error = Some(error);
                    }
                }
                _ => {
                    participant.error = Some(
                        "Общая policy не разрешила автоматическое действие для Shown".into(),
                    );
                    if let Some(recovery) = participant.recovery.as_mut() {
                        recovery.phase = RecoveryPhase::Failed;
                        recovery.operation_id = None;
                        recovery.error = participant.error.clone();
                    }
                }
            }
        } else if desired
            && matches!(
                status.phase,
                PresentationPhase::Preparing
                    | PresentationPhase::Starting
                    | PresentationPhase::Closing
            )
        {
            // Agent продолжил исходный Open через reconnect: второй Open не нужен.
            let status_error = if status.focus == PresentationFocus::Unconfirmed {
                None
            } else {
                status.error.clone()
            };
            if let Some(error) = &status_error {
                participant.error = Some(error.clone());
            }
            if let Some(recovery) = participant.recovery.as_mut() {
                if recovery.phase != RecoveryPhase::Failed {
                    recovery.phase = RecoveryPhase::Opening;
                    recovery.operation_id = Some(status.operation_id);
                    recovery
                        .operation_deadline
                        .get_or_insert(now + RECOVERY_OPEN_TIMEOUT);
                    if status_error.is_some() {
                        recovery.error = status_error;
                    }
                }
            }
        } else {
            let open_in_flight = participant.recovery.as_ref().is_some_and(|recovery| {
                recovery.phase == RecoveryPhase::Opening
                    && recovery.operation_id.is_some()
                    && matches!(
                        status.phase,
                        PresentationPhase::Preparing
                            | PresentationPhase::Starting
                            | PresentationPhase::Shown
                    )
            });
            if !open_in_flight {
                participant.pending = None;
                participant.inflight = None;
                if let Some(recovery) = participant.recovery.as_mut() {
                    if recovery.phase != RecoveryPhase::Failed {
                        recovery.phase = RecoveryPhase::WaitingMaterial;
                        recovery.operation_id = None;
                        recovery.operation_deadline = None;
                        if status.phase == PresentationPhase::Failed {
                            recovery.retry_at = Some(now + RECOVERY_RETRY_DELAY);
                        }
                        recovery.error = status.error.clone();
                    }
                }
            }
        }
        if participant.recovery.is_none()
            && active.local_ooxml
            && active.kind == Some(MaterialKind::PowerPoint)
            && participant.display_mode == DisplayMode::Native
        {
            participant.native_navigation.visual_phase_unknown = true;
            participant.native_navigation.last_outcome =
                Some("slide_observed_animation_unknown".into());
        }
        confirm_restore_click = true;
        finish_active = true;
        plan
    })();
    RecoveryStatusResult {
        plan,
        finish_active,
        confirm_restore_click,
    }
}


/// Построить только запросы, разрешённые текущей фазой. Material readiness и
/// финальный ReconciliationPlan проверяются существующим Coordinator/ShowRuntime.
pub(super) fn requests(active: &ActiveShow) -> Vec<OpenCommand> {
    if active.closing {
        return Vec::new();
    }
    let target = active.target_slide.index();
    active
        .participants
        .values()
        .filter(|participant| {
            participant.online
                && if active.kind == Some(MaterialKind::Video) {
                    participant.video_recovery.as_ref().is_some_and(|recovery| {
                        matches!(
                            recovery.phase,
                            VideoRecoveryPhase::WaitingStatus | VideoRecoveryPhase::WaitingMaterial
                        )
                    })
                } else {
                    participant.recovery.as_ref().is_some_and(|recovery| {
                        recovery.phase == RecoveryPhase::WaitingMaterial
                    })
                }
        })
        .map(|participant| OpenCommand {
            agent_id: participant.agent_id.clone(),
            session_id: participant.session_id,
            show_id: participant.show_id,
            operation_id: 0,
            intent_seq: active.intent_seq,
            file: active.material.clone(),
            display_mode: participant.display_mode,
            slide: target.filter(|_| participant.display_mode == DisplayMode::Pse),
            total_slides: active.total_slides,
        })
        .collect()
}

/// Истечение scoped recovery operation. Timeout не является release и не
/// запускает новый Open; общий Group/Video deadline обрабатывается отдельно.
pub(super) fn expire(participant: &mut AgentSession, now: Instant) {
    if let Some(pending) = participant.pending.as_mut() {
        if now >= pending.deadline && pending.error.is_none() {
            if pending.absolute_click {
                participant.semantic_clicks.clear();
            }
            pending.error = Some(if pending.accepted {
                "фактическая позиция не подтверждена вовремя".into()
            } else {
                "Agent не подтвердил приём перехода".into()
            });
            if participant.recovery.as_ref().is_some_and(|recovery| {
                recovery.phase == RecoveryPhase::Navigating
                    && recovery.operation_id == Some(pending.operation_id)
            }) {
                let error = pending.error.clone();
                participant
                    .recovery
                    .as_mut()
                    .expect("checked")
                    .navigation_failed(error);
            }
        }
    }
    let recovery_expired = participant.recovery.as_ref().is_some_and(|recovery| {
        matches!(recovery.phase, RecoveryPhase::Opening | RecoveryPhase::Closing)
            && recovery.operation_deadline.is_some_and(|deadline| now >= deadline)
    });
    if recovery_expired {
        let closing = participant
            .recovery
            .as_ref()
            .is_some_and(|recovery| recovery.phase == RecoveryPhase::Closing);
        let error = if closing {
            "Recovery Close прежнего player не подтверждён за 45 с; новый Open не отправлен".to_string()
        } else {
            "Recovery Opening не завершился за 120 с; повторный Open не отправлен".to_string()
        };
        participant.phase = PresentationPhase::Failed;
        participant.pending = None;
        participant.inflight = None;
        participant.error = Some(error.clone());
        if let Some(recovery) = participant.recovery.as_mut() {
            recovery.fail(error);
        }
    }
}

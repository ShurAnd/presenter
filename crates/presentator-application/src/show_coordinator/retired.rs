use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

use presentator_core::material::{DisplayMode, MaterialKind, ShowPosition, LOCAL_TARGET};
use presentator_diagnostics::jlog;
use presentator_fleet::protocol::{FileMeta, PresentationPhase, PresentationStatus};

use crate::agent_session::{AgentSession, ExpiredPresentation, PendingPresentationKind};
use crate::reconciliation::material_matches;

use super::{
    apply_status, push_close, session_matches, Participant, ParticipantSeed, RecoveryPhase,
    SlideCommand, StartPlan, CLOSE_CONFIRM_TIMEOUT, RECOVERY_RETRY_DELAY,
};

const MAX_RETIRED_CLOSE_SENDS: u8 = 3;

type RetiredKey = (String, u64);

#[derive(Clone, Debug)]
pub struct RetiredShow {
    pub material: FileMeta,
    pub participant: AgentSession,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RetiredObservation {
    Ignored,
    AcceptedNonTerminal,
    AcceptedFailed,
    AcceptedRelease,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RetiredRecoveryUpdate {
    pub handled: bool,
}

#[derive(Clone, Copy, Debug)]
struct RetiredCloseState {
    session_id: u64,
    operation_id: u64,
    sends: u8,
    retry_at: Option<Instant>,
}

/// Прикладной учёт прежних показов и доказательств освобождения их ресурсов.
/// Физическим lifecycle по-прежнему владеют Player Supervisor и StageHost.
#[derive(Clone, Debug, Default)]
pub(crate) struct RetiredShows {
    records: BTreeMap<RetiredKey, RetiredShow>,
    close_operations: BTreeMap<RetiredKey, RetiredCloseState>,
}

impl RetiredShows {
    pub fn retire(&mut self, material: FileMeta, participant: AgentSession, close_sent: bool) {
        let key = (participant.agent_id.clone(), participant.show_id);
        if close_sent {
            self.close_operations.insert(
                key.clone(),
                RetiredCloseState {
                    session_id: participant.session_id,
                    operation_id: 0,
                    sends: 1,
                    retry_at: None,
                },
            );
        }
        self.records.insert(key, RetiredShow { material, participant });
    }

    pub fn retire_unconfirmed(&mut self, material: FileMeta, participant: AgentSession) {
        let key = (participant.agent_id.clone(), participant.show_id);
        self.close_operations.remove(&key);
        self.records.insert(key, RetiredShow { material, participant });
    }

    pub fn restore(&mut self, agent_id: &str, show_id: u64, material: FileMeta) {
        if agent_id == LOCAL_TARGET || show_id == 0 {
            return;
        }
        let seed = ParticipantSeed {
            agent_id: agent_id.to_string(),
            session_id: 0,
            show_id,
            slide_sync: true,
            chairman_control: false,
            chairman_ack: false,
        };
        let mut participant = Participant::new(seed, DisplayMode::Native);
        participant.online = false;
        participant.phase = PresentationPhase::Preparing;
        participant.actual_show_id = None;
        participant.actual_material = None;
        participant.recovery = None;
        self.records.insert(
            (agent_id.to_string(), show_id),
            RetiredShow { material, participant },
        );
    }

    pub fn observe(
        &mut self,
        agent_id: &str,
        status: &PresentationStatus,
        trusted_session: bool,
    ) -> Option<RetiredObservation> {
        let key = (agent_id.to_string(), status.show_id);
        let retired = self.records.get_mut(&key)?;
        if !status.confirmed {
            return Some(RetiredObservation::Ignored);
        }
        let idle_without_file = status.phase == PresentationPhase::Idle && status.file.is_none();
        if !material_matches(&retired.material, status.file.as_ref()) && !idle_without_file {
            return Some(RetiredObservation::Ignored);
        }
        let expected_material = (retired.material.sha256.as_str(), retired.material.size);
        if !session_matches(&mut retired.participant, status, trusted_session)
            || !apply_status(
                &mut retired.participant,
                status,
                MaterialKind::from_name(&retired.material.name),
                Some(expected_material),
            )
        {
            return Some(RetiredObservation::Ignored);
        }
        let observation = match status.phase {
            PresentationPhase::Idle => RetiredObservation::AcceptedRelease,
            PresentationPhase::Failed => RetiredObservation::AcceptedFailed,
            _ => RetiredObservation::AcceptedNonTerminal,
        };
        if observation == RetiredObservation::AcceptedRelease {
            self.records.remove(&key);
            self.close_operations.remove(&key);
        }
        Some(observation)
    }

    pub fn apply_release_or_failure(
        &self,
        observation: Option<RetiredObservation>,
        participant: &mut AgentSession,
        active_intent_seq: u64,
        active_closing: bool,
        status: &PresentationStatus,
    ) -> RetiredRecoveryUpdate {
        let retired_status = participant.show_id != status.show_id && observation.is_some();
        if !retired_status {
            return RetiredRecoveryUpdate::default();
        }
        if observation == Some(RetiredObservation::Ignored) {
            return RetiredRecoveryUpdate { handled: true };
        }
        if observation == Some(RetiredObservation::AcceptedFailed) && !active_closing {
            if !participant.recovery.as_ref().is_some_and(|recovery| {
                recovery.close_operations.contains_key(&status.show_id)
            }) {
                return RetiredRecoveryUpdate { handled: true };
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
                recovery.phase = RecoveryPhase::Failed;
                recovery.operation_id = None;
                recovery.operation_deadline = None;
                recovery.retry_at = None;
                recovery.error = Some(error);
            }
            return RetiredRecoveryUpdate { handled: true };
        }
        if observation == Some(RetiredObservation::AcceptedRelease) && !active_closing {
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
                    return RetiredRecoveryUpdate { handled: true };
                };
                if !recovery.close_operations.is_empty() {
                    if recovery.operation_id == Some(released_operation) {
                        recovery.operation_id = recovery.close_operations.values().next().copied();
                    }
                    return RetiredRecoveryUpdate { handled: true };
                }
                participant.phase = PresentationPhase::Idle;
                participant.actual_show_id = None;
                participant.actual_material = None;
                participant.actual_display_mode = None;
                participant.current_position = None;
                participant.observation_confirmed = true;
                recovery.phase = RecoveryPhase::WaitingMaterial;
                recovery.operation_id = None;
                recovery.operation_deadline = None;
                recovery.retry_at = None;
                recovery.error = None;
                participant.error = None;
            }
            return RetiredRecoveryUpdate { handled: true };
        }
        if participant
            .recovery
            .as_ref()
            .is_some_and(|recovery| recovery.phase == RecoveryPhase::Failed)
        {
            return RetiredRecoveryUpdate { handled: true };
        }
        RetiredRecoveryUpdate::default()
    }

    pub fn plan_recovery_close(
        &self,
        participant: &mut AgentSession,
        status: &PresentationStatus,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Option<SlideCommand> {
        let recovery = participant.recovery.as_mut().expect("recovery status checked");
        let mut command = None;
        if !recovery.close_operations.contains_key(&status.show_id) {
            let operation_id = next_operation();
            let first_close = recovery.close_operations.is_empty();
            recovery.close_operations.insert(status.show_id, operation_id);
            if first_close {
                recovery.operation_id = Some(operation_id);
                recovery.operation_deadline = Some(now + CLOSE_CONFIRM_TIMEOUT);
            }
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

    pub fn observe_initial_idle(&mut self, agent_id: &str, trusted_session: bool) -> bool {
        let trusted = trusted_session
            || self.records.iter().all(|((id, _), retired)| {
                id != agent_id || !retired.participant.online
            });
        if trusted {
            self.remove_agent(agent_id);
        }
        trusted
    }

    pub fn close_all(&mut self) -> StartPlan {
        let mut plan = StartPlan::default();
        for retired in self.records.values() {
            push_close(&mut plan, &retired.participant);
        }
        let closes: Vec<(RetiredKey, u64)> = self
            .records
            .iter()
            .filter(|((agent_id, _), retired)| {
                agent_id != LOCAL_TARGET
                    && retired.participant.online
                    && retired.participant.phase != PresentationPhase::Idle
            })
            .map(|(key, retired)| (key.clone(), retired.participant.session_id))
            .collect();
        for (key, session_id) in closes {
            self.close_operations.insert(
                key,
                RetiredCloseState {
                    session_id,
                    operation_id: 0,
                    sends: 1,
                    retry_at: None,
                },
            );
        }
        plan
    }

    pub fn close_requests(
        &mut self,
        now: Instant,
        active_ids: &HashSet<String>,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Vec<SlideCommand> {
        let mut pending = Vec::new();
        for ((agent_id, show_id), retired) in &self.records {
            if retired.participant.agent_id == LOCAL_TARGET
                || active_ids.contains(agent_id)
                || !retired.participant.online
                || retired.participant.phase == PresentationPhase::Idle
            {
                continue;
            }
            let session_id = retired.participant.session_id;
            let key = (agent_id.clone(), *show_id);
            let sends = match self.close_operations.get(&key) {
                Some(state) if state.session_id == session_id => {
                    if state.sends >= MAX_RETIRED_CLOSE_SENDS
                        || !state.retry_at.is_some_and(|deadline| now >= deadline)
                    {
                        continue;
                    }
                    state.sends.saturating_add(1)
                }
                _ => 1,
            };
            pending.push((key, session_id, sends));
        }
        let mut commands = Vec::with_capacity(pending.len());
        for ((agent_id, show_id), session_id, sends) in pending {
            let operation_id = next_operation();
            let key = (agent_id.clone(), show_id);
            self.close_operations.insert(
                key.clone(),
                RetiredCloseState {
                    session_id,
                    operation_id,
                    sends,
                    retry_at: None,
                },
            );
            if let Some(retired) = self.records.get_mut(&key) {
                retired.participant.error = None;
            }
            commands.push(SlideCommand {
                agent_id,
                session_id,
                show_id,
                operation_id,
                position: ShowPosition::NotApplicable,
                click_index: None,
                absolute_click: false,
            });
        }
        commands
    }

    pub fn close_failed(&mut self, command: &SlideCommand, now: Instant) {
        let key = (command.agent_id.clone(), command.show_id);
        let Some(state) = self.close_operations.get_mut(&key) else {
            return;
        };
        if state.session_id != command.session_id {
            return;
        }
        if command.operation_id != 0
            && state.operation_id != 0
            && state.operation_id != command.operation_id
        {
            return;
        }
        let exhausted = state.sends >= MAX_RETIRED_CLOSE_SENDS;
        if exhausted {
            state.retry_at = None;
            if let Some(retired) = self.records.get_mut(&key) {
                retired
                    .participant
                    .error
                    .get_or_insert_with(|| "не удалось отправить Close; повторите закрытие вручную".into());
                retired.participant.online = false;
                retired.participant.phase = PresentationPhase::Failed;
            }
        } else {
            state.retry_at = Some(now + RECOVERY_RETRY_DELAY);
        }
    }

    pub fn authorize_session(&mut self, agent_id: &str, session_id: u64) {
        for retired in self.records.values_mut() {
            if retired.participant.agent_id == agent_id
                && retired.participant.session_id != session_id
            {
                retired.participant.session_id = session_id;
                retired.participant.online = true;
                retired.participant.state_seq = 0;
            }
        }
    }

    pub fn revoke_sessions(&mut self) {
        for retired in self.records.values_mut() {
            if retired.participant.agent_id != LOCAL_TARGET {
                retired.participant.online = false;
            }
        }
    }

    pub fn mark_offline(&mut self, agent_id: &str, session_id: u64) {
        for retired in self.records.values_mut() {
            if retired.participant.agent_id == agent_id
                && retired.participant.session_id == session_id
            {
                retired.participant.online = false;
            }
        }
    }

    pub fn update_capabilities(&mut self, agent_id: &str, slide_sync: bool) {
        for retired in self.records.values_mut() {
            if retired.participant.agent_id == agent_id {
                retired.participant.slide_sync = slide_sync;
            }
        }
    }

    pub fn remove_agent(&mut self, agent_id: &str) {
        self.records.retain(|(id, _), _| id != agent_id);
        self.close_operations.retain(|(id, _), _| id != agent_id);
    }

    pub fn matches_resource(
        &self,
        agent_id: &str,
        show_id: u64,
        material: Option<&FileMeta>,
    ) -> bool {
        self.records
            .get(&(agent_id.to_string(), show_id))
            .is_some_and(|retired| material_matches(&retired.material, material))
    }

    pub fn has_online_unreleased(&self) -> bool {
        self.records.values().any(|retired| {
            retired.participant.online && retired.participant.phase != PresentationPhase::Idle
        })
    }

    pub fn iter(&self) -> impl Iterator<Item = &RetiredShow> {
        self.records.values()
    }

    pub fn session_mut(&mut self, agent_id: &str, show_id: u64) -> Option<&mut AgentSession> {
        self.records
            .get_mut(&(agent_id.to_string(), show_id))
            .map(|retired| &mut retired.participant)
    }

    pub fn cancel_presentation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> bool {
        self.records
            .values_mut()
            .find(|retired| {
                retired.participant.agent_id == agent_id
                    && retired.participant.matches_presentation(
                        session_id,
                        show_id,
                        operation_id,
                    )
            })
            .is_some_and(|retired| {
                retired
                    .participant
                    .cancel_presentation(session_id, show_id, operation_id)
            })
    }

    #[cfg(test)]
    pub fn complete_presentation(&mut self, status: &PresentationStatus, agent_id: &str) -> bool {
        self.records
            .values_mut()
            .find(|retired| {
                retired.participant.agent_id == agent_id
                    && retired.participant.matches_presentation(
                        status.session_id,
                        status.show_id,
                        status.operation_id,
                    )
            })
            .is_some_and(|retired| retired.participant.complete_presentation(status))
    }

    pub fn reject_presentation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> Option<PendingPresentationKind> {
        self.records
            .values_mut()
            .filter(|retired| retired.participant.agent_id == agent_id)
            .find_map(|retired| {
                retired
                    .participant
                    .reject_presentation(session_id, show_id, operation_id)
            })
    }

    pub fn expire_presentations(&mut self, now: Instant) -> Vec<ExpiredPresentation> {
        self.records
            .values_mut()
            .flat_map(|retired| retired.participant.expire_presentations(now))
            .collect()
    }

    pub fn pending_presentation_count(&self) -> usize {
        self.records
            .values()
            .map(|retired| retired.participant.pending_presentation_count())
            .sum()
    }

    pub fn clear_presentations(&mut self) {
        for retired in self.records.values_mut() {
            retired.participant.clear_presentations();
        }
    }

    pub fn invalidate_stale_network_pending(&mut self, agent_id: &str, session_id: u64) {
        for retired in self
            .records
            .values_mut()
            .filter(|retired| retired.participant.agent_id == agent_id)
        {
            retired
                .participant
                .invalidate_stale_network_pending(session_id);
        }
    }
}

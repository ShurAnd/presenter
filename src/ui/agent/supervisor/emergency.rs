use super::lifecycle::LifecycleOwner;
use super::stage::{StageEvidence, StageHost};
use presentator_engine_api::{PlayerEvent, PlayerEventKind, PlayerIdentity};
use presentator_fleet::agent::EmergencyResetCompletion;
use presentator_fleet::protocol::{PresentationPhase, PresentationStatus};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const RESET_BUDGET: Duration = Duration::from_secs(3);
const MAX_SCOPES: usize = 4;
const MAX_WAITERS: usize = 16;
const MAX_HISTORY: usize = 64;
const MAX_BOUNDARIES: usize = 16;
const RETRY_COMPLETION: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ResetKey {
    session_id: u64,
    session_epoch: u64,
    operation_id: u64,
    show_id: u64,
}

pub(super) struct ResetRequest {
    key: ResetKey,
    received_at: Instant,
    completion: EmergencyResetCompletion,
    pub(super) accepted: std::sync::mpsc::SyncSender<Result<(), String>>,
}

impl ResetRequest {
    pub(super) fn new(
        session_id: u64,
        session_epoch: u64,
        operation_id: u64,
        show_id: u64,
        completion: EmergencyResetCompletion,
        accepted: std::sync::mpsc::SyncSender<Result<(), String>>,
    ) -> Self {
        Self {
            key: ResetKey { session_id, session_epoch, operation_id, show_id },
            received_at: Instant::now(),
            completion,
            accepted,
        }
    }
}

struct ResetOperation {
    key: ResetKey,
    completion: EmergencyResetCompletion,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ResetMetrics {
    pub received_to_accept_us: u128,
    pub accept_to_stage_request_us: Option<u128>,
    pub stage_request_to_visible_us: Option<u128>,
    pub accept_to_close_request_us: Option<u128>,
    pub close_request_to_closed_us: Option<u128>,
    pub closed_to_release_us: Option<u128>,
    pub release_to_next_start_us: Option<u128>,
}

struct Timing {
    received: Instant,
    accepted: Instant,
    stage_requested: Option<Instant>,
    background_visible: Option<Instant>,
    close_requested: Option<Instant>,
    closed: Option<Instant>,
    released: Option<Instant>,
    next_start: Option<Instant>,
}

impl Timing {
    fn metrics(&self) -> ResetMetrics {
        ResetMetrics {
            received_to_accept_us: self.accepted.duration_since(self.received).as_micros(),
            accept_to_stage_request_us: self.stage_requested.map(|at| at.duration_since(self.accepted).as_micros()),
            stage_request_to_visible_us: match (self.stage_requested, self.background_visible) {
                (Some(start), Some(end)) => Some(end.duration_since(start).as_micros()),
                _ => None,
            },
            accept_to_close_request_us: self.close_requested.map(|at| at.duration_since(self.accepted).as_micros()),
            close_request_to_closed_us: match (self.close_requested, self.closed) {
                (Some(start), Some(end)) => Some(end.duration_since(start).as_micros()),
                _ => None,
            },
            closed_to_release_us: match (self.closed, self.released) {
                (Some(start), Some(end)) => Some(end.duration_since(start).as_micros()),
                _ => None,
            },
            release_to_next_start_us: match (self.released, self.next_start) {
                (Some(start), Some(end)) => Some(end.duration_since(start).as_micros()),
                _ => None,
            },
        }
    }
}

struct ResetWait {
    session_id: u64,
    session_epoch: u64,
    show_id: u64,
    targets: Vec<PlayerIdentity>,
    operations: Vec<ResetOperation>,
    deadline: Instant,
    timing: Timing,
    background_error: Option<String>,
}

struct Boundary {
    session_id: u64,
    session_epoch: u64,
    show_id: u64,
    floor: u64,
}

struct PendingCompletion {
    key: ResetKey,
    status: PresentationStatus,
    completion: EmergencyResetCompletion,
    retry_at: Instant,
}

#[derive(Default)]
pub(super) struct EmergencyOwner {
    waits: Vec<ResetWait>,
    boundaries: Vec<Boundary>,
    managed: VecDeque<ResetKey>,
    completed: VecDeque<(ResetKey, PresentationStatus)>,
    pending: VecDeque<PendingCompletion>,
    recent_metrics: VecDeque<ResetMetrics>,
}

impl EmergencyOwner {
    pub(super) fn is_active(&self) -> bool {
        !self.waits.is_empty() || !self.pending.is_empty()
    }

    fn operation_load(&self) -> usize {
        self.pending.len() + self.waits.iter().map(|wait| wait.operations.len()).sum::<usize>()
    }

    pub(super) fn is_managed(&self, session_id: u64, session_epoch: u64, operation_id: u64, show_id: u64) -> bool {
        let key = ResetKey { session_id, session_epoch, operation_id, show_id };
        self.managed.contains(&key)
    }

    fn remember(&mut self, key: ResetKey) {
        if self.managed.contains(&key) {
            return;
        }
        if self.managed.len() >= MAX_HISTORY {
            self.managed.pop_front();
        }
        self.managed.push_back(key);
    }

    fn status(key: ResetKey, error: Option<String>) -> PresentationStatus {
        let mut status = PresentationStatus::idle();
        status.session_id = key.session_id;
        status.operation_id = key.operation_id;
        status.show_id = key.show_id;
        if let Some(error) = error {
            status.phase = PresentationPhase::Failed;
            status.confirmed = false;
            status.error = Some(error);
        }
        status
    }

    fn queue_completion(
        &mut self,
        key: ResetKey,
        status: PresentationStatus,
        completion: EmergencyResetCompletion,
        now: Instant,
    ) {
        self.remember(key);
        self.completed.retain(|(completed, _)| completed != &key);
        if self.completed.len() >= MAX_HISTORY {
            self.completed.pop_front();
        }
        self.completed.push_back((key, status.clone()));
        if self.pending.len() >= MAX_HISTORY {
            presentator_diagnostics::jlog_critical!(
                "[PlayerSupervisor] RESET_COMPLETION_BACKLOG_UNCONFIRMED operation={} show={}",
                key.operation_id,
                key.show_id
            );
            return;
        }
        self.pending.push_back(PendingCompletion { key, status, completion, retry_at: now });
    }

    pub(super) fn accept(
        &mut self,
        request: ResetRequest,
        owner: &mut LifecycleOwner,
        stage: &mut StageHost,
        now: Instant,
    ) -> Result<(), String> {
        let ResetRequest { key, received_at, completion, accepted: _ } = request;
        if key.operation_id == 0 || key.show_id == 0 || key.session_id == 0 {
            let status = Self::status(key, Some("аварийный сброс требует session/show/operation identity".into()));
            self.queue_completion(key, status, completion, now);
            return Ok(());
        }
        if let Some((_, status)) = self.completed.iter().find(|(completed, _)| completed == &key) {
            if self.pending.len() >= MAX_HISTORY {
                return Err("Reset completion backlog заполнен; duplicate отклонён".into());
            }
            self.pending.push_back(PendingCompletion {
                key,
                status: status.clone(),
                completion,
                retry_at: now,
            });
            return Ok(());
        }
        let operation_load = self.operation_load();
        if let Some(wait) = self.waits.iter_mut().find(|wait| {
            wait.session_id == key.session_id
                && wait.session_epoch == key.session_epoch
                && wait.show_id == key.show_id
        }) {
            if wait.operations.iter().any(|operation| operation.key == key) {
                return Ok(());
            }
            if wait.operations.len() >= MAX_WAITERS || operation_load >= MAX_HISTORY {
                return Err("слишком много ожидающих подтверждений Reset scope".into());
            }
            wait.operations.push(ResetOperation { key, completion });
            self.remember(key);
            return Ok(());
        }
        if self.waits.len() >= MAX_SCOPES || operation_load >= MAX_HISTORY {
            return Err("очередь Reset Supervisor заполнена; ресурсы сохранены".into());
        }
        if let Some(boundary) = self.boundaries.iter().find(|boundary| {
            boundary.session_id == key.session_id
                && boundary.session_epoch == key.session_epoch
                && boundary.show_id == key.show_id
        }) {
            if key.operation_id < boundary.floor {
                let status = Self::status(key, Some("устаревший Reset отклонён reset boundary".into()));
                self.queue_completion(key, status, completion, now);
                return Ok(());
            }
        }

        if let Some(boundary) = self.boundaries.iter_mut().find(|boundary| {
            boundary.session_id == key.session_id
                && boundary.session_epoch == key.session_epoch
                && boundary.show_id == key.show_id
        }) {
            boundary.floor = boundary.floor.max(key.operation_id);
        } else {
            if self.boundaries.len() >= MAX_BOUNDARIES {
                return Err("Reset boundary storage заполнен".into());
            }
            self.boundaries.push(Boundary {
                session_id: key.session_id,
                session_epoch: key.session_epoch,
                show_id: key.show_id,
                floor: key.operation_id,
            });
        }
        self.remember(key);
        let targets = owner.reset_show(key.show_id, key.operation_id);
        let mut timing = Timing {
            received: received_at,
            accepted: now,
            stage_requested: None,
            background_visible: None,
            close_requested: Some(now),
            closed: None,
            released: None,
            next_start: None,
        };
        timing.stage_requested = Some(Instant::now());
        let background = stage.emergency_cover();
        let background_error = match background {
            Ok(evidence) => {
                if evidence.background_visible {
                    timing.background_visible = Some(Instant::now());
                }
                (!evidence.background_visible).then(|| {
                    format!("StageHost coverage unconfirmed: {evidence:?}")
                })
            }
            Err(error) => Some(error),
        };
        if targets.is_empty() {
            timing.released = Some(Instant::now());
        }
        self.waits.push(ResetWait {
            session_id: key.session_id,
            session_epoch: key.session_epoch,
            show_id: key.show_id,
            targets,
            operations: vec![ResetOperation { key, completion }],
            deadline: now + RESET_BUDGET,
            timing,
            background_error,
        });
        Ok(())
    }

    pub(super) fn observe_event(&mut self, event: &PlayerEvent, now: Instant) {
        for wait in &mut self.waits {
            if !wait.targets.iter().any(|target| target.same_player(&event.identity)) {
                continue;
            }
            match event.kind {
                PlayerEventKind::Closed => { wait.timing.closed.get_or_insert(now); }
                PlayerEventKind::ResourceReleased | PlayerEventKind::ResourceNotCreated => {
                    wait.timing.released.get_or_insert(now);
                }
                _ => {}
            }
        }
    }

    pub(super) fn close_dispatched(&mut self, identity: &PlayerIdentity, now: Instant) {
        for wait in &mut self.waits {
            if wait.targets.iter().any(|target| target.same_player(identity)) {
                wait.timing.close_requested.get_or_insert(now);
            }
        }
    }

    pub(super) fn tick(&mut self, owner: &mut LifecycleOwner, evidence: &StageEvidence, now: Instant) {
        let mut remaining = Vec::new();
        for mut wait in std::mem::take(&mut self.waits) {
            let records = owner.matching_records(&wait.targets);
            let busy = !records.is_empty();
            if evidence.background_visible {
                wait.timing.background_visible.get_or_insert(now);
            }
            if !busy {
                wait.timing.released.get_or_insert(now);
                if evidence.background_visible {
                    wait.timing.next_start.get_or_insert(now);
                }
            }
            let confirmed = !busy && evidence.background_visible;
            if !confirmed && busy && now >= wait.deadline {
                let operation_id = wait.operations.first().map_or(0, |operation| operation.key.operation_id);
                for record in &records {
                    let mut identity = record.identity().clone();
                    identity.operation_id = operation_id;
                    owner.slot().apply(PlayerEvent::with_detail(
                        identity,
                        PlayerEventKind::Timeout,
                        "Supervisor Reset deadline истёк; физическое release не подтверждено",
                    ));
                }
            }
            if confirmed || now >= wait.deadline {
                let metrics = wait.timing.metrics();
                presentator_diagnostics::jlog!(
                    "[PlayerSupervisor] RESET_METRICS show={} confirmed={} received_accept_us={} accept_stage_us={:?} stage_visible_us={:?} accept_close_us={:?} close_closed_us={:?} closed_release_us={:?} release_next_start_us={:?}",
                    wait.show_id,
                    confirmed,
                    metrics.received_to_accept_us,
                    metrics.accept_to_stage_request_us,
                    metrics.stage_request_to_visible_us,
                    metrics.accept_to_close_request_us,
                    metrics.close_request_to_closed_us,
                    metrics.closed_to_release_us,
                    metrics.release_to_next_start_us
                );
                if self.recent_metrics.len() >= MAX_HISTORY {
                    self.recent_metrics.pop_front();
                }
                self.recent_metrics.push_back(metrics);
                let error = if confirmed {
                    None
                } else {
                    Some(format!(
                        "Reset Unconfirmed: background_returned={} player_release={} retained={}{}",
                        evidence.background_visible,
                        if busy { "unconfirmed" } else { "confirmed" },
                        records.len(),
                        wait.background_error.as_ref().map(|error| format!("; stage={error}")).unwrap_or_default()
                    ))
                };
                for operation in wait.operations {
                    let status = Self::status(operation.key, error.clone());
                    self.queue_completion(operation.key, status, operation.completion, now);
                }
            } else {
                remaining.push(wait);
            }
        }
        self.waits = remaining;
        self.flush_completions(now);
    }

    #[cfg(test)]
    pub(super) fn expire_deadlines(&mut self) {
        let now = Instant::now();
        for wait in &mut self.waits {
            wait.deadline = now;
        }
    }

    fn flush_completions(&mut self, now: Instant) {
        let mut remaining = VecDeque::new();
        while let Some(mut pending) = self.pending.pop_front() {
            if now < pending.retry_at {
                remaining.push_back(pending);
                continue;
            }
            match (pending.completion)(pending.status.clone()) {
                Ok(()) => {
                    presentator_diagnostics::jlog!(
                        "[PlayerSupervisor] RESET_RESULT_PUBLISHED operation={} show={} phase={:?}",
                        pending.key.operation_id,
                        pending.key.show_id,
                        pending.status.phase
                    );
                }
                Err(status) => {
                    pending.status = status;
                    pending.retry_at = now + RETRY_COMPLETION;
                    remaining.push_back(pending);
                }
            }
        }
        self.pending = remaining;
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use presentator_engine_api::PlayerSlotPolicy;
    use std::sync::Arc;

    #[test]
    fn completed_duplicate_cannot_grow_full_terminal_backlog() {
        let completion: EmergencyResetCompletion = Arc::new(|status| Err(status));
        let mut emergency = EmergencyOwner::default();
        let key = ResetKey { session_id: 7, session_epoch: 11, operation_id: 100, show_id: 10 };
        emergency.completed.push_back((key, PresentationStatus::idle()));
        for operation_id in 0..MAX_HISTORY {
            emergency.pending.push_back(PendingCompletion {
                key: ResetKey { operation_id: operation_id as u64 + 1, ..key },
                status: PresentationStatus::idle(),
                completion: completion.clone(),
                retry_at: Instant::now(),
            });
        }
        let (accepted, _rx) = std::sync::mpsc::sync_channel(1);
        let request = ResetRequest::new(7, 11, 100, 10, completion, accepted);
        let mut owner = LifecycleOwner::new(PlayerSlotPolicy::default());
        let mut stage = StageHost::new();
        assert!(emergency.accept(request, &mut owner, &mut stage, Instant::now()).is_err());
        assert_eq!(emergency.pending.len(), MAX_HISTORY);
        assert!(owner.snapshot().current.is_none());
        assert!(!stage.evidence().created);
    }
}

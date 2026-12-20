use std::collections::VecDeque;

use crate::{EngineGeneration, EngineKind};

pub type PlayerInstanceId = u64;
pub type PlayerOperationId = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerScope {
    pub runtime_instance: u64,
    pub session_id: u64,
    pub session_epoch: u64,
    pub group_id: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerIdentity {
    pub scope: PlayerScope,
    pub show_id: u64,
    pub generation: EngineGeneration,
    pub player: PlayerInstanceId,
    pub operation_id: PlayerOperationId,
    pub material_sha256: String,
    pub engine: EngineKind,
}

impl PlayerIdentity {
    pub fn same_player(&self, other: &Self) -> bool {
        self.scope == other.scope
            && self.show_id == other.show_id
            && self.generation == other.generation
            && self.player == other.player
            && self.material_sha256.eq_ignore_ascii_case(&other.material_sha256)
            && self.engine == other.engine
    }

    fn same_content(&self, other: &Self) -> bool {
        self.material_sha256.eq_ignore_ascii_case(&other.material_sha256)
            && self.engine == other.engine
    }

    fn valid_start(&self) -> bool {
        self.generation.0 != 0
            && self.player != 0
            && self.operation_id != 0
            && !self.material_sha256.is_empty()
            && self.engine != EngineKind::None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerPhase {
    Preparing,
    Opening,
    AwaitingFirstFrame,
    FirstFrame,
    Shown,
    Closing,
    Closed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerOperationKind {
    Prepare,
    Open,
    Close,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerOperation {
    pub kind: PlayerOperationKind,
    pub id: PlayerOperationId,
    pub accepted: bool,
    pub unconfirmed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerResource {
    NotCreated,
    PossiblyCreated,
    Created,
    ReleasePending,
    Released,
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerEvidence {
    pub preparation_completed: bool,
    pub resource_created: bool,
    pub opened: bool,
    pub first_frame: bool,
    pub shown: bool,
    pub close_requested: bool,
    pub closed: bool,
    pub resource_released: bool,
    pub background_painted: bool,
    pub background_visible: bool,
    pub surface: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct PlayerRecord {
    identity: PlayerIdentity,
    phase: PlayerPhase,
    operation: PlayerOperation,
    resource: PlayerResource,
    evidence: PlayerEvidence,
    error: Option<String>,
}

impl PlayerRecord {
    fn new(identity: PlayerIdentity) -> Self {
        Self {
            operation: PlayerOperation {
                kind: PlayerOperationKind::Prepare,
                id: identity.operation_id,
                accepted: false,
                unconfirmed: false,
            },
            identity,
            phase: PlayerPhase::Preparing,
            resource: PlayerResource::NotCreated,
            evidence: PlayerEvidence::default(),
            error: None,
        }
    }

    pub fn identity(&self) -> &PlayerIdentity { &self.identity }
    pub fn phase(&self) -> PlayerPhase { self.phase }
    pub fn operation(&self) -> PlayerOperation { self.operation }
    pub fn resource(&self) -> PlayerResource { self.resource }
    pub fn evidence(&self) -> &PlayerEvidence { &self.evidence }
    pub fn error(&self) -> Option<&str> { self.error.as_deref() }

    fn safely_removable(&self) -> bool {
        self.resource == PlayerResource::Released
            || (self.resource == PlayerResource::NotCreated
                && matches!(self.phase, PlayerPhase::Closed | PlayerPhase::Failed))
    }

    fn request_close(&mut self, id: PlayerOperationId, kind: PlayerOperationKind) {
        self.operation = PlayerOperation {
            kind,
            id,
            accepted: true,
            unconfirmed: false,
        };
        if self.phase != PlayerPhase::Failed {
            self.phase = PlayerPhase::Closing;
        }
        self.evidence.close_requested = true;
        if matches!(self.resource, PlayerResource::PossiblyCreated | PlayerResource::Created) {
            self.resource = PlayerResource::ReleasePending;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerEventKind {
    CommandAccepted(PlayerOperationKind),
    PreparationCompleted,
    ResourceCreated { surface: Option<u64> },
    ResourceNotCreated,
    Opened,
    FirstFrame,
    Shown,
    CloseRequested,
    Closed,
    CloseFailed,
    ResourceReleased,
    BackgroundPainted,
    BackgroundVisible,
    Failed,
    Panicked,
    Timeout,
    WorkerExitedWithoutResult,
    Dispatched,
    Completed,
    Rejected,
    Busy,
    Cancelled,
    Unconfirmed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerEvent {
    pub identity: PlayerIdentity,
    pub kind: PlayerEventKind,
    pub detail: Option<String>,
}

impl PlayerEvent {
    pub fn new(identity: PlayerIdentity, kind: PlayerEventKind) -> Self {
        Self { identity, kind, detail: None }
    }

    pub fn with_detail(identity: PlayerIdentity, kind: PlayerEventKind, detail: impl Into<String>) -> Self {
        Self { identity, kind, detail: Some(detail.into()) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerApply {
    Applied,
    Duplicate,
    CancelledQueued,
    Stale,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerStartDecision {
    Start,
    Existing,
    Queue,
    Conflict,
    Saturated,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerStart {
    pub decision: PlayerStartDecision,
    pub retire: Option<PlayerIdentity>,
    pub close_current: bool,
    pub cancelled_queued: Option<PlayerIdentity>,
}

impl PlayerStart {
    fn new(decision: PlayerStartDecision) -> Self {
        Self { decision, retire: None, close_current: false, cancelled_queued: None }
    }

    pub fn rejected() -> Self {
        Self::new(PlayerStartDecision::Rejected)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerSlotPolicy {
    pub max_retired: usize,
    pub allow_concurrent: bool,
}

impl Default for PlayerSlotPolicy {
    fn default() -> Self {
        Self { max_retired: 1, allow_concurrent: false }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayerShutdown {
    pub retained: usize,
    pub unknown: usize,
    pub cancelled_queued: usize,
}

#[derive(Debug)]
pub struct PlayerSlot {
    current: Option<PlayerRecord>,
    retired: VecDeque<PlayerRecord>,
    queued: Option<PlayerIdentity>,
    policy: PlayerSlotPolicy,
    accepts_starts: bool,
}

impl Default for PlayerSlot {
    fn default() -> Self { Self::new() }
}

impl PlayerSlot {
    pub fn new() -> Self { Self::with_policy(PlayerSlotPolicy::default()) }

    pub fn with_policy(policy: PlayerSlotPolicy) -> Self {
        Self {
            current: None,
            retired: VecDeque::new(),
            queued: None,
            policy,
            accepts_starts: true,
        }
    }

    pub fn current(&self) -> Option<&PlayerRecord> { self.current.as_ref() }
    pub fn queued(&self) -> Option<&PlayerIdentity> { self.queued.as_ref() }
    pub fn retired(&self) -> impl Iterator<Item = &PlayerRecord> { self.retired.iter() }
    pub fn retired_len(&self) -> usize { self.retired.len() }
    pub fn is_blocked(&self) -> bool {
        self.current.is_some() || !self.retired.is_empty()
    }

    fn conflicting_operation(&self, identity: &PlayerIdentity) -> bool {
        self.current.as_ref().is_some_and(|record| {
            record.identity.operation_id == identity.operation_id
                && !record.identity.same_player(identity)
        }) || self.retired.iter().any(|record| {
            record.identity.operation_id == identity.operation_id
                && !record.identity.same_player(identity)
        }) || self.queued.as_ref().is_some_and(|queued| {
            queued.operation_id == identity.operation_id && !queued.same_player(identity)
        })
    }

    fn queue(&mut self, identity: PlayerIdentity, close_current: bool) -> PlayerStart {
        if self.queued.as_ref().is_some_and(|queued| queued.same_player(&identity)) {
            return PlayerStart::new(PlayerStartDecision::Existing);
        }
        let cancelled_queued = self.queued.replace(identity);
        PlayerStart {
            decision: PlayerStartDecision::Queue,
            retire: None,
            close_current: close_current && self.current.as_ref().is_some_and(|record| {
                record.phase != PlayerPhase::Closing
                    && !record.safely_removable()
            }),
            cancelled_queued,
        }
    }

    fn install(&mut self, identity: PlayerIdentity) -> PlayerStart {
        let Some(old) = self.current.take() else {
            self.current = Some(PlayerRecord::new(identity));
            return PlayerStart::new(PlayerStartDecision::Start);
        };
        if old.resource == PlayerResource::NotCreated {
            self.current = Some(PlayerRecord::new(identity));
            return PlayerStart {
                decision: PlayerStartDecision::Start,
                retire: Some(old.identity),
                close_current: false,
                cancelled_queued: self.queued.take(),
            };
        }
        if self.retired.len() >= self.policy.max_retired {
            self.current = Some(old);
            return PlayerStart::new(PlayerStartDecision::Saturated);
        }
        let mut old = old;
        old.request_close(0, PlayerOperationKind::Close);
        let retire = old.identity.clone();
        self.retired.push_back(old);
        self.current = Some(PlayerRecord::new(identity));
        PlayerStart {
            decision: PlayerStartDecision::Start,
            retire: Some(retire),
            close_current: false,
            cancelled_queued: self.queued.take(),
        }
    }

    pub fn start(&mut self, identity: PlayerIdentity) -> PlayerStart {
        self.start_with_concurrency(identity, self.policy.allow_concurrent)
    }

    pub fn start_with_concurrency(&mut self, identity: PlayerIdentity, allow_concurrent: bool) -> PlayerStart {
        if !self.accepts_starts || !identity.valid_start() {
            return PlayerStart::new(PlayerStartDecision::Rejected);
        }
        self.reap();
        if self.conflicting_operation(&identity) {
            return PlayerStart::new(PlayerStartDecision::Conflict);
        }
        if let Some(current) = self.current.as_ref() {
            if current.identity.same_player(&identity) {
                if current.phase == PlayerPhase::Closing
                    && current.identity.operation_id != identity.operation_id
                {
                    return self.queue(identity, false);
                }
                if current.phase == PlayerPhase::Closing
                    || matches!(current.phase, PlayerPhase::Closed | PlayerPhase::Failed)
                {
                    if current.identity.operation_id == identity.operation_id {
                        return PlayerStart::new(PlayerStartDecision::Existing);
                    }
                    return self.queue(identity, false);
                }
                return PlayerStart::new(PlayerStartDecision::Existing);
            }
            if current.phase == PlayerPhase::Closing && !allow_concurrent {
                return self.queue(identity, false);
            }
            if current.identity.same_content(&identity)
                && current.identity.show_id != identity.show_id
            {
                if matches!(
                    current.phase,
                    PlayerPhase::Closing | PlayerPhase::Closed | PlayerPhase::Failed
                ) {
                    return self.queue(identity, false);
                }
                return PlayerStart::new(PlayerStartDecision::Conflict);
            }
            if !self.retired.is_empty() && !allow_concurrent {
                return self.queue(identity, true);
            }
            if self.retired.len() >= self.policy.max_retired {
                return PlayerStart::new(PlayerStartDecision::Saturated);
            }
            return self.install(identity);
        }
        if let Some(retired) = self.retired.iter().find(|record| record.identity.same_player(&identity)) {
            if retired.identity.operation_id == identity.operation_id {
                return PlayerStart::new(PlayerStartDecision::Existing);
            }
        }
        if !self.retired.is_empty() && !allow_concurrent {
            return self.queue(identity, false);
        }
        self.current = Some(PlayerRecord::new(identity));
        PlayerStart {
            decision: PlayerStartDecision::Start,
            retire: None,
            close_current: false,
            cancelled_queued: self.queued.take(),
        }
    }

    pub fn take_queued(&mut self) -> Option<PlayerIdentity> {
        self.queued.take()
    }

    pub fn update_queued_operation(&mut self, identity: &PlayerIdentity) -> PlayerApply {
        if identity.operation_id == 0 {
            return PlayerApply::Rejected;
        }
        let Some(queued) = self.queued.as_mut().filter(|queued| queued.same_player(identity)) else {
            return PlayerApply::Stale;
        };
        queued.operation_id = identity.operation_id;
        PlayerApply::Applied
    }

    pub fn promote_queued(&mut self) -> PlayerStart {
        let Some(identity) = self.queued.take() else {
            return PlayerStart::new(PlayerStartDecision::Existing);
        };
        self.start(identity)
    }

    fn find_mut(&mut self, identity: &PlayerIdentity) -> Option<&mut PlayerRecord> {
        if self.current.as_ref().is_some_and(|record| record.identity.same_player(identity)) {
            return self.current.as_mut();
        }
        self.retired.iter_mut().find(|record| record.identity.same_player(identity))
    }

    fn request(&mut self, identity: &PlayerIdentity, kind: PlayerOperationKind) -> PlayerApply {
        if let Some(queued) = self.queued.as_ref().filter(|queued| queued.same_player(identity)) {
            let same_operation = queued.operation_id == identity.operation_id;
            if same_operation {
                return PlayerApply::Duplicate;
            }
            self.queued = None;
            return PlayerApply::CancelledQueued;
        }
        let duplicate = self.find_mut(identity).is_some_and(|record| {
            record.evidence.close_requested
                && record.operation.kind == kind
                && (record.operation.id == identity.operation_id || identity.operation_id == 0)
        });
        if duplicate {
            return PlayerApply::Duplicate;
        }
        let Some(record) = self.find_mut(identity) else {
            return PlayerApply::Stale;
        };
        if record.resource == PlayerResource::Released {
            return PlayerApply::Stale;
        }
        record.request_close(identity.operation_id, kind);
        PlayerApply::Applied
    }

    pub fn retire(&mut self, identity: &PlayerIdentity) -> PlayerApply {
        if !self.current.as_ref().is_some_and(|record| record.identity.same_player(identity)) {
            return PlayerApply::Stale;
        }
        if self.retired.len() >= self.policy.max_retired {
            return PlayerApply::Rejected;
        }
        let mut record = self.current.take().expect("current checked");
        record.request_close(identity.operation_id, PlayerOperationKind::Close);
        self.retired.push_back(record);
        PlayerApply::Applied
    }

    pub fn rebind(&mut self, identity: &PlayerIdentity, scope: PlayerScope) -> PlayerApply {
        let Some(record) = self.find_mut(identity) else {
            return PlayerApply::Stale;
        };
        record.identity.scope = scope;
        record.identity.show_id = scope.group_id;
        PlayerApply::Applied
    }

    pub fn close(&mut self, identity: &PlayerIdentity) -> PlayerApply {
        self.request(identity, PlayerOperationKind::Close)
    }

    pub fn reset(&mut self, identity: &PlayerIdentity) -> PlayerApply {
        self.request(identity, PlayerOperationKind::Reset)
    }

    pub fn apply(&mut self, event: PlayerEvent) -> PlayerApply {
        if matches!(event.kind, PlayerEventKind::Timeout) {
            let operation_matches = self.find_mut(&event.identity).is_some_and(|record| {
                record.operation.id == event.identity.operation_id
                    || event.identity.operation_id == 0
            });
            if !operation_matches {
                return PlayerApply::Stale;
            }
        }
        let Some(record) = self.find_mut(&event.identity) else {
            return PlayerApply::Stale;
        };
        if record.resource == PlayerResource::Released
            && matches!(
                event.kind,
                PlayerEventKind::CommandAccepted(_)
                    | PlayerEventKind::CloseRequested
                    | PlayerEventKind::CloseFailed
                    | PlayerEventKind::ResourceNotCreated
                    | PlayerEventKind::Failed
                    | PlayerEventKind::Panicked
                    | PlayerEventKind::Timeout
                    | PlayerEventKind::WorkerExitedWithoutResult
            )
        {
            return PlayerApply::Stale;
        }
        match event.kind {
            PlayerEventKind::CommandAccepted(PlayerOperationKind::Open | PlayerOperationKind::Prepare) => {
                if record.evidence.close_requested
                    || matches!(record.phase, PlayerPhase::Closing | PlayerPhase::Closed | PlayerPhase::Failed)
                    || (event.identity.operation_id != 0
                        && event.identity.operation_id != record.identity.operation_id)
                {
                    return PlayerApply::Stale;
                }
            }
            PlayerEventKind::CommandAccepted(PlayerOperationKind::Close | PlayerOperationKind::Reset)
            | PlayerEventKind::CloseFailed => {
                if !record.evidence.close_requested
                    || (event.identity.operation_id != 0
                        && record.operation.id != 0
                        && event.identity.operation_id != record.operation.id)
                {
                    return PlayerApply::Stale;
                }
            }
            PlayerEventKind::ResourceNotCreated
                if record.evidence.resource_created
                    || record.evidence.opened
                    || record.evidence.first_frame
                    || record.evidence.shown =>
            {
                return PlayerApply::Rejected;
            }
            _ => {}
        }
        let duplicate = match event.kind {
            PlayerEventKind::PreparationCompleted => record.evidence.preparation_completed,
            PlayerEventKind::ResourceCreated { .. } => record.evidence.resource_created,
            PlayerEventKind::ResourceNotCreated => {
                record.resource == PlayerResource::NotCreated
                    && record.phase == PlayerPhase::Closed
            }
            PlayerEventKind::ResourceReleased => record.resource == PlayerResource::Released,
            PlayerEventKind::Opened => record.evidence.opened,
            PlayerEventKind::FirstFrame => record.evidence.first_frame,
            PlayerEventKind::Shown => record.evidence.shown,
            PlayerEventKind::CloseRequested => false,
            PlayerEventKind::Closed => record.evidence.closed,
            PlayerEventKind::BackgroundPainted => record.evidence.background_painted,
            PlayerEventKind::BackgroundVisible => record.evidence.background_visible,
            _ => false,
        };
        if duplicate {
            return PlayerApply::Duplicate;
        }
        match event.kind {
            PlayerEventKind::CommandAccepted(kind) => {
                record.operation = PlayerOperation {
                    kind,
                    id: if event.identity.operation_id == 0 {
                        record.operation.id
                    } else {
                        event.identity.operation_id
                    },
                    accepted: true,
                    unconfirmed: false,
                };
                if kind == PlayerOperationKind::Open {
                    if record.phase == PlayerPhase::Preparing {
                        record.phase = PlayerPhase::Opening;
                    }
                    if record.resource == PlayerResource::NotCreated {
                        record.resource = PlayerResource::PossiblyCreated;
                    }
                }
            }
            PlayerEventKind::PreparationCompleted => {
                record.evidence.preparation_completed = true;
                if record.phase == PlayerPhase::Preparing {
                    record.phase = PlayerPhase::Opening;
                }
            }
            PlayerEventKind::ResourceCreated { surface } => {
                record.evidence.resource_created = true;
                record.evidence.surface = surface;
                if !matches!(record.resource, PlayerResource::Released | PlayerResource::Unknown) {
                    record.resource = if record.evidence.close_requested {
                        PlayerResource::ReleasePending
                    } else {
                        PlayerResource::Created
                    };
                }
                if record.phase == PlayerPhase::Preparing {
                    record.phase = PlayerPhase::Opening;
                }
            }
            PlayerEventKind::ResourceNotCreated => {
                record.resource = PlayerResource::NotCreated;
                record.phase = PlayerPhase::Closed;
            }
            PlayerEventKind::Opened => {
                record.evidence.opened = true;
                record.evidence.resource_created = true;
                if !matches!(record.resource, PlayerResource::Released | PlayerResource::Unknown) {
                    record.resource = if record.evidence.close_requested {
                        PlayerResource::ReleasePending
                    } else {
                        PlayerResource::Created
                    };
                }
                if !matches!(record.phase, PlayerPhase::Closing | PlayerPhase::Closed | PlayerPhase::Failed) {
                    record.phase = PlayerPhase::AwaitingFirstFrame;
                }
            }
            PlayerEventKind::FirstFrame => {
                record.evidence.opened = true;
                record.evidence.first_frame = true;
                if !matches!(record.resource, PlayerResource::Released | PlayerResource::Unknown) {
                    record.resource = if record.evidence.close_requested {
                        PlayerResource::ReleasePending
                    } else {
                        PlayerResource::Created
                    };
                }
                if !matches!(record.phase, PlayerPhase::Closing | PlayerPhase::Closed | PlayerPhase::Failed) {
                    record.phase = PlayerPhase::FirstFrame;
                }
            }
            PlayerEventKind::Shown => {
                record.evidence.opened = true;
                record.evidence.first_frame = true;
                record.evidence.shown = true;
                if !matches!(record.resource, PlayerResource::Released | PlayerResource::Unknown) {
                    record.resource = if record.evidence.close_requested {
                        PlayerResource::ReleasePending
                    } else {
                        PlayerResource::Created
                    };
                }
                if !matches!(record.phase, PlayerPhase::Closing | PlayerPhase::Closed | PlayerPhase::Failed) {
                    record.phase = PlayerPhase::Shown;
                }
            }
            PlayerEventKind::CloseRequested => {
                record.request_close(event.identity.operation_id, PlayerOperationKind::Close);
            }
            PlayerEventKind::Closed => {
                record.evidence.closed = true;
                if record.phase != PlayerPhase::Failed {
                    record.phase = PlayerPhase::Closed;
                }
            }
            PlayerEventKind::CloseFailed => {
                record.phase = PlayerPhase::Failed;
                record.operation.unconfirmed = true;
                if !matches!(record.resource, PlayerResource::NotCreated | PlayerResource::Released) {
                    record.resource = PlayerResource::Unknown;
                }
                record.error = event.detail;
            }
            PlayerEventKind::ResourceReleased => {
                record.resource = PlayerResource::Released;
                record.evidence.resource_released = true;
                if record.phase != PlayerPhase::Failed {
                    record.phase = PlayerPhase::Closed;
                }
            }
            PlayerEventKind::BackgroundPainted => {
                record.evidence.background_painted = true;
            }
            PlayerEventKind::BackgroundVisible => {
                record.evidence.background_painted = true;
                record.evidence.background_visible = true;
            }
            PlayerEventKind::Failed | PlayerEventKind::Panicked | PlayerEventKind::Timeout
            | PlayerEventKind::WorkerExitedWithoutResult => {
                record.phase = PlayerPhase::Failed;
                record.operation.unconfirmed = true;
                if matches!(event.kind, PlayerEventKind::Panicked | PlayerEventKind::Timeout | PlayerEventKind::WorkerExitedWithoutResult)
                    && !matches!(record.resource, PlayerResource::NotCreated | PlayerResource::Released)
                {
                    record.resource = PlayerResource::Unknown;
                }
                record.error = event.detail;
            }
            PlayerEventKind::Dispatched
            | PlayerEventKind::Completed
            | PlayerEventKind::Rejected
            | PlayerEventKind::Busy
            | PlayerEventKind::Cancelled
            | PlayerEventKind::Unconfirmed => {}
        }
        PlayerApply::Applied
    }

    pub fn reap(&mut self) {
        if self.current.as_ref().is_some_and(PlayerRecord::safely_removable) {
            self.current = None;
        }
        self.retired.retain(|record| !record.safely_removable());
    }

    pub fn shutdown(&mut self) -> PlayerShutdown {
        self.accepts_starts = false;
        let cancelled_queued = usize::from(self.queued.take().is_some());
        let retained = usize::from(self.current.is_some()) + self.retired.len();
        let unknown = self.current.iter().chain(self.retired.iter()).filter(|record| {
            record.resource == PlayerResource::Unknown
        }).count();
        for record in self.current.iter_mut().chain(self.retired.iter_mut()) {
            if !record.safely_removable() {
                record.operation.unconfirmed = true;
            }
        }
        PlayerShutdown { retained, unknown, cancelled_queued }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGINES: [EngineKind; 6] = [
        EngineKind::NativePowerPoint,
        EngineKind::OoxmlPowerPoint,
        EngineKind::Pdf,
        EngineKind::Image,
        EngineKind::Video,
        EngineKind::Raster,
    ];

    fn identity(engine: EngineKind, show: u64, generation: u64, sha: &str) -> PlayerIdentity {
        PlayerIdentity {
            scope: PlayerScope { runtime_instance: 1, session_id: 7, session_epoch: 9, group_id: 22 },
            show_id: show,
            generation: EngineGeneration(generation),
            player: generation,
            operation_id: generation * 100,
            material_sha256: sha.repeat(8),
            engine,
        }
    }

    fn apply(slot: &mut PlayerSlot, identity: &PlayerIdentity, kind: PlayerEventKind) -> PlayerApply {
        slot.apply(PlayerEvent::new(identity.clone(), kind))
    }

    fn created(slot: &mut PlayerSlot, identity: &PlayerIdentity) {
        apply(slot, identity, PlayerEventKind::CommandAccepted(PlayerOperationKind::Open));
        apply(slot, identity, PlayerEventKind::PreparationCompleted);
        apply(slot, identity, PlayerEventKind::ResourceCreated { surface: None });
    }

    fn shown(slot: &mut PlayerSlot, identity: &PlayerIdentity) {
        created(slot, identity);
        apply(slot, identity, PlayerEventKind::Opened);
        apply(slot, identity, PlayerEventKind::FirstFrame);
        apply(slot, identity, PlayerEventKind::Shown);
    }

    fn released(slot: &mut PlayerSlot, identity: &PlayerIdentity) {
        apply(slot, identity, PlayerEventKind::Closed);
        apply(slot, identity, PlayerEventKind::ResourceReleased);
        slot.reap();
    }

    fn concurrent(limit: usize) -> PlayerSlot {
        PlayerSlot::with_policy(PlayerSlotPolicy { max_retired: limit, allow_concurrent: true })
    }

    #[test]
    fn accepted_open_is_opening_without_opened_or_frame_evidence() {
        let mut slot = PlayerSlot::new();
        let a = identity(EngineKind::Image, 10, 1, "a");
        slot.start(a.clone());
        apply(&mut slot, &a, PlayerEventKind::CommandAccepted(PlayerOperationKind::Open));
        let record = slot.current().unwrap();
        assert_eq!(record.phase(), PlayerPhase::Opening);
        assert!(!record.evidence().opened);
        assert!(!record.evidence().first_frame);
        assert!(!record.evidence().shown);
        assert_ne!(record.resource(), PlayerResource::Released);
    }

    #[test]
    fn l01_open_first_frame_close_release() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            assert_eq!(slot.start(a.clone()).decision, PlayerStartDecision::Start);
            created(&mut slot, &a);
            assert!(!slot.current().unwrap().evidence().opened);
            apply(&mut slot, &a, PlayerEventKind::Opened);
            assert!(!slot.current().unwrap().evidence().first_frame);
            apply(&mut slot, &a, PlayerEventKind::FirstFrame);
            assert!(!slot.current().unwrap().evidence().shown);
            apply(&mut slot, &a, PlayerEventKind::Shown);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
            apply(&mut slot, &a, PlayerEventKind::BackgroundPainted);
            assert!(!slot.current().unwrap().evidence().background_visible);
            apply(&mut slot, &a, PlayerEventKind::BackgroundVisible);
            assert!(slot.current().unwrap().evidence().background_painted);
            assert!(slot.current().unwrap().evidence().background_visible);
            assert_eq!(slot.close(&a), PlayerApply::Applied);
            apply(&mut slot, &a, PlayerEventKind::Closed);
            assert_ne!(slot.current().unwrap().resource(), PlayerResource::Released);
            apply(&mut slot, &a, PlayerEventKind::ResourceReleased);
            slot.reap();
            assert!(slot.current().is_none(), "{engine:?}");
        }
    }

    #[test]
    fn l02_failure_before_resource_creation() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            apply(&mut slot, &a, PlayerEventKind::Failed);
            assert_eq!(slot.current().unwrap().resource(), PlayerResource::NotCreated);
            slot.reap();
            assert!(slot.current().is_none());
        }
    }

    #[test]
    fn l03_failure_after_resource_creation_retains_ownership() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            apply(&mut slot, &a, PlayerEventKind::Failed);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Failed);
            assert_ne!(slot.current().unwrap().resource(), PlayerResource::Released);
            slot.reap();
            assert!(slot.current().is_some());
        }
    }

    #[test]
    fn l04_close_during_opening() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.close(&a);
            apply(&mut slot, &a, PlayerEventKind::Opened);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Closing);
            assert_ne!(slot.current().unwrap().phase(), PlayerPhase::Shown);
        }
    }

    #[test]
    fn l05_duplicate_close_does_not_restart_operation() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            assert_eq!(slot.close(&a), PlayerApply::Applied);
            let operation = slot.current().unwrap().operation();
            assert_eq!(slot.close(&a), PlayerApply::Duplicate);
            assert_eq!(slot.current().unwrap().operation(), operation);
        }
    }

    #[test]
    fn l06_duplicate_start_during_opening_preserves_lease() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let mut repeated = a.clone();
            repeated.operation_id += 1;
            slot.start(a.clone());
            created(&mut slot, &a);
            assert_eq!(slot.start(repeated).decision, PlayerStartDecision::Existing);
            assert_eq!(slot.current().unwrap().identity().generation, a.generation);
            assert_eq!(slot.current().unwrap().identity().player, a.player);
        }
    }

    #[test]
    fn l07_new_start_during_closing_is_queued() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.close(&a);
            assert_eq!(slot.start(b.clone()).decision, PlayerStartDecision::Queue);
            assert!(slot.queued().is_some());
            released(&mut slot, &a);
            assert_eq!(slot.promote_queued().decision, PlayerStartDecision::Start);
            assert_eq!(slot.current().unwrap().identity(), &b);
        }
    }

    #[test]
    fn l08_late_closed_a_does_not_change_b_and_releases_a() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            slot.start(a.clone());
            shown(&mut slot, &a);
            assert_eq!(slot.start(b.clone()).decision, PlayerStartDecision::Start);
            shown(&mut slot, &b);
            apply(&mut slot, &a, PlayerEventKind::Closed);
            assert_eq!(slot.current().unwrap().identity(), &b);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
            apply(&mut slot, &a, PlayerEventKind::ResourceReleased);
            slot.reap();
            assert_eq!(slot.retired_len(), 0);
            assert_eq!(slot.current().unwrap().identity(), &b);
        }
    }

    #[test]
    fn l09_late_close_failed_a_is_retained_without_failing_b() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.start(b.clone());
            shown(&mut slot, &b);
            apply(&mut slot, &a, PlayerEventKind::CloseFailed);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
            assert_eq!(slot.retired().next().unwrap().resource(), PlayerResource::Unknown);
            slot.reap();
            assert_eq!(slot.retired_len(), 1);
        }
    }

    #[test]
    fn l10_late_error_a_does_not_move_b_position_or_generation() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.start(b.clone());
            shown(&mut slot, &b);
            let before = slot.current().unwrap().identity().clone();
            apply(&mut slot, &a, PlayerEventKind::Failed);
            assert_eq!(slot.current().unwrap().identity(), &before);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
        }
    }

    #[test]
    fn l11_same_sha_different_show_is_not_same_player() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "same");
            let b = identity(engine, 11, 2, "same");
            slot.start(a.clone());
            created(&mut slot, &a);
            assert_eq!(slot.start(b.clone()).decision, PlayerStartDecision::Conflict);
            assert_eq!(slot.current().unwrap().identity(), &a);
            slot.close(&a);
            released(&mut slot, &a);
            assert_eq!(slot.start(b).decision, PlayerStartDecision::Start);
        }
    }

    #[test]
    fn same_content_closing_reopen_is_queued_with_compatible_overlap() {
        for engine in ENGINES {
            let mut slot = concurrent(1);
            let a = identity(engine, 10, 1, "same");
            let b = identity(engine, 11, 2, "same");
            slot.start(a.clone());
            shown(&mut slot, &a);
            assert_eq!(slot.start(b.clone()).decision, PlayerStartDecision::Conflict);
            slot.close(&a);
            assert_eq!(slot.start(b.clone()).decision, PlayerStartDecision::Queue, "{engine:?}");
            assert_eq!(slot.queued(), Some(&b));
            released(&mut slot, &a);
            assert_eq!(slot.promote_queued().decision, PlayerStartDecision::Start);
            assert_eq!(slot.current().unwrap().identity(), &b);
            assert_eq!(slot.retired_len(), 0);
        }
    }

    #[test]
    fn l12_lost_closed_becomes_unconfirmed_not_released() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.close(&a);
            apply(&mut slot, &a, PlayerEventKind::Timeout);
            assert_eq!(slot.current().unwrap().resource(), PlayerResource::Unknown);
            assert!(slot.current().unwrap().operation().unconfirmed);
        }
    }

    #[test]
    fn l13_closed_without_release_is_retained() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.close(&a);
            apply(&mut slot, &a, PlayerEventKind::Closed);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Closed);
            slot.reap();
            assert!(slot.current().is_some());
            assert_ne!(slot.current().unwrap().resource(), PlayerResource::Released);
        }
    }

    #[test]
    fn l14_release_after_timeout_is_applied_to_owning_record() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.close(&a);
            apply(&mut slot, &a, PlayerEventKind::Timeout);
            apply(&mut slot, &a, PlayerEventKind::ResourceReleased);
            slot.reap();
            assert!(slot.current().is_none());
        }
    }

    #[test]
    fn l15_panic_before_and_after_open_has_distinct_ownership() {
        for engine in ENGINES {
            let mut before = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            before.start(a.clone());
            apply(&mut before, &a, PlayerEventKind::Panicked);
            assert_eq!(before.current().unwrap().resource(), PlayerResource::NotCreated);

            let mut after = PlayerSlot::new();
            after.start(a.clone());
            created(&mut after, &a);
            apply(&mut after, &a, PlayerEventKind::Panicked);
            assert_eq!(after.current().unwrap().resource(), PlayerResource::Unknown);
            after.reap();
            assert!(after.current().is_some());
        }
    }

    #[test]
    fn l16_panic_during_close_never_proves_release() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.close(&a);
            apply(&mut slot, &a, PlayerEventKind::Panicked);
            assert_eq!(slot.current().unwrap().resource(), PlayerResource::Unknown);
            assert!(!slot.current().unwrap().evidence().resource_released);
        }
    }

    #[test]
    fn l17_repeated_terminal_events_are_idempotent() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.close(&a);
            assert_eq!(apply(&mut slot, &a, PlayerEventKind::Closed), PlayerApply::Applied);
            assert_eq!(apply(&mut slot, &a, PlayerEventKind::Closed), PlayerApply::Duplicate);
            assert_eq!(apply(&mut slot, &a, PlayerEventKind::ResourceReleased), PlayerApply::Applied);
            assert_eq!(apply(&mut slot, &a, PlayerEventKind::ResourceReleased), PlayerApply::Duplicate);
        }
    }

    #[test]
    fn l18_stale_generation_is_ignored() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let stale = identity(engine, 10, 99, "a");
            slot.start(a.clone());
            shown(&mut slot, &a);
            assert_eq!(apply(&mut slot, &stale, PlayerEventKind::Failed), PlayerApply::Stale);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
        }
    }

    #[test]
    fn l19_stale_session_is_ignored() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let mut stale = a.clone();
            stale.scope.session_id += 1;
            slot.start(a.clone());
            shown(&mut slot, &a);
            assert_eq!(apply(&mut slot, &stale, PlayerEventKind::Closed), PlayerApply::Stale);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
        }
    }

    #[test]
    fn l20_reset_during_opening_requests_close_without_release() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            assert_eq!(slot.reset(&a), PlayerApply::Applied);
            assert_eq!(slot.current().unwrap().operation().kind, PlayerOperationKind::Reset);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Closing);
            assert_ne!(slot.current().unwrap().resource(), PlayerResource::Released);
        }
    }

    #[test]
    fn l21_reset_during_closing_is_idempotent_and_retained() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.close(&a);
            let mut reset = a.clone();
            reset.operation_id += 1;
            assert_eq!(slot.reset(&reset), PlayerApply::Applied);
            assert_eq!(slot.reset(&reset), PlayerApply::Duplicate);
            assert_eq!(slot.current().unwrap().operation().kind, PlayerOperationKind::Reset);
        }
    }

    #[test]
    fn l22_new_start_after_reset_uses_new_generation() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "same");
            let b = identity(engine, 11, 2, "same");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.reset(&a);
            released(&mut slot, &a);
            assert_eq!(slot.start(b.clone()).decision, PlayerStartDecision::Start);
            assert_eq!(slot.current().unwrap().identity().generation, EngineGeneration(2));
        }
    }

    #[test]
    fn l23_terminal_storage_overflow_is_explicit_and_lossless() {
        let mut slot = concurrent(2);
        let a = identity(EngineKind::Image, 10, 1, "a");
        let b = identity(EngineKind::Image, 11, 2, "b");
        let c = identity(EngineKind::Image, 12, 3, "c");
        let d = identity(EngineKind::Image, 13, 4, "d");
        slot.start(a.clone());
        created(&mut slot, &a);
        slot.start(b.clone());
        created(&mut slot, &b);
        slot.start(c.clone());
        created(&mut slot, &c);
        slot.close(&c);
        assert_eq!(slot.start(d).decision, PlayerStartDecision::Saturated);
        assert_eq!(slot.retired_len(), 2);
        assert_eq!(slot.current().unwrap().identity(), &c);
    }

    #[test]
    fn l24_late_worker_result_only_changes_owning_player() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.start(b.clone());
            shown(&mut slot, &b);
            apply(&mut slot, &a, PlayerEventKind::FirstFrame);
            assert_eq!(slot.current().unwrap().identity(), &b);
            assert_eq!(slot.current().unwrap().identity().generation, b.generation);
            assert!(slot.current().unwrap().evidence().shown);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
            apply(&mut slot, &a, PlayerEventKind::ResourceReleased);
            slot.reap();
            assert_eq!(slot.current().unwrap().identity(), &b);
        }
    }

    #[test]
    fn l25_fast_a_b_c_d_retains_unknown_and_isolates_terminal_events() {
        for engine in ENGINES {
            let mut slot = concurrent(4);
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            let c = identity(engine, 12, 3, "c");
            let d = identity(engine, 13, 4, "d");
            for player in [&a, &b, &c, &d] {
                assert_eq!(slot.start(player.clone()).decision, PlayerStartDecision::Start);
                created(&mut slot, player);
            }
            shown(&mut slot, &d);
            apply(&mut slot, &a, PlayerEventKind::Failed);
            apply(&mut slot, &b, PlayerEventKind::CloseFailed);
            apply(&mut slot, &c, PlayerEventKind::Closed);
            apply(&mut slot, &c, PlayerEventKind::ResourceReleased);
            slot.reap();
            assert_eq!(slot.current().unwrap().identity(), &d);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
            assert_eq!(slot.retired_len(), 2);
        }
    }

    #[test]
    fn l26_shutdown_retains_resources_and_rejects_new_start() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            slot.start(a.clone());
            created(&mut slot, &a);
            let report = slot.shutdown();
            assert_eq!(report.retained, 1);
            assert_eq!(slot.start(b).decision, PlayerStartDecision::Rejected);
            assert!(slot.current().is_some());
            apply(&mut slot, &a, PlayerEventKind::ResourceReleased);
            slot.reap();
            assert!(slot.current().is_none());
        }
    }

    #[test]
    fn l27_old_close_cannot_close_visible_new_player() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            slot.start(a.clone());
            created(&mut slot, &a);
            slot.start(b.clone());
            shown(&mut slot, &b);
            slot.close(&a);
            apply(&mut slot, &a, PlayerEventKind::Closed);
            assert_eq!(slot.current().unwrap().identity(), &b);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
        }
    }

    #[test]
    fn l28_reused_surface_is_scoped_by_player_identity() {
        for engine in ENGINES {
            let mut slot = PlayerSlot::new();
            let a = identity(engine, 10, 1, "a");
            let b = identity(engine, 11, 2, "b");
            let reused_hwnd = Some(0x55);
            slot.start(a.clone());
            apply(&mut slot, &a, PlayerEventKind::ResourceCreated { surface: reused_hwnd });
            slot.start(b.clone());
            apply(&mut slot, &b, PlayerEventKind::ResourceCreated { surface: reused_hwnd });
            shown(&mut slot, &b);
            apply(&mut slot, &a, PlayerEventKind::Closed);
            assert_eq!(slot.current().unwrap().identity(), &b);
            assert_eq!(slot.current().unwrap().evidence().surface, reused_hwnd);
            assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Shown);
        }
    }

    #[test]
    fn install_preserves_cancelled_queued_identity() {
        let mut slot = PlayerSlot::new();
        let retired = identity(EngineKind::Image, 10, 1, "a");
        let active = identity(EngineKind::Image, 11, 2, "b");
        let queued = identity(EngineKind::Image, 12, 3, "c");
        let replacement = identity(EngineKind::Image, 13, 4, "d");
        slot.start(retired.clone());
        created(&mut slot, &retired);
        slot.start(active.clone());
        created(&mut slot, &active);
        let queued_outcome = slot.start(queued.clone());
        assert_eq!(queued_outcome.decision, PlayerStartDecision::Queue);
        assert!(queued_outcome.close_current);
        released(&mut slot, &retired);
        assert!(slot.current().is_some());
        assert!(slot.queued().is_some());

        let outcome = slot.start(replacement.clone());
        assert_eq!(outcome.decision, PlayerStartDecision::Start);
        assert_eq!(outcome.cancelled_queued, Some(queued));
    }

    #[test]
    fn queued_replacement_retains_exact_identity_through_a_b_c_d() {
        let mut slot = PlayerSlot::new();
        let a = identity(EngineKind::Image, 10, 1, "a");
        let b = identity(EngineKind::Image, 11, 2, "b");
        let c = identity(EngineKind::Image, 12, 3, "c");
        let d = identity(EngineKind::Image, 13, 4, "d");
        slot.start(a.clone());
        shown(&mut slot, &a);
        slot.close(&a);
        assert_eq!(slot.start(b.clone()).decision, PlayerStartDecision::Queue);
        assert_eq!(slot.start(c.clone()).cancelled_queued, Some(b));
        assert_eq!(slot.start(d.clone()).cancelled_queued, Some(c));
        released(&mut slot, &a);
        assert_eq!(slot.promote_queued().decision, PlayerStartDecision::Start);
        assert_eq!(slot.current().unwrap().identity(), &d);
        assert!(slot.queued().is_none());
    }

    #[test]
    fn resource_not_created_cannot_retract_positive_creation_evidence() {
        let mut slot = PlayerSlot::new();
        let a = identity(EngineKind::Image, 10, 1, "a");
        slot.start(a.clone());
        created(&mut slot, &a);
        assert_eq!(apply(&mut slot, &a, PlayerEventKind::ResourceNotCreated), PlayerApply::Rejected);
        assert_eq!(slot.current().unwrap().resource(), PlayerResource::Created);
        assert!(slot.current().unwrap().evidence().resource_created);
    }

    #[test]
    fn stale_open_acceptance_cannot_replace_close_operation() {
        let mut slot = PlayerSlot::new();
        let a = identity(EngineKind::Image, 10, 1, "a");
        let mut close = a.clone();
        close.operation_id += 1;
        slot.start(a.clone());
        created(&mut slot, &a);
        slot.close(&close);
        assert_eq!(
            apply(&mut slot, &a, PlayerEventKind::CommandAccepted(PlayerOperationKind::Open)),
            PlayerApply::Stale
        );
        assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Closing);
        assert_eq!(slot.current().unwrap().operation().id, close.operation_id);
        assert_eq!(slot.current().unwrap().operation().kind, PlayerOperationKind::Close);
    }

    #[test]
    fn stale_close_failure_and_timeout_cannot_change_new_close_operation() {
        let mut slot = PlayerSlot::new();
        let a = identity(EngineKind::Image, 10, 1, "a");
        let mut old_close = a.clone();
        old_close.operation_id += 1;
        let mut new_close = a.clone();
        new_close.operation_id += 2;
        slot.start(a.clone());
        created(&mut slot, &a);
        slot.close(&old_close);
        slot.close(&new_close);
        assert_eq!(apply(&mut slot, &old_close, PlayerEventKind::CloseFailed), PlayerApply::Stale);
        assert_eq!(apply(&mut slot, &old_close, PlayerEventKind::Timeout), PlayerApply::Stale);
        assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Closing);
        assert_eq!(slot.current().unwrap().operation().id, new_close.operation_id);
        assert!(!slot.current().unwrap().operation().unconfirmed);
    }

    #[test]
    fn physical_release_is_allowed_after_old_operation_timeout() {
        let mut slot = PlayerSlot::new();
        let a = identity(EngineKind::Image, 10, 1, "a");
        let mut close = a.clone();
        close.operation_id += 1;
        let mut platform_callback = a.clone();
        platform_callback.operation_id += 100;
        slot.start(a.clone());
        created(&mut slot, &a);
        slot.close(&close);
        apply(&mut slot, &close, PlayerEventKind::Timeout);
        assert_eq!(apply(&mut slot, &platform_callback, PlayerEventKind::Closed), PlayerApply::Applied);
        assert_eq!(apply(&mut slot, &platform_callback, PlayerEventKind::ResourceReleased), PlayerApply::Applied);
        slot.reap();
        assert!(slot.current().is_none());
    }

    #[test]
    fn released_player_cannot_be_revived_by_late_operation_results() {
        let mut slot = PlayerSlot::new();
        let a = identity(EngineKind::Image, 10, 1, "a");
        slot.start(a.clone());
        created(&mut slot, &a);
        apply(&mut slot, &a, PlayerEventKind::Closed);
        apply(&mut slot, &a, PlayerEventKind::ResourceReleased);
        assert_eq!(apply(&mut slot, &a, PlayerEventKind::Panicked), PlayerApply::Stale);
        assert_eq!(apply(&mut slot, &a, PlayerEventKind::ResourceNotCreated), PlayerApply::Stale);
        assert_eq!(slot.current().unwrap().phase(), PlayerPhase::Closed);
        assert_eq!(slot.current().unwrap().resource(), PlayerResource::Released);
    }
}

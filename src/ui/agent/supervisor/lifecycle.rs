use presentator_engine_api::{
    EngineKind, PlayerApply, PlayerEvent, PlayerEventKind, PlayerIdentity, PlayerRecord,
    PlayerSlot, PlayerSlotPolicy, PlayerStartDecision,
};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const QUEUED_START_TIMEOUT: Duration = Duration::from_secs(45);

pub(crate) fn engines_may_overlap(left: EngineKind, right: EngineKind) -> bool {
    use EngineKind::{Image, NativePowerPoint, OoxmlPowerPoint, Pdf, Raster, Video};
    if matches!(left, NativePowerPoint) || matches!(right, NativePowerPoint) {
        return false;
    }
    if (left == OoxmlPowerPoint && right == OoxmlPowerPoint) || (left == Video && right == Video) {
        return false;
    }
    matches!(
        (left, right),
        (Image | Pdf | Raster | OoxmlPowerPoint | Video, Image | Pdf | Raster | OoxmlPowerPoint | Video)
    )
}

pub(super) struct LifecycleOwner {
    slot: PlayerSlot,
    allow_concurrent: bool,
    close_deadlines: BTreeMap<u64, (Instant, PlayerIdentity)>,
    queued_deadline: Option<(Instant, PlayerIdentity)>,
}

impl LifecycleOwner {
    pub(super) fn new(policy: PlayerSlotPolicy) -> Self {
        Self {
            slot: PlayerSlot::with_policy(policy),
            allow_concurrent: policy.allow_concurrent,
            close_deadlines: BTreeMap::new(),
            queued_deadline: None,
        }
    }

    pub(super) fn slot(&mut self) -> &mut PlayerSlot {
        &mut self.slot
    }

    pub(super) fn start(&mut self, identity: PlayerIdentity) -> presentator_engine_api::PlayerStart {
        let conflict = self.slot.current().is_some_and(|record| {
            !record.identity().same_player(&identity)
                && !engines_may_overlap(record.identity().engine, identity.engine)
        });
        let allow_concurrent = self.allow_concurrent || (self.slot.retired_len() == 0 && !conflict);
        let outcome = self.slot.start_with_concurrency(identity, allow_concurrent);
        match outcome.decision {
            PlayerStartDecision::Queue => {
                if let Some(queued) = self.slot.queued().cloned() {
                    self.queued_deadline = Some((Instant::now() + QUEUED_START_TIMEOUT, queued));
                }
            }
            PlayerStartDecision::Start => self.queued_deadline = None,
            _ => {}
        }
        if self.slot.queued().is_none() {
            self.queued_deadline = None;
        }
        outcome
    }

    fn close_timeout(engine: EngineKind) -> Duration {
        match engine {
            EngineKind::OoxmlPowerPoint => Duration::from_secs(10),
            EngineKind::NativePowerPoint => Duration::from_secs(45),
            EngineKind::Video | EngineKind::Pdf | EngineKind::Image | EngineKind::Raster => {
                Duration::from_secs(30)
            }
            _ => Duration::from_secs(30),
        }
    }

    pub(super) fn close(&mut self, identity: &PlayerIdentity, reset: bool) -> PlayerApply {
        let result = if reset { self.slot.reset(identity) } else { self.slot.close(identity) };
        if result == PlayerApply::CancelledQueued {
            self.queued_deadline = None;
        }
        if result == PlayerApply::Applied {
            self.close_deadlines.entry(identity.player).or_insert_with(|| {
                (Instant::now() + Self::close_timeout(identity.engine), identity.clone())
            });
        }
        result
    }

    pub(super) fn apply(&mut self, event: PlayerEvent) -> PlayerApply {
        let player = event.identity.player;
        let release = matches!(event.kind, PlayerEventKind::ResourceReleased | PlayerEventKind::ResourceNotCreated);
        let result = self.slot.apply(event);
        if release {
            self.close_deadlines.remove(&player);
        }
        result
    }

    pub(super) fn take_queued(&mut self) -> Option<PlayerIdentity> {
        self.queued_deadline = None;
        self.slot.take_queued()
    }

    pub(super) fn update_queued_operation(&mut self, identity: &PlayerIdentity) -> PlayerApply {
        let result = self.slot.update_queued_operation(identity);
        if result == PlayerApply::Applied {
            if let Some((_, queued)) = &mut self.queued_deadline {
                *queued = identity.clone();
            }
        }
        result
    }

    pub(super) fn take_expired_queued(&mut self, now: Instant) -> Option<PlayerIdentity> {
        if !self.queued_deadline.as_ref().is_some_and(|(deadline, _)| now >= *deadline) {
            return None;
        }
        self.queued_deadline = None;
        self.slot.take_queued()
    }

    pub(super) fn tick(&mut self, now: Instant) {
        let expired: Vec<u64> = self.close_deadlines.iter()
            .filter(|(_, (deadline, _))| now >= *deadline)
            .map(|(player, _)| *player)
            .collect();
        for player in expired {
            if let Some((_, identity)) = self.close_deadlines.remove(&player) {
                self.slot.apply(PlayerEvent::with_detail(
                    identity,
                    PlayerEventKind::Timeout,
                    "Supervisor lifecycle deadline истёк; release не подтверждён",
                ));
            }
        }
    }

    pub(super) fn reap(&mut self) {
        self.slot.reap();
        let active: std::collections::BTreeSet<u64> = self.slot.current().into_iter()
            .chain(self.slot.retired())
            .map(|record| record.identity().player)
            .collect();
        self.close_deadlines.retain(|player, _| active.contains(player));
    }

    pub(super) fn shutdown(&mut self) -> presentator_engine_api::PlayerShutdown {
        self.queued_deadline = None;
        self.slot.shutdown()
    }

    #[cfg(test)]
    pub(super) fn expire_deadlines_for_test(&mut self) {
        let now = Instant::now();
        for (deadline, _) in self.close_deadlines.values_mut() {
            *deadline = now;
        }
        if let Some((deadline, _)) = &mut self.queued_deadline {
            *deadline = now;
        }
    }

    pub(super) fn snapshot(&self) -> LifecycleSnapshot {
        LifecycleSnapshot {
            current: self.slot.current().cloned(),
            queued: self.slot.queued().cloned(),
            retired: self.slot.retired_len(),
            retired_records: self.slot.retired().cloned().collect(),
        }
    }

    pub(super) fn reset_show(&mut self, show_id: u64, operation_id: u64) -> Vec<presentator_engine_api::PlayerIdentity> {
        let mut targets: Vec<_> = self.slot.current().into_iter()
            .chain(self.slot.retired())
            .filter(|record| record.identity().show_id == show_id)
            .map(|record| record.identity().clone())
            .collect();
        if let Some(queued) = self.slot.queued().filter(|queued| queued.show_id == show_id).cloned() {
            targets.push(queued);
        }
        for target in &targets {
            let mut identity = target.clone();
            identity.operation_id = operation_id;
            self.slot.reset(&identity);
        }
        if self.slot.queued().is_none() {
            self.queued_deadline = None;
        }
        targets
    }

    pub(super) fn matching_records(&self, targets: &[presentator_engine_api::PlayerIdentity]) -> Vec<presentator_engine_api::PlayerRecord> {
        self.slot.current().into_iter()
            .chain(self.slot.retired())
            .filter(|record| targets.iter().any(|target| record.identity().same_player(target)))
            .cloned()
            .collect()
    }
}

#[derive(Clone, Default)]
pub(crate) struct LifecycleSnapshot {
    pub(crate) current: Option<PlayerRecord>,
    pub(crate) queued: Option<presentator_engine_api::PlayerIdentity>,
    pub(crate) retired: usize,
    pub(crate) retired_records: Vec<PlayerRecord>,
}

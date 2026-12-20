use presentator_engine_api::{PlayerRecord, PlayerSlot, PlayerSlotPolicy};

pub(super) struct LifecycleOwner {
    slot: PlayerSlot,
}

impl LifecycleOwner {
    pub(super) fn new(policy: PlayerSlotPolicy) -> Self {
        Self { slot: PlayerSlot::with_policy(policy) }
    }

    pub(super) fn slot(&mut self) -> &mut PlayerSlot {
        &mut self.slot
    }

    pub(super) fn snapshot(&self) -> LifecycleSnapshot {
        LifecycleSnapshot {
            current: self.slot.current().cloned(),
            queued: self.slot.queued().cloned(),
            retired: self.slot.retired_len(),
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
}

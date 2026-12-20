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
}

#[derive(Clone, Default)]
pub(crate) struct LifecycleSnapshot {
    pub(crate) current: Option<PlayerRecord>,
    pub(crate) queued: Option<presentator_engine_api::PlayerIdentity>,
    pub(crate) retired: usize,
}

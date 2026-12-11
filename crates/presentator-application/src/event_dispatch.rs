use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, RwLock};

use super::events::{ApplicationEvent, SequencedApplicationEvent};
use super::snapshot::ApplicationSnapshot;

const LEGACY_QUEUE_CAPACITY: usize = 512;
const MAX_SUBSCRIPTION_CAPACITY: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventSubscriptionCursor {
    pub subscription_id: u64,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventStreamError {
    UnknownSubscription,
}

struct Subscriber {
    events: VecDeque<SequencedApplicationEvent>,
    capacity: usize,
    gap_first: Option<u64>,
}

impl Subscriber {
    fn new(capacity: usize) -> Self {
        Self {
            events: VecDeque::with_capacity(capacity),
            capacity,
            gap_first: None,
        }
    }

    fn flush_gap(&mut self) {
        let Some(first) = self.gap_first.take() else { return };
        if self.events.len() < self.capacity {
            self.events.push_back(SequencedApplicationEvent {
                sequence: first,
                event: ApplicationEvent::EventGap,
            });
        } else {
            self.gap_first = Some(first);
        }
    }

    fn push(&mut self, event: SequencedApplicationEvent) {
        self.flush_gap();
        if self.events.len() >= self.capacity {
            self.gap_first.get_or_insert(event.sequence);
            return;
        }
        self.events.push_back(event);
    }

    fn drain(&mut self, limit: usize) -> Vec<SequencedApplicationEvent> {
        let mut events = Vec::with_capacity(limit.min(self.events.len()));
        while events.len() < limit {
            self.flush_gap();
            let Some(event) = self.events.pop_front() else { break };
            events.push(event);
        }
        events
    }
}

struct EventHubInner {
    receiver: Receiver<SequencedApplicationEvent>,
    legacy: Subscriber,
    subscribers: BTreeMap<u64, Subscriber>,
    latest_sequence: u64,
}

/// Единственный consumer runtime receiver. Legacy и каждая frontend-подписка
/// имеют собственные bounded очереди, поэтому drain одного клиента не крадёт
/// события другого. Медленный клиент получает EventGap и обязан перечитать snapshot.
pub struct EventDispatcher {
    inner: Mutex<EventHubInner>,
    next_subscription: AtomicU64,
}

impl EventDispatcher {
    pub fn new(receiver: Receiver<SequencedApplicationEvent>) -> Self {
        Self {
            inner: Mutex::new(EventHubInner {
                receiver,
                legacy: Subscriber::new(LEGACY_QUEUE_CAPACITY),
                subscribers: BTreeMap::new(),
                latest_sequence: 0,
            }),
            next_subscription: AtomicU64::new(1),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, EventHubInner> {
        self.inner
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn pump(inner: &mut EventHubInner) {
        while let Ok(event) = inner.receiver.try_recv() {
            inner.latest_sequence = inner.latest_sequence.max(event.sequence);
            inner.legacy.push(event.clone());
            for subscriber in inner.subscribers.values_mut() {
                subscriber.push(event.clone());
            }
        }
    }

    pub fn drain_legacy(&self, limit: usize) -> Vec<ApplicationEvent> {
        let mut inner = self.lock();
        Self::pump(&mut inner);
        inner
            .legacy
            .drain(limit)
            .into_iter()
            .map(|event| event.event)
            .collect()
    }

    pub fn subscribe(&self, capacity: usize) -> EventSubscriptionCursor {
        let mut inner = self.lock();
        Self::pump(&mut inner);
        let id = self.next_subscription.fetch_add(1, Ordering::SeqCst).max(1);
        let cursor = EventSubscriptionCursor {
            subscription_id: id,
            sequence: inner.latest_sequence,
        };
        inner.subscribers.insert(
            id,
            Subscriber::new(capacity.clamp(1, MAX_SUBSCRIPTION_CAPACITY)),
        );
        cursor
    }

    pub fn snapshot_and_subscribe(
        &self,
        snapshot: &Arc<RwLock<Arc<ApplicationSnapshot>>>,
        capacity: usize,
    ) -> (Arc<ApplicationSnapshot>, EventSubscriptionCursor) {
        let mut inner = self.lock();
        Self::pump(&mut inner);
        let snapshot = match snapshot.read() {
            Ok(guard) => guard.clone(),
            Err(error) => error.into_inner().clone(),
        };
        let id = self.next_subscription.fetch_add(1, Ordering::SeqCst).max(1);
        let cursor = EventSubscriptionCursor {
            subscription_id: id,
            sequence: inner.latest_sequence,
        };
        inner.subscribers.insert(
            id,
            Subscriber::new(capacity.clamp(1, MAX_SUBSCRIPTION_CAPACITY)),
        );
        (snapshot, cursor)
    }

    pub fn drain(
        &self,
        subscription_id: u64,
        limit: usize,
    ) -> Result<Vec<SequencedApplicationEvent>, EventStreamError> {
        let mut inner = self.lock();
        Self::pump(&mut inner);
        let subscriber = inner
            .subscribers
            .get_mut(&subscription_id)
            .ok_or(EventStreamError::UnknownSubscription)?;
        Ok(subscriber.drain(limit))
    }

    pub fn unsubscribe(&self, subscription_id: u64) -> bool {
        self.lock().subscribers.remove(&subscription_id).is_some()
    }

    pub fn subscription_count(&self) -> usize {
        self.lock().subscribers.len()
    }
}

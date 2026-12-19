//! Компактная внутренняя диагностика bounded queues и workers. Реестр содержит
//! только статические имена подсистем и не публикует событие на каждое изменение.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_COMPONENTS: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueueMetricSnapshot {
    pub name: &'static str,
    pub depth: u64,
    pub capacity: u64,
    pub high_water: u64,
    pub rejected: u64,
    pub dropped: u64,
    pub coalesced: u64,
    pub stale: u64,
    pub oldest_pending_age_ms: u64,
    pub last_progress_ms: u64,
    pub last_processing_us: u64,
    pub max_processing_us: u64,
    pub processing_p95_us: u64,
    pub emergency_p95_us: u64,
    pub worker_busy_ms: u64,
    pub emergency_last_us: u64,
    pub emergency_max_us: u64,
}

pub struct QueueMetrics {
    name: &'static str,
    capacity: u64,
    depth: AtomicU64,
    high_water: AtomicU64,
    rejected: AtomicU64,
    dropped: AtomicU64,
    coalesced: AtomicU64,
    stale: AtomicU64,
    oldest_since_ms: AtomicU64,
    last_progress_ms: AtomicU64,
    last_processing_us: AtomicU64,
    max_processing_us: AtomicU64,
    busy_started_ms: AtomicU64,
    worker_busy_ms: AtomicU64,
    emergency_last_us: AtomicU64,
    emergency_max_us: AtomicU64,
    processing_samples: Mutex<Vec<u64>>,
    emergency_samples: Mutex<Vec<u64>>,
}

fn clock_start() -> Instant {
    *CLOCK_START.get_or_init(Instant::now)
}

static CLOCK_START: OnceLock<Instant> = OnceLock::new();

pub fn monotonic_ms() -> u64 {
    clock_start().elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

impl QueueMetrics {
    fn new(name: &'static str, capacity: usize) -> Self {
        Self {
            name,
            capacity: capacity as u64,
            depth: AtomicU64::new(0),
            high_water: AtomicU64::new(0),
            rejected: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            coalesced: AtomicU64::new(0),
            stale: AtomicU64::new(0),
            oldest_since_ms: AtomicU64::new(0),
            last_progress_ms: AtomicU64::new(0),
            last_processing_us: AtomicU64::new(0),
            max_processing_us: AtomicU64::new(0),
            busy_started_ms: AtomicU64::new(0),
            worker_busy_ms: AtomicU64::new(0),
            emergency_last_us: AtomicU64::new(0),
            emergency_max_us: AtomicU64::new(0),
            processing_samples: Mutex::new(Vec::new()),
            emergency_samples: Mutex::new(Vec::new()),
        }
    }

    pub fn enqueued(&self) {
        if self.depth.fetch_add(1, Ordering::SeqCst) == 0 {
            self.oldest_since_ms.store(monotonic_ms(), Ordering::SeqCst);
        }
        self.high_water.fetch_max(self.depth.load(Ordering::SeqCst), Ordering::SeqCst);
    }

    pub fn enqueue_reverted(&self) {
        self.dequeued();
    }

    pub fn dequeued(&self) {
        let previous = self
            .depth
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |depth| {
                Some(depth.saturating_sub(1))
            })
            .unwrap_or(0);
        if previous <= 1 {
            self.oldest_since_ms.store(0, Ordering::SeqCst);
        }
        self.last_progress_ms.store(monotonic_ms(), Ordering::SeqCst);
    }

    pub fn rejected(&self) {
        self.rejected.fetch_add(1, Ordering::SeqCst);
    }

    pub fn dropped(&self) {
        self.dropped.fetch_add(1, Ordering::SeqCst);
    }

    pub fn coalesced(&self) {
        self.coalesced.fetch_add(1, Ordering::SeqCst);
    }

    pub fn stale(&self) {
        self.stale.fetch_add(1, Ordering::SeqCst);
    }

    pub fn processed(&self, elapsed: Duration) {
        let micros = elapsed.as_micros().min(u128::from(u64::MAX)) as u64;
        self.last_processing_us.store(micros, Ordering::SeqCst);
        self.max_processing_us.fetch_max(micros, Ordering::SeqCst);
        record_sample(&self.processing_samples, micros);
        self.last_progress_ms.store(monotonic_ms(), Ordering::SeqCst);
    }

    pub fn worker_busy(&self, elapsed: Duration) {
        self.worker_busy_ms.fetch_add(
            elapsed.as_millis().min(u128::from(u64::MAX)) as u64,
            Ordering::SeqCst,
        );
    }

    pub fn emergency_dispatched(&self, elapsed: Duration) {
        let micros = elapsed.as_micros().min(u128::from(u64::MAX)) as u64;
        self.emergency_last_us.store(micros, Ordering::SeqCst);
        self.emergency_max_us.fetch_max(micros, Ordering::SeqCst);
        record_sample(&self.emergency_samples, micros);
    }

    pub fn snapshot(&self) -> QueueMetricSnapshot {
        let oldest_since = self.oldest_since_ms.load(Ordering::SeqCst);
        let busy_started = self.busy_started_ms.load(Ordering::SeqCst);
        let running_busy = if busy_started == 0 {
            0
        } else {
            monotonic_ms().saturating_sub(busy_started)
        };
        QueueMetricSnapshot {
            name: self.name,
            depth: self.depth.load(Ordering::SeqCst),
            capacity: self.capacity,
            high_water: self.high_water.load(Ordering::SeqCst),
            rejected: self.rejected.load(Ordering::SeqCst),
            dropped: self.dropped.load(Ordering::SeqCst),
            coalesced: self.coalesced.load(Ordering::SeqCst),
            stale: self.stale.load(Ordering::SeqCst),
            oldest_pending_age_ms: if oldest_since == 0 {
                0
            } else {
                monotonic_ms().saturating_sub(oldest_since)
            },
            last_progress_ms: self.last_progress_ms.load(Ordering::SeqCst),
            last_processing_us: self.last_processing_us.load(Ordering::SeqCst),
            max_processing_us: self.max_processing_us.load(Ordering::SeqCst),
            processing_p95_us: percentile_95(&self.processing_samples),
            emergency_p95_us: percentile_95(&self.emergency_samples),
            worker_busy_ms: self.worker_busy_ms.load(Ordering::SeqCst) + running_busy,
            emergency_last_us: self.emergency_last_us.load(Ordering::SeqCst),
            emergency_max_us: self.emergency_max_us.load(Ordering::SeqCst),
        }
    }
}

fn record_sample(samples: &Mutex<Vec<u64>>, value: u64) {
    let mut samples = samples.lock().unwrap_or_else(|error| error.into_inner());
    if samples.len() >= 256 {
        samples.remove(0);
    }
    samples.push(value);
}

fn percentile_95(samples: &Mutex<Vec<u64>>) -> u64 {
    let samples = samples.lock().unwrap_or_else(|error| error.into_inner());
    if samples.is_empty() {
        return 0;
    }
    let mut ordered = samples.clone();
    ordered.sort_unstable();
    ordered[((ordered.len() - 1) * 95) / 100]
}

static REGISTRY: OnceLock<Mutex<Vec<Arc<QueueMetrics>>>> = OnceLock::new();

pub fn register(name: &'static str, capacity: usize) -> Arc<QueueMetrics> {
    let registry = REGISTRY.get_or_init(|| Mutex::new(Vec::new()));
    let mut registry = registry.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(existing) = registry.iter().find(|metrics| metrics.name == name) {
        return existing.clone();
    }
    if registry.len() >= MAX_COMPONENTS {
        return registry[0].clone();
    }
    let metrics = Arc::new(QueueMetrics::new(name, capacity));
    registry.push(metrics.clone());
    metrics
}

pub fn snapshots() -> Vec<QueueMetricSnapshot> {
    REGISTRY
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .map(|metrics| metrics.snapshot())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_are_bounded_and_use_monotonic_age() {
        let metrics = QueueMetrics::new("test", 2);
        metrics.enqueued();
        metrics.enqueued();
        assert_eq!(metrics.snapshot().depth, 2);
        assert_eq!(metrics.snapshot().high_water, 2);
        metrics.dequeued();
        metrics.dequeued();
        metrics.dequeued();
        assert_eq!(metrics.snapshot().depth, 0);
        assert_eq!(metrics.snapshot().oldest_pending_age_ms, 0);
        metrics.processed(Duration::from_micros(17));
        assert_eq!(metrics.snapshot().last_processing_us, 17);
    }
}

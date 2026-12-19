use presentator_core::interactive::{EmbeddedMedia, InteractiveRegion, InteractiveTrigger, SlideIdentity};
use presentator_diagnostics::queue::QueueMetrics;
#[cfg(test)]
use presentator_diagnostics::queue::QueueMetricSnapshot;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) const PREPARATION_QUEUE_CAPACITY: usize = 16;
const PREPARATION_RESULT_CAPACITY: usize = 32;
const PREPARATION_CACHE_CAPACITY: usize = 8;
const PREPARATION_CANCEL_CAPACITY: usize = 64;
const PSE_ANALYZER_VERSION: u32 = 1;
const PSE_ANALYSIS_SCHEMA_VERSION: u32 = 1;

pub(crate) type InteractiveAnalysis = (
    Vec<SlideIdentity>,
    Vec<InteractiveRegion>,
    Vec<InteractiveTrigger>,
    Vec<EmbeddedMedia>,
);

pub(crate) type SharedInteractiveAnalysis = Arc<InteractiveAnalysis>;
pub(crate) type Analyzer = Arc<
    dyn Fn(&Path, &str) -> Result<InteractiveAnalysis, String> + Send + Sync + 'static,
>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PreparationIdentity {
    pub operation_id: u64,
    pub show_id: u64,
    pub generation: u64,
    pub material_sha256: String,
}

#[derive(Clone, Debug)]
struct PreparationJob {
    identity: PreparationIdentity,
    path: PathBuf,
}

#[derive(Clone, Debug)]
struct PreparationResult {
    identity: PreparationIdentity,
    result: Result<SharedInteractiveAnalysis, String>,
}

#[derive(Default)]
struct PreparationState {
    pending: BTreeSet<PreparationIdentity>,
    cancelled: BTreeSet<PreparationIdentity>,
    completed: VecDeque<PreparationResult>,
    cache: BTreeMap<String, SharedInteractiveAnalysis>,
    cache_order: VecDeque<String>,
}

pub(crate) enum PreparationStatus {
    Pending,
    Ready(SharedInteractiveAnalysis),
    Failed(String),
}

pub(crate) struct PreparationWorker {
    jobs: SyncSender<PreparationJob>,
    state: Arc<Mutex<PreparationState>>,
    accepting: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    join: Mutex<Option<std::thread::JoinHandle<()>>>,
    jobs_metrics: Arc<QueueMetrics>,
    results_metrics: Arc<QueueMetrics>,
}

impl PreparationWorker {
    pub(crate) fn new() -> Self {
        Self::with_analyzer(Arc::new(|path, sha| {
            crate::ui::tauri::ooxml::analyze_interactive_metadata(path, sha)
        }))
    }

    pub(crate) fn with_analyzer(analyzer: Analyzer) -> Self {
        let (jobs, receiver) = sync_channel(PREPARATION_QUEUE_CAPACITY);
        let state = Arc::new(Mutex::new(PreparationState::default()));
        let accepting = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let jobs_metrics = presentator_diagnostics::queue::register(
            "pse.preparation.jobs",
            PREPARATION_QUEUE_CAPACITY,
        );
        let results_metrics = presentator_diagnostics::queue::register(
            "pse.preparation.results",
            PREPARATION_RESULT_CAPACITY,
        );
        let thread_state = state.clone();
        let thread_stop = stop.clone();
        let thread_done = done.clone();
        let thread_jobs_metrics = jobs_metrics.clone();
        let thread_results_metrics = results_metrics.clone();
        let spawned = std::thread::Builder::new()
            .name("pse-preparation".into())
            .spawn(move || {
                preparation_loop(
                    receiver,
                    analyzer,
                    thread_state,
                    thread_stop,
                    thread_jobs_metrics,
                    thread_results_metrics,
                );
                thread_done.store(true, Ordering::SeqCst);
            });
        match spawned {
            Ok(join) => Self {
                jobs,
                state,
                accepting,
                stop,
                done,
                join: Mutex::new(Some(join)),
                jobs_metrics,
                results_metrics,
            },
            Err(error) => {
                accepting.store(false, Ordering::SeqCst);
                done.store(true, Ordering::SeqCst);
                jobs_metrics.rejected();
                presentator_diagnostics::jlog!("[PsePreparation] worker spawn failed: {error}");
                Self {
                    jobs,
                    state,
                    accepting,
                    stop,
                    done,
                    join: Mutex::new(None),
                    jobs_metrics,
                    results_metrics,
                }
            }
        }
    }

    pub(crate) fn poll(
        &self,
        operation_id: u64,
        show_id: u64,
        generation: u64,
        material_sha256: &str,
        path: &Path,
    ) -> Result<PreparationStatus, String> {
        let identity = PreparationIdentity {
            operation_id,
            show_id,
            generation,
            material_sha256: material_sha256.to_ascii_lowercase(),
        };
        let key = cache_key(material_sha256);
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(index) = state
            .completed
            .iter()
            .position(|completed| completed.identity == identity)
        {
            let completed = state.completed.remove(index).expect("result index checked");
            self.results_metrics.dequeued();
            return Ok(match completed.result {
                Ok(analysis) => PreparationStatus::Ready(analysis),
                Err(error) => PreparationStatus::Failed(error),
            });
        }
        if let Some(analysis) = state.cache.get(&key).cloned() {
            return Ok(PreparationStatus::Ready(analysis));
        }
        if state.pending.contains(&identity) {
            return Ok(PreparationStatus::Pending);
        }
        if !self.accepting.load(Ordering::SeqCst) {
            return Err("PSE preparation worker остановлен".into());
        }
        if state.pending.len() >= PREPARATION_QUEUE_CAPACITY {
            self.jobs_metrics.rejected();
            return Err(format!(
                "PSE preparation queue заполнена ({PREPARATION_QUEUE_CAPACITY})"
            ));
        }
        let job = PreparationJob {
            identity: identity.clone(),
            path: path.to_path_buf(),
        };
        state.pending.insert(identity.clone());
        self.jobs_metrics.enqueued();
        if let Err(error) = self.jobs.try_send(job) {
            self.jobs_metrics.enqueue_reverted();
            self.jobs_metrics.rejected();
            state.pending.remove(&identity);
            return Err(format!("PSE preparation worker недоступен: {error}"));
        }
        Ok(PreparationStatus::Pending)
    }

    pub(crate) fn cancel(&self, operation_id: u64, show_id: u64, generation: u64, sha: &str) -> bool {
        let identity = PreparationIdentity {
            operation_id,
            show_id,
            generation,
            material_sha256: sha.to_ascii_lowercase(),
        };
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if !state.pending.contains(&identity) {
            return false;
        }
        if state.cancelled.len() >= PREPARATION_CANCEL_CAPACITY {
            if let Some(oldest) = state.cancelled.iter().next().cloned() {
                state.cancelled.remove(&oldest);
                self.results_metrics.stale();
            }
        }
        state.cancelled.insert(identity);
        true
    }

    pub(crate) fn request_stop(&self) {
        self.accepting.store(false, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
    }

    pub(crate) fn shutdown(&self, timeout: Duration) -> bool {
        self.request_stop();
        let deadline = Instant::now() + timeout;
        while !self.done.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        if !self.done.load(Ordering::SeqCst) {
            return false;
        }
        if let Some(join) = self
            .join
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            return join.join().is_ok();
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn diagnostics(&self) -> (QueueMetricSnapshot, QueueMetricSnapshot) {
        (self.jobs_metrics.snapshot(), self.results_metrics.snapshot())
    }
}

impl Drop for PreparationWorker {
    fn drop(&mut self) {
        self.request_stop();
    }
}

fn cache_key(sha256: &str) -> String {
    format!(
        "analyzer={PSE_ANALYZER_VERSION}:schema={PSE_ANALYSIS_SCHEMA_VERSION}:{}",
        sha256.to_ascii_lowercase()
    )
}

fn preparation_loop(
    jobs: Receiver<PreparationJob>,
    analyzer: Analyzer,
    state: Arc<Mutex<PreparationState>>,
    stop: Arc<AtomicBool>,
    jobs_metrics: Arc<QueueMetrics>,
    results_metrics: Arc<QueueMetrics>,
) {
    while !stop.load(Ordering::SeqCst) {
        let job = match jobs.recv_timeout(Duration::from_millis(25)) {
            Ok(job) => job,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        jobs_metrics.dequeued();
        if state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .cancelled
            .contains(&job.identity)
        {
            let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
            state.pending.remove(&job.identity);
            state.cancelled.remove(&job.identity);
            results_metrics.stale();
            continue;
        }
        let started = Instant::now();
        let analysis = analyzer(&job.path, &job.identity.material_sha256);
        jobs_metrics.worker_busy(started.elapsed());
        jobs_metrics.processed(started.elapsed());
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        state.pending.remove(&job.identity);
        let cancelled = state.cancelled.remove(&job.identity);
        if let Ok(analysis) = &analysis {
            let key = cache_key(&job.identity.material_sha256);
            if !state.cache.contains_key(&key) {
                state.cache_order.push_back(key.clone());
            }
            state.cache.insert(key, Arc::new(analysis.clone()));
            while state.cache.len() > PREPARATION_CACHE_CAPACITY {
                if let Some(oldest) = state.cache_order.pop_front() {
                    state.cache.remove(&oldest);
                } else {
                    break;
                }
            }
        }
        if cancelled {
            results_metrics.stale();
            continue;
        }
        let result = analysis.map(Arc::new);
        if state.completed.len() >= PREPARATION_RESULT_CAPACITY {
            state.completed.pop_front();
            results_metrics.dropped();
        }
        state.completed.push_back(PreparationResult {
            identity: job.identity,
            result,
        });
        results_metrics.enqueued();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Condvar;

    fn identity(number: u64) -> PreparationIdentity {
        PreparationIdentity {
            operation_id: number,
            show_id: number,
            generation: number,
            material_sha256: format!("{number:064x}"),
        }
    }

    #[test]
    fn delayed_analysis_cancel_is_immediate_and_shutdown_is_bounded() {
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let analyzer_entered = entered.clone();
        let analyzer_release = release.clone();
        let worker = PreparationWorker::with_analyzer(Arc::new(move |_, _| {
            let (lock, wake) = &*analyzer_entered;
            *lock.lock().unwrap() = true;
            wake.notify_all();
            let (lock, wake) = &*analyzer_release;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = wake.wait(released).unwrap();
            }
            Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()))
        }));
        let id = identity(1);
        assert!(matches!(
            worker.poll(id.operation_id, id.show_id, id.generation, &id.material_sha256, Path::new("a.pptx")),
            Ok(PreparationStatus::Pending)
        ));
        let (lock, wake) = &*entered;
        let mut seen = lock.lock().unwrap();
        while !*seen {
            seen = wake.wait(seen).unwrap();
        }
        drop(seen);
        let started = Instant::now();
        assert!(worker.cancel(id.operation_id, id.show_id, id.generation, &id.material_sha256));
        assert!(started.elapsed() < Duration::from_millis(100));
        assert!(!worker.shutdown(Duration::from_millis(30)));
        let (lock, wake) = &*release;
        *lock.lock().unwrap() = true;
        wake.notify_all();
        assert!(worker.shutdown(Duration::from_secs(1)));
        let (jobs, _) = worker.diagnostics();
        assert!(jobs.max_processing_us > 0);
    }

    #[test]
    fn analysis_error_is_explicit_and_late_result_does_not_complete_another_identity() {
        let worker = PreparationWorker::with_analyzer(Arc::new(|_, sha| {
            if sha.ends_with('1') {
                Err("injected XML failure".into())
            } else {
                Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()))
            }
        }));
        let first = identity(1);
        let second = identity(2);
        assert!(matches!(
            worker.poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("a.pptx")),
            Ok(PreparationStatus::Pending)
        ));
        let deadline = Instant::now() + Duration::from_secs(1);
        let error = loop {
            match worker.poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("a.pptx")) {
                Ok(PreparationStatus::Failed(error)) => break error,
                Ok(PreparationStatus::Pending) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
                other => panic!("unexpected analysis result: {other:?}"),
            }
        };
        assert!(error.contains("injected XML failure"));
        assert!(matches!(
            worker.poll(second.operation_id, second.show_id, second.generation, &second.material_sha256, Path::new("b.pptx")),
            Ok(PreparationStatus::Pending) | Ok(PreparationStatus::Ready(_))
        ));
        assert!(worker.shutdown(Duration::from_secs(1)));
    }

    impl std::fmt::Debug for PreparationStatus {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Pending => formatter.write_str("Pending"),
                Self::Ready(_) => formatter.write_str("Ready"),
                Self::Failed(error) => formatter.debug_tuple("Failed").field(error).finish(),
            }
        }
    }
}

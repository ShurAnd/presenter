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
const PREPARATION_DISCARDED_CAPACITY: usize = 64;
const PREPARATION_JOB_TIMEOUT: Duration = Duration::from_secs(120);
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
    active: Option<(PreparationIdentity, Instant)>,
    cancelled: BTreeSet<PreparationIdentity>,
    discarded: VecDeque<(PreparationIdentity, String)>,
    completed: VecDeque<PreparationResult>,
    cache: BTreeMap<String, SharedInteractiveAnalysis>,
    cache_order: VecDeque<String>,
    worker_fault: Option<String>,
}

impl PreparationState {
    fn discard(&mut self, identity: PreparationIdentity, reason: String) {
        if let Some(existing) = self
            .discarded
            .iter_mut()
            .find(|(discarded, _)| *discarded == identity)
        {
            existing.1 = reason;
            return;
        }
        if self.discarded.len() >= PREPARATION_DISCARDED_CAPACITY {
            self.discarded.pop_front();
        }
        self.discarded.push_back((identity, reason));
    }

    fn fail_worker(&mut self, reason: String) {
        if self.worker_fault.is_none() {
            self.worker_fault = Some(reason);
        }
        let pending: Vec<PreparationIdentity> = self.pending.iter().cloned().collect();
        for identity in pending {
            if self.cancelled.len() >= PREPARATION_CANCEL_CAPACITY {
                let oldest = self.cancelled.iter().next().cloned();
                if let Some(oldest) = oldest {
                    self.cancelled.remove(&oldest);
                }
            }
            self.cancelled.insert(identity);
        }
    }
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
    job_timeout: Duration,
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
        let thread_accepting = accepting.clone();
        let spawned = std::thread::Builder::new()
            .name("pse-preparation".into())
            .spawn(move || {
                let fault_state = thread_state.clone();
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    preparation_loop(
                        receiver,
                        analyzer,
                        thread_state,
                        thread_stop,
                        thread_jobs_metrics,
                        thread_results_metrics,
                    );
                }));
                if outcome.is_err() {
                    fault_state
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .fail_worker("PSE analyzer panic; worker остановлен".into());
                    thread_accepting.store(false, Ordering::SeqCst);
                }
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
                job_timeout: PREPARATION_JOB_TIMEOUT,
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
                    job_timeout: PREPARATION_JOB_TIMEOUT,
                    jobs_metrics,
                    results_metrics,
                }
            }
        }
    }

    #[cfg(test)]
    fn with_analyzer_and_timeout(analyzer: Analyzer, timeout: Duration) -> Self {
        let mut worker = Self::with_analyzer(analyzer);
        worker.job_timeout = timeout;
        worker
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
        if state
            .active
            .as_ref()
            .is_some_and(|(_, started)| started.elapsed() >= self.job_timeout)
        {
            state.fail_worker(
                "PSE analyzer не отвечает за отведённый срок; worker недоступен".into(),
            );
            self.accepting.store(false, Ordering::SeqCst);
            self.jobs_metrics.rejected();
        }
        if let Some((_, reason)) = state
            .discarded
            .iter()
            .find(|(discarded, _)| *discarded == identity)
        {
            return Err(reason.clone());
        }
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
        if let Some(reason) = &state.worker_fault {
            return Err(reason.clone());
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
            if matches!(error, std::sync::mpsc::TrySendError::Disconnected(_)) {
                state.fail_worker("PSE preparation worker канал закрыт".into());
                self.accepting.store(false, Ordering::SeqCst);
            }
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
        let pending = state.pending.contains(&identity);
        let completed = state
            .completed
            .iter()
            .position(|completed| completed.identity == identity);
        if !pending && completed.is_none() {
            return false;
        }
        if pending {
            if state.cancelled.len() >= PREPARATION_CANCEL_CAPACITY {
                if let Some(oldest) = state.cancelled.iter().next().cloned() {
                    state.cancelled.remove(&oldest);
                    self.results_metrics.stale();
                }
            }
            state.cancelled.insert(identity.clone());
        }
        if let Some(index) = completed {
            state.completed.remove(index);
            self.results_metrics.dequeued();
            self.results_metrics.stale();
        }
        state.discard(identity, "PSE preparation отменена владельцем показа".into());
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
        let cancelled = {
            let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
            if state.cancelled.contains(&job.identity) {
                state.pending.remove(&job.identity);
                state.cancelled.remove(&job.identity);
                true
            } else {
                state.active = Some((job.identity.clone(), Instant::now()));
                false
            }
        };
        if cancelled {
            results_metrics.stale();
            continue;
        }
        let started = Instant::now();
        let analysis = analyzer(&job.path, &job.identity.material_sha256);
        jobs_metrics.worker_busy(started.elapsed());
        jobs_metrics.processed(started.elapsed());
        let result = analysis.map(Arc::new);
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        state.active = None;
        state.pending.remove(&job.identity);
        let cancelled = state.cancelled.remove(&job.identity);
        if cancelled {
            results_metrics.stale();
            continue;
        }
        if let Ok(analysis) = &result {
            let key = cache_key(&job.identity.material_sha256);
            if !state.cache.contains_key(&key) {
                state.cache_order.push_back(key.clone());
            }
            state.cache.insert(key, analysis.clone());
            while state.cache.len() > PREPARATION_CACHE_CAPACITY {
                if let Some(oldest) = state.cache_order.pop_front() {
                    state.cache.remove(&oldest);
                } else {
                    break;
                }
            }
        }
        if state.completed.len() >= PREPARATION_RESULT_CAPACITY {
            if let Some(evicted) = state.completed.pop_front() {
                state.discard(
                    evicted.identity,
                    "PSE preparation result вытеснен; повторный анализ запрещён".into(),
                );
                results_metrics.dequeued();
                results_metrics.dropped();
            }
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

    #[test]
    fn permanently_blocked_analyzer_fails_bounded_and_late_result_is_discarded() {
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let analyzer_entered = entered.clone();
        let analyzer_release = release.clone();
        let worker = PreparationWorker::with_analyzer_and_timeout(
            Arc::new(move |_, _| {
                let (lock, wake) = &*analyzer_entered;
                *lock.lock().unwrap() = true;
                wake.notify_all();
                let (lock, wake) = &*analyzer_release;
                let mut released = lock.lock().unwrap();
                while !*released {
                    released = wake.wait(released).unwrap();
                }
                Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()))
            }),
            Duration::ZERO,
        );
        let first = identity(101);
        assert!(matches!(
            worker.poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("a.pptx")),
            Ok(PreparationStatus::Pending)
        ));
        let (lock, wake) = &*entered;
        let mut seen = lock.lock().unwrap();
        while !*seen {
            seen = wake.wait(seen).unwrap();
        }
        drop(seen);
        let error = worker
            .poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("a.pptx"))
            .expect_err("зависший analyzer обязан получить bounded failure");
        assert!(error.contains("не отвечает"), "{error}");
        let second = identity(102);
        assert!(worker
            .poll(second.operation_id, second.show_id, second.generation, &second.material_sha256, Path::new("b.pptx"))
            .is_err());
        assert!(worker.cancel(first.operation_id, first.show_id, first.generation, &first.material_sha256));
        assert!(!worker.shutdown(Duration::from_millis(30)));
        let (lock, wake) = &*release;
        *lock.lock().unwrap() = true;
        wake.notify_all();
        assert!(worker.shutdown(Duration::from_secs(1)));
        let state = worker.state.lock().unwrap();
        assert!(state.completed.is_empty());
        assert!(state.cache.is_empty());
    }

    #[test]
    fn analyzer_panic_is_terminal_and_visible_to_pending_operations() {
        let entered = Arc::new((Mutex::new(false), Condvar::new()));
        let analyzer_entered = entered.clone();
        let worker = PreparationWorker::with_analyzer(Arc::new(move |_, _| {
            let (lock, wake) = &*analyzer_entered;
            *lock.lock().unwrap() = true;
            wake.notify_all();
            panic!("injected analyzer panic");
        }));
        let id = identity(111);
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
        assert!(worker.shutdown(Duration::from_secs(1)), "поток после catch_unwind завершён и join подтверждён");
        let error = worker
            .poll(id.operation_id, id.show_id, id.generation, &id.material_sha256, Path::new("a.pptx"))
            .expect_err("panic должен быть виден как worker failure");
        assert!(error.contains("panic"), "{error}");
    }

    #[test]
    fn evicted_failure_is_terminal_and_does_not_reanalyze_cancelled_identity() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let analyzer_calls = calls.clone();
        let worker = PreparationWorker::with_analyzer(Arc::new(move |_, _| {
            analyzer_calls.fetch_add(1, Ordering::SeqCst);
            Err("injected corrupt PPTX".into())
        }));
        for batch in 0..3u64 {
            for number in batch * 11 + 1..=(batch * 11 + 11).min(33) {
                let id = identity(number);
                assert!(matches!(
                    worker.poll(id.operation_id, id.show_id, id.generation, &id.material_sha256, Path::new("bad.pptx")),
                    Ok(PreparationStatus::Pending)
                ));
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if worker.state.lock().unwrap().pending.is_empty() {
                    break;
                }
                assert!(Instant::now() < deadline, "analyzer results не завершились");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let first = identity(1);
        let error = worker
            .poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("bad.pptx"))
            .expect_err("вытесненный результат имеет terminal tombstone");
        assert!(error.contains("вытеснен"), "{error}");
        assert_eq!(calls.load(Ordering::SeqCst), 33);
        assert!(worker
            .poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("bad.pptx"))
            .is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 33);
        assert!(worker.shutdown(Duration::from_secs(1)));
    }

    #[test]
    fn completed_and_cache_share_one_analysis_allocation() {
        let worker = PreparationWorker::with_analyzer(Arc::new(|_, _| {
            Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()))
        }));
        let first = identity(201);
        let second = PreparationIdentity {
            operation_id: 202,
            ..first.clone()
        };
        assert!(matches!(
            worker.poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("a.pptx")),
            Ok(PreparationStatus::Pending)
        ));
        let deadline = Instant::now() + Duration::from_secs(2);
        let first_analysis = loop {
            match worker.poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("a.pptx")) {
                Ok(PreparationStatus::Ready(analysis)) => break analysis,
                Ok(PreparationStatus::Pending) => {
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(2));
                }
                other => panic!("unexpected result: {other:?}"),
            }
        };
        let second_analysis = match worker.poll(second.operation_id, second.show_id, second.generation, &second.material_sha256, Path::new("a.pptx")) {
            Ok(PreparationStatus::Ready(analysis)) => analysis,
            other => panic!("cache miss: {other:?}"),
        };
        assert!(Arc::ptr_eq(&first_analysis, &second_analysis));
        assert!(worker.shutdown(Duration::from_secs(1)));
    }

    #[test]
    fn completed_result_can_be_cancelled_without_losing_shared_cache() {
        let worker = PreparationWorker::with_analyzer(Arc::new(|_, _| {
            Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()))
        }));
        let first = identity(211);
        let second = PreparationIdentity {
            operation_id: 212,
            ..first.clone()
        };
        assert!(matches!(
            worker.poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("a.pptx")),
            Ok(PreparationStatus::Pending)
        ));
        let deadline = Instant::now() + Duration::from_secs(2);
        while !worker
            .state
            .lock()
            .unwrap()
            .completed
            .iter()
            .any(|result| result.identity == first)
        {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(worker.cancel(first.operation_id, first.show_id, first.generation, &first.material_sha256));
        assert!(worker
            .poll(first.operation_id, first.show_id, first.generation, &first.material_sha256, Path::new("a.pptx"))
            .is_err());
        assert!(matches!(
            worker.poll(second.operation_id, second.show_id, second.generation, &second.material_sha256, Path::new("a.pptx")),
            Ok(PreparationStatus::Ready(_))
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

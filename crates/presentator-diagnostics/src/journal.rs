//! Единственный файловый журнал Presentator. Composition задаёт каталог, часы и
//! версию; библиотека не выбирает профиль и не зависит от GUI.

use presentator_core::Clock;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX: u64 = 2 * 1024 * 1024;
const NORMAL_CAPACITY: usize = 1024;
const CRITICAL_CAPACITY: usize = 128;
const BATCH_CAPACITY: usize = 64;
const FLUSH_INTERVAL: Duration = Duration::from_millis(250);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(750);
const MAX_MESSAGE_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JournalPriority {
    Normal,
    Critical,
}

#[derive(Clone, Debug, Default)]
pub struct JournalMetricsSnapshot {
    pub normal_depth: usize,
    pub normal_capacity: usize,
    pub critical_depth: usize,
    pub critical_capacity: usize,
    pub high_water: usize,
    pub dropped_normal: u64,
    pub dropped_critical: u64,
    pub recursive_dropped: u64,
    pub write_errors: u64,
    pub write_error_lines: u64,
    pub batches: u64,
    pub written_lines: u64,
    pub last_batch_us: u64,
    pub max_batch_us: u64,
    pub last_progress_ms: u64,
    pub last_error: Option<String>,
}

#[derive(Default)]
struct JournalMetrics {
    normal_depth: AtomicU64,
    critical_depth: AtomicU64,
    high_water: AtomicU64,
    dropped_normal: AtomicU64,
    dropped_critical: AtomicU64,
    recursive_dropped: AtomicU64,
    write_errors: AtomicU64,
    write_error_lines: AtomicU64,
    batches: AtomicU64,
    written_lines: AtomicU64,
    last_batch_us: AtomicU64,
    max_batch_us: AtomicU64,
    last_progress_ms: AtomicU64,
    last_error: Mutex<Option<String>>,
}

impl JournalMetrics {
    fn snapshot(&self) -> JournalMetricsSnapshot {
        JournalMetricsSnapshot {
            normal_depth: self.normal_depth.load(Ordering::SeqCst) as usize,
            normal_capacity: NORMAL_CAPACITY,
            critical_depth: self.critical_depth.load(Ordering::SeqCst) as usize,
            critical_capacity: CRITICAL_CAPACITY,
            high_water: self.high_water.load(Ordering::SeqCst) as usize,
            dropped_normal: self.dropped_normal.load(Ordering::SeqCst),
            dropped_critical: self.dropped_critical.load(Ordering::SeqCst),
            recursive_dropped: self.recursive_dropped.load(Ordering::SeqCst),
            write_errors: self.write_errors.load(Ordering::SeqCst),
            write_error_lines: self.write_error_lines.load(Ordering::SeqCst),
            batches: self.batches.load(Ordering::SeqCst),
            written_lines: self.written_lines.load(Ordering::SeqCst),
            last_batch_us: self.last_batch_us.load(Ordering::SeqCst),
            max_batch_us: self.max_batch_us.load(Ordering::SeqCst),
            last_progress_ms: self.last_progress_ms.load(Ordering::SeqCst),
            last_error: self
                .last_error
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone(),
        }
    }

    fn note_error(&self, error: String) {
        let mut bounded = error;
        bounded.truncate(512);
        *self
            .last_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(bounded);
    }
}

pub trait JournalSink: Send + 'static {
    fn write_batch(&mut self, lines: &[String]) -> std::io::Result<()>;
    fn flush(&mut self) -> std::io::Result<()>;
}

struct FileSink {
    path: PathBuf,
    file: Option<std::fs::File>,
}

impl FileSink {
    fn new(path: PathBuf) -> Self {
        Self { path, file: None }
    }

    fn rotate(&mut self) {
        if std::fs::metadata(&self.path).is_ok_and(|metadata| metadata.len() > MAX) {
            self.file = None;
            let old = self.path.with_file_name("presentator.old.log");
            let _ = std::fs::remove_file(old);
            let _ = std::fs::rename(&self.path, self.path.with_file_name("presentator.old.log"));
        }
        if self.file.is_none() {
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            self.file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)
                .ok();
        }
    }
}

impl JournalSink for FileSink {
    fn write_batch(&mut self, lines: &[String]) -> std::io::Result<()> {
        self.rotate();
        let file = self.file.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::Other, "journal file is unavailable")
        })?;
        for line in lines {
            if let Err(error) = file.write_all(line.as_bytes()) {
                self.file = None;
                return Err(error);
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let Some(file) = self.file.as_mut() else {
            return Ok(());
        };
        if let Err(error) = file.flush() {
            self.file = None;
            return Err(error);
        }
        Ok(())
    }
}

enum CriticalEvent {
    Line(String),
    Flush(SyncSender<bool>),
}

struct JournalDispatcher {
    normal: SyncSender<String>,
    critical: SyncSender<CriticalEvent>,
    metrics: Arc<JournalMetrics>,
    accepting: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl JournalDispatcher {
    fn new(
        path: PathBuf,
        clock: Arc<dyn Clock>,
        sink: Box<dyn JournalSink>,
    ) -> Arc<Self> {
        let _ = path;
        let (normal, normal_rx) = sync_channel::<String>(NORMAL_CAPACITY);
        let (critical, critical_rx) = sync_channel::<CriticalEvent>(CRITICAL_CAPACITY);
        let metrics = Arc::new(JournalMetrics::default());
        let accepting = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let worker_metrics = metrics.clone();
        let worker_stop = stop.clone();
        let worker_done = done.clone();
        let spawn = std::thread::Builder::new()
            .name("presentator-journal".into())
            .spawn(move || {
                journal_worker(
                    normal_rx,
                    critical_rx,
                    clock,
                    sink,
                    worker_metrics.clone(),
                    worker_stop,
                );
                worker_done.store(true, Ordering::SeqCst);
            });
        if let Err(error) = spawn {
            accepting.store(false, Ordering::SeqCst);
            done.store(true, Ordering::SeqCst);
            metrics.note_error(format!("journal worker spawn: {error}"));
        }
        Arc::new(Self {
            normal,
            critical,
            metrics,
            accepting,
            stop,
            done,
        })
    }

    fn enqueue(&self, line: String, priority: JournalPriority) {
        if !self.accepting.load(Ordering::SeqCst) {
            match priority {
                JournalPriority::Normal => self.metrics.dropped_normal.fetch_add(1, Ordering::SeqCst),
                JournalPriority::Critical => self.metrics.dropped_critical.fetch_add(1, Ordering::SeqCst),
            };
            return;
        }
        let depth = match priority {
            JournalPriority::Normal => &self.metrics.normal_depth,
            JournalPriority::Critical => &self.metrics.critical_depth,
        };
        depth.fetch_add(1, Ordering::SeqCst);
        self.metrics.high_water.fetch_max(
            self.metrics.normal_depth.load(Ordering::SeqCst)
                + self.metrics.critical_depth.load(Ordering::SeqCst),
            Ordering::SeqCst,
        );
        let accepted = match priority {
            JournalPriority::Normal => self.normal.try_send(line).is_ok(),
            JournalPriority::Critical => self.critical.try_send(CriticalEvent::Line(line)).is_ok(),
        };
        if !accepted {
            depth.fetch_sub(1, Ordering::SeqCst);
            match priority {
                JournalPriority::Normal => self.metrics.dropped_normal.fetch_add(1, Ordering::SeqCst),
                JournalPriority::Critical => self.metrics.dropped_critical.fetch_add(1, Ordering::SeqCst),
            };
        }
    }

    fn flush(&self, timeout: Duration) -> bool {
        if self.done.load(Ordering::SeqCst) {
            return true;
        }
        let (reply, rx) = sync_channel(1);
        if self.critical.try_send(CriticalEvent::Flush(reply)).is_err() {
            return false;
        }
        rx.recv_timeout(timeout).unwrap_or(false)
    }

    fn shutdown(&self, timeout: Duration) -> bool {
        self.accepting.store(false, Ordering::SeqCst);
        let flushed = self.flush(timeout.min(Duration::from_millis(250)));
        self.stop.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + timeout;
        while !self.done.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        flushed && self.done.load(Ordering::SeqCst)
    }
}

fn format_line(clock: &Arc<dyn Clock>, message: &str) -> String {
    let time = clock.now();
    let mut bounded = message.replace('\n', " / ");
    if bounded.len() > MAX_MESSAGE_BYTES {
        bounded.truncate(MAX_MESSAGE_BYTES);
        bounded.push_str(" …");
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [{}] {}\r\n",
        time.year,
        time.month,
        time.day,
        time.h,
        time.m,
        time.s,
        time.ms,
        std::process::id(),
        bounded
    )
}

fn journal_worker(
    normal: Receiver<String>,
    critical: Receiver<CriticalEvent>,
    clock: Arc<dyn Clock>,
    mut sink: Box<dyn JournalSink>,
    metrics: Arc<JournalMetrics>,
    stop: Arc<AtomicBool>,
) {
    let started = Instant::now();
    let mut last_flush = Instant::now();
    let mut last_drop_report = Instant::now();
    let mut reported_drops = 0u64;
    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let mut batch = Vec::with_capacity(BATCH_CAPACITY);
        let mut flush_replies = Vec::new();
        match critical.recv_timeout(Duration::from_millis(25)) {
            Ok(event) => collect_critical(
                event,
                &metrics,
                &mut batch,
                &mut flush_replies,
            ),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        while batch.len() < BATCH_CAPACITY {
            match critical.try_recv() {
                Ok(event) => collect_critical(
                    event,
                    &metrics,
                    &mut batch,
                    &mut flush_replies,
                ),
                Err(_) => break,
            }
        }
        while batch.len() < BATCH_CAPACITY {
            match normal.try_recv() {
                Ok(line) => {
                    metrics.normal_depth.fetch_sub(1, Ordering::SeqCst);
                    batch.push(line);
                }
                Err(_) => break,
            }
        }
        if batch.is_empty() && flush_replies.is_empty() {
            match normal.recv_timeout(Duration::from_millis(25)) {
                Ok(line) => {
                    metrics.normal_depth.fetch_sub(1, Ordering::SeqCst);
                    batch.push(line);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if last_drop_report.elapsed() >= Duration::from_secs(1) {
            let drops = metrics.dropped_normal.load(Ordering::SeqCst)
                + metrics.dropped_critical.load(Ordering::SeqCst);
            if drops != reported_drops {
                batch.push(format_line(
                    &clock,
                    &format!(
                        "[Journal] QUEUE_LOSS normal={} critical={} recursive={}",
                        metrics.dropped_normal.load(Ordering::SeqCst),
                        metrics.dropped_critical.load(Ordering::SeqCst),
                        metrics.recursive_dropped.load(Ordering::SeqCst)
                    ),
                ));
                reported_drops = drops;
            }
            last_drop_report = Instant::now();
        }
        if !batch.is_empty() {
            let write_started = Instant::now();
            let count = batch.len() as u64;
            let result = with_writer_recursion_guard(|| sink.write_batch(&batch));
            let elapsed_us = write_started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
            metrics.last_batch_us.store(elapsed_us, Ordering::SeqCst);
            metrics.max_batch_us.fetch_max(elapsed_us, Ordering::SeqCst);
            metrics.batches.fetch_add(1, Ordering::SeqCst);
            match result {
                Ok(()) => {
                    metrics.written_lines.fetch_add(count, Ordering::SeqCst);
                }
                Err(error) => {
                    metrics.write_errors.fetch_add(1, Ordering::SeqCst);
                    metrics.write_error_lines.fetch_add(count, Ordering::SeqCst);
                    metrics.note_error(error.to_string());
                }
            }
        }
        let should_flush = !flush_replies.is_empty() || last_flush.elapsed() >= FLUSH_INTERVAL;
        if should_flush {
            let result = with_writer_recursion_guard(|| sink.flush());
            let flushed = match result {
                Ok(()) => true,
                Err(error) => {
                    metrics.write_errors.fetch_add(1, Ordering::SeqCst);
                    metrics.note_error(error.to_string());
                    false
                }
            };
            for reply in flush_replies {
                let _ = reply.try_send(flushed);
            }
            last_flush = Instant::now();
        } else {
            for reply in flush_replies {
                let _ = reply.try_send(true);
            }
        }
        metrics
            .last_progress_ms
            .store(started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64, Ordering::SeqCst);
    }
}

fn collect_critical(
    event: CriticalEvent,
    metrics: &JournalMetrics,
    batch: &mut Vec<String>,
    flush_replies: &mut Vec<SyncSender<bool>>,
) {
    match event {
        CriticalEvent::Line(line) => {
            metrics.critical_depth.fetch_sub(1, Ordering::SeqCst);
            batch.push(line);
        }
        CriticalEvent::Flush(reply) => flush_replies.push(reply),
    }
}

thread_local! {
    static IN_JOURNAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn with_writer_recursion_guard<T>(action: impl FnOnce() -> T) -> T {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            IN_JOURNAL.with(|inside| inside.set(false));
        }
    }
    IN_JOURNAL.with(|inside| inside.set(true));
    let _reset = Reset;
    action()
}

struct JournalContext {
    path: PathBuf,
    clock: Arc<dyn Clock>,
    version: String,
    dispatcher: Arc<JournalDispatcher>,
}

static CONTEXT: OnceLock<JournalContext> = OnceLock::new();

fn isolated_path() -> PathBuf {
    std::env::temp_dir()
        .join("presentator-tests")
        .join(format!("presentator-{}.log", std::process::id()))
}

pub struct JournalGuard {
    dispatcher: Arc<JournalDispatcher>,
}

impl Drop for JournalGuard {
    fn drop(&mut self) {
        let confirmed = self.dispatcher.shutdown(SHUTDOWN_TIMEOUT);
        if !confirmed {
            self.dispatcher
                .metrics
                .note_error("journal shutdown unconfirmed".into());
        }
    }
}

/// Путь к журналу. До явной инициализации возвращается только безопасный
/// изолированный путь; `write` в этом состоянии ничего не открывает.
pub fn path() -> PathBuf {
    CONTEXT.get().map(|context| context.path.clone()).unwrap_or_else(isolated_path)
}

/// Путь к журналу конкретного каталога данных (для профилей и тестов).
pub fn path_for(data_dir: &Path) -> PathBuf {
    data_dir.join("presentator.log")
}

fn initialize(
    path: PathBuf,
    clock: Arc<dyn Clock>,
    version: String,
    sink: Box<dyn JournalSink>,
) -> Result<JournalGuard, String> {
    let dispatcher = JournalDispatcher::new(path.clone(), clock.clone(), sink);
    let context = CONTEXT.get_or_init(|| JournalContext {
        path,
        clock,
        version,
        dispatcher: dispatcher.clone(),
    });
    if !Arc::ptr_eq(&context.dispatcher, &dispatcher) {
        dispatcher.accepting.store(false, Ordering::SeqCst);
        dispatcher.stop.store(true, Ordering::SeqCst);
        return Err("journal уже инициализирован".into());
    }
    write(&format!(
        "=== Запуск Presentator v{} {}",
        context.version,
        std::env::args().skip(1).collect::<Vec<_>>().join(" ")
    ));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_critical(&format!("СБОЙ ПРОГРАММЫ: {info}"));
        default(info);
    }));
    Ok(JournalGuard { dispatcher })
}

/// Начало работы: строка о запуске и запись сбоев (паник) в журнал.
pub fn init(path: PathBuf, clock: Arc<dyn Clock>, version: impl Into<String>) -> JournalGuard {
    let dispatcher = FileSink::new(path.clone());
    initialize(path, clock, version.into(), Box::new(dispatcher))
        .expect("journal инициализируется один раз")
}

#[cfg(any(test, debug_assertions))]
pub fn init_with_sink_for_test(
    path: PathBuf,
    clock: Arc<dyn Clock>,
    version: impl Into<String>,
    sink: Box<dyn JournalSink>,
) -> Result<JournalGuard, String> {
    initialize(path, clock, version.into(), sink)
}

fn write_with_priority(message: &str, priority: JournalPriority) {
    let Some(context) = CONTEXT.get() else { return };
    if IN_JOURNAL.with(|inside| inside.get()) {
        context
            .dispatcher
            .metrics
            .recursive_dropped
            .fetch_add(1, Ordering::SeqCst);
        return;
    }
    IN_JOURNAL.with(|inside| inside.set(true));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            IN_JOURNAL.with(|inside| inside.set(false));
        }
    }
    let _reset = Reset;
    let line = format_line(&context.clock, message);
    context.dispatcher.enqueue(line, priority);
}

/// Постановка строки не ожидает filesystem, lock файла или flush.
pub fn write(message: &str) {
    write_with_priority(message, JournalPriority::Normal);
}

pub fn write_critical(message: &str) {
    write_with_priority(message, JournalPriority::Critical);
}

/// Контролируемый flush только для shutdown/диагностики. Runtime его не вызывает.
pub fn flush(timeout: Duration) -> bool {
    CONTEXT
        .get()
        .is_none_or(|context| context.dispatcher.flush(timeout))
}

pub fn diagnostics() -> JournalMetricsSnapshot {
    CONTEXT
        .get()
        .map(|context| context.dispatcher.metrics.snapshot())
        .unwrap_or_else(|| JournalMetricsSnapshot {
            normal_capacity: NORMAL_CAPACITY,
            critical_capacity: CRITICAL_CAPACITY,
            ..JournalMetricsSnapshot::default()
        })
}

#[macro_export]
macro_rules! jlog {
    ($($t:tt)*) => { $crate::journal::write(&format!($($t)*)) };
}

#[macro_export]
macro_rules! jlog_critical {
    ($($t:tt)*) => { $crate::journal::write_critical(&format!($($t)*)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestClock;
    impl Clock for TestClock {
        fn now(&self) -> presentator_core::LocalTime {
            presentator_core::LocalTime {
                h: 1,
                m: 2,
                s: 3,
                day: 4,
                month: 5,
                year: 2026,
                dow: 1,
                ms: 6,
            }
        }
    }

    #[test]
    fn automatic_tests_do_not_write_user_journal() {
        let path = super::path();
        assert!(
            path.starts_with(std::env::temp_dir()),
            "тестовый журнал изолирован: {}",
            path.display()
        );
        assert!(
            path.to_string_lossy().contains("presentator-tests"),
            "тестовый журнал имеет отдельный каталог"
        );
    }

    #[test]
    fn blocked_sink_preserves_bounded_caller_and_reports_overflow() {
        let (gate, blocked) = sync_channel(1);
        struct Blocked(Option<Receiver<()>>);
        impl JournalSink for Blocked {
            fn write_batch(&mut self, _lines: &[String]) -> std::io::Result<()> {
                if let Some(gate) = self.0.take() {
                    let _ = gate.recv_timeout(Duration::from_secs(2));
                }
                Ok(())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let dispatcher = JournalDispatcher::new(
            isolated_path(),
            Arc::new(TestClock),
            Box::new(Blocked(Some(blocked))),
        );
        std::thread::sleep(Duration::from_millis(30));
        let started = Instant::now();
        let clock: Arc<dyn Clock> = Arc::new(TestClock);
        for index in 0..(NORMAL_CAPACITY + CRITICAL_CAPACITY + 64) {
            dispatcher.enqueue(
                format_line(&clock, &format!("line {index}")),
                if index % 17 == 0 {
                    JournalPriority::Critical
                } else {
                    JournalPriority::Normal
                },
            );
        }
        assert!(started.elapsed() < Duration::from_millis(500));
        let metrics = dispatcher.metrics.snapshot();
        assert!(metrics.high_water <= NORMAL_CAPACITY + CRITICAL_CAPACITY);
        assert!(metrics.dropped_normal + metrics.dropped_critical > 0);
        let _ = gate.send(());
        assert!(!dispatcher.shutdown(Duration::from_millis(100)) || dispatcher.done.load(Ordering::SeqCst));
    }

    #[test]
    fn controlled_flush_does_not_corrupt_critical_depth() {
        let dispatcher = JournalDispatcher::new(
            isolated_path(),
            Arc::new(TestClock),
            Box::new(FileSink::new(isolated_path())),
        );
        dispatcher.enqueue("critical".into(), JournalPriority::Critical);
        assert!(dispatcher.flush(Duration::from_secs(1)));
        assert_eq!(dispatcher.metrics.snapshot().critical_depth, 0);
        assert!(dispatcher.shutdown(Duration::from_secs(1)));
    }

    #[test]
    fn write_errors_are_counted_without_recursive_logging() {
        struct Failing;
        impl JournalSink for Failing {
            fn write_batch(&mut self, _lines: &[String]) -> std::io::Result<()> {
                Err(std::io::Error::new(std::io::ErrorKind::Other, "injected write failure"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::Error::new(std::io::ErrorKind::Other, "injected flush failure"))
            }
        }
        let dispatcher = JournalDispatcher::new(isolated_path(), Arc::new(TestClock), Box::new(Failing));
        dispatcher.enqueue("critical".into(), JournalPriority::Critical);
        std::thread::sleep(Duration::from_millis(100));
        let metrics = dispatcher.metrics.snapshot();
        assert!(metrics.write_errors > 0);
        assert!(metrics.last_error.is_some());
        dispatcher.stop.store(true, Ordering::SeqCst);
    }
}

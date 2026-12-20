//! Этап 3: автоматическая синхронизация материалов Controller → Agent.
//!
//! Менеджер живёт в отдельном потоке, хеширует файлы, держит ограниченную
//! очередь передач (не более четырёх одновременно) и публикует компактный
//! снимок состояния для интерфейса. Содержимое читается блоками, в память
//! целиком не загружается.

use super::protocol::{ControllerToAgent, FileMeta, FileOfferResult};
use super::raster::RasterSlideMetadata;
use super::transfer::{encode_chunk, sha256_file_cancellable, CHUNK_BYTES, MAX_FILE_BYTES};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{Read, Seek};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Максимум одновременно активных файловых передач Controller.
pub const MAX_ACTIVE_TRANSFERS: usize = 4;
pub const SYNC_INPUT_QUEUE: usize = 256;
pub const SYNC_CANCEL_QUEUE: usize = 64;
pub const SYNC_RESET_QUEUE: usize = 1;
pub const SYNC_HASH_QUEUE: usize = 32;
pub const SYNC_CRITICAL_QUEUE: usize = 256;
#[derive(Clone)]
pub struct InputSender {
    ordinary: SyncSender<Input>,
    critical: Arc<Mutex<CriticalInputs>>,
    stop: Arc<AtomicBool>,
}

impl InputSender {
    fn new(ordinary: SyncSender<Input>, stop: Arc<AtomicBool>) -> Self {
        Self {
            ordinary,
            critical: Arc::new(Mutex::new(CriticalInputs::default())),
            stop,
        }
    }

    pub fn try_send(
        &self,
        input: Input,
    ) -> Result<(), std::sync::mpsc::TrySendError<Input>> {
        let stop_requested = matches!(input, Input::Stop);
        if self.stop.load(Ordering::SeqCst) && !stop_requested {
            return Err(std::sync::mpsc::TrySendError::Disconnected(input));
        }
        if input.is_critical() {
            return self
                .critical
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(input);
        }
        self.ordinary.try_send(input)
    }

    #[cfg(any(test, debug_assertions))]
    pub fn send(&self, input: Input) -> Result<(), std::sync::mpsc::TrySendError<Input>> {
        self.try_send(input)
    }

    fn next_critical(&self) -> Option<Input> {
        self.critical
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .queue
            .pop_front()
    }

    fn take_delivery_overflow(&self) -> (BTreeSet<DeliveryOverflow>, bool) {
        let mut critical = self
            .critical
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        (
            std::mem::take(&mut critical.overflow),
            std::mem::take(&mut critical.overflow_all),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct DeliveryOverflow {
    agent_id: String,
    session_id: u64,
    transfer_id: Option<u64>,
}

#[derive(Default)]
struct CriticalInputs {
    queue: VecDeque<Input>,
    overflow: BTreeSet<DeliveryOverflow>,
    overflow_all: bool,
}

impl CriticalInputs {
    fn push(&mut self, input: Input) -> Result<(), std::sync::mpsc::TrySendError<Input>> {
        if self.queue.len() >= SYNC_CRITICAL_QUEUE {
            self.record_overflow(&input);
            return Err(std::sync::mpsc::TrySendError::Full(input));
        }
        self.queue.push_back(input);
        Ok(())
    }

    fn record_overflow(&mut self, input: &Input) {
        let Some(identity) = input.delivery_overflow() else { return };
        if self.overflow.len() >= SYNC_CRITICAL_QUEUE && !self.overflow.contains(&identity) {
            self.overflow.clear();
            self.overflow_all = true;
            return;
        }
        self.overflow.insert(identity);
    }
}
/// Тайм-аут ожидания ответа Agent на этапе передачи.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);
/// Ожидание решения по FileOffer: проверка SHA-256 большого кэша на Agent
/// может быть длительной, но остаётся ограниченной.
const OFFER_DECISION_TIMEOUT: Duration = Duration::from_secs(180);
/// Ожидание фактического освобождения ресурсов Agent после отмены.
const CANCEL_ACK_TIMEOUT: Duration = Duration::from_secs(180);
/// Сколько хранить сведения об отменённых transfer_id в сессии.
pub(crate) const CANCELLED_TTL: Duration = Duration::from_secs(120);
pub(crate) const CANCELLED_MAX: usize = 128;
/// Как часто менеджер просыпается для проверки тайм-аутов.
const TICK: Duration = Duration::from_millis(100);
#[cfg(any(test, debug_assertions))]
static TEST_SEND_DELAY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(any(test, debug_assertions))]
pub fn test_set_send_delay(ms: u64) {
    TEST_SEND_DELAY_MS.store(ms, Ordering::SeqCst);
}

/// Общий ограничитель скорости всех передач Controller. Резервирование слота
/// под блок сериализуется мьютексом, поэтому несколько worker-ов получают
/// примерно равные доли и не могут занять весь канал.
struct BandwidthLimiter {
    rate_bps: AtomicU64,
    next: Mutex<Instant>,
}

impl BandwidthLimiter {
    fn new(rate_bps: u64) -> Self {
        Self {
            rate_bps: AtomicU64::new(rate_bps),
            next: Mutex::new(Instant::now()),
        }
    }

    fn set_rate(&self, rate_bps: u64) {
        self.rate_bps.store(rate_bps, Ordering::SeqCst);
        if rate_bps == 0 {
            *self.next.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        }
    }

    fn wait(&self, bytes: usize, cancel: &AtomicBool) -> bool {
        let rate = self.rate_bps.load(Ordering::SeqCst);
        if rate == 0 || bytes == 0 {
            return !cancel.load(Ordering::SeqCst);
        }
        let delay = {
            let now = Instant::now();
            let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
            let start = (*next).max(now);
            let duration = Duration::from_secs_f64(bytes as f64 / rate as f64);
            *next = start + duration;
            start.saturating_duration_since(now)
        };
        let mut left = delay;
        while !left.is_zero() {
            if cancel.load(Ordering::SeqCst) {
                return false;
            }
            let step = left.min(Duration::from_millis(50));
            std::thread::sleep(step);
            left = left.saturating_sub(step);
        }
        !cancel.load(Ordering::SeqCst)
    }
}

fn chunk_bytes_for(rate_bps: u64) -> usize {
    if rate_bps == 0 || rate_bps >= 8_000_000 {
        CHUNK_BYTES
    } else if rate_bps >= 1_000_000 {
        8 * 1024
    } else {
        4 * 1024
    }
}

/// Материал, который нужно иметь на Agent. Ключ стабилен внутри Controller
/// (`i:<id>` для презентации, `a:<id>` для аудио).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialSource {
    pub key: String,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum RasterPriority {
    Current,
    Next,
    Previous,
    #[default]
    Other,
}

/// Производный PNG существующего материала. `targets == None` означает все
/// подключённые совместимые Agent; список задаёт адресную синхронизацию.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RasterSource {
    pub key: String,
    pub material_key: String,
    pub name: String,
    pub path: PathBuf,
    pub mtime_ms: u64,
    pub metadata: RasterSlideMetadata,
    pub priority: RasterPriority,
    pub targets: Option<HashSet<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileStatus {
    pub ready: usize,
    pub total: usize,
    /// Сколько Agent когда-либо подтвердили наличие этого объекта (даже если
    /// сейчас offline). Это отдельный показатель от `ready`.
    pub known: usize,
    /// Сколько известных получателей сейчас в сети.
    pub online: usize,
    /// Онлайн-участники, которым нужна повторная проверка/передача.
    pub recheck: usize,
    pub active: bool,
    /// 7.6.4.2: с какого смещения продолжена активная передача.
    pub resumed_from: u64,
    /// Идёт вычисление SHA-256 исходника.
    pub hashing: bool,
    pub failed: usize,
    /// 0..100 для активной передачи.
    pub percent: u8,
    pub local_error: bool,
    /// Последняя причина ошибки — для журнала и подсказки.
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialAgentStatus {
    /// Объект был подтверждён ранее и сохраняется между сессиями.
    pub known: bool,
    /// Текущая сессия подтвердила готовность после проверки.
    pub ready: bool,
    pub online: bool,
    /// Онлайн и требует повторной проверки/передачи.
    pub recheck: bool,
    pub error: Option<String>,
}

/// Авторитетная связь элемента списка с объектом кэша и готовностью по AgentId.
/// `generation` — поколение запроса публикации, к которому относится файл.
/// Результат с чужим поколением не должен применяться как актуальный SHA.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialStatus {
    pub generation: u64,
    pub file: Option<FileMeta>,
    pub agents: HashMap<String, MaterialAgentStatus>,
}

#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // NotRequested/Preparing используются API подготовки 7.IMG.3
pub enum RasterSlideTransferState {
    NotRequested,
    Preparing,
    Pending,
    Transferring,
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RasterAgentStatus {
    pub ready: usize,
    pub total: usize,
    /// Изображение ранее было подтверждено, но требует проверки в новой сессии.
    pub known: usize,
    pub online: bool,
    pub active: bool,
    pub failed: usize,
    pub last_error: Option<String>,
    pub slides: HashMap<u32, RasterSlideTransferState>,
    /// Пути удерживаемых staging-файлов; используются только для очистки Controller.
    pub active_paths: HashSet<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RasterMaterialStatus {
    pub material_key: String,
    pub presentation_sha256: String,
    pub profile: String,
    pub export_version: u32,
    pub total_slides: u32,
    pub agents: HashMap<String, RasterAgentStatus>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub files: HashMap<String, FileStatus>,
    pub materials: HashMap<String, MaterialStatus>,
    pub raster: HashMap<String, RasterMaterialStatus>,
    pub errors: usize,
    pub error_agents: usize,
    pub capable_agents: usize,
    /// Онлайн среди известных capability-совместимых Agent.
    pub online_agents: usize,
    /// Все известные capability-совместимые Agent, включая offline.
    pub known_agents: usize,
    /// Сколько файловых workers ещё не завершено, включая retiring.
    pub active_transfers: usize,
    /// Отменённые Controller workers, фактическое завершение которых ещё не подтверждено.
    pub retiring_workers: usize,
    /// Все разрешённые worker slots заняты; новые передачи временно не запускаются.
    pub worker_budget_exhausted: bool,
    pub raster_capable_agents: usize,
    pub unsupported_agents: usize,
}

impl Snapshot {
    pub fn raster_slide(
        &self,
        material_key: &str,
        agent_id: &str,
        slide: u32,
    ) -> Option<&RasterSlideTransferState> {
        self.raster
            .values()
            .find(|status| status.material_key == material_key)
            .and_then(|status| status.agents.get(agent_id))
            .and_then(|agent| agent.slides.get(&slide))
    }

    /// Готовность конкретного PNG с полной Raster-идентичностью исходника,
    /// профиля и версии экспорта. Номер слайда без этих полей не доказательство.
    pub fn raster_slide_checked(
        &self,
        material_key: &str,
        presentation_sha256: &str,
        profile: &str,
        export_version: u32,
        agent_id: &str,
        slide: u32,
    ) -> Option<&RasterSlideTransferState> {
        self.raster
            .values()
            .find(|status| {
                status.material_key == material_key
                    && status.presentation_sha256.eq_ignore_ascii_case(presentation_sha256)
                    && status.profile == profile
                    && status.export_version == export_version
            })
            .and_then(|status| status.agents.get(agent_id))
            .and_then(|agent| agent.slides.get(&slide))
    }
}

/// Запрос на отмену конкретной передачи. Идёт отдельным bounded каналом:
/// повтор по transfer_id коалесцируется, а отмена не зависит от Sync progress.
#[derive(Clone, Debug)]
pub struct CancelRequest {
    pub transfer_id: u64,
    pub reason: String,
}

/// Канал сессии, через который менеджер отправляет файл конкретному Agent.
#[derive(Clone)]
pub struct SessionIo {
    pub ctrl: tokio::sync::mpsc::Sender<ControllerToAgent>,
    pub data: tokio::sync::mpsc::Sender<SessionData>,
    pub cancel: tokio::sync::mpsc::Sender<CancelRequest>,
    /// Аварийный сброс сессии, если Agent не подтвердил освобождение после отмены.
    pub reset: tokio::sync::mpsc::Sender<()>,
    pub session_id: u64,
}

struct CancelPending {
    transfer_id: u64,
    reason: String,
    deadline: Instant,
    cancel_sent: bool,
    reset_sent: bool,
}

/// Данные сессии. Блоки и завершающий FileFinish идут одним FIFO-каналом:
/// управляющее сообщение не может обогнать ещё не отправленные байты.
pub enum SessionData {
    Chunk(Vec<u8>),
    Control(ControllerToAgent),
}

/// Ответы Agent, которые session_loop пересылает менеджеру.
#[derive(Clone, Debug)]
pub enum TransferResponse {
    OfferResult { transfer_id: u64, result: FileOfferResult },
    Ready { transfer_id: u64, sha256: String },
    Failed { transfer_id: u64, reason: String },
}

pub enum Input {
    /// Публикация desired set с поколениями источников. Внутренний контракт
    /// sync worker (не Fleet Protocol): позволяет отличить результат старого
    /// запроса от повторной публикации того же пути.
    SetMaterialsWithGenerations {
        materials: Vec<MaterialSource>,
        generations: HashMap<String, u64>,
    },
    SetRasterTasks(Vec<RasterSource>),
    RecheckRaster {
        agent_id: String,
        material_key: String,
        profile: String,
        export_version: u32,
        slide: u32,
    },
    AgentOnline {
        agent_id: String,
        session_id: u64,
        file_transfer: bool,
        raster_slides: bool,
        resume_transfer: bool,
        io: SessionIo,
    },
    AgentOffline { agent_id: String, session_id: u64 },
    /// Agent удалён оператором: исторические сведения больше не нужны.
    AgentRemoved { agent_id: String },
    Response { agent_id: String, session_id: u64, response: TransferResponse },
    /// Локальная ошибка отправки (файл/сессия/канал).
    LocalFail { agent_id: String, session_id: u64, transfer_id: u64, reason: String },
    /// Источник изменился между хешированием и отправкой.
    SourceChanged { agent_id: String, session_id: u64, transfer_id: u64, key: String },
    /// Все блоки и FileFinish отправлены, ждём FileReady.
    WorkerFinished { agent_id: String, session_id: u64, transfer_id: u64 },
    Progress { agent_id: String, transfer_id: u64, sent: u64 },
    Retry,
    /// 7.6.4.3: живое изменение лимитов без перезапуска Controller.
    SetNetworkLimits { max_parallel: u8, rate_mbit: u32 },
    Stop,
}

impl Input {
    fn is_critical(&self) -> bool {
        matches!(
            self,
            Self::AgentOnline { .. }
                | Self::AgentOffline { .. }
                | Self::AgentRemoved { .. }
                | Self::Response { .. }
                | Self::LocalFail { .. }
                | Self::SourceChanged { .. }
                | Self::WorkerFinished { .. }
        )
    }

    fn delivery_overflow(&self) -> Option<DeliveryOverflow> {
        let (agent_id, session_id, transfer_id) = match self {
            Self::AgentOnline { agent_id, session_id, .. }
            | Self::AgentOffline { agent_id, session_id } => {
                (agent_id, *session_id, None)
            }
            Self::AgentRemoved { agent_id } => (agent_id, 0, None),
            Self::Response { agent_id, session_id, response } => {
                let transfer_id = match response {
                    TransferResponse::OfferResult { transfer_id, .. }
                    | TransferResponse::Ready { transfer_id, .. }
                    | TransferResponse::Failed { transfer_id, .. } => *transfer_id,
                };
                (agent_id, *session_id, Some(transfer_id))
            }
            Self::LocalFail { agent_id, session_id, transfer_id, .. }
            | Self::SourceChanged { agent_id, session_id, transfer_id, .. }
            | Self::WorkerFinished { agent_id, session_id, transfer_id } => {
                (agent_id, *session_id, Some(*transfer_id))
            }
            _ => return None,
        };
        Some(DeliveryOverflow {
            agent_id: agent_id.clone(),
            session_id,
            transfer_id,
        })
    }
}

struct Material {
    key: String,
    name: String,
    path: PathBuf,
    /// Поколение запроса публикации, с которым связано текущее содержимое.
    generation: u64,
    /// Внутренний токен hash-запроса. Retry/смена поколения делает старый
    /// результат недействительным, не меняя публикуемое поколение источника.
    hash_token: u64,
    sha: Option<String>,
    size: u64,
    mtime_ms: u64,
    hashing: bool,
    local_error: Option<String>,
}

#[derive(Clone, Debug)]
enum FileState {
    Unknown,
    Ready,
    Failed(String),
}

#[derive(Clone, Debug)]
struct RasterFileState {
    metadata: RasterSlideMetadata,
    state: FileState,
}

struct AgentConn {
    session_id: u64,
    capable: bool,
    raster_capable: bool,
    resume_capable: bool,
    io: SessionIo,
    files: HashMap<String, FileState>,
    /// Подтверждённые наличия объектов, переживающие текущую сессию.
    known: HashSet<String>,
    raster_files: HashMap<String, RasterFileState>,
    active: Option<Active>,
    /// Отмена отправлена, ждём подтверждения освобождения ресурсов Agent.
    cancelling: Option<CancelPending>,
}

/// Сведения об Agent между сессиями: capability и подтверждённые объекты.
/// Не содержит session_id/io и не считается доказательством текущей готовности.
struct KnownAgent {
    capable: bool,
    raster_capable: bool,
    files: HashSet<String>,
}

enum Phase {
    Offering,
    Uploading,
    AwaitingReady,
}

struct Active {
    transfer_id: u64,
    key: String,
    sha: String,
    size: u64,
    path: PathBuf,
    raster: Option<RasterSlideMetadata>,
    cancel: Arc<AtomicBool>,
    decision: Sender<Decision>,
    deadline: Instant,
    phase: Phase,
    percent: u8,
    /// Начальное смещение подтверждённой докачки (0 — обычная передача).
    resume_from: u64,
    thread: Option<std::thread::JoinHandle<()>>,
}

enum Decision {
    Upload,
    Resume(u64),
    Cancel,
}

struct HashJob {
    key: String,
    path: PathBuf,
    generation: u64,
    token: u64,
    attempts: u8,
}

/// Публичный дескриптор менеджера для GUI и ShutdownBarrier.
pub struct Handle {
    tx: InputSender,
    snapshot: Arc<Mutex<Snapshot>>,
    join: Option<std::thread::JoinHandle<()>>,
    done: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    workers: SharedWorkerRetirement,
}

impl Handle {
    #[cfg(any(test, debug_assertions))]
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Handle {
        Self::start_with_limits(wake, MAX_ACTIVE_TRANSFERS as u8, 0)
    }

    pub fn start_with_limits(
        wake: Arc<dyn Fn() + Send + Sync>,
        max_parallel: u8,
        rate_mbit: u32
    ) -> Handle {
        let max_parallel = usize::from(max_parallel.clamp(1, MAX_ACTIVE_TRANSFERS as u8));
        let rate_bps = u64::from(rate_mbit).saturating_mul(1_000_000) / 8;
        let (ordinary, rx) = sync_channel(SYNC_INPUT_QUEUE);
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let done = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let tx = InputSender::new(ordinary, stop.clone());
        let workers = Arc::new(Mutex::new(WorkerRetirement::default()));
        let manager = Manager {
            rx,
            tx: tx.clone(),
            snapshot: snapshot.clone(),
            wake,
            materials: Vec::new(),
            raster_tasks: Vec::new(),
            agents: HashMap::new(),
            offline_known: HashMap::new(),
            next_transfer: 1,
            max_parallel,
            bandwidth: Arc::new(BandwidthLimiter::new(rate_bps)),
            raster_turn: false,
            hash_tx: None,
            hash_join: None,
            stop: stop.clone(),
            workers: workers.clone(),
            worker_saturated: false,
        };
        let join = std::thread::Builder::new()
            .name("fleet-sync".into())
            .spawn(move || manager.run())
            .ok();
        Handle { tx, snapshot, join, done, stop, workers }
    }

    /// Канал для сервера Controller и публикации списка материалов.
    pub fn sender(&self) -> InputSender {
        self.tx.clone()
    }

    pub fn set_materials_with_generations(
        &self,
        materials: Vec<MaterialSource>,
        generations: HashMap<String, u64>,
    ) -> Result<(), String> {
        self.tx
            .try_send(Input::SetMaterialsWithGenerations { materials, generations })
            .map_err(|error| format!("sync input недоступен: {error}"))
    }

    #[cfg(any(test, debug_assertions))]
    pub fn set_materials(&self, materials: Vec<MaterialSource>) {
        let _ = self.set_materials_with_generations(materials, HashMap::new());
    }

    pub fn set_raster_tasks(&self, tasks: Vec<RasterSource>) -> Result<(), String> {
        self.tx
            .try_send(Input::SetRasterTasks(tasks))
            .map_err(|error| format!("sync input недоступен: {error}"))
    }

    /// Проверить ранее доставленный PNG на конкретном Agent заново. Сбрасывает
    /// локальное Ready в Unknown и запускает существующий Offer/Verify; если
    /// файл был вытеснен или повреждён, Agent ответит NeedUpload.
    pub fn recheck_raster_slide(
        &self,
        agent_id: String,
        material_key: String,
        profile: String,
        export_version: u32,
        slide: u32,
    ) -> Result<(), String> {
        self.tx
            .try_send(Input::RecheckRaster {
                agent_id,
                material_key,
                profile,
                export_version,
                slide,
            })
            .map_err(|error| format!("sync input недоступен: {error}"))
    }

    pub fn retry(&self) -> Result<(), String> {
        self.tx
            .try_send(Input::Retry)
            .map_err(|error| format!("sync input недоступен: {error}"))
    }

    pub fn set_network_limits(&self, max_parallel: u8, rate_mbit: u32) -> Result<(), String> {
        self.tx
            .try_send(Input::SetNetworkLimits {
                max_parallel,
                rate_mbit,
            })
            .map_err(|error| format!("sync input недоступен: {error}"))
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Остановить менеджер и подтвердить фактическое завершение его потоков.
    pub fn stop_async(mut self) -> Option<Receiver<()>> {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.try_send(Input::Stop);
        let done = self.done.clone();
        let Some(join) = self.join.take() else {
            done.store(true, Ordering::SeqCst);
            return None;
        };
        let (tx, rx) = channel();
        let workers = self.workers.clone();
        let _ = std::thread::Builder::new().name("fleet-sync-stop".into()).spawn(move || {
            let _ = join.join();
            loop {
                let worker = workers
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .transfers
                    .pop_front();
                let Some(worker) = worker else { break };
                if worker.thread.join().is_err() {
                    presentator_diagnostics::jlog_critical!(
                        "[FileSync] WORKER_PANIC transfer={}",
                        worker.transfer_id
                    );
                }
            }
            let hash = workers
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .hash
                .take();
            if let Some(hash) = hash {
                let _ = hash.join();
            }
            done.store(true, Ordering::SeqCst);
            let _ = tx.send(());
        });
        Some(rx)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // Не оставляем менеджер жить из-за собственного sender-а: при
        // аварийном пути без stop_async отправляем штатную остановку.
        if self.join.is_some() {
            self.stop.store(true, Ordering::SeqCst);
            let _ = self.tx.try_send(Input::Stop);
        }
    }
}

struct RetiringWorker {
    transfer_id: u64,
    thread: std::thread::JoinHandle<()>,
}

#[derive(Default)]
struct WorkerRetirement {
    transfers: VecDeque<RetiringWorker>,
    hash: Option<std::thread::JoinHandle<()>>,
}

type SharedWorkerRetirement = Arc<Mutex<WorkerRetirement>>;

fn halt_active(workers: &SharedWorkerRetirement, mut active: Active) {
    active.cancel.store(true, Ordering::SeqCst);
    let _ = active.decision.send(Decision::Cancel);
    if let Some(thread) = active.thread.take() {
        let transfer_id = active.transfer_id;
        workers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .transfers
            .push_back(RetiringWorker { transfer_id, thread });
        presentator_diagnostics::jlog!(
            "[FileSync] WORKER_RETIRING transfer={transfer_id}"
        );
    }
}

fn request_cancel(agent: &mut AgentConn, transfer_id: u64, reason: &str) {
    if agent
        .cancelling
        .as_ref()
        .is_some_and(|pending| pending.transfer_id == transfer_id)
    {
        presentator_diagnostics::queue::register("fleet.sync.cancel", SYNC_CANCEL_QUEUE)
            .coalesced();
        return;
    }
    let request = CancelRequest {
        transfer_id,
        reason: reason.to_string(),
    };
    let cancel_sent = match agent.io.cancel.try_send(request) {
        Ok(()) => {
            presentator_diagnostics::queue::register("fleet.sync.cancel", SYNC_CANCEL_QUEUE)
                .enqueued();
            true
        }
        Err(error) => {
            presentator_diagnostics::queue::register("fleet.sync.cancel", SYNC_CANCEL_QUEUE)
                .rejected();
            presentator_diagnostics::jlog_critical!(
                "[FileSync] CANCEL_DEFERRED transfer={transfer_id} reason={error}"
            );
            false
        }
    };
    agent.cancelling = Some(CancelPending {
        transfer_id,
        reason: reason.to_string(),
        deadline: Instant::now() + CANCEL_ACK_TIMEOUT,
        cancel_sent,
        reset_sent: false,
    });
}

/// 7.6.4.5/3.2: порядок проходов и лимит обычных материалов. При
/// max_parallel=1 проходы чередуются, чтобы Raster не голодал; при этом
/// raster pass выполняется даже после заполнения normal limit.
fn schedule_plan(
    raster_waiting: bool,
    max_parallel: usize,
    raster_turn: &mut bool
) -> (usize, [bool; 2]) {
    let normal_limit = if raster_waiting {
        max_parallel.saturating_sub(1).max(1)
    } else {
        max_parallel
    };
    let order = if max_parallel <= 1 && raster_waiting {
        let order = if *raster_turn { [true, false] } else { [false, true] };
        *raster_turn = !*raster_turn;
        order
    } else {
        [false, true]
    };
    (normal_limit, order)
}

struct Manager {
    rx: Receiver<Input>,
    tx: InputSender,
    snapshot: Arc<Mutex<Snapshot>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    materials: Vec<Material>,
    raster_tasks: Vec<RasterSource>,
    agents: HashMap<String, AgentConn>,
    offline_known: HashMap<String, KnownAgent>,
    next_transfer: u64,
    max_parallel: usize,
    bandwidth: Arc<BandwidthLimiter>,
    raster_turn: bool,
    hash_tx: Option<SyncSender<HashJob>>,
    hash_join: Option<std::thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    workers: SharedWorkerRetirement,
    worker_saturated: bool,
}

impl Manager {
    fn run(mut self) {
        let (hash_tx, hash_rx) = sync_channel::<HashJob>(SYNC_HASH_QUEUE);
        let (hash_out, hash_events) = sync_channel::<HashDone>(SYNC_HASH_QUEUE);
        let stop = self.stop.clone();
        self.hash_join = std::thread::Builder::new()
            .name("fleet-hash".into())
            .spawn(move || hash_worker(hash_rx, hash_out, stop))
            .ok();
        self.hash_tx = Some(hash_tx);
        loop {
            if self.stop.load(Ordering::SeqCst) {
                break;
            }
            let input = match self.tx.next_critical() {
                Some(input) => Ok(input),
                None => self.rx.recv_timeout(TICK),
            };
            match input {
                Ok(Input::Stop) => break,
                Ok(Input::SetMaterialsWithGenerations {
                    materials,
                    generations,
                }) => self.set_materials(materials, generations),
                Ok(Input::SetRasterTasks(tasks)) => self.set_raster_tasks(tasks),
                Ok(Input::RecheckRaster { agent_id, material_key, profile, export_version, slide }) => {
                    self.recheck_raster(&agent_id, &material_key, &profile, export_version, slide);
                }
                Ok(Input::AgentOnline { agent_id, session_id, file_transfer, raster_slides, resume_transfer, io }) => {
                    self.agent_online(agent_id, session_id, file_transfer, raster_slides, resume_transfer, io);
                }
                Ok(Input::AgentOffline { agent_id, session_id }) => self.agent_offline(&agent_id, session_id),
                Ok(Input::AgentRemoved { agent_id }) => self.agent_removed(&agent_id),
                Ok(Input::Response { agent_id, session_id, response }) => {
                    self.response(&agent_id, session_id, response);
                }
                Ok(Input::LocalFail { agent_id, session_id, transfer_id, reason }) => {
                    self.local_fail(&agent_id, session_id, transfer_id, &reason);
                }
                Ok(Input::SourceChanged { agent_id, session_id, transfer_id, key }) => {
                    self.source_changed(&agent_id, session_id, transfer_id, &key);
                }
                Ok(Input::WorkerFinished { agent_id, session_id, transfer_id }) => {
                    self.worker_finished(&agent_id, session_id, transfer_id);
                }
                Ok(Input::Progress { agent_id, transfer_id, sent }) => {
                    self.progress(&agent_id, transfer_id, sent);
                }
                Ok(Input::Retry) => self.retry(),
                Ok(Input::SetNetworkLimits { max_parallel, rate_mbit }) => {
                    self.max_parallel = usize::from(max_parallel.clamp(1, MAX_ACTIVE_TRANSFERS as u8));
                    self.bandwidth
                        .set_rate(u64::from(rate_mbit).saturating_mul(1_000_000) / 8);
                    presentator_diagnostics::jlog!(
                        "[FileSync] LIMITS parallel={} rate_mbit={rate_mbit}",
                        self.max_parallel
                    );
                    self.publish(true);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
            self.fail_critical_delivery_overflow();
            while let Ok(done) = hash_events.try_recv() {
                self.hash_done(done);
            }
            self.expire();
            self.expire_cancels();
            self.schedule();
            self.publish(false);
        }
        self.stop.store(true, Ordering::SeqCst);
        for agent in self.agents.values_mut() {
            if let Some(active) = agent.active.take() {
                request_cancel(agent, active.transfer_id, "синхронизация остановлена");
                halt_active(&self.workers, active);
            }
        }
        drop(self.hash_tx.take());
        if let Some(hash) = self.hash_join.take() {
            self.workers
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .hash = Some(hash);
        }
        self.publish(true);
        presentator_diagnostics::jlog!("[FileSync] STOP");
    }

    fn fail_critical_delivery_overflow(&mut self) {
        let (overflow, overflow_all) = self.tx.take_delivery_overflow();
        if overflow.is_empty() && !overflow_all {
            return;
        }
        let identities = if overflow_all {
            self.agents
                .iter()
                .map(|(agent_id, agent)| DeliveryOverflow {
                    agent_id: agent_id.clone(),
                    session_id: agent.session_id,
                    transfer_id: None,
                })
                .collect::<Vec<_>>()
        } else {
            overflow.into_iter().collect::<Vec<_>>()
        };
        for identity in identities {
            if identity.session_id == 0 {
                self.agent_removed(&identity.agent_id);
                continue;
            }
            let Some(agent) = self.agents.get(&identity.agent_id) else { continue };
            if agent.session_id != identity.session_id {
                continue;
            }
            let active_matches = agent.active.as_ref().is_some_and(|active| {
                identity
                    .transfer_id
                    .is_none_or(|transfer_id| active.transfer_id == transfer_id)
            });
            let cancel_matches = agent.cancelling.as_ref().is_some_and(|cancel| {
                identity
                    .transfer_id
                    .is_none_or(|transfer_id| cancel.transfer_id == transfer_id)
            });
            if identity.transfer_id.is_some() && !active_matches && !cancel_matches {
                continue;
            }
            presentator_diagnostics::jlog_critical!(
                "[FileSync] CRITICAL_DELIVERY_UNCONFIRMED agent={} session={} transfer={:?}",
                identity.agent_id,
                identity.session_id,
                identity.transfer_id
            );
            if active_matches {
                if let Some(transfer_id) = identity.transfer_id {
                    self.local_fail(
                        &identity.agent_id,
                        identity.session_id,
                        transfer_id,
                        "критический результат Sync не доставлен; исход не подтверждён",
                    );
                }
            }
            if let Some(agent) = self.agents.get_mut(&identity.agent_id) {
                if agent.cancelling.as_ref().is_some_and(|cancel| {
                    identity
                        .transfer_id
                        .is_none_or(|transfer_id| cancel.transfer_id == transfer_id)
                }) {
                    agent.cancelling = None;
                }
                match agent.io.reset.try_send(()) {
                    Ok(()) | Err(tokio::sync::mpsc::error::TrySendError::Full(())) => {
                        presentator_diagnostics::jlog_critical!(
                            "[FileSync] SESSION_RESET_SCHEDULED agent={} session={}",
                            identity.agent_id,
                            identity.session_id
                        );
                    }
                    Err(tokio::sync::mpsc::error::TrySendError::Closed(())) => {
                        presentator_diagnostics::jlog_critical!(
                            "[FileSync] SESSION_ALREADY_DISCONNECTED agent={} session={}",
                            identity.agent_id,
                            identity.session_id
                        );
                    }
                }
            }
            self.agent_offline(&identity.agent_id, identity.session_id);
        }
        self.publish(true);
    }

    fn set_materials(
        &mut self,
        sources: Vec<MaterialSource>,
        generations: HashMap<String, u64>,
    ) {
        let prior_shas: Vec<String> = self
            .materials
            .iter()
            .filter_map(|m| m.sha.clone())
            .collect();
        let mut old: HashMap<String, Material> = std::mem::take(&mut self.materials)
            .into_iter()
            .map(|m| (m.key.clone(), m))
            .collect();
        let mut next = Vec::with_capacity(sources.len());
        for src in sources {
            let prior = old.remove(&src.key);
            let generation = generations.get(&src.key).copied().unwrap_or(0);
            let mut m = match prior {
                Some(mut m) if m.path == src.path => {
                    m.name = src.name;
                    // Новое поколение инвалидирует прежний SHA и незавершённый
                    // hash: результат старого запроса не должен применяться к
                    // повторной публикации того же пути.
                    if m.generation != generation {
                        m.generation = generation;
                        m.hash_token = m.hash_token.wrapping_add(1).max(1);
                        m.sha = None;
                        m.hashing = false;
                        m.local_error = None;
                    }
                    m
                }
                Some(_) | None => Material {
                    key: src.key,
                    name: src.name,
                    path: src.path,
                    generation,
                    hash_token: 0,
                    sha: None,
                    size: 0,
                    mtime_ms: 0,
                    hashing: false,
                    local_error: None,
                },
            };
            // Источник мог измениться, пока материал лежал в списке.
            let (size, mtime) = meta(&m.path);
            if m.sha.is_some() && (size != m.size || mtime != m.mtime_ms) {
                m.sha = None;
                m.local_error = None;
            }
            next.push(m);
        }
        self.materials = next;
        // Удалённые ключи и заменённые источники: отменяем только те sha,
        // на которые больше никто не ссылается.
        let used: HashSet<String> = self.materials.iter().filter_map(|m| m.sha.clone()).collect();
        let removed: Vec<String> = prior_shas.into_iter().filter(|s| !used.contains(s)).collect();
        for sha in removed {
            self.cancel_sha(&sha, "материал удалён из списка");
            self.forget_known_sha(&sha);
            for a in self.agents.values_mut() {
                a.files.remove(&sha);
            }
        }
        self.hash_pending_materials();
        self.publish(true);
    }

    fn recheck_raster(
        &mut self,
        agent_id: &str,
        material_key: &str,
        profile: &str,
        export_version: u32,
        slide: u32,
    ) {
        let Some(task) = self.raster_tasks.iter().find(|task| {
            task.material_key == material_key
                && task.metadata.profile == profile
                && task.metadata.export_version == export_version
                && task.metadata.slide == slide
        }) else {
            return;
        };
        let key = task.key.clone();
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.active.as_ref().is_some_and(|active| active.key == key) {
            return;
        }
        if let Some(state) = agent.raster_files.get_mut(&key) {
            state.state = FileState::Unknown;
        }
        presentator_diagnostics::jlog!(
            "[FileSync] RASTER_RECHECK agent={agent_id} material={material_key} slide={slide} profile={profile} v{export_version}"
        );
        self.publish(true);
    }

    fn set_raster_tasks(&mut self, tasks: Vec<RasterSource>) {
        let desired: HashMap<String, RasterSlideMetadata> = tasks
            .iter()
            .map(|task| (task.key.clone(), task.metadata.clone()))
            .collect();
        let removed: Vec<String> = self
            .raster_tasks
            .iter()
            .filter(|task| desired.get(&task.key) != Some(&task.metadata))
            .map(|task| task.key.clone())
            .collect();
        self.raster_tasks = tasks;
        for agent in self.agents.values_mut() {
            agent.raster_files.retain(|key, state| {
                desired.get(key) == Some(&state.metadata)
            });
            let stale_active = agent.active.as_ref().is_some_and(|active| {
                active.raster.as_ref().is_some_and(|metadata| {
                    desired.get(&active.key) != Some(metadata)
                })
            });
            if stale_active {
                let active = agent.active.take().expect("active checked");
                request_cancel(agent, active.transfer_id, "Raster-задание устарело");
                halt_active(&self.workers, active);
            }
        }
        for key in removed {
            presentator_diagnostics::jlog!("[FileSync] RASTER_CANCEL key={key}");
        }
        self.publish(true);
    }

    fn hash_pending_materials(&mut self) {
        for m in self.materials.iter_mut() {
            if m.sha.is_some() || m.hashing || m.local_error.is_some() {
                continue;
            }
            let Some(tx) = &self.hash_tx else { continue };
            let (size, mtime) = meta(&m.path);
            if size > MAX_FILE_BYTES {
                m.local_error = Some(format!(
                    "файл больше допустимых {} ГиБ",
                    MAX_FILE_BYTES / (1024 * 1024 * 1024)
                ));
                continue;
            }
            if tx.try_send(HashJob {
                key: m.key.clone(),
                path: m.path.clone(),
                generation: m.generation,
                token: m.hash_token,
                attempts: 0,
            }).is_ok() {
                m.hashing = true;
                m.size = size;
                m.mtime_ms = mtime;
            }
        }
        self.publish(false);
    }

    fn hash_done(&mut self, done: HashDone) {
        let Some(idx) = self
            .materials
            .iter()
            .position(|m| m.key == done.key && m.path == done.path)
        else {
            return;
        };
        if self.materials[idx].hash_token != done.token {
            presentator_diagnostics::jlog!(
                "[FileSync] HASH_STALE key={} request_generation={} current_generation={}",
                done.key,
                done.generation,
                self.materials[idx].generation
            );
            return;
        }
        let mut old_sha = None;
        let mut new_sha = None;
        {
            let m = &mut self.materials[idx];
            m.hashing = false;
            match done.result {
                Ok((sha, size, mtime)) if done.mtime_before == mtime => {
                    if m.sha.as_deref() != Some(sha.as_str()) {
                        old_sha = m.sha.replace(sha.clone());
                    }
                    m.size = size;
                    m.mtime_ms = mtime;
                    m.local_error = None;
                    new_sha = Some(sha.clone());
                    presentator_diagnostics::jlog!("[FileSync] HASH key={} size={} sha={}", m.key, size, &sha[..sha.len().min(12)]);
                }
                Ok(_) => {
                    // Файл менялся во время хеширования — повторим один раз.
                    if done.attempts < 1 {
                        if let Some(tx) = &self.hash_tx {
                            if tx.try_send(HashJob {
                                key: m.key.clone(),
                                path: m.path.clone(),
                                generation: m.generation,
                                token: m.hash_token,
                                attempts: done.attempts + 1,
                            }).is_ok() {
                                m.hashing = true;
                            }
                        }
                    } else {
                        m.local_error = Some("файл меняется во время подготовки".into());
                    }
                }
                Err(e) => {
                    presentator_diagnostics::jlog!("[FileSync] HASH_FAIL key={} reason={e}", m.key);
                    m.local_error = Some(e);
                    m.sha = None;
                }
            }
        }
        if let Some(old) = old_sha {
            let used = self.materials.iter().any(|m| m.sha.as_deref() == Some(old.as_str()));
            if !used {
                self.cancel_sha(&old, "содержимое файла изменилось");
                self.forget_known_sha(&old);
                for a in self.agents.values_mut() {
                    a.files.remove(&old);
                }
            }
        }
        if let Some(sha) = new_sha {
            for a in self.agents.values_mut() {
                a.files.remove(&sha);
            }
        }
        self.publish(true);
    }

    fn agent_online(&mut self, agent_id: String, session_id: u64, file_transfer: bool, raster_slides: bool, resume_transfer: bool, io: SessionIo) {
        // Перед сверкой кэша нового Agent проверяем актуальность источников:
        // старый Cached не должен относиться к уже изменённому файлу.
        self.refresh_materials();
        // Повторная регистрация того же AgentId не должна оставлять worker
        // прошлой сессии: новый сеанс всегда сверяет кэш заново. Подтверждённое
        // ранее наличие объекта сохраняется отдельно от сессии.
        let mut known = HashSet::new();
        if let Some(old) = self.agents.remove(&agent_id) {
            known.extend(old.known);
            if let Some(active) = old.active {
                halt_active(&self.workers, active);
            }
        }
        if let Some(previous) = self.offline_known.remove(&agent_id) {
            known.extend(previous.files);
        }
        self.agents.insert(agent_id, AgentConn {
            session_id,
            capable: file_transfer,
            raster_capable: file_transfer && raster_slides,
            resume_capable: file_transfer && resume_transfer,
            io,
            files: HashMap::new(),
            known,
            raster_files: HashMap::new(),
            active: None,
            cancelling: None,
        });
        self.publish(true);
    }

    fn agent_offline(&mut self, agent_id: &str, session_id: u64) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.session_id != session_id {
            return;
        }
        if let Some(active) = agent.active.take() {
            halt_active(&self.workers, active);
        }
        let agent = self.agents.remove(agent_id).expect("agent checked");
        if agent.capable || agent.raster_capable {
            let entry = self.offline_known.entry(agent_id.to_string()).or_insert_with(|| KnownAgent {
                capable: false,
                raster_capable: false,
                files: HashSet::new()
            });
            entry.capable |= agent.capable;
            entry.raster_capable |= agent.raster_capable;
            entry.files.extend(agent.known);
        }
        self.publish(true);
    }

    fn agent_removed(&mut self, agent_id: &str) {
        self.offline_known.remove(agent_id);
        if let Some(agent) = self.agents.remove(agent_id) {
            if let Some(active) = agent.active {
                halt_active(&self.workers, active);
            }
        }
        self.publish(true);
    }

    fn forget_known_sha(&mut self, sha: &str) {
        for agent in self.agents.values_mut() {
            agent.known.remove(sha);
        }
        for agent in self.offline_known.values_mut() {
            agent.files.remove(sha);
        }
    }

    fn response(&mut self, agent_id: &str, session_id: u64, response: TransferResponse) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.session_id != session_id {
            return;
        }
        // Подтверждение освобождения после отмены: Agent присылает FileFailed
        // (в том числе для отменённого pending_finish), реже — запоздавший
        // FileReady. Ресурсы освобождены, следующую передачу можно планировать.
        let cancel_ack = match &response {
            TransferResponse::Failed { transfer_id, .. } | TransferResponse::Ready { transfer_id, .. } => {
                agent.cancelling.as_ref().is_some_and(|c| c.transfer_id == *transfer_id)
            }
            _ => false,
        };
        if cancel_ack {
            let id = agent.cancelling.as_ref().map(|c| c.transfer_id).unwrap_or(0);
            agent.cancelling = None;
            presentator_diagnostics::jlog!("[FileSync] CANCEL_ACK agent={agent_id} transfer={id}");
            self.publish(true);
            return;
        }
        let Some(mut active) = agent.active.take() else { return };
        let tid = active.transfer_id;
        let sha = active.sha.clone();
        let key = active.key.clone();
        let raster = active.raster.clone();
        let path = active.path.clone();
        let source_current = || {
            if let Some(metadata) = &raster {
                raster_source_current(&self.raster_tasks, &key, metadata, &path)
            } else {
                material_source_current(&self.materials, &key, &sha)
            }
        };
        let mut stale: Option<(String, String, Option<RasterSlideMetadata>)> = None;
        match response {
            TransferResponse::OfferResult { transfer_id, result } if transfer_id == tid => match result {
                FileOfferResult::Cached => {
                    halt_active(&self.workers, active);
                    if source_current() {
                        agent.known.insert(sha.clone());
                        record_active_result(agent, key, sha.clone(), raster, FileState::Ready);
                        presentator_diagnostics::jlog!("[FileSync] CACHED agent={agent_id} sha={}", &sha[..sha.len().min(12)]);
                    } else {
                        stale = Some((key.clone(), sha.clone(), raster.clone()));
                    }
                }
                FileOfferResult::NeedUpload => {
                    // Agent явно сообщил, что проверенного объекта нет:
                    // историческое подтверждение больше не действительно.
                    agent.known.remove(&sha);
                    active.phase = Phase::Uploading;
                    active.deadline = Instant::now() + TRANSFER_TIMEOUT;
                    let _ = active.decision.send(Decision::Upload);
                    agent.active = Some(active);
                    self.publish(true);
                    return;
                }
                FileOfferResult::Resume { offset } => {
                    let valid = agent.resume_capable && offset > 0 && offset <= active.size;
                    if !valid {
                        halt_active(&self.workers, active);
                        record_active_result(
                            agent,
                            key,
                            sha,
                            raster,
                            FileState::Failed("некорректное смещение докачки".into())
                        );
                    } else {
                        active.resume_from = offset;
                        active.percent = offset
                            .saturating_mul(100)
                            .checked_div(active.size.max(1))
                            .unwrap_or(0)
                            .min(99) as u8;
                        active.phase = Phase::Uploading;
                        active.deadline = Instant::now() + TRANSFER_TIMEOUT;
                        let _ = active.decision.send(Decision::Resume(offset));
                        agent.active = Some(active);
                        self.publish(true);
                        return;
                    }
                }
                FileOfferResult::Rejected(reason) => {
                    halt_active(&self.workers, active);
                    record_active_result(agent, key, sha, raster, FileState::Failed(reason));
                }
            },
            TransferResponse::Ready { transfer_id, sha256 } if transfer_id == tid => {
                halt_active(&self.workers, active);
                if !source_current() {
                    stale = Some((key.clone(), sha.clone(), raster.clone()));
                } else if sha256.eq_ignore_ascii_case(&sha) {
                    agent.known.insert(sha.clone());
                    record_active_result(agent, key, sha.clone(), raster, FileState::Ready);
                    presentator_diagnostics::jlog!("[FileSync] READY agent={agent_id} sha={}", &sha[..sha.len().min(12)]);
                } else {
                    record_active_result(
                        agent,
                        key,
                        sha,
                        raster,
                        FileState::Failed("неверный SHA-256 в подтверждении".into()),
                    );
                }
            }
            TransferResponse::Failed { transfer_id, reason } if transfer_id == tid => {
                halt_active(&self.workers, active);
                record_active_result(agent, key, sha.clone(), raster, FileState::Failed(reason.clone()));
                presentator_diagnostics::jlog!("[FileSync] FAILED agent={agent_id} sha={} reason={reason}", &sha[..sha.len().min(12)]);
            }
            _ => {
                agent.active = Some(active);
                return;
            }
        }
        if let Some((key, sha, raster)) = stale {
            if let Some(metadata) = raster {
                record_active_result(
                    agent,
                    key,
                    sha,
                    Some(metadata),
                    FileState::Failed("источник Raster изменился".into()),
                );
                self.publish(true);
            } else {
                self.invalidate_stale_source(&key, &sha);
            }
            return;
        }
        self.publish(true);
    }

    /// Источник изменился уже после проверки в worker. Снимаем старый SHA-256
    /// и запускаем повторное хеширование; другие Agent получат новый объект.
    fn invalidate_stale_source(&mut self, key: &str, old_sha: &str) {
        if let Some(m) = self.materials.iter_mut().find(|m| m.key == key) {
            if m.sha.as_deref() == Some(old_sha) {
                m.sha = None;
                m.hashing = false;
                m.local_error = None;
            }
        }
        let used = self.materials.iter().any(|m| m.sha.as_deref() == Some(old_sha));
        if !used {
            self.cancel_sha(old_sha, "исходный файл изменился");
            self.forget_known_sha(old_sha);
            for a in self.agents.values_mut() {
                a.files.remove(old_sha);
            }
        }
        presentator_diagnostics::jlog!("[FileSync] SOURCE_CHANGED key={key}");
        self.hash_pending_materials();
        self.publish(true);
    }

    fn local_fail(&mut self, agent_id: &str, session_id: u64, transfer_id: u64, reason: &str) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.session_id != session_id || agent.active.as_ref().is_none_or(|a| a.transfer_id != transfer_id) {
            return;
        }
        let Some(active) = agent.active.take() else { return };
        let key = active.key.clone();
        let sha = active.sha.clone();
        let raster = active.raster.clone();
        request_cancel(agent, transfer_id, "ошибка Controller при передаче");
        halt_active(&self.workers, active);
        record_active_result(agent, key, sha, raster, FileState::Failed(reason.into()));
        presentator_diagnostics::jlog!("[FileSync] LOCAL_FAIL agent={agent_id} reason={reason}");
        self.publish(true);
    }

    fn source_changed(&mut self, agent_id: &str, session_id: u64, transfer_id: u64, key: &str) {
        let (old_sha, raster) = {
            let Some(agent) = self.agents.get_mut(agent_id) else { return };
            if agent.session_id != session_id || agent.active.as_ref().is_none_or(|a| a.transfer_id != transfer_id) {
                return;
            }
            let Some(active) = agent.active.take() else { return };
            let old_sha = active.sha.clone();
            let raster = active.raster.clone();
            request_cancel(agent, transfer_id, "исходный файл изменился");
            halt_active(&self.workers, active);
            if let Some(metadata) = raster.clone() {
                record_active_result(
                    agent,
                    key.to_string(),
                    old_sha.clone(),
                    Some(metadata),
                    FileState::Failed("источник Raster изменился".into()),
                );
            }
            (old_sha, raster)
        };
        if raster.is_none() {
            if let Some(m) = self.materials.iter_mut().find(|m| m.key == key) {
                m.sha = None;
                m.hashing = false;
                m.local_error = None;
            }
            let still_used = self.materials.iter().any(|m| m.sha.as_deref() == Some(old_sha.as_str()));
            if !still_used {
                self.cancel_sha(&old_sha, "содержимое файла изменилось");
                self.forget_known_sha(&old_sha);
                for a in self.agents.values_mut() {
                    a.files.remove(&old_sha);
                }
            }
            self.hash_pending_materials();
        }
        presentator_diagnostics::jlog!("[FileSync] SOURCE_CHANGED key={key}");
        self.publish(true);
    }

    fn worker_finished(&mut self, agent_id: &str, session_id: u64, transfer_id: u64) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        if agent.session_id != session_id {
            return;
        }
        if let Some(active) = agent.active.as_mut() {
            if active.transfer_id == transfer_id {
                active.phase = Phase::AwaitingReady;
                active.deadline = Instant::now() + TRANSFER_TIMEOUT;
            }
        }
    }

    fn progress(&mut self, agent_id: &str, transfer_id: u64, sent: u64) {
        let Some(agent) = self.agents.get_mut(agent_id) else { return };
        let Some(active) = agent.active.as_mut() else { return };
        if active.transfer_id != transfer_id {
            return;
        }
        let total = active.size;
        if total > 0 {
            active.percent = sent
                .min(total)
                .saturating_mul(100)
                .checked_div(total)
                .unwrap_or(100)
                .min(100) as u8;
        }
        // Идёт реальный прогресс — продлеваем сессию, не увеличивая общий
        // inactivity timeout соединения.
        active.deadline = Instant::now() + TRANSFER_TIMEOUT;
        self.publish(false);
    }

    /// Актуализировать размер/mtime всех источников. Вызывается перед
    /// подключением нового Agent и перед повторной отправкой; постоянного
    /// watcher нет. Изменённый источник теряет старый SHA-256 и хешируется
    /// заново, а его прежние передачи/готовность снимаются.
    fn refresh_materials(&mut self) {
        let mut old_shas = Vec::new();
        for m in &mut self.materials {
            let (size, mtime) = meta(&m.path);
            if m.sha.is_some() && (size != m.size || mtime != m.mtime_ms) {
                if let Some(old) = m.sha.take() {
                    old_shas.push(old);
                }
                m.local_error = None;
            }
        }
        for old in old_shas {
            let used = self.materials.iter().any(|m| m.sha.as_deref() == Some(old.as_str()));
            if !used {
                self.cancel_sha(&old, "исходный файл изменился");
                self.forget_known_sha(&old);
                for a in self.agents.values_mut() {
                    a.files.remove(&old);
                }
            }
        }
        self.hash_pending_materials();
        self.publish(true);
    }

    fn retry(&mut self) {
        // Сначала проверяем источник: старый SHA-256 не должен считаться
        // актуальным для изменившегося файла.
        self.refresh_materials();
        for agent in self.agents.values_mut() {
            if !agent.capable {
                continue;
            }
            // Ошибочные задания занятого Agent тоже переводим в ожидание:
            // текущую корректную передачу не отменяем, дубликат не создаём.
            let keys: Vec<String> = agent
                .files
                .iter()
                .filter(|(_, s)| matches!(s, FileState::Failed(_)))
                .map(|(k, _)| k.clone())
                .collect();
            for sha in keys {
                agent.files.insert(sha, FileState::Unknown);
            }
            for state in agent.raster_files.values_mut() {
                if matches!(state.state, FileState::Failed(_)) {
                    state.state = FileState::Unknown;
                }
            }
        }
        for m in self.materials.iter_mut() {
            if m.local_error.take().is_some() {
                m.sha = None;
                // Retry инвалидирует прежний hash request и освобождает слот:
                // иначе старый in-flight job не даст запустить новый.
                m.hashing = false;
                m.hash_token = m.hash_token.wrapping_add(1).max(1);
            }
        }
        self.hash_pending_materials();
        self.publish(true);
    }

    fn expire_cancels(&mut self) {
        let mut disconnected = Vec::new();
        let now = Instant::now();
        for (agent_id, agent) in self.agents.iter_mut() {
            let Some(cancel) = agent.cancelling.as_mut() else { continue };
            if !cancel.cancel_sent && now < cancel.deadline {
                match agent.io.cancel.try_send(CancelRequest {
                    transfer_id: cancel.transfer_id,
                    reason: cancel.reason.clone(),
                }) {
                    Ok(()) => {
                        cancel.cancel_sent = true;
                        presentator_diagnostics::queue::register(
                            "fleet.sync.cancel",
                            SYNC_CANCEL_QUEUE,
                        )
                        .enqueued();
                    }
                    Err(_) => {
                        presentator_diagnostics::queue::register(
                            "fleet.sync.cancel",
                            SYNC_CANCEL_QUEUE,
                        )
                        .rejected();
                    }
                }
            }
            if cancel.reset_sent || now < cancel.deadline {
                continue;
            }

            presentator_diagnostics::jlog!(
                "[FileSync] CANCEL_ACK_TIMEOUT agent={agent_id} transfer={} — сброс сессии",
                cancel.transfer_id
            );
            match agent.io.reset.try_send(()) {
                Ok(()) | Err(tokio::sync::mpsc::error::TrySendError::Full(())) => {
                    // Канал создан для этой конкретной session и имеет ёмкость 1.
                    // Уже поставленный Reset выполняет то же идемпотентное закрытие
                    // session, поэтому Full является доказанным эквивалентом.
                    cancel.reset_sent = true;
                }
                Err(tokio::sync::mpsc::error::TrySendError::Closed(())) => {
                    disconnected.push((agent_id.clone(), agent.session_id));
                }
            }
        }
        for (agent_id, session_id) in disconnected {
            self.agent_offline(&agent_id, session_id);
        }
    }

    fn expire(&mut self) {
        let now = Instant::now();
        for agent in self.agents.values_mut() {
            let expired = agent.active.as_ref().is_some_and(|a| now >= a.deadline);
            if !expired {
                continue;
            }
            let Some(active) = agent.active.take() else { continue };
            let key = active.key.clone();
            let sha = active.sha.clone();
            let raster = active.raster.clone();
            request_cancel(agent, active.transfer_id, "тайм-аут передачи");
            halt_active(&self.workers, active);
            record_active_result(
                agent,
                key,
                sha,
                raster,
                FileState::Failed("тайм-аут передачи".into()),
            );
        }
    }

    fn cancel_sha(&mut self, sha: &str, reason: &str) {
        for agent in self.agents.values_mut() {
            let Some(active) = agent.active.take() else { continue };
            if active.sha != sha || active.raster.is_some() {
                agent.active = Some(active);
                continue;
            }
            request_cancel(agent, active.transfer_id, reason);
            halt_active(&self.workers, active);
        }
    }

    fn reap_workers(&mut self) {
        let mut finished = Vec::new();
        {
            let mut workers = self
                .workers
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            for _ in 0..workers.transfers.len() {
                let worker = workers.transfers.pop_front().expect("length checked");
                if worker.thread.is_finished() {
                    finished.push(worker);
                } else {
                    workers.transfers.push_back(worker);
                }
            }
        }
        for worker in finished {
            if worker.thread.join().is_err() {
                presentator_diagnostics::jlog_critical!(
                    "[FileSync] WORKER_PANIC transfer={}",
                    worker.transfer_id
                );
            } else {
                presentator_diagnostics::jlog!(
                    "[FileSync] WORKER_RETIRED transfer={}",
                    worker.transfer_id
                );
            }
        }
    }

    fn schedule(&mut self) {
        self.reap_workers();
        let retiring = self
            .workers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .transfers
            .len();
        let occupied = self.agents.values().filter(|agent| agent.active.is_some()).count()
            + retiring;
        if retiring > 0 && occupied >= self.max_parallel {
            if !self.worker_saturated {
                presentator_diagnostics::jlog_critical!(
                    "[FileSync] WORKER_BUDGET_EXHAUSTED occupied={occupied} retiring={retiring} limit={}",
                    self.max_parallel
                );
            }
            self.worker_saturated = true;
        } else {
            self.worker_saturated = false;
        }
        let mut active_count = occupied;
        let mut agent_ids: Vec<String> = self.agents.keys().cloned().collect();
        agent_ids.sort();
        // Обычные материалы не занимают последний слот, если есть Raster-задачи:
        // это не позволяет потоку PNG голодать. Raster использует все слоты.
        let raster_waiting = self.agents.iter().any(|(agent_id, agent)| {
            agent.raster_capable
                && self.raster_tasks.iter().any(|task| {
                    task.targets
                        .as_ref()
                        .is_none_or(|targets| targets.contains(agent_id.as_str()))
                        && matches!(
                            agent.raster_files.get(&task.key),
                            None | Some(RasterFileState { state: FileState::Unknown, .. })
                        )
                })
        });
        let (normal_limit, order) =
            schedule_plan(raster_waiting, self.max_parallel, &mut self.raster_turn);
        for raster_pass in order {
            let limit = if raster_pass { self.max_parallel } else { normal_limit };
            if active_count >= limit {
                if raster_pass {
                    break;
                }
                continue;
            }
            for agent_id in &agent_ids {
                if active_count >= limit {
                    break;
                }
                let Some(agent) = self.agents.get(agent_id) else { continue };
                if agent.active.is_some() || agent.cancelling.is_some() {
                    continue;
                }
                let candidate = if !raster_pass {
                    if !agent.capable {
                        continue;
                    }
                    self.materials
                        .iter()
                        .filter(|material| material.sha.is_some())
                        .find(|material| {
                            matches!(
                                agent.files.get(material.sha.as_deref().expect("checked")),
                                None | Some(FileState::Unknown)
                            )
                        })
                        .map(|material| TransferCandidate {
                            key: material.key.clone(),
                            name: material.name.clone(),
                            path: material.path.clone(),
                            size: material.size,
                            mtime_ms: material.mtime_ms,
                            sha: material.sha.clone().expect("checked"),
                            raster: None,

                        })
                } else {
                    if !agent.raster_capable {
                        continue;
                    }
                    let mut tasks: Vec<&RasterSource> = self
                        .raster_tasks
                        .iter()
                        .filter(|task| {
                            task.targets.as_ref().is_none_or(|targets| targets.contains(agent_id))
                                && matches!(
                                    agent.raster_files.get(&task.key),
                                    None | Some(RasterFileState { state: FileState::Unknown, .. })
                                )
                        })
                        .collect();
                    tasks.sort_by_key(|task| (task.priority, task.metadata.slide, task.key.clone()));
                    tasks.first().map(|task| TransferCandidate {
                        key: task.key.clone(),
                        name: task.name.clone(),
                        path: task.path.clone(),
                        size: task.metadata.image_size,
                        mtime_ms: task.mtime_ms,
                        sha: task.metadata.image_sha256.clone(),
                        raster: Some(task.metadata.clone()),

                    })
                };
                let Some(candidate) = candidate else { continue };
                let agent = self.agents.get_mut(agent_id).expect("agent exists");
                Self::start_candidate(
                    &self.tx,
                    &mut self.next_transfer,
                    agent_id,
                    agent,
                    candidate,
                    self.bandwidth.clone(),
                );
                active_count += 1;
            }
        }
    }

    fn start_candidate(
        sync: &InputSender,
        next_transfer: &mut u64,
        agent_id: &str,
        agent: &mut AgentConn,
        candidate: TransferCandidate,
        bandwidth: Arc<BandwidthLimiter>,
    ) {
        let transfer_id = *next_transfer;
        *next_transfer = next_transfer.saturating_add(1);
        let (decision_tx, decision_rx) = channel::<Decision>();
        let cancel = Arc::new(AtomicBool::new(false));
        let tx = sync.clone();
        let io = agent.io.clone();
        let meta = FileMeta {
            sha256: candidate.sha.clone(),
            size: candidate.size,
            name: candidate.name.clone(),
        };
        let path = candidate.path.clone();
        let cancel2 = cancel.clone();
        let agent2 = agent_id.to_string();
        let key2 = candidate.key.clone();
        let raster = candidate.raster.clone();
        let worker_raster = raster.clone();
        let thread = std::thread::Builder::new()
            .name(if raster.is_some() { "raster-send".into() } else { "file-send".into() })
            .spawn(move || {
                transfer_worker(
                    transfer_id,
                    agent2,
                    key2,
                    io,
                    meta,
                    path,
                    candidate.size,
                    candidate.mtime_ms,
                    worker_raster,
                    decision_rx,
                    cancel2,
                    tx,
                    bandwidth,
                )
            })
            .ok();
        if thread.is_none() {
            presentator_diagnostics::jlog_critical!(
                "[FileSync] WORKER_UNAVAILABLE agent={agent_id} transfer={transfer_id}"
            );
            record_active_result(
                agent,
                candidate.key,
                candidate.sha,
                candidate.raster,
                FileState::Failed("файловый worker недоступен".into()),
            );
            return;
        }
        if let Some(metadata) = &raster {
            agent.raster_files.insert(
                candidate.key.clone(),
                RasterFileState { metadata: metadata.clone(), state: FileState::Unknown },
            );
        } else {
            agent.files.insert(candidate.sha.clone(), FileState::Unknown);
        }
        agent.active = Some(Active {
            transfer_id,
            key: candidate.key,
            sha: candidate.sha.clone(),
            size: candidate.size,
            path: candidate.path,
            raster,
            cancel,
            decision: decision_tx,
            deadline: Instant::now() + TRANSFER_TIMEOUT,
            phase: Phase::Offering,
            percent: 0,
            resume_from: 0,
            thread,
        });
        presentator_diagnostics::jlog!(
            "[FileSync] START agent={agent_id} transfer={transfer_id} sha={} raster={}",
            &candidate.sha[..candidate.sha.len().min(12)],
            candidate.raster.is_some()
        );
    }

    fn publish(&mut self, force: bool) {
        let online_capable: Vec<(&String, &AgentConn)> = self
            .agents
            .iter()
            .filter(|(_, agent)| agent.capable)
            .collect();
        let offline_capable: Vec<(&String, &KnownAgent)> = self
            .offline_known
            .iter()
            .filter(|(_, agent)| agent.capable)
            .collect();
        let online_total = online_capable.len();
        let total = online_total + offline_capable.len();
        let unsupported = self.agents.values().filter(|agent| !agent.capable).count();
        let raster_capable_agents = self
            .agents
            .values()
            .filter(|agent| agent.raster_capable)
            .count()
            + self
                .offline_known
                .values()
                .filter(|agent| agent.raster_capable)
                .count();
        let mut files = HashMap::new();
        let mut materials = HashMap::new();
        let mut errors = 0usize;
        let mut error_agents = HashSet::new();
        for m in &self.materials {
            let mut st = FileStatus {
                total,
                online: online_total,
                local_error: m.local_error.is_some(),
                last_error: m.local_error.clone(),
                hashing: m.hashing,
                ..Default::default()
            };
            let mut material = MaterialStatus {
                generation: m.generation,
                ..MaterialStatus::default()
            };
            if m.local_error.is_some() {
                errors += 1;
            }
            if let Some(sha) = &m.sha {
                material.file = Some(FileMeta {
                    sha256: sha.clone(),
                    size: m.size,
                    name: m.name.clone()
                });
                for (agent_id, agent) in &online_capable {
                    let mut agent_status = MaterialAgentStatus {
                        online: true,
                        known: agent.known.contains(sha),
                        ..MaterialAgentStatus::default()
                    };
                    match agent.files.get(sha) {
                        Some(FileState::Ready) => {
                            st.ready += 1;
                            agent_status.ready = true;
                        }
                        Some(FileState::Failed(reason)) => {
                            st.failed += 1;
                            agent_status.error = Some(reason.clone());
                            if st.last_error.is_none() {
                                st.last_error = Some(reason.clone());
                            }
                            errors += 1;
                            error_agents.insert((*agent_id).clone());
                        }
                        _ => {}
                    }
                    if agent_status.known {
                        st.known += 1;
                    }
                    let active = agent.active.as_ref().filter(|active| {
                        active.raster.is_none() && active.key == m.key
                    });
                    if let Some(active) = active {
                        st.active = true;
                        st.percent = active.percent;
                        st.resumed_from = active.resume_from;
                    }
                    if agent_status.known
                        && !agent_status.ready
                        && agent_status.error.is_none()
                        && active.is_none()
                    {
                        st.recheck += 1;
                        agent_status.recheck = true;
                    }
                    material.agents.insert((*agent_id).clone(), agent_status);
                }
                for (agent_id, agent) in &offline_capable {
                    let known = agent.files.contains(sha);
                    if known {
                        st.known += 1;
                    }
                    material.agents.insert(
                        (*agent_id).clone(),
                        MaterialAgentStatus {
                            known,
                            online: false,
                            ..MaterialAgentStatus::default()
                        }
                    );
                }
            }
            files.insert(m.key.clone(), st.clone());
            materials.insert(m.key.clone(), material);
        }

        let mut raster: HashMap<String, RasterMaterialStatus> = HashMap::new();
        for task in &self.raster_tasks {
            let status_key = format!(
                "{}:{}:v{}",
                task.material_key, task.metadata.profile, task.metadata.export_version
            );
            let status = raster.entry(status_key).or_insert_with(|| RasterMaterialStatus {
                material_key: task.material_key.clone(),
                presentation_sha256: task.metadata.presentation_sha256.clone(),
                profile: task.metadata.profile.clone(),
                export_version: task.metadata.export_version,
                total_slides: task.metadata.total_slides,
                agents: HashMap::new(),
            });
            for (agent_id, agent) in self.agents.iter().filter(|(agent_id, agent)| {
                agent.raster_capable
                    && task.targets.as_ref().is_none_or(|targets| targets.contains(agent_id.as_str()))
            }) {
                let known = agent.known.contains(&task.metadata.image_sha256);
                let agent_status = status.agents.entry(agent_id.clone()).or_insert_with(|| {
                    RasterAgentStatus {
                        total: status.total_slides as usize,
                        online: true,
                        ..Default::default()
                    }
                });
                agent_status.online = true;
                if known {
                    agent_status.known = agent_status.known.max(1);
                }
                if agent.active.as_ref().is_some_and(|active| active.key == task.key) {
                    agent_status.active = true;
                    agent_status.active_paths.insert(task.path.clone());
                    agent_status.slides.insert(task.metadata.slide, RasterSlideTransferState::Transferring);
                    continue;
                }
                match agent.raster_files.get(&task.key) {
                    Some(RasterFileState { state: FileState::Ready, .. }) => {
                        agent_status.ready += 1;
                        agent_status.slides.insert(task.metadata.slide, RasterSlideTransferState::Ready);
                    }
                    Some(RasterFileState { state: FileState::Failed(reason), .. }) => {
                        agent_status.failed += 1;
                        agent_status.last_error = Some(reason.clone());
                        agent_status.slides.insert(
                            task.metadata.slide,
                            RasterSlideTransferState::Failed(reason.clone()),
                        );
                    }
                    _ => {
                        agent_status.slides.insert(task.metadata.slide, RasterSlideTransferState::Pending);
                    }
                }
            }
            for (agent_id, agent) in self.offline_known.iter().filter(|(agent_id, agent)| {
                agent.raster_capable
                    && task.targets.as_ref().is_none_or(|targets| targets.contains(agent_id.as_str()))
            }) {
                let known = agent.files.contains(&task.metadata.image_sha256);
                if !known {
                    continue;
                }
                let agent_status = status.agents.entry(agent_id.clone()).or_insert_with(|| {
                    RasterAgentStatus {
                        total: status.total_slides as usize,
                        online: false,
                        ..Default::default()
                    }
                });
                agent_status.known = agent_status.known.max(1);
                agent_status.slides.insert(task.metadata.slide, RasterSlideTransferState::Pending);
            }
        }
        let retiring_workers = self
            .workers
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .transfers
            .len();
        let active_workers = self.agents.values().filter(|agent| agent.active.is_some()).count()
            + retiring_workers;
        let next = Snapshot {
            files,
            materials,
            raster,
            errors,
            error_agents: error_agents.len(),
            capable_agents: total,
            online_agents: online_total,
            known_agents: total,
            active_transfers: active_workers,
            retiring_workers,
            worker_budget_exhausted: self.worker_saturated,
            raster_capable_agents,
            unsupported_agents: unsupported,
        };
        let changed = {
            let mut guard = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if *guard == next {
                false
            } else {
                *guard = next;
                true
            }
        };
        if changed || force {
            (self.wake)();
        }
    }
}

trait TransferSource: Read + Seek + Send {}
impl<T: Read + Seek + Send> TransferSource for T {}

#[cfg(test)]
type TestTransferSourceFactory =
    dyn Fn() -> std::io::Result<Box<dyn TransferSource>> + Send + Sync + 'static;
#[cfg(test)]
static TEST_TRANSFER_SOURCE: Mutex<Option<(PathBuf, Arc<TestTransferSourceFactory>)>> =
    Mutex::new(None);

fn open_transfer_source(path: &PathBuf) -> std::io::Result<Box<dyn TransferSource>> {
    #[cfg(test)]
    {
        let factory = TEST_TRANSFER_SOURCE
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
            .and_then(|(blocked_path, factory)| {
                (blocked_path == path).then(|| Arc::clone(factory))
            });
        if let Some(factory) = factory {
            return factory();
        }
    }
    Ok(Box::new(std::fs::File::open(path)?))
}

struct TransferCandidate {
    key: String,
    name: String,
    path: PathBuf,
    size: u64,
    mtime_ms: u64,
    sha: String,
    raster: Option<RasterSlideMetadata>,

}

fn record_active_result(
    agent: &mut AgentConn,
    key: String,
    sha: String,
    raster: Option<RasterSlideMetadata>,
    state: FileState,
) {
    let ready = matches!(state, FileState::Ready);
    if let Some(metadata) = raster {
        agent.raster_files.insert(key, RasterFileState { metadata, state });
        if ready {
            agent.files.insert(sha, FileState::Ready);
        }
    } else {
        agent.files.insert(sha, state);
    }
}

struct HashDone {
    key: String,
    path: PathBuf,
    generation: u64,
    token: u64,
    attempts: u8,
    mtime_before: u64,
    result: Result<(String, u64, u64), String>,
}

fn hash_worker(rx: Receiver<HashJob>, out: SyncSender<HashDone>, stop: Arc<AtomicBool>) {
    while let Ok(job) = rx.recv() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let (_, mtime_before) = meta(&job.path);
        let result = sha256_file_cancellable(&job.path, &stop).map(|sha| {
            let (size, mtime) = meta(&job.path);
            (sha, size, mtime)
        });
        let mut done = Some(HashDone {
            key: job.key,
            path: job.path,
            generation: job.generation,
            token: job.token,
            attempts: job.attempts,
            mtime_before,
            result,
        });
        while !stop.load(Ordering::SeqCst) {
            match out.try_send(done.take().expect("hash result present")) {
                Ok(()) => break,
                Err(std::sync::mpsc::TrySendError::Full(result)) => {
                    done = Some(result);
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break,
            }
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
    }
}

fn meta(path: &PathBuf) -> (u64, u64) {
    let Ok(m) = std::fs::metadata(path) else { return (0, 0) };
    let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
    (m.len(), mtime)
}

fn material_source_current(materials: &[Material], key: &str, sha: &str) -> bool {
    let Some(m) = materials.iter().find(|m| m.key == key) else { return false };
    if m.sha.as_deref() != Some(sha) {
        return false;
    }
    let (size, mtime) = meta(&m.path);
    size == m.size && mtime == m.mtime_ms
}

fn raster_source_current(
    tasks: &[RasterSource],
    key: &str,
    metadata: &RasterSlideMetadata,
    path: &PathBuf,
) -> bool {
    let Some(task) = tasks.iter().find(|task| task.key == key) else { return false };
    if &task.metadata != metadata || &task.path != path || metadata.validate().is_err() {
        return false;
    }
    let (size, mtime) = meta(path);
    size == metadata.image_size && mtime == task.mtime_ms
}

/// Отправить сообщение в ограниченный канал сессии, не блокируясь навсегда:
/// при заполнении проверяем отмену и ждём освобождения слота.
fn send_session<T>(
    tx: &tokio::sync::mpsc::Sender<T>,
    mut msg: T,
    cancel: &AtomicBool,
) -> Result<(), ()> {
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(());
        }
        match tx.try_send(msg) {
            Ok(()) => return Ok(()),
            Err(tokio::sync::mpsc::error::TrySendError::Full(back)) => {
                msg = back;
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => return Err(()),
        }
    }
}

/// Отправить один файл. Блокирующий поток: читает по 32 КиБ и ждёт решения
/// менеджера после FileOffer. Ограничение параллелизма — в менеджере.
#[allow(clippy::too_many_arguments)]
fn transfer_worker(
    transfer_id: u64,
    agent_id: String,
    key: String,
    io: SessionIo,
    file_meta: FileMeta,
    path: PathBuf,
    size: u64,
    mtime_ms: u64,
    raster: Option<RasterSlideMetadata>,
    decision: Receiver<Decision>,
    cancel: Arc<AtomicBool>,
    sync: InputSender,
    bandwidth: Arc<BandwidthLimiter>,
) {
    let offer = ControllerToAgent::FileOffer { transfer_id, file: file_meta, raster };
    if send_session(&io.ctrl, offer, &cancel).is_err() {
        if !cancel.load(Ordering::SeqCst) {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "сессия закрыта".into());
        }
        return;
    }
    let decision = match decision.recv_timeout(OFFER_DECISION_TIMEOUT) {
        Ok(d) => d,
        Err(_) => {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "Agent не ответил на предложение файла".into());
            return;
        }
    };
    let start = match decision {
        Decision::Cancel => return,
        Decision::Upload => 0,
        Decision::Resume(offset) => offset
    };
    if cancel.load(Ordering::SeqCst) {
        return;
    }
    // Проверяем, что источник не изменился между хешированием и отправкой.
    let (now_size, now_mtime) = meta_now(&path);
    if now_size != size || now_mtime != mtime_ms {
        let _ = sync.try_send(Input::SourceChanged {
            agent_id, session_id: io.session_id, transfer_id, key,
        });
        return;
    }
    let mut file = match open_transfer_source(&path) {
        Ok(f) => f,
        Err(e) => {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, format!("источник не открывается: {e}"));
            return;
        }
    };
    if start > 0 {
        use std::io::{Seek, SeekFrom};
        if let Err(error) = file.seek(SeekFrom::Start(start)) {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, format!("некорректное смещение докачки: {error}"));
            return;
        }
    }
    let mut sent = start;
    let mut last_percent = sent
        .saturating_mul(100)
        .checked_div(size.max(1))
        .unwrap_or(0)
        .min(99);
    let mut buf = vec![0u8; CHUNK_BYTES];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        use std::io::Read;
        let limit = chunk_bytes_for(bandwidth.rate_bps.load(Ordering::SeqCst));
        let n = match file.read(&mut buf[..limit]) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, format!("ошибка чтения источника: {e}"));
                return;
            }
        };
        if sent + n as u64 > size {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "источник вырос во время передачи".into());
            return;
        }
        if !bandwidth.wait(n, &cancel) {
            return;
        }
        let frame = encode_chunk(transfer_id, sent, &buf[..n]);
        if send_session(&io.data, SessionData::Chunk(frame), &cancel).is_err() {
            if !cancel.load(Ordering::SeqCst) {
                send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "сессия закрыта во время передачи".into());
            }
            return;
        }
        sent += n as u64;
        #[cfg(any(test, debug_assertions))]
        {
            let delay = TEST_SEND_DELAY_MS.load(Ordering::SeqCst);
            if delay > 0 {
                std::thread::sleep(Duration::from_millis(delay));
            }
        }
        let percent = sent
            .saturating_mul(100)
            .checked_div(size)
            .unwrap_or(99)
            .min(99);
        if percent != last_percent {
            last_percent = percent;
            if sync.try_send(Input::Progress { agent_id: agent_id.clone(), transfer_id, sent }).is_err() {
                presentator_diagnostics::queue::register("fleet.sync.progress", SYNC_INPUT_QUEUE)
                    .coalesced();
            }
        }
    }
    let (now_size, now_mtime) = meta_now(&path);
    if now_size != size || now_mtime != mtime_ms {
        let _ = sync.try_send(Input::SourceChanged {
            agent_id, session_id: io.session_id, transfer_id, key,
        });
        return;
    }
    if send_session(
        &io.data,
        SessionData::Control(ControllerToAgent::FileFinish { transfer_id }),
        &cancel,
    )
    .is_err()
    {
        if !cancel.load(Ordering::SeqCst) {
            send_worker_fail(&sync, &agent_id, io.session_id, transfer_id, "сессия закрыта перед FileFinish".into());
        }
        return;
    }
    let _ = sync.try_send(Input::WorkerFinished {
        agent_id,
        session_id: io.session_id,
        transfer_id,
    });
}

fn meta_now(path: &PathBuf) -> (u64, u64) {
    meta(path)
}

fn send_worker_fail(
    sync: &InputSender,
    agent_id: &str,
    session_id: u64,
    transfer_id: u64,
    reason: String,
) {
    let _ = sync.try_send(Input::LocalFail {
        agent_id: agent_id.to_string(),
        session_id,
        transfer_id,
        reason,
    });
}

#[cfg(test)]
mod tests;


#[cfg(test)]
mod raster_tests {
    use super::*;
    use crate::raster::{RasterSlideMetadata, RASTER_EXPORT_VERSION, RASTER_PROFILE_1920X1080};
    use sha2::{Digest, Sha256};

    fn task(root: &PathBuf, item: u64, slide: u32, data: &[u8], priority: RasterPriority) -> RasterSource {
        let path = root.join(format!("slide-{slide}.png"));
        std::fs::write(&path, data).unwrap();
        let sha = super::super::transfer::hex(&Sha256::digest(data));
        let metadata = RasterSlideMetadata {
            presentation_sha256: "a".repeat(64),
            slide,
            total_slides: 3,
            profile: RASTER_PROFILE_1920X1080.into(),
            export_version: RASTER_EXPORT_VERSION,
            width: 1920,
            height: 1080,
            image_sha256: sha,
            image_size: data.len() as u64,
        };
        RasterSource {
            key: format!("r:i:{item}:s{slide}"),
            material_key: format!("i:{item}"),
            name: format!("slide-{slide}.png"),
            mtime_ms: meta(&path).1,
            path,
            metadata,
            priority,
            targets: None,
        }
    }

    fn online(
        handle: &Handle,
        agent_id: &str,
        session_id: u64,
        raster: bool,
    ) -> (
        tokio::sync::mpsc::Receiver<ControllerToAgent>,
        tokio::sync::mpsc::Receiver<SessionData>,
        tokio::sync::mpsc::Receiver<CancelRequest>,
    ) {
        let (ctrl_tx, ctrl_rx) = tokio::sync::mpsc::channel(16);
        let (data_tx, data_rx) = tokio::sync::mpsc::channel(16);
        let (cancel_tx, cancel_rx) = tokio::sync::mpsc::channel(64);
        let (reset_tx, _reset_rx) = tokio::sync::mpsc::channel(64);
        handle.sender().try_send(Input::AgentOnline {
            agent_id: agent_id.into(),
            session_id,
            file_transfer: true,
            raster_slides: raster,
            resume_transfer: false,
            io: SessionIo {
                ctrl: ctrl_tx,
                data: data_tx,
                cancel: cancel_tx,
                reset: reset_tx,
                session_id,
            },
        }).unwrap();
        (ctrl_rx, data_rx, cancel_rx)
    }

    fn offer(rx: &mut tokio::sync::mpsc::Receiver<ControllerToAgent>) -> (u64, FileMeta, Option<RasterSlideMetadata>) {
        match super::tests::recv_tokio(rx, Duration::from_secs(5)).expect("FileOffer") {
            ControllerToAgent::FileOffer { transfer_id, file, raster } => (transfer_id, file, raster),
            other => panic!("ожидался FileOffer: {other:?}"),
        }
    }

    fn cached(handle: &Handle, agent: &str, session: u64, transfer_id: u64) {
        handle.sender().try_send(Input::Response {
            agent_id: agent.into(),
            session_id: session,
            response: TransferResponse::OfferResult {
                transfer_id,
                result: FileOfferResult::Cached,
            },
        }).unwrap();
    }

    fn wait_slide(handle: &Handle, item: u64, slide: u32) -> RasterSlideTransferState {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let snapshot = handle.snapshot();
            if let Some(state) = snapshot.raster_slide(&format!("i:{item}"), "agent", slide) {
                if matches!(state, RasterSlideTransferState::Ready) {
                    return state.clone();
                }
            }
            assert!(Instant::now() < deadline, "слайд не готов: {:?}", handle.snapshot());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn original_precedes_raster_and_legacy_agent_receives_only_original() {
        let root = super::tests::scratch("raster_capability");
        let original = root.join("deck.pptx");
        std::fs::write(&original, b"original").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: original,
        }]);
        let _ = handle.set_raster_tasks(vec![task(&root, 1, 1, b"png", RasterPriority::Current)]);
        let (mut old_ctrl, _old_data, _old_cancel) = online(&handle, "old", 4, false);
        let (old_id, old_file, old_raster) = offer(&mut old_ctrl);
        assert_eq!(old_file.name, "deck.pptx");
        assert!(old_raster.is_none());
        cached(&handle, "old", 4, old_id);
        assert!(super::tests::recv_tokio(&mut old_ctrl, Duration::from_millis(300)).is_none());

        let (mut ctrl, _data, _cancel) = online(&handle, "agent", 1, true);
        let (original_id, original_file, original_raster) = offer(&mut ctrl);
        assert_eq!(original_file.name, "deck.pptx");
        assert!(original_raster.is_none());
        cached(&handle, "agent", 1, original_id);
        super::tests::wait_ready(&handle, "i:1", 2);
        let (_, png, raster) = offer(&mut ctrl);
        assert_eq!(raster.unwrap().slide, 1);
        assert!(png.name.ends_with(".png"));
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn identical_png_gets_manifest_offer_without_duplicate_binary_transfer() {
        let root = super::tests::scratch("raster_dedup");
        let handle = Handle::start(Arc::new(|| {}));
        let _ = handle.set_raster_tasks(vec![
            task(&root, 1, 1, b"same png", RasterPriority::Other),
            task(&root, 1, 2, b"same png", RasterPriority::Other),
        ]);
        let (mut ctrl, mut data, _cancel) = online(&handle, "agent", 1, true);
        let (first_id, first_file, first) = offer(&mut ctrl);
        assert_eq!(first.unwrap().slide, 1);
        cached(&handle, "agent", 1, first_id);
        wait_slide(&handle, 1, 1);
        let (second_id, second_file, second) = offer(&mut ctrl);
        assert_eq!(second.unwrap().slide, 2);
        assert_eq!(first_file.sha256, second_file.sha256);
        cached(&handle, "agent", 1, second_id);
        wait_slide(&handle, 1, 2);
        assert!(super::tests::recv_tokio(&mut data, Duration::from_millis(300)).is_none());
        assert!(super::tests::recv_tokio(&mut ctrl, Duration::from_millis(300)).is_none());
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn new_current_slide_wins_without_cancelling_active_transfer() {
        let root = super::tests::scratch("raster_priority");
        let handle = Handle::start(Arc::new(|| {}));
        let _ = handle.set_raster_tasks(vec![
            task(&root, 1, 1, b"one", RasterPriority::Other),
            task(&root, 1, 2, b"two", RasterPriority::Other),
            task(&root, 1, 3, b"three", RasterPriority::Current),
        ]);
        let (mut ctrl, _data, mut cancel) = online(&handle, "agent", 1, true);
        let (current_id, _, current) = offer(&mut ctrl);
        assert_eq!(current.unwrap().slide, 3);
        let next_tasks = vec![
            task(&root, 1, 1, b"one", RasterPriority::Next),
            task(&root, 1, 2, b"two", RasterPriority::Previous),
            task(&root, 1, 3, b"three", RasterPriority::Current),
        ];
        let _ = handle.set_raster_tasks(next_tasks);
        assert!(super::tests::recv_unbounded(&mut cancel, Duration::from_millis(200)).is_none());
        cached(&handle, "agent", 1, current_id);
        wait_slide(&handle, 1, 3);
        let (_, _, next) = offer(&mut ctrl);
        assert_eq!(next.unwrap().slide, 1);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn raster_slide_checked_requires_source_profile_and_export_version() {
        use crate::raster::{RASTER_EXPORT_VERSION, RASTER_PROFILE_1920X1080};
        let mut slide = HashMap::new();
        slide.insert(3, RasterSlideTransferState::Ready);
        let mut agents = HashMap::new();
        agents.insert("a".to_string(), RasterAgentStatus {
            ready: 1,
            total: 3,
            slides: slide,
            ..RasterAgentStatus::default()
        });
        let mut raster = HashMap::new();
        raster.insert("i:1:1920:v1".into(), RasterMaterialStatus {
            material_key: "i:1".into(),
            presentation_sha256: "a".repeat(64),
            profile: RASTER_PROFILE_1920X1080.into(),
            export_version: RASTER_EXPORT_VERSION,
            total_slides: 3,
            agents,
        });
        let snapshot = Snapshot { raster, ..Snapshot::default() };
        assert_eq!(
            snapshot.raster_slide_checked(
                "i:1",
                &"a".repeat(64),
                RASTER_PROFILE_1920X1080,
                RASTER_EXPORT_VERSION,
                "a",
                3
            ),
            Some(&RasterSlideTransferState::Ready)
        );
        assert!(snapshot.raster_slide_checked(
            "i:1",
            &"b".repeat(64),
            RASTER_PROFILE_1920X1080,
            RASTER_EXPORT_VERSION,
            "a",
            3
        ).is_none(), "чужой SHA-256 исходника");
        assert!(snapshot.raster_slide_checked(
            "i:1",
            &"a".repeat(64),
            "other-profile",
            RASTER_EXPORT_VERSION,
            "a",
            3
        ).is_none(), "чужой профиль");
        assert!(snapshot.raster_slide_checked(
            "i:1",
            &"a".repeat(64),
            RASTER_PROFILE_1920X1080,
            RASTER_EXPORT_VERSION + 1,
            "a",
            3
        ).is_none(), "другая версия экспорта");
    }

    #[test]
    fn recheck_ready_raster_slide_reoffers_and_keeps_original_ready() {
        let root = super::tests::scratch("raster_recheck");
        let original = root.join("deck.pptx");
        std::fs::write(&original, b"original").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: original,
        }]);
        let _ = handle.set_raster_tasks(vec![task(&root, 1, 1, b"png", RasterPriority::Current)]);
        let (mut ctrl, _data, _cancel) = online(&handle, "agent", 1, true);
        let mut original_done = false;
        let mut raster_done = false;
        for _ in 0..2 {
            let (transfer_id, file, raster) = offer(&mut ctrl);
            if let Some(metadata) = raster {
                assert_eq!(metadata.slide, 1);
                cached(&handle, "agent", 1, transfer_id);
                wait_slide(&handle, 1, 1);
                raster_done = true;
            } else {
                assert_eq!(file.name, "deck.pptx");
                cached(&handle, "agent", 1, transfer_id);
                super::tests::wait_ready(&handle, "i:1", 1);
                original_done = true;
            }
        }
        assert!(original_done && raster_done);

        let _ = handle.recheck_raster_slide(
            "agent".into(),
            "i:1".into(),
            RASTER_PROFILE_1920X1080.into(),
            RASTER_EXPORT_VERSION,
            1,
        );
        let (again_id, _, again) = offer(&mut ctrl);
        assert_eq!(again.expect("raster metadata").slide, 1);
        assert!(
            !matches!(
                handle.snapshot().raster_slide("i:1", "agent", 1),
                Some(RasterSlideTransferState::Ready)
            ),
            "до повторного Cached готовность не гарантируется"
        );
        cached(&handle, "agent", 1, again_id);
        wait_slide(&handle, 1, 1);
        assert!(handle.snapshot().materials["i:1"].agents["agent"].ready, "оригинальный PPTX не затронут");
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn addressed_tasks_and_removal_do_not_touch_original() {
        let root = super::tests::scratch("raster_targets");
        let original = root.join("deck.pptx");
        std::fs::write(&original, b"original").unwrap();
        let handle = Handle::start(Arc::new(|| {}));
        handle.set_materials(vec![MaterialSource {
            key: "i:1".into(),
            name: "deck.pptx".into(),
            path: original,
        }]);
        let mut addressed = task(&root, 1, 1, b"png", RasterPriority::Current);
        addressed.targets = Some(HashSet::from(["other".to_string()]));
        let _ = handle.set_raster_tasks(vec![addressed.clone()]);
        let (mut ctrl, _data, mut cancel) = online(&handle, "agent", 1, true);
        let (original_id, _, _) = offer(&mut ctrl);
        cached(&handle, "agent", 1, original_id);
        super::tests::wait_ready(&handle, "i:1", 1);
        assert!(super::tests::recv_tokio(&mut ctrl, Duration::from_millis(300)).is_none());
        addressed.targets = Some(HashSet::from(["agent".to_string()]));
        let _ = handle.set_raster_tasks(vec![addressed]);
        let (raster_id, _, _) = offer(&mut ctrl);
        let _ = handle.set_raster_tasks(Vec::new());
        let cancelled = super::tests::recv_unbounded(&mut cancel, Duration::from_secs(5)).unwrap();
        assert_eq!(cancelled.transfer_id, raster_id);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !handle.snapshot().raster.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let snapshot = handle.snapshot();
        assert!(snapshot.materials["i:1"].agents["agent"].ready);
        assert!(snapshot.raster.is_empty(), "снимок не обновился: {:?}", snapshot.raster);
        let _ = handle.stop_async();
        let _ = std::fs::remove_dir_all(root);
    }
}


#[cfg(test)]
mod responsiveness_tests {
    use super::*;

    #[test]
    fn full_sync_progress_does_not_block_file_cancel() {
        let (progress, _progress_rx) = sync_channel::<Input>(2);
        for sent in 0..2 {
            progress
                .try_send(Input::Progress {
                    agent_id: "a".into(),
                    transfer_id: 1,
                    sent,
                })
                .unwrap();
        }
        assert!(progress
            .try_send(Input::Progress {
                agent_id: "a".into(),
                transfer_id: 1,
                sent: 3,
            })
            .is_err());

        let (ctrl, _ctrl_rx) = tokio::sync::mpsc::channel(1);
        let (data, _data_rx) = tokio::sync::mpsc::channel(1);
        let (cancel, mut cancelled) = tokio::sync::mpsc::channel(1);
        let (reset, _reset_rx) = tokio::sync::mpsc::channel(1);
        let mut agent = AgentConn {
            session_id: 7,
            capable: true,
            raster_capable: false,
            resume_capable: false,
            io: SessionIo {
                ctrl,
                data,
                cancel,
                reset,
                session_id: 7,
            },
            files: HashMap::new(),
            known: HashSet::new(),
            raster_files: HashMap::new(),
            active: None,
            cancelling: None,
        };
        request_cancel(&mut agent, 42, "test overflow");
        assert!(agent.cancelling.as_ref().unwrap().cancel_sent);
        let request = cancelled.blocking_recv().unwrap();
        assert_eq!(request.transfer_id, 42);
        eprintln!("F6 PASS sync_progress=full file_cancel=delivered");
    }
}

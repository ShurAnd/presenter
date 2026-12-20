use super::{lab_cache_limit, AgentApp};
use presentator_api::{ApiError, ApiErrorCode, ApiResult};
use presentator_core::material::DisplayMode;
use presentator_fleet::protocol::{
    ChairmanVideoControl, FileMeta, InteractiveAction, MediaControl, MediaObjectStatus, PresentationFocus,
    PresentationPhase, PresentationStatus, ShowReturnPhase, ShowReturnState, VideoPhase,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const AGENT_API_VERSION: u32 = 1;
const COMMAND_QUEUE: usize = 64;
const RESULT_LIMIT: usize = 128;
const MAX_SUBSCRIPTIONS: usize = 16;
const MAX_FRONTEND_SESSIONS: usize = 64;

#[derive(Clone, Debug, Serialize)]
pub struct AgentLifecycleDto {
    pub state: String,
    pub confirmed_stopped: bool,
    pub unconfirmed: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentDeviceDto {
    pub name: String,
    pub agent_id: String,
    pub profile: Option<String>,
    pub controller_name: String,
    pub address: String,
    pub port: u16,
    pub pinned: bool,
    pub trusted: bool,
    pub enrollment_saved: bool,
    pub certificate_sha256: String,
    pub certificate_not_after: String,
    pub pptx_display_mode: DisplayMode,
    pub pse_runtime_instance_id: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentConnectionDto {
    pub state: String,
    pub note: String,
    pub status: String,
    pub session_id: String,
    pub auto_reconnect: bool,
    pub worker_active: bool,
    pub closing_workers: usize,
    pub last_activity_seconds: Option<u64>,
    pub identify_name: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentCacheDto {
    pub available: bool,
    pub count: usize,
    pub bytes: u64,
    pub limit: u64,
    pub clear_requested: bool,
    pub clearing: bool,
    pub error: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentTransferDto {
    pub name: String,
    pub sent: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentImportProgressDto {
    pub phase: String,
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentImportSummaryDto {
    pub added: usize,
    pub already: usize,
    pub failed: usize,
    pub raster_added: usize,
    pub raster_failed: usize,
    pub bytes: u64,
    pub cancelled: bool,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentImportDto {
    pub running: bool,
    pub progress: Option<AgentImportProgressDto>,
    pub summary: Option<AgentImportSummaryDto>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentFileDto {
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

impl From<FileMeta> for AgentFileDto {
    fn from(file: FileMeta) -> Self {
        Self {
            name: file.name,
            sha256: file.sha256,
            size: file.size,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentVideoDto {
    pub generation: String,
    pub operation_id: String,
    pub seek_operation_id: String,
    pub show_id: String,
    pub material_sha256: String,
    pub state: VideoPhase,
    pub duration: Option<f64>,
    pub position: Option<f64>,
    pub muted_desired: bool,
    pub muted_confirmed: Option<bool>,
    pub mute_error: Option<String>,
    pub playback_error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentPresentationDto {
    pub session_id: String,
    pub operation_id: String,
    pub show_id: String,
    pub phase: PresentationPhase,
    pub file: Option<AgentFileDto>,
    pub error: Option<String>,
    pub focus: PresentationFocus,
    pub confirmed: bool,
    pub current_slide: Option<u32>,
    pub total_slides: Option<u32>,
    pub click_index: Option<i32>,
    pub click_count: Option<i32>,
    pub semantic_step: Option<i32>,
    pub semantic_step_count: Option<i32>,
    pub semantic_animation_running: Option<bool>,
    pub engine_generation: String,
    pub media: Option<Vec<MediaObjectStatus>>,
    pub state_seq: String,
    pub display_mode: DisplayMode,
    pub video: Option<AgentVideoDto>,
    pub active: bool,
}

impl AgentPresentationDto {
    fn from_status(status: &PresentationStatus, active: bool, engine_generation: u64) -> Self {
        Self {
            session_id: status.session_id.to_string(),
            operation_id: status.operation_id.to_string(),
            show_id: status.show_id.to_string(),
            phase: status.phase,
            file: status.file.clone().map(AgentFileDto::from),
            error: status.error.clone(),
            focus: status.focus,
            confirmed: status.confirmed,
            current_slide: status.current_slide,
            total_slides: status.total_slides,
            click_index: status.click_index,
            click_count: status.click_count,
            semantic_step: status.semantic_step,
            semantic_step_count: status.semantic_step_count,
            semantic_animation_running: status.semantic_animation_running,
            engine_generation: engine_generation.to_string(),
            media: status.media.clone(),
            state_seq: status.state_seq.to_string(),
            display_mode: status.display_mode,
            video: status.video.as_ref().map(|video| AgentVideoDto {
                generation: video.generation.to_string(),
                operation_id: video.operation_id.to_string(),
                seek_operation_id: video.seek_operation_id.to_string(),
                show_id: video.show_id.to_string(),
                material_sha256: video.material_sha256.clone(),
                state: video.state,
                duration: video.duration,
                position: video.position,
                muted_desired: video.muted_desired,
                muted_confirmed: video.muted_confirmed,
                mute_error: video.mute_error.clone(),
                playback_error: video.playback_error.clone(),
            }),
            active,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentSceneTimerDto {
    pub countdown: bool,
    pub total: u32,
    pub elapsed_ms: String,
    pub running: bool,
    pub revision: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentSceneStateDto {
    pub kind: presentator_fleet::protocol::SceneKind,
    pub timer: Option<AgentSceneTimerDto>,
    pub revision: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentSceneDto {
    pub state: Option<AgentSceneStateDto>,
    pub ready: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentChairmanAuthorityDto {
    pub show_id: String,
    pub presentation_sha256: String,
    pub authority_epoch: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentChairmanDto {
    pub authority: Option<AgentChairmanAuthorityDto>,
    pub video_ready: bool,
    pub media_ready: bool,
    pub input_mode: String,
    pub pending_intents: usize,
    pub last_intent_result: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentReturnDto {
    pub show_id: String,
    pub intent_seq: String,
    pub file: AgentFileDto,
    pub position: Option<u32>,
    pub total: Option<u32>,
    pub display_mode: DisplayMode,
    pub phase: ShowReturnPhase,
    pub error: Option<String>,
    pub requested: bool,
}

impl AgentReturnDto {
    fn from_state(state: &ShowReturnState, requested: bool) -> Self {
        Self {
            show_id: state.show_id.to_string(),
            intent_seq: state.intent_seq.to_string(),
            file: state.file.clone().into(),
            position: state.position,
            total: state.total,
            display_mode: state.display_mode,
            phase: state.phase,
            error: state.error.clone(),
            requested,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentEnrollmentDto {
    pub controller_name: String,
    pub address: String,
    pub port: u16,
    pub certificate_sha256: String,
    pub certificate_not_after: String,
    pub enrollment_name: String,
    pub expires_at: Option<u64>,
    pub max_registrations: u32,
    pub warning: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentSnapshotDto {
    pub api_version: u32,
    pub role: String,
    pub runtime_instance_id: String,
    pub revision: String,
    pub lifecycle: AgentLifecycleDto,
    pub device: AgentDeviceDto,
    pub connection: AgentConnectionDto,
    pub cache: AgentCacheDto,
    pub transfer: Option<AgentTransferDto>,
    pub import: AgentImportDto,
    pub presentation: AgentPresentationDto,
    pub scene: AgentSceneDto,
    pub chairman: AgentChairmanDto,
    pub show_return: Option<AgentReturnDto>,
    pub enrollment_candidate: Option<AgentEnrollmentDto>,
    pub dark: bool,
    pub lab_mode: bool,
    pub diagnostics: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentCommand {
    Connect,
    Disconnect,
    SaveSettings {
        name: String,
        server: String,
        port: u16,
        auto_reconnect: bool,
        #[serde(default)]
        pptx_display_mode: DisplayMode,
    },
    ImportEnrollmentPath {
        path: PathBuf,
    },
    ImportEnrollmentText {
        text: String,
    },
    ApplyEnrollment,
    CancelEnrollment,
    ImportCache {
        paths: Vec<PathBuf>,
    },
    CancelImport,
    ClearCache {
        confirmed: bool,
    },
    CloseShow,
    ReturnShow,
    ChairmanVideo {
        control: ChairmanVideoControl,
    },
    ChairmanMedia {
        shape_id: i32,
        control: MediaControl,
    },
    ChairmanAction {
        action: InteractiveAction,
    },
    SetDark {
        dark: bool,
    },
    LabDrop,
    LabRetry,
    LabSkipNext,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AgentCommandRequest {
    pub api_version: u32,
    pub runtime_instance_id: String,
    pub request_id: String,
    #[serde(default)]
    pub frontend_session_id: Option<String>,
    #[serde(default)]
    pub client_sequence: Option<String>,
    pub command: AgentCommand,
}

#[derive(Clone)]
struct AgentResultEntry {
    fingerprint: String,
    sequence: Option<(String, u64)>,
    receipt: AgentCommandReceipt,
}

#[derive(Default)]
struct AgentRequestHistory {
    results: VecDeque<AgentResultEntry>,
    sessions: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentCommandReceipt {
    pub request_id: String,
    pub status: String,
    pub error: Option<ApiError>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentEventDto {
    pub sequence: String,
    pub revision: String,
    pub kind: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentSubscriptionStart {
    pub snapshot: AgentSnapshotDto,
    pub subscription_id: String,
    pub cursor: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AgentEventBatch {
    pub events: Vec<AgentEventDto>,
    pub snapshot: Option<AgentSnapshotDto>,
    pub resync_required: bool,
}

struct Shared {
    instance_id: String,
    pse: Arc<super::pse::PseBridge>,
    snapshot: Mutex<AgentSnapshotDto>,
    encoded: Mutex<Vec<u8>>,
    revision: AtomicU64,
    results: Mutex<AgentRequestHistory>,
    stopping: AtomicBool,
    done: AtomicBool,
    executed_commands: AtomicU64,
    stage_active: AtomicBool,
    probe_pause: AtomicBool,
    probe_paused: AtomicBool,
}

enum RuntimeRequest {
    Wake,
    Command {
        request: AgentCommandRequest,
        reply: SyncSender<AgentCommandReceipt>,
    },
}

pub struct AgentRuntimeHandle {
    shared: Arc<Shared>,
    tx: SyncSender<RuntimeRequest>,
    join: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl AgentRuntimeHandle {
    pub fn start(main_hwnd: isize, auto_connect: bool) -> Result<Arc<Self>, String> {
        let instance_id = format!("agent-{}-{}", std::process::id(), unique_id());
        let pse = super::pse::PseBridge::new(unique_id());
        let (tx, rx) = sync_channel(COMMAND_QUEUE);
        let wake_tx = tx.clone();
        let wake_pending = Arc::new(AtomicBool::new(false));
        let wake_flag = wake_pending.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if !wake_flag.swap(true, Ordering::SeqCst)
                && wake_tx.try_send(RuntimeRequest::Wake).is_err()
            {
                wake_flag.store(false, Ordering::SeqCst);
            }
        });
        let (init_tx, init_rx) = sync_channel(1);
        let thread_instance = instance_id.clone();
        let join = std::thread::Builder::new()
            .name("presentator-agent-runtime".into())
            .spawn(move || {
                let app = AgentApp::new_runtime_with_pse(auto_connect, main_hwnd, wake, pse.clone());
                let initial = snapshot_for(&app, &thread_instance, 1, running_lifecycle());
                let encoded = serde_json::to_vec(&initial).unwrap_or_default();
                let shared = Arc::new(Shared {
                    instance_id: thread_instance,
                    pse: pse.clone(),
                    snapshot: Mutex::new(initial),
                    encoded: Mutex::new(encoded),
                    revision: AtomicU64::new(1),
                    results: Mutex::new(AgentRequestHistory::default()),
                    stopping: AtomicBool::new(false),
                    done: AtomicBool::new(false),
                    executed_commands: AtomicU64::new(0),
                    stage_active: AtomicBool::new(app.show.stage_active()),
                    probe_pause: AtomicBool::new(false),
                    probe_paused: AtomicBool::new(false),
                });
                if init_tx.send(shared.clone()).is_err() {
                    return;
                }
                run_loop(app, rx, shared, wake_pending);
            })
            .map_err(|error| format!("Agent Runtime thread: {error}"))?;
        let shared = init_rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|error| format!("Agent Runtime initialization: {error}"))?;
        let pse_wake = tx.clone();
        shared.pse.set_wake(Arc::new(move || {
            let _ = pse_wake.try_send(RuntimeRequest::Wake);
        }));
        Ok(Arc::new(Self {
            shared,
            tx,
            join: Mutex::new(Some(join)),
        }))
    }

    pub fn snapshot(&self) -> AgentSnapshotDto {
        self.shared
            .snapshot
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn runtime_instance_id(&self) -> &str {
        &self.shared.instance_id
    }

    pub fn pse(&self) -> Arc<super::pse::PseBridge> {
        self.shared.pse.clone()
    }

    pub fn stage_active(&self) -> bool {
        self.shared.stage_active.load(Ordering::SeqCst)
    }

    pub fn submit(&self, request: AgentCommandRequest) -> ApiResult<AgentCommandReceipt> {
        if request.api_version != AGENT_API_VERSION {
            return Err(ApiError::new(
                ApiErrorCode::InvalidVersion,
                "Agent API version не совпадает",
            ));
        }
        if request.runtime_instance_id != self.shared.instance_id {
            return Err(ApiError::new(
                ApiErrorCode::StaleIdentity,
                "команда относится к другому Agent Runtime",
            ));
        }
        validate_request_identity(&request)?;
        if self.shared.stopping.load(Ordering::SeqCst) {
            return Err(ApiError::new(
                ApiErrorCode::NotReady,
                "Agent Runtime завершает работу",
            ));
        }
        let (reply, rx) = sync_channel(1);
        self.tx
            .try_send(RuntimeRequest::Command { request, reply })
            .map_err(|error| match error {
                TrySendError::Full(_) => ApiError::busy("очередь команд Agent заполнена"),
                TrySendError::Disconnected(_) => {
                    ApiError::new(ApiErrorCode::NotReady, "Agent Runtime остановлен")
                }
            })?;
        rx.recv_timeout(Duration::from_secs(8)).map_err(|_| {
            ApiError::new(
                ApiErrorCode::Timeout,
                "Agent не подтвердил приём команды; проверьте snapshot",
            )
        })
    }

    pub fn command_result(&self, request_id: &str) -> Option<AgentCommandReceipt> {
        self.shared
            .results
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .results
            .iter()
            .find(|entry| entry.receipt.request_id == request_id)
            .map(|entry| entry.receipt.clone())
    }

    pub fn request_shutdown(&self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        // Shutdown intent не занимает место в bounded command queue. Wake лишь
        // сокращает ожидание recv_timeout и может быть потерян без последствий.
        let _ = self.tx.try_send(RuntimeRequest::Wake);
    }

    pub fn shutdown_and_wait(&self, timeout: Duration) -> bool {
        self.request_shutdown();
        let deadline = Instant::now() + timeout;
        while !self.shared.done.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        let confirmed =
            self.shared.done.load(Ordering::SeqCst) && self.snapshot().lifecycle.confirmed_stopped;
        if self.shared.done.load(Ordering::SeqCst) {
            if let Some(join) = self
                .join
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .take()
            {
                let _ = join.join();
            }
        }
        confirmed
    }

    pub fn worker_count(&self) -> usize {
        usize::from(!self.shared.done.load(Ordering::SeqCst))
    }
}

fn run_loop(
    mut app: AgentApp,
    rx: Receiver<RuntimeRequest>,
    shared: Arc<Shared>,
    wake_pending: Arc<AtomicBool>,
) {
    let mut shutdown: Option<super::AgentShutdown> = None;
    let mut shutdown_at = Instant::now();
    let mut show_release_confirmed = false;
    loop {
        if shared.probe_pause.load(Ordering::SeqCst) {
            shared.probe_paused.store(true, Ordering::SeqCst);
            while shared.probe_pause.load(Ordering::SeqCst)
                && !shared.stopping.load(Ordering::SeqCst)
            {
                std::thread::sleep(Duration::from_millis(2));
            }
            shared.probe_paused.store(false, Ordering::SeqCst);
        }
        if shared.stopping.load(Ordering::SeqCst) && shutdown.is_none() {
            let (pending, show_done) = initiate_shutdown(&mut app);
            shutdown = Some(pending);
            shutdown_at = Instant::now();
            show_release_confirmed = show_done;
            cancel_queued(&rx, &shared);
        }
        let timeout = if shutdown.is_some() || app.show.is_active() {
            Duration::from_millis(20)
        } else {
            Duration::from_millis(120)
        };
        match rx.recv_timeout(timeout) {
            Ok(RuntimeRequest::Wake) => {
                wake_pending.store(false, Ordering::SeqCst);
            }
            Ok(RuntimeRequest::Command { request, reply }) => {
                let receipt = if shared.stopping.load(Ordering::SeqCst) || shutdown.is_some() {
                    cancelled_command(request, &shared)
                } else {
                    execute_command(&mut app, request, &shared)
                };
                let _ = reply.try_send(receipt);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                shared.stopping.store(true, Ordering::SeqCst);
            }
        }
        if shared.stopping.load(Ordering::SeqCst) && shutdown.is_none() {
            let (pending, show_done) = initiate_shutdown(&mut app);
            shutdown = Some(pending);
            shutdown_at = Instant::now();
            show_release_confirmed = show_done;
        }
        if shutdown.is_some() {
            cancel_queued(&rx, &shared);
        }
        app.poll();
        if let Some(pending) = shutdown.as_ref() {
            if !show_release_confirmed {
                show_release_confirmed = shutdown_show_done(pending);
            }
            let resources_done = shutdown_resources_done(pending, show_release_confirmed);
            if resources_done || shutdown_at.elapsed() >= Duration::from_secs(12) {
                let unconfirmed = if resources_done {
                    Vec::new()
                } else {
                    shutdown_unconfirmed(pending, show_release_confirmed)
                };
                let revision = shared.revision.fetch_add(1, Ordering::SeqCst) + 1;
                let lifecycle = AgentLifecycleDto {
                    state: if unconfirmed.is_empty() {
                        "stopped".into()
                    } else {
                        "unconfirmed".into()
                    },
                    confirmed_stopped: unconfirmed.is_empty(),
                    unconfirmed,
                };
                let snapshot = snapshot_for(&app, &shared.instance_id, revision, lifecycle);
                *shared
                    .snapshot
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = snapshot;
                shared.done.store(true, Ordering::SeqCst);
                break;
            }
        }
        publish_snapshot(&app, &shared, shutdown.as_ref(), show_release_confirmed);
    }
}

fn initiate_shutdown(app: &mut AgentApp) -> (super::AgentShutdown, bool) {
    let pending = app.begin_shutdown_agent();
    let show_done = pending.show_done.is_none();
    (pending, show_done)
}

fn cancel_queued(rx: &Receiver<RuntimeRequest>, shared: &Arc<Shared>) {
    while let Ok(request) = rx.try_recv() {
        match request {
            RuntimeRequest::Command { request, reply } => {
                let receipt = cancelled_command(request, shared);
                let _ = reply.try_send(receipt);
            }
            RuntimeRequest::Wake => {}
        }
    }
}

fn shutdown_show_done(shutdown: &super::AgentShutdown) -> bool {
    shutdown
        .show_done
        .as_ref()
        .is_none_or(|done| matches!(done.try_recv(), Ok(())))
}

fn shutdown_resources_done(shutdown: &super::AgentShutdown, show_confirmed: bool) -> bool {
    let flags = shutdown
        .flags
        .iter()
        .all(|flag| flag.load(Ordering::SeqCst));
    flags && show_confirmed
}

fn shutdown_unconfirmed(shutdown: &super::AgentShutdown, show_confirmed: bool) -> Vec<String> {
    let mut result = Vec::new();
    if shutdown
        .flags
        .iter()
        .any(|flag| !flag.load(Ordering::SeqCst))
    {
        result.push("Fleet/cache/import worker не подтвердил остановку".into());
    }
    if shutdown.show_done.is_some() && !show_confirmed {
        result.push("AgentShow не подтвердил освобождение ресурсов".into());
    }
    result
}

fn publish_snapshot(
    app: &AgentApp,
    shared: &Arc<Shared>,
    shutdown: Option<&super::AgentShutdown>,
    show_release_confirmed: bool,
) {
    let current_revision = shared.revision.load(Ordering::SeqCst);
    shared.stage_active.store(app.show.stage_active(), Ordering::SeqCst);
    presentator_visual_lab::report_connection(app.fleet.agent.state == crate::fleet::AgentLinkState::Connected);
    app.show.report_visual_lab();
    let lifecycle = if let Some(shutdown) = shutdown {
        AgentLifecycleDto {
            state: "stopping".into(),
            confirmed_stopped: false,
            unconfirmed: shutdown_unconfirmed(shutdown, show_release_confirmed),
        }
    } else {
        running_lifecycle()
    };
    let candidate = snapshot_for(app, &shared.instance_id, current_revision, lifecycle);
    let encoded = serde_json::to_vec(&candidate).unwrap_or_default();
    let mut previous = shared
        .encoded
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if *previous == encoded {
        return;
    }
    let revision = shared.revision.fetch_add(1, Ordering::SeqCst) + 1;
    let mut snapshot = candidate;
    snapshot.revision = revision.to_string();
    let encoded = serde_json::to_vec(&snapshot).unwrap_or_default();
    *previous = encoded;
    *shared
        .snapshot
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = snapshot;
}

fn validate_request_identity(request: &AgentCommandRequest) -> ApiResult<()> {
    if request.request_id.is_empty() || request.request_id.len() > 160 {
        return Err(ApiError::invalid("Agent request_id должен содержать 1..160 байт"));
    }
    request_sequence(request).map(|_| ())
}

fn request_sequence(request: &AgentCommandRequest) -> ApiResult<Option<(String, u64)>> {
    match (&request.frontend_session_id, &request.client_sequence) {
        (Some(session), Some(sequence)) => {
            if session.is_empty()
                || session.len() > 128
                || !session
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-/_ .:".contains(&byte))
            {
                return Err(ApiError::invalid("некорректный Agent frontend_session_id"));
            }
            let sequence = sequence
                .parse::<u64>()
                .ok()
                .filter(|sequence| *sequence > 0)
                .ok_or_else(|| ApiError::invalid("Agent client_sequence должен начинаться с 1"))?;
            Ok(Some((session.clone(), sequence)))
        }
        (None, None) => Ok(None),
        _ => Err(ApiError::invalid(
            "Agent frontend_session_id и client_sequence передаются вместе",
        )),
    }
}

fn rejected(request_id: String, code: ApiErrorCode, message: impl Into<String>) -> AgentCommandReceipt {
    AgentCommandReceipt {
        request_id,
        status: "rejected".into(),
        error: Some(ApiError::new(code, message)),
    }
}

fn cancelled_command(request: AgentCommandRequest, shared: &Arc<Shared>) -> AgentCommandReceipt {
    let request_id = request.request_id.clone();
    let receipt = AgentCommandReceipt {
        request_id: request_id.clone(),
        status: "cancelled".into(),
        error: Some(ApiError::new(
            ApiErrorCode::NotReady,
            "команда отменена до исполнения: Agent Runtime завершает работу",
        )),
    };
    remember_result(
        shared,
        request_id,
        format!("{:?}", request.command),
        request_sequence(&request).ok().flatten(),
        receipt.clone(),
    );
    receipt
}

fn remember_result(
    shared: &Arc<Shared>,
    request_id: String,
    fingerprint: String,
    sequence: Option<(String, u64)>,
    receipt: AgentCommandReceipt,
) {
    let mut history = shared
        .results
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    history
        .results
        .retain(|current| current.receipt.request_id != request_id);
    history.results.push_back(AgentResultEntry {
        fingerprint,
        sequence,
        receipt,
    });
    while history.results.len() > RESULT_LIMIT {
        history.results.pop_front();
    }
}

fn execute_command(
    app: &mut AgentApp,
    request: AgentCommandRequest,
    shared: &Arc<Shared>,
) -> AgentCommandReceipt {
    let request_id = request.request_id.clone();
    let fingerprint = format!("{:?}", request.command);
    let sequence = match request_sequence(&request) {
        Ok(sequence) => sequence,
        Err(error) => {
            return rejected(request_id, error.code, error.message);
        }
    };
    {
        let history = shared
            .results
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(entry) = history
            .results
            .iter()
            .find(|entry| entry.receipt.request_id == request_id)
        {
            if entry.fingerprint != fingerprint || entry.sequence != sequence {
                return rejected(
                    request_id,
                    ApiErrorCode::InvalidRequest,
                    "request_id уже использован для другой Agent команды или sequence",
                );
            }
            return entry.receipt.clone();
        }
        if let Some((session, sequence)) = sequence.as_ref() {
            if history
                .sessions
                .get(session)
                .is_some_and(|highest| *sequence <= *highest)
            {
                return rejected(
                    request_id,
                    ApiErrorCode::ResultUnavailable,
                    "Agent client_sequence уже исполнена или вытеснена из bounded истории",
                );
            }
            if !history.sessions.contains_key(session)
                && history.sessions.len() >= MAX_FRONTEND_SESSIONS
            {
                return rejected(
                    request_id,
                    ApiErrorCode::OperationLimit,
                    "исчерпан bounded лимит Agent frontend sessions",
                );
            }
        }
    }
    shared.executed_commands.fetch_add(1, Ordering::SeqCst);
    let result = execute(app, request.command);
    let receipt = AgentCommandReceipt {
        request_id: request_id.clone(),
        status: if result.is_ok() {
            "accepted".into()
        } else {
            "rejected".into()
        },
        error: result
            .err()
            .map(|message| ApiError::new(ApiErrorCode::InvalidRequest, message)),
    };
    if let Some((session, sequence)) = sequence.as_ref() {
        let mut history = shared
            .results
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        history
            .sessions
            .entry(session.clone())
            .and_modify(|highest| *highest = (*highest).max(*sequence))
            .or_insert(*sequence);
    }
    remember_result(shared, request_id, fingerprint, sequence, receipt.clone());
    receipt
}

fn execute(app: &mut AgentApp, command: AgentCommand) -> Result<(), String> {
    match command {
        AgentCommand::Connect => {
            if app.fleet.agent.handle.is_some() {
                return Err("Agent уже подключён или подключается".into());
            }
            app.connect();
            Ok(())
        }
        AgentCommand::Disconnect => {
            app.disconnect();
            Ok(())
        }
        AgentCommand::SaveSettings {
            name,
            server,
            port,
            auto_reconnect,
            pptx_display_mode,
        } => {
            let network_changed = app.fleet.agent.cfg.name != name.trim()
                || app.fleet.agent.cfg.server != server.trim()
                || app.fleet.agent.cfg.port != port
                || app.fleet.agent.cfg.auto_reconnect != auto_reconnect;
            if app.fleet.agent.handle.is_some() && network_changed {
                return Err("Отключитесь перед изменением параметров подключения".into());
            }
            if name.trim().is_empty() {
                return Err("Имя устройства не должно быть пустым".into());
            }
            if server.trim().is_empty() || port == 0 {
                return Err("Укажите адрес и порт Controller".into());
            }
            app.fleet.agent.cfg.name = name.trim().to_string();
            app.fleet.agent.cfg.server = server.trim().to_string();
            app.fleet.agent.cfg.port = port;
            app.fleet.agent.cfg.auto_reconnect = auto_reconnect;
            app.fleet.agent.cfg.pptx_display_mode = pptx_display_mode;
            app.fleet
                .save_section(presentator_fleet::config::FleetSection::Agent)?;
            app.fleet.agent.status = "настройки сохранены".into();
            Ok(())
        }
        AgentCommand::ImportEnrollmentPath { path } => {
            let file = presentator_fleet::enrollment::read(&path)?;
            app.set_import_candidate(file, &path.display().to_string());
            Ok(())
        }
        AgentCommand::ImportEnrollmentText { text } => {
            let file = presentator_fleet::enrollment::parse(text.as_bytes())?;
            app.set_import_candidate(file, "текст из интерфейса");
            Ok(())
        }
        AgentCommand::ApplyEnrollment => {
            if app.apply_import() {
                Ok(())
            } else {
                Err(app.fleet.agent.status.clone())
            }
        }
        AgentCommand::CancelEnrollment => {
            app.import_candidate = None;
            app.import_warning.clear();
            app.connect_after_stop = false;
            Ok(())
        }
        AgentCommand::ImportCache { paths } => {
            if paths.is_empty() {
                return Err("Файлы для импорта не выбраны".into());
            }
            let cache = app
                .cache
                .clone()
                .ok_or_else(|| "локальный кэш недоступен".to_string())?;
            if !app.cache_import.start(cache, paths) {
                return Err("импорт уже выполняется".into());
            }
            app.cache_import_error.clear();
            Ok(())
        }
        AgentCommand::CancelImport => {
            app.cache_import.cancel("импорт отменён оператором");
            Ok(())
        }
        AgentCommand::ClearCache { confirmed } => {
            if !confirmed {
                return Err("Очистка кэша требует подтверждения".into());
            }
            if app.show.is_active() {
                return Err("Сначала закройте показ и дождитесь освобождения материала".into());
            }
            if app.cache.is_none() {
                return Err("локальный кэш недоступен".into());
            }
            if app.cache_clear_requested || app.cache_clear_rx.is_some() {
                return Err("очистка кэша уже выполняется".into());
            }
            app.transfer = None;
            app.cache_clear_reconnect = app.fleet.agent.handle.is_some();
            app.cache_clear_requested = true;
            if app.cache_clear_reconnect {
                app.disconnect();
            }
            Ok(())
        }
        AgentCommand::CloseShow => {
            app.show.close_local();
            Ok(())
        }
        AgentCommand::ReturnShow => {
            let state = app
                .show_return
                .clone()
                .ok_or_else(|| "Controller не разрешил возврат".to_string())?;
            let session_id = app
                .fleet
                .agent
                .handle
                .as_ref()
                .map(|handle| handle.current_session())
                .unwrap_or(0);
            if session_id == 0 {
                return Err("Нет связи с Controller".into());
            }
            let handle = app.fleet.agent.handle.as_ref().expect("checked");
            handle.request_show_return(state.show_id, state.intent_seq)?;
            app.return_requested =
                Some((session_id, state.show_id, state.intent_seq, Instant::now()));
            Ok(())
        }
        AgentCommand::ChairmanVideo { control } => app.send_chairman_video(control),
        AgentCommand::ChairmanMedia { shape_id, control } => {
            app.send_chairman_media(shape_id, control)
        }
        AgentCommand::ChairmanAction { action } => {
            app.show.queue_chairman_action(action);
            Ok(())
        }
        AgentCommand::SetDark { dark } => {
            app.dark = dark;
            let mut config = crate::load_main_config();
            config.dark = dark;
            crate::write_main_preference(&config).map_err(|error| error.to_string())
        }
        AgentCommand::LabDrop | AgentCommand::LabRetry | AgentCommand::LabSkipNext
            if !app.lab_mode =>
        {
            Err("Лабораторные команды доступны только с --lab".into())
        }
        AgentCommand::LabDrop => {
            app.fleet
                .agent
                .handle
                .as_ref()
                .ok_or_else(|| "агент не подключён".to_string())?
                .simulate_drop();
            Ok(())
        }
        AgentCommand::LabRetry => {
            app.fleet
                .agent
                .handle
                .as_ref()
                .ok_or_else(|| "агент не подключён".to_string())?
                .retry_now();
            Ok(())
        }
        AgentCommand::LabSkipNext => {
            app.fleet
                .agent
                .handle
                .as_ref()
                .ok_or_else(|| "агент не подключён".to_string())?
                .skip_next_command();
            Ok(())
        }
    }
}

fn running_lifecycle() -> AgentLifecycleDto {
    AgentLifecycleDto {
        state: "running".into(),
        confirmed_stopped: false,
        unconfirmed: Vec::new(),
    }
}

fn snapshot_for(
    app: &AgentApp,
    instance_id: &str,
    revision: u64,
    lifecycle: AgentLifecycleDto,
) -> AgentSnapshotDto {
    let agent = &app.fleet.agent;
    let import = app.cache_import.snapshot();
    let session_id = agent
        .handle
        .as_ref()
        .map(|handle| handle.current_session())
        .unwrap_or(0);
    let requested = app
        .return_requested
        .is_some_and(|(session, show, intent, _)| {
            session == session_id
                && app
                    .show_return
                    .as_ref()
                    .is_some_and(|state| state.show_id == show && state.intent_seq == intent)
        });
    let mut diagnostics = vec![
        format!("Agent API {AGENT_API_VERSION}"),
        format!(
            "Fleet Protocol {}",
            presentator_fleet::protocol::FLEET_PROTOCOL_VERSION
        ),
        format!("Runtime: независимый поток; egui Context не требуется"),
        format!(
            "Heartbeat {} с",
            presentator_fleet::protocol::HEARTBEAT_SECS
        ),
    ];
    if !app.cache_import_error.is_empty() {
        diagnostics.push(app.cache_import_error.clone());
    }
    let pse = app.pse.diagnostics();
    if pse != (0, 0, 0) {
        diagnostics.push(format!("PSE: resources={} players={} pending={}", pse.0, pse.1, pse.2));
    }
    AgentSnapshotDto {
        api_version: AGENT_API_VERSION,
        role: "agent".into(),
        runtime_instance_id: instance_id.into(),
        revision: revision.to_string(),
        lifecycle,
        device: AgentDeviceDto {
            name: agent.cfg.name.clone(),
            agent_id: agent.cfg.agent_id.clone(),
            profile: crate::storage::profile::name().map(str::to_string),
            controller_name: agent.cfg.controller_name.clone(),
            address: agent.cfg.server.clone(),
            port: agent.cfg.port,
            pinned: agent.cfg.has_pinned_controller(),
            trusted: agent.cfg.trusted,
            enrollment_saved: agent.cfg.enrollment_token_blob.is_some(),
            certificate_sha256: agent.cfg.certificate_sha256.clone(),
            certificate_not_after: agent.cfg.certificate_not_after.clone(),
            pptx_display_mode: agent.cfg.pptx_display_mode,
            pse_runtime_instance_id: app.pse.instance_id().to_string(),
        },
        connection: AgentConnectionDto {
            state: format!("{:?}", agent.state).to_lowercase(),
            note: agent.note.clone(),
            status: agent.status.clone(),
            session_id: session_id.to_string(),
            auto_reconnect: agent.cfg.auto_reconnect,
            worker_active: agent.handle.is_some(),
            closing_workers: agent.closing.len(),
            last_activity_seconds: agent
                .last_activity
                .map(|instant| instant.elapsed().as_secs()),
            identify_name: agent
                .identify_until
                .filter(|until| *until > Instant::now())
                .map(|_| agent.identify_name.clone()),
        },
        cache: AgentCacheDto {
            available: app.cache.is_some(),
            count: app.cache_count,
            bytes: app.cache_bytes,
            limit: lab_cache_limit(),
            clear_requested: app.cache_clear_requested,
            clearing: app.cache_clear_rx.is_some(),
            error: app.cache_error.clone(),
        },
        transfer: app
            .transfer
            .as_ref()
            .map(|(name, sent, total)| AgentTransferDto {
                name: name.clone(),
                sent: *sent,
                total: *total,
            }),
        import: AgentImportDto {
            running: import.running,
            progress: import.progress.map(|progress| AgentImportProgressDto {
                phase: progress.phase.label().into(),
                done: progress.done,
                total: progress.total,
                bytes: progress.bytes,
                message: progress.message,
            }),
            summary: import.summary.map(|summary| AgentImportSummaryDto {
                added: summary.added,
                already: summary.already,
                failed: summary.failed,
                raster_added: summary.raster_added,
                raster_failed: summary.raster_failed,
                bytes: summary.bytes,
                cancelled: summary.cancelled,
                errors: summary.errors,
            }),
            error: import.error.or_else(|| {
                (!app.cache_import_error.is_empty()).then(|| app.cache_import_error.clone())
            }),
        },
        presentation: AgentPresentationDto::from_status(
            app.show.status(),
            app.show.is_active(),
            app.show.pse_generation().unwrap_or(0),
        ),
        scene: AgentSceneDto {
            state: app.show.scene_state().map(|scene| AgentSceneStateDto {
                kind: scene.kind,
                timer: scene.timer.map(|timer| AgentSceneTimerDto {
                    countdown: timer.countdown,
                    total: timer.total,
                    elapsed_ms: timer.elapsed_ms.to_string(),
                    running: timer.running,
                    revision: timer.revision.to_string(),
                }),
                revision: scene.revision.to_string(),
            }),
            ready: app.show.scene_ready_for_ack(),
        },
        chairman: AgentChairmanDto {
            authority: app
                .show
                .chairman_authority()
                .map(|authority| AgentChairmanAuthorityDto {
                    show_id: authority.show_id.to_string(),
                    presentation_sha256: authority.presentation_sha256,
                    authority_epoch: authority.authority_epoch.to_string(),
                }),
            video_ready: app.show.chairman_video_ready(),
            media_ready: app.show.chairman_media_ready(),
            input_mode: app.show.chairman_input_status(),
            pending_intents: app.show.interactive_pending_count(),
            last_intent_result: app.show.interactive_last_result(),
        },
        show_return: app
            .show_return
            .as_ref()
            .map(|state| AgentReturnDto::from_state(state, requested)),
        enrollment_candidate: app
            .import_candidate
            .as_ref()
            .map(|file| AgentEnrollmentDto {
                controller_name: file.controller.name.clone(),
                address: file.controller.address.clone(),
                port: file.controller.port,
                certificate_sha256: file.controller.certificate_sha256.clone(),
                certificate_not_after: file.controller.certificate_not_after.clone(),
                enrollment_name: file.enrollment.name.clone(),
                expires_at: file.enrollment.expires_at,
                max_registrations: file.enrollment.max_registrations,
                warning: app.import_warning.clone(),
            }),
        dark: app.dark,
        lab_mode: app.lab_mode,
        diagnostics,
    }
}

#[derive(Default)]
pub struct AgentEventRegistry {
    subscriptions: Mutex<BTreeMap<String, u64>>,
}

impl AgentEventRegistry {
    pub fn subscribe(
        &self,
        runtime: &Arc<AgentRuntimeHandle>,
    ) -> ApiResult<AgentSubscriptionStart> {
        let mut subscriptions = self
            .subscriptions
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if subscriptions.len() >= MAX_SUBSCRIPTIONS {
            return Err(ApiError::new(
                ApiErrorCode::OperationLimit,
                "слишком много Agent event subscriptions",
            ));
        }
        let snapshot = runtime.snapshot();
        let revision = snapshot.revision.parse::<u64>().unwrap_or(0);
        let id = format!("agent-sub-{}", unique_id());
        subscriptions.insert(id.clone(), revision);
        Ok(AgentSubscriptionStart {
            snapshot,
            subscription_id: id,
            cursor: revision.to_string(),
        })
    }

    pub fn poll(&self, runtime: &Arc<AgentRuntimeHandle>, id: &str) -> ApiResult<AgentEventBatch> {
        let mut subscriptions = self
            .subscriptions
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let previous = subscriptions.get_mut(id).ok_or_else(|| {
            ApiError::new(
                ApiErrorCode::UnknownSubscription,
                "Agent event subscription закрыта",
            )
        })?;
        let snapshot = runtime.snapshot();
        let revision = snapshot.revision.parse::<u64>().unwrap_or(0);
        if revision == *previous {
            return Ok(AgentEventBatch {
                events: Vec::new(),
                snapshot: None,
                resync_required: false,
            });
        }
        *previous = revision;
        Ok(AgentEventBatch {
            events: vec![AgentEventDto {
                sequence: revision.to_string(),
                revision: revision.to_string(),
                kind: "snapshot".into(),
            }],
            snapshot: Some(snapshot),
            resync_required: false,
        })
    }

    pub fn unsubscribe(&self, id: &str) -> bool {
        self.subscriptions
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(id)
            .is_some()
    }

    pub fn clear(&self) {
        self.subscriptions
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
    }
}

fn unique_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::SeqCst)
}

pub fn lifecycle_probe() -> Result<String, String> {
    let runtime = AgentRuntimeHandle::start(0, false)?;
    let initial = runtime.snapshot();
    if initial.role != "agent" || initial.lifecycle.state != "running" {
        return Err("Agent Runtime не опубликовал Running snapshot".into());
    }
    let events = AgentEventRegistry::default();
    let subscription = events.subscribe(&runtime).map_err(|error| error.message)?;
    let batch = events
        .poll(&runtime, &subscription.subscription_id)
        .map_err(|error| error.message)?;
    if !batch.events.is_empty() {
        return Err("Новая Agent subscription получила повторный snapshot".into());
    }
    let request = AgentCommandRequest {
        api_version: AGENT_API_VERSION,
        runtime_instance_id: initial.runtime_instance_id.clone(),
        request_id: "agent-lifecycle-close".into(),
        frontend_session_id: Some("agent-lifecycle-session".into()),
        client_sequence: Some("1".into()),
        command: AgentCommand::CloseShow,
    };
    let receipt = runtime
        .submit(request.clone())
        .map_err(|error| error.message)?;
    if receipt.status != "accepted" || runtime.command_result(&request.request_id).is_none() {
        return Err("Agent command result не сохранён".into());
    }
    let duplicate = runtime.submit(request).map_err(|error| error.message)?;
    if duplicate.request_id != receipt.request_id {
        return Err("Повторный request_id не идемпотентен".into());
    }
    let rejected = runtime
        .submit(AgentCommandRequest {
            api_version: AGENT_API_VERSION,
            runtime_instance_id: initial.runtime_instance_id.clone(),
            request_id: "agent-lifecycle-clear-without-confirmation".into(),
            frontend_session_id: Some("agent-lifecycle-session".into()),
            client_sequence: Some("2".into()),
            command: AgentCommand::ClearCache { confirmed: false },
        })
        .map_err(|error| error.message)?;
    if rejected.status != "rejected" {
        return Err("Неподтверждённая очистка кэша не отклонена".into());
    }
    events.clear();
    let reloaded = events.subscribe(&runtime).map_err(|error| error.message)?;
    if reloaded.snapshot.runtime_instance_id != initial.runtime_instance_id
        || runtime.worker_count() != 1
    {
        return Err("Reload пересоздал Agent Runtime или сетевой worker".into());
    }
    let _ = events.unsubscribe(&reloaded.subscription_id);

    let concurrent_request = AgentCommandRequest {
        api_version: AGENT_API_VERSION,
        runtime_instance_id: initial.runtime_instance_id.clone(),
        request_id: "agent-lifecycle-concurrent-close".into(),
        frontend_session_id: Some("agent-lifecycle-session".into()),
        client_sequence: Some("3".into()),
        command: AgentCommand::CloseShow,
    };
    let executed_before = runtime.shared.executed_commands.load(Ordering::SeqCst);
    let mut submitters = Vec::new();
    for _ in 0..2 {
        let runtime = runtime.clone();
        let request = concurrent_request.clone();
        submitters.push(std::thread::spawn(move || runtime.submit(request)));
    }
    for submitter in submitters {
        let receipt = submitter
            .join()
            .map_err(|_| "Agent duplicate submit panic".to_string())?
            .map_err(|error| error.message)?;
        if receipt.status != "accepted" {
            return Err("Одновременный duplicate request не вернул исходный результат".into());
        }
    }
    if runtime.shared.executed_commands.load(Ordering::SeqCst) != executed_before + 1 {
        return Err("Одновременные request_id исполнены более одного раза".into());
    }
    for index in 0..=RESULT_LIMIT {
        runtime
            .submit(AgentCommandRequest {
                api_version: AGENT_API_VERSION,
                runtime_instance_id: initial.runtime_instance_id.clone(),
                request_id: format!("agent-lifecycle-evict-{index}"),
                frontend_session_id: Some("agent-lifecycle-session".into()),
                client_sequence: Some((index as u64 + 4).to_string()),
                command: AgentCommand::CancelEnrollment,
            })
            .map_err(|error| error.message)?;
    }
    let evicted = runtime
        .submit(concurrent_request)
        .map_err(|error| error.message)?;
    if evicted.status != "rejected"
        || evicted.error.as_ref().is_some_and(|error| {
            error.code != ApiErrorCode::ResultUnavailable
        })
    {
        return Err("Вытесненный request_id повторно исполнен вместо отклонения".into());
    }

    runtime.shared.probe_pause.store(true, Ordering::SeqCst);
    let pause_deadline = Instant::now() + Duration::from_secs(2);
    while !runtime.shared.probe_paused.load(Ordering::SeqCst)
        && Instant::now() < pause_deadline
    {
        std::thread::sleep(Duration::from_millis(2));
    }
    if !runtime.shared.probe_paused.load(Ordering::SeqCst) {
        return Err("Agent lifecycle probe не приостановил Runtime loop".into());
    }
    let mut queued_replies = Vec::new();
    for index in 0..COMMAND_QUEUE {
        let (reply, rx) = sync_channel(1);
        match runtime.tx.try_send(RuntimeRequest::Command {
            request: AgentCommandRequest {
                api_version: AGENT_API_VERSION,
                runtime_instance_id: initial.runtime_instance_id.clone(),
                request_id: format!("agent-lifecycle-queued-{index}"),
                frontend_session_id: None,
                client_sequence: None,
                command: AgentCommand::CancelEnrollment,
            },
            reply,
        }) {
            Ok(()) => queued_replies.push(rx),
            Err(TrySendError::Full(_)) => break,
            Err(error) => return Err(format!("не удалось заполнить Agent queue: {error}")),
        }
    }
    if queued_replies.len() + 1 < COMMAND_QUEUE
        || !matches!(runtime.tx.try_send(RuntimeRequest::Wake), Err(TrySendError::Full(_)))
    {
        return Err("Agent lifecycle probe не заполнил bounded command queue".into());
    }
    let executed_before_shutdown = runtime.shared.executed_commands.load(Ordering::SeqCst);
    runtime.request_shutdown();
    runtime.shared.probe_pause.store(false, Ordering::SeqCst);
    let queued_count = queued_replies.len();
    for rx in queued_replies {
        let receipt = rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|error| format!("queued Agent command не получила terminal result: {error}"))?;
        if receipt.status != "cancelled" {
            return Err("Queued Agent command исполнена после shutdown intent".into());
        }
    }
    let confirmed = runtime.shutdown_and_wait(Duration::from_secs(15));
    let lifecycle = runtime.snapshot().lifecycle;
    if !confirmed || !lifecycle.confirmed_stopped {
        return Err(format!(
            "Agent shutdown не подтверждён: {:?}",
            lifecycle.unconfirmed
        ));
    }
    if runtime.shared.executed_commands.load(Ordering::SeqCst) != executed_before_shutdown {
        return Err("После заполненной очереди shutdown исполнил устаревшие команды".into());
    }
    Ok(format!(
        "AGENT_LIFECYCLE_PROBE OK role=agent runtime={} commands=2 duplicate=once eviction=bounded full_queue_cancelled={} reload=same_runtime workers=1 shutdown_confirmed={}",
        initial.runtime_instance_id, queued_count, lifecycle.confirmed_stopped
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_dto_uses_js_safe_identities() {
        let mut status = PresentationStatus::idle();
        status.session_id = u64::MAX;
        status.operation_id = u64::MAX - 1;
        status.show_id = u64::MAX - 2;
        status.state_seq = u64::MAX - 3;
        let dto = AgentPresentationDto::from_status(&status, false, 0);
        let json = serde_json::to_value(dto).unwrap();
        assert_eq!(json["session_id"], u64::MAX.to_string());
        assert_eq!(json["operation_id"], (u64::MAX - 1).to_string());
        assert_eq!(json["show_id"], (u64::MAX - 2).to_string());
        assert_eq!(json["state_seq"], (u64::MAX - 3).to_string());
    }

    #[test]
    fn subscriptions_coalesce_snapshots_without_creating_runtime() {
        let registry = AgentEventRegistry::default();
        assert!(registry.subscriptions.lock().unwrap().is_empty());
        assert_eq!(registry.unsubscribe("missing"), false);
    }
}

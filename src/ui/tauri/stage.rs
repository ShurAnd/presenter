//! Native local-stage resource host for the Tauri Controller.
//!
//! This is a platform owner, not an application decision maker. It consumes the
//! existing application-owned PlatformEffect contract and owns only real
//! Windows resources: PowerPoint COM bridge, libmpv/MFPlay video window, and a
//! GDI window for PDF/image. It never creates another Runtime, ShowCoordinator,
//! AudioService or preview cache.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use presentator_api::{ApiError, ApiErrorCode};
use presentator_application::commands::{AppCommand, ShowCommand};
use presentator_application::playback::PlaybackCommand;
use presentator_application::effects::{EffectId, EffectStatus, PlatformEffect, PlatformEffectResult};
use presentator_application::playback::{LocalEngineObservation, PlaybackPhase, PlaybackPosition};
use presentator_application::runtime::ApplicationHandle;
use presentator_core::material::{DisplayMode, MaterialKind};
use presentator_engine_api::{EngineKind, VideoObservation};

use crate::engines::powerpoint::{Host as PptHost, NavAction, PptEvent};
use crate::engines::video::{Video, VideoEvent};

#[derive(Clone, Debug, PartialEq)]
pub struct VideoSurfaceUpdate {
    pub surface_id: String,
    pub generation: u64,
    pub group_id: u64,
    pub material_sha256: String,
    pub rect: (i32, i32, i32, i32),
    pub visible: bool,
}

pub enum StageCommand {
    Effect(PlatformEffect),
    VideoSurface(VideoSurfaceUpdate),
    /// Диагностика: заранее зарегистрировать retired video identity, чтобы
    /// проверить поздний Closed без зависимости от реального backend timing.
    DiagnosticRetireVideo {
        generation: u64,
        group_id: u64,
        material_sha256: String,
    },
}

#[derive(Clone)]
pub struct StageSender {
    tx: SyncSender<StageCommand>,
}

impl StageSender {
    pub fn apply(&self, effect: PlatformEffect) -> Result<(), PlatformEffect> {
        match self.tx.try_send(StageCommand::Effect(effect)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(StageCommand::Effect(effect)))
            | Err(TrySendError::Disconnected(StageCommand::Effect(effect))) => Err(effect),
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                unreachable!("non-effect diagnostic command")
            }
        }
    }

    pub fn update_video_surface(&self, update: VideoSurfaceUpdate) -> Result<(), ApiError> {
        self.tx
            .try_send(StageCommand::VideoSurface(update))
            .map_err(|error| ApiError::new(ApiErrorCode::Busy, format!("video surface queue: {error}")))
    }

    pub fn probe_retire_video(&self, generation: u64, group_id: u64, material_sha256: &str) -> bool {
        self.tx
            .try_send(StageCommand::DiagnosticRetireVideo {
                generation,
                group_id,
                material_sha256: material_sha256.to_string(),
            })
            .is_ok()
    }
}

pub struct StageHost {
    tx: StageSender,
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<bool>>,
    video_tx: SyncSender<(u64, VideoEvent)>,
}

impl StageHost {
    pub fn start(
        handle: Arc<ApplicationHandle>,
        ppt: Arc<PptHost>,
        ppt_events: Receiver<(u64, PptEvent)>,
        video_events: Receiver<(u64, VideoEvent)>,
        video_tx: SyncSender<(u64, VideoEvent)>,
        muted: bool,
        operator_parent: Option<isize>,
    ) -> Result<Self, String> {
        let (tx, rx) = sync_channel(64);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let ppt_thread = ppt.clone();
        let host_video_tx = video_tx.clone();
        let join = std::thread::Builder::new()
            .name("tauri-windows-stage".into())
            .spawn(move || {
                let mut host = StageState::new(
                    handle,
                    ppt_thread,
                    rx,
                    ppt_events,
                    video_events,
                    video_tx,
                    muted,
                    operator_parent,
                );
                // PDF/Image живут только в identity-checked WebView resources.
                // Временный отдельный native route сохранён исключительно для PPTX.
                let mut window: Option<StageWindow> = None;
                while !stop_thread.load(Ordering::SeqCst) {
                    if let Some(window) = window.as_mut() {
                        if window.pump(&host) {
                            // User closed the operator stage; close through the
                            // application playback lifecycle, not by dropping a
                            // lease behind PlaybackRuntime's back.
                            let _ = host.handle.try_submit(AppCommand::Playback(
                                PlaybackCommand::CloseCurrent {
                                    reason: "operator_window_closed".into(),
                                },
                            ));
                            window.hide();
                        }
                    }
                    host.drain_ppt(&mut window);
                    host.drain_video();
                    host.tick(&mut window);
                    match host.rx.recv_timeout(Duration::from_millis(10)) {
                        Ok(StageCommand::Effect(effect)) => host.apply(effect, &mut window),
                        Ok(StageCommand::VideoSurface(update)) => host.update_video_surface(update),
                        Ok(StageCommand::DiagnosticRetireVideo {
                            generation,
                            group_id,
                            material_sha256,
                        }) => host.retire_video_identity(generation, group_id, &material_sha256),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    host.flush();
                }
                host.shutdown(&mut window)
            })
            .map_err(|error| format!("windows stage thread: {error}"))?;
        Ok(Self {
            tx: StageSender { tx },
            stop,
            join: Some(join),
            video_tx: host_video_tx,
        })
    }

    pub fn sender(&self) -> StageSender {
        self.tx.clone()
    }

    pub fn probe_send_video_event(&self, generation: u64, event: VideoEvent) -> bool {
        self.video_tx.try_send((generation, event)).is_ok()
    }

    pub fn stop(&mut self) -> bool {
        self.stop.store(true, Ordering::SeqCst);
        self.join
            .take()
            .is_none_or(|join| join.join().unwrap_or(false))
    }

}

impl Drop for StageHost {
    fn drop(&mut self) {
        self.stop();
    }
}

struct CurrentStage {
    generation: u64,
    group_id: u64,
    standalone: bool,
    material_sha256: String,
    kind: MaterialKind,
    backend: StageBackend,
    effect_open: Option<EffectId>,
    expires_at: Instant,
}

enum StageBackend {
    Ppt(PptLease),
    Pdf(PdfLease),
    Image,
    Video(VideoLease),
}

struct PptLease {
    hwnd: isize,
    total: Option<u32>,
    /// Только фактически наблюдаемые значения COM/telemetry. Никогда не
    /// заполняются target-значением до подтверждения перехода.
    observed_slide: Option<u32>,
    observed_click: Option<i32>,
    observed_click_count: Option<i32>,
    last_observation: Option<(u32, Option<i32>, Option<i32>)>,
    requested_slide: Option<u32>,
    requested_click: Option<i32>,
    open_ready: bool,
    visible: Option<bool>,
    visibility_request: Option<(u64, bool)>,
    visibility_attempts: u32,
    visibility_retry_at: Option<Instant>,
    goto_request: Option<(u64, u32)>,
}

struct PdfLease {
    renderer: presentator_engines::pdf::Renderer,
    events: Receiver<presentator_engines::pdf::PdfEvent>,
    pages: usize,
    /// Только фактически отрисованная страница.
    current: u32,
    image: Option<(u32, u32, Vec<u8>)>,
    want_page: Option<u32>,
}

struct VideoLease {
    generation: u64,
    group_id: u64,
    material_sha256: String,
    video: Video,
    phase: PlaybackPhase,
    ready: bool,
    position: f64,
    duration: f64,
    playing: bool,
    stopped: bool,
    muted: Option<bool>,
    pos_seq: u64,
    stop_seq: u64,
    mute_seq: u64,
}

struct ClosingStage {
    generation: u64,
    group_id: u64,
    material_sha256: String,
    kind: MaterialKind,
    effects: Vec<(EffectId, Instant)>,
    deadline: Instant,
    release_rx: Option<Receiver<()>>,
    /// Фактический HWND закрываемого PowerPoint. Ноль — идентичность
    /// недоступна; нельзя считать это доказательством закрытия.
    ppt_hwnd: Option<isize>,
}

#[derive(Clone, Debug)]
struct RetiredVideo {
    generation: u64,
    group_id: u64,
    material_sha256: String,
}

struct PendingVideoEffect {    effect_id: EffectId,
    generation: u64,
    control: presentator_fleet::protocol::VideoControl,
    deadline: Instant,
    issued_pos_seq: u64,
    issued_stop_seq: u64,
    issued_mute_seq: u64,
    seek_target: Option<f64>,
}

struct PendingStep {
    effect_id: EffectId,
    generation: u64,
    request_id: u64,
    deadline: Instant,
}

struct StageState {
    handle: Arc<ApplicationHandle>,
    ppt: Arc<PptHost>,
    rx: Receiver<StageCommand>,
    ppt_events: Receiver<(u64, PptEvent)>,
    video_events: Receiver<(u64, VideoEvent)>,
    video_tx: SyncSender<(u64, VideoEvent)>,
    current: Option<CurrentStage>,
    closing: Option<ClosingStage>,
    video: Option<VideoLease>,
    retired_video: Option<RetiredVideo>,
    muted: bool,
    pending_steps: Vec<PendingStep>,
    pending_video: Vec<PendingVideoEffect>,
    pending_render: Vec<(EffectId, u64, u32, Instant)>,
    results: VecDeque<AppCommand>,
    observations: VecDeque<AppCommand>,
    ledger: presentator_engine_api::EngineResourceLedger,
    next_request: u64,
    last_error: Option<String>,
    last_video_observation: Instant,
    operator_parent: Option<isize>,
    video_surface: Option<VideoSurfaceUpdate>,
    applied_video_surface: Option<VideoSurfaceUpdate>,
}

impl StageState {
    fn new(
        handle: Arc<ApplicationHandle>,
        ppt: Arc<PptHost>,
        rx: Receiver<StageCommand>,
        ppt_events: Receiver<(u64, PptEvent)>,
        video_events: Receiver<(u64, VideoEvent)>,
        video_tx: SyncSender<(u64, VideoEvent)>,
        muted: bool,
        operator_parent: Option<isize>,
    ) -> Self {
        Self {
            handle,
            ppt,
            rx,
            ppt_events,
            video_events,
            video_tx,
            current: None,
            closing: None,
            video: None,
            retired_video: None,
            muted,
            pending_steps: Vec::new(),
            pending_video: Vec::new(),
            pending_render: Vec::new(),
            results: VecDeque::new(),
            observations: VecDeque::new(),
            ledger: presentator_engine_api::EngineResourceLedger::default(),
            next_request: 1,
            last_error: None,
            last_video_observation: Instant::now() - Duration::from_secs(10),
            operator_parent,
            video_surface: None,
            applied_video_surface: None,
        }
    }

    fn update_video_surface(&mut self, update: VideoSurfaceUpdate) {
        if !update.visible
            && self.video_surface.as_ref().is_some_and(|current| {
                current.surface_id != update.surface_id
            })
        {
            return;
        }
        let playback = self.handle.snapshot().show.playback_lifecycle.clone();
        if playback.generation.0 != update.generation
            || !playback
                .material_sha256
                .eq_ignore_ascii_case(&update.material_sha256)
        {
            return;
        }
        self.video_surface = Some(update);
        self.apply_video_surface();
    }

    fn apply_video_surface(&mut self) {
        let Some(update) = self.video_surface.clone() else { return };
        if self.applied_video_surface.as_ref() == Some(&update) {
            return;
        }
        let Some(current) = self.current.as_ref() else { return };
        if current.generation != update.generation
            || current.group_id != update.group_id
            || !current
                .material_sha256
                .eq_ignore_ascii_case(&update.material_sha256)
        {
            return;
        }
        let StageBackend::Video(lease) = &current.backend else { return };
        let (x, y, width, height) = update.rect;
        lease.video.set_rect(x, y, width, height);
        lease.video.set_visible(update.visible);
        self.applied_video_surface = Some(update);
    }

    fn retire_video_identity(&mut self, generation: u64, group_id: u64, sha: &str) {
        if self.current.is_some() || self.video.is_some() || self.closing.is_some() {
            return;
        }
        self.ledger
            .record_present(generation, group_id, sha, MaterialKind::Video);
        self.retired_video = Some(RetiredVideo {
            generation,
            group_id,
            material_sha256: sha.to_string(),
        });
        presentator_diagnostics::jlog!(
            "[TauriStage] VIDEO_RETIRED gen={generation} diagnostic=1"
        );
    }

    fn request_id(&mut self) -> u64 {
        let id = self.next_request;
        self.next_request = self.next_request.saturating_add(1).max(1);
        id
    }

    fn authority_epoch(&self) -> u64 {
        self.handle.snapshot().show.playback.authority_epoch
    }

    fn enqueue_observation(
        &mut self,
        generation: u64,
        group_id: u64,
        sha: &str,
        kind: MaterialKind,
        phase: PlaybackPhase,
        position: Option<PlaybackPosition>,
    ) {
        self.observations
            .push_back(AppCommand::Show(ShowCommand::LocalEngine(
                LocalEngineObservation {
                    group_id,
                    material_sha256: sha.to_ascii_lowercase(),
                    generation: presentator_engine_api::EngineGeneration(generation),
                    kind: EngineKind::resolve(Some(kind), DisplayMode::Native)
                        .expect("Native stage material resolution"),
                    phase,
                    position,
                    video: None,
                    authority_epoch: self.authority_epoch(),
                },
            )));
    }

    fn enqueue_video_observation(
        &mut self,
        generation: u64,
        group_id: u64,
        sha: &str,
        phase: PlaybackPhase,
        video: VideoObservation,
    ) {
        self.observations
            .push_back(AppCommand::Show(ShowCommand::LocalEngine(
                LocalEngineObservation {
                    group_id,
                    material_sha256: sha.to_ascii_lowercase(),
                    generation: presentator_engine_api::EngineGeneration(generation),
                    kind: EngineKind::resolve(Some(MaterialKind::Video), DisplayMode::Native)
                        .expect("Native video resolution"),
                    phase,
                    position: None,
                    video: Some(video),
                    authority_epoch: self.authority_epoch(),
                },
            )));
    }

    fn enqueue_result(&mut self, id: EffectId, generation: u64, status: EffectStatus, error: Option<String>) {
        self.results
            .push_back(AppCommand::Show(ShowCommand::EffectResult(
                PlatformEffectResult {
                    id,
                    generation,
                    status,
                    error,
                },
            )));
    }

    fn background_visible(&self) -> bool {
        if probe_window_visible() {
            return true;
        }
        #[cfg(windows)]
        if let Some(raw) = self.operator_parent.filter(|raw| *raw != 0) {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::{
                GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
            };
            let hwnd = HWND(raw as *mut _);
            let mut owner = 0;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut owner));
                return owner == std::process::id()
                    && IsWindow(hwnd).as_bool()
                    && IsWindowVisible(hwnd).as_bool()
                    && !IsIconic(hwnd).as_bool();
            }
        }
        false
    }

    fn enqueue_close_completion(&mut self, id: EffectId, generation: u64) {
        let background_visible = self.background_visible();
        presentator_diagnostics::jlog!(
            "[TauriStage] LOCAL_CLOSE_COMPLETED id={id} gen={generation} background_visible={background_visible} operator_parent={:?} stage_visible={}",
            self.operator_parent,
            probe_window_visible(),
        );
        self.enqueue_result(id, generation, EffectStatus::Completed, None);
        if background_visible {
            self.enqueue_result(id, generation, EffectStatus::BackgroundVisible, None);
        }
    }

    fn flush(&mut self) {
        for _ in 0..128 {
            let Some(command) = self.results.pop_front() else { break };
            match self.handle.try_submit_retain(command) {
                Ok(_) => {}
                Err((error, command)) if error.code == "runtime_busy" => {
                    self.results.push_front(command);
                    break;
                }
                Err((error, _)) => {
                    presentator_diagnostics::jlog!(
                        "[TauriStage] effect result delivery failed: {}",
                        error.message
                    );
                    break;
                }
            }
        }
        for _ in 0..64 {
            let Some(command) = self.observations.pop_front() else { break };
            match self.handle.try_submit_retain(command) {
                Ok(_) => {}
                Err((error, command)) if error.code == "runtime_busy" => {
                    self.observations.push_front(command);
                    break;
                }
                Err((error, _)) => {
                    presentator_diagnostics::jlog!(
                        "[TauriStage] observation delivery failed: {}",
                        error.message
                    );
                    break;
                }
            }
        }
    }

    fn drain_ppt(&mut self, window: &mut Option<StageWindow>) {
        while let Ok((generation, event)) = self.ppt_events.try_recv() {
            self.on_ppt_event(generation, event, window);
        }
    }

    fn on_ppt_event(
        &mut self,
        generation: u64,
        event: PptEvent,
        window: &mut Option<StageWindow>,
    ) {
        let current_matches = self
            .current
            .as_ref()
            .is_some_and(|current| current.generation == generation);
        if !current_matches && self.closing.as_ref().is_none_or(|closing| closing.generation != generation) {
            return;
        }
        match event {
            PptEvent::Ready(total, hwnd) => {
                let target = match self.current.as_mut() {
                    Some(current) => match &mut current.backend {
                        StageBackend::Ppt(lease) => {
                            lease.total = Some(total as u32);
                            lease.hwnd = hwnd;
                            lease.open_ready = true;
                            Some((
                                current.generation,
                                current.group_id,
                                current.material_sha256.clone(),
                                lease.requested_slide,
                                lease.requested_click,
                            ))
                        }
                        _ => None,
                    },
                    None => None,
                };
                let Some((generation, _group_id, _sha, requested_slide, requested_click)) = target
                else {
                    return;
                };
                stage_ppt_hwnd().store(hwnd, Ordering::SeqCst);
                if let Some(slide) = requested_slide {
                    if slide == 0 || slide > total as u32 {
                        self.fail_ppt_open(
                            generation,
                            format!(
                                "PowerPoint слайд {slide} вне диапазона 1..{total}"
                            ),
                        );
                        return;
                    }
                }
                if let Err(error) = self.request_ppt_visibility(generation) {
                    presentator_diagnostics::jlog!(
                        "[TauriStage] PPT_VISIBILITY_RETRY gen={generation} reason={error}"
                    );
                }
                if let Some(slide) = requested_slide {
                    let goto_request = self.request_id();
                    let result = if let Some(click) = requested_click {
                        self.ppt.goto_click_checked(
                            generation,
                            goto_request,
                            slide as usize,
                            click,
                            false,
                        )
                    } else {
                        self.ppt.goto_checked(generation, goto_request, slide as usize)
                    };
                    match result {
                        Ok(()) => {
                            if let Some(current) = self.current.as_mut() {
                                if let StageBackend::Ppt(lease) = &mut current.backend {
                                    lease.goto_request = Some((goto_request, slide));
                                }
                            }
                        }
                        Err(error) => {
                            self.fail_ppt_open(
                                generation,
                                format!("PowerPoint goto slide {slide}: {error}"),
                            );
                            return;
                        }
                    }
                }
                presentator_diagnostics::jlog!(
                    "[TauriStage] PPT_READY gen={generation} total={total} hwnd={hwnd} requested={requested_slide:?}"
                );
            }
            PptEvent::WindowChanged { hwnd, .. } => {
                stage_ppt_hwnd().store(hwnd, Ordering::SeqCst);
                let reassert = self.current.as_ref().is_some_and(|current| {
                    matches!(&current.backend, StageBackend::Ppt(lease)
                        if lease.visible == Some(true) || current.effect_open.is_some())
                });
                if let Some(current) = self.current.as_mut() {
                    if let StageBackend::Ppt(lease) = &mut current.backend {
                        lease.hwnd = hwnd;
                        lease.visibility_attempts = 0;
                        lease.visibility_retry_at = None;
                    }
                }
                if reassert {
                    let _ = self.request_ppt_visibility(generation);
                }
            }
            PptEvent::Telemetry {
                slide,
                total: _,
                click_index,
                click_count,
                ..
            } => self.update_ppt_position(generation, slide as u32, click_index, click_count),
            PptEvent::Pos(slide, _) => {
                self.update_ppt_slide_only(generation, slide as u32)
            }
            PptEvent::Click {
                slide,
                click_index,
                click_count,
            } => self.update_ppt_position(generation, slide as u32, click_index, click_count),
            PptEvent::NativeActionCompleted {
                request_id,
                action,
                executed: _,
                result,
            } => {
                let _ = action;
                if let Some(index) = self
                    .pending_steps
                    .iter()
                    .position(|pending| pending.request_id == request_id && pending.generation == generation)
                {
                    let pending = self.pending_steps.remove(index);
                    let status = match result {
                        Ok(()) => EffectStatus::Completed,
                        Err(error) => {
                            self.last_error = Some(error.clone());
                            EffectStatus::Failed
                        }
                    };
                    self.enqueue_result(pending.effect_id, generation, status, None);
                }
            }
            PptEvent::NextCompleted {
                request_id,
                executed: _,
                result,
            } => {
                if let Some(index) = self
                    .pending_steps
                    .iter()
                    .position(|pending| pending.request_id == request_id && pending.generation == generation)
                {
                    let pending = self.pending_steps.remove(index);
                    let status = if result.is_err() {
                        EffectStatus::Failed
                    } else {
                        EffectStatus::Completed
                    };
                    self.enqueue_result(pending.effect_id, generation, status, None);
                }
            }
            PptEvent::Closed => {
                self.complete_close(generation, MaterialKind::PowerPoint, window);
            }
            PptEvent::CloseFailed(error) | PptEvent::Error(error) => {
                self.last_error = Some(error.clone());
                if let Some(closing) = self.closing.as_mut().filter(|closing| closing.generation == generation) {
                    let effects: Vec<_> = closing.effects.drain(..).collect();
                    for (id, _) in effects {
                        self.enqueue_result(
                            id,
                            generation,
                            EffectStatus::Unconfirmed,
                            Some(error.clone()),
                        );
                    }
                    self.closing = None;
                } else if let Some((effect_open, group_id, sha, kind)) = self
                    .current
                    .as_ref()
                    .filter(|current| current.generation == generation)
                    .map(|current| {
                        (
                            current.effect_open,
                            current.group_id,
                            current.material_sha256.clone(),
                            current.kind,
                        )
                    })
                {
                    if let Some(id) = effect_open {
                        self.enqueue_result(
                            id,
                            generation,
                            EffectStatus::Failed,
                            Some(error.clone()),
                        );
                        if let Some(current) = self.current.as_mut() {
                            if current.generation == generation {
                                current.effect_open = None;
                            }
                        }
                    }
                    self.enqueue_observation(
                        generation,
                        group_id,
                        &sha,
                        kind,
                        PlaybackPhase::Failed,
                        None,
                    );
                }
            }
            PptEvent::Ended => {
                if let Some((group_id, sha, kind)) = self.current.as_ref().map(|current| {
                    (
                        current.group_id,
                        current.material_sha256.clone(),
                        current.kind,
                    )
                }) {
                    if let Some(current) = self.current.as_mut() {
                        if let Some(id) = current.effect_open.take() {
                            self.enqueue_result(
                                id,
                                generation,
                                EffectStatus::Failed,
                                Some("PowerPoint завершил показ до подтверждения Open".into()),
                            );
                        }
                    }
                    self.enqueue_observation(
                        generation,
                        group_id,
                        &sha,
                        kind,
                        PlaybackPhase::Idle,
                        None,
                    );
                }
                set_probe_observed_slide(None);
                self.current = None;
            }
            PptEvent::VisibilityConfirmed {
                request_id,
                generation: event_generation,
                visible,
                result,
            } => {
                let matches_request = self.current.as_ref().is_some_and(|current| {
                    current.generation == event_generation
                        && matches!(
                            &current.backend,
                            StageBackend::Ppt(lease)
                                if lease.visibility_request.is_some_and(|(id, _)| id == request_id)
                        )
                });
                if !matches_request {
                    return;
                }
                let pending_open = self
                    .current
                    .as_ref()
                    .is_some_and(|current| current.effect_open.is_some());
                if let Some(current) = self.current.as_mut() {
                    if let StageBackend::Ppt(lease) = &mut current.backend {
                        lease.visibility_request = None;
                        lease.visible = result.as_ref().ok().map(|_| visible);
                    }
                }
                if result.is_err() || !visible {
                    let error = result
                        .err()
                        .unwrap_or_else(|| "PowerPoint slideshow не подтвердил видимость".into());
                    let attempts = if let Some(current) = self.current.as_mut() {
                        if let StageBackend::Ppt(lease) = &mut current.backend {
                            lease.visibility_attempts =
                                lease.visibility_attempts.saturating_add(1);
                            lease.visibility_retry_at =
                                Some(Instant::now() + Duration::from_millis(400));
                            lease.visibility_attempts
                        } else {
                            6
                        }
                    } else {
                        6
                    };
                    if pending_open && attempts >= 6 {
                        self.fail_ppt_open(event_generation, error);
                    } else {
                        presentator_diagnostics::jlog!(
                            "[TauriStage] PPT_VISIBILITY_UNCONFIRMED gen={event_generation} attempts={attempts} error={error}"
                        );
                    }
                    return;
                }
                if let Some(current) = self.current.as_mut() {
                    if let StageBackend::Ppt(lease) = &mut current.backend {
                        lease.visibility_attempts = 0;
                        lease.visibility_retry_at = None;
                    }
                }
                self.maybe_complete_ppt_open(event_generation);
            }
            PptEvent::GotoCompleted { request_id, result } => {
                let matches_request = self.current.as_ref().is_some_and(|current| {
                    current.generation == generation
                        && matches!(
                            &current.backend,
                            StageBackend::Ppt(lease)
                                if lease.goto_request.is_some_and(|(id, _)| id == request_id)
                        )
                });
                if !matches_request {
                    return;
                }
                if let Some(current) = self.current.as_mut() {
                    if let StageBackend::Ppt(lease) = &mut current.backend {
                        lease.goto_request = None;
                    }
                }
                match result {
                    Ok(()) => self.maybe_complete_ppt_open(generation),
                    Err(error) => self.fail_ppt_open(
                        generation,
                        format!("PowerPoint не подтвердил переход: {error}"),
                    ),
                }
            }
            PptEvent::ActivateCompleted { .. }
            | PptEvent::MediaCompleted { .. }
            | PptEvent::Media(_, _)
            | PptEvent::MediaError(_, _)
            | PptEvent::AnimationMetadata { .. }
            | PptEvent::Slide(_)
            | PptEvent::Zoom(_)
            | PptEvent::ZoomFailed(_)
            | PptEvent::PreviewOpened { .. }
            | PptEvent::PreviewExported { .. }
            | PptEvent::PreviewClosed { .. }
            | PptEvent::NativeTriggerCompleted { .. } => {}
        }
    }

    fn update_ppt_slide_only(&mut self, generation: u64, slide: u32) {
        let (group_id, sha, position, open_pending) = {
            let Some(current) = self.current.as_mut() else { return };
            if current.generation != generation {
                return;
            }
            let StageBackend::Ppt(lease) = &mut current.backend else {
                return;
            };
            lease.observed_slide = Some(slide.max(1));
            set_probe_observed_slide(lease.observed_slide);
            let signature = (
                lease.observed_slide.expect("set"),
                lease.observed_click,
                lease.observed_click_count,
            );
            if lease.last_observation == Some(signature) {
                return;
            }
            lease.last_observation = Some(signature);
            (
                current.group_id,
                current.material_sha256.clone(),
                PlaybackPosition {
                    slide: lease.observed_slide,
                    click: lease.observed_click,
                    click_count: lease.observed_click_count,
                },
                current.effect_open.is_some(),
            )
        };
        if open_pending {
            self.maybe_complete_ppt_open(generation);
            return;
        }
        self.enqueue_observation(
            generation,
            group_id,
            &sha,
            MaterialKind::PowerPoint,
            PlaybackPhase::Active,
            Some(position),
        );
    }

    fn request_ppt_visibility(&mut self, generation: u64) -> Result<(), String> {
        let request_id = self.request_id();
        match self
            .ppt
            .operator_visibility(generation, request_id, true, true)
        {
            Ok(()) => {
                if let Some(current) = self.current.as_mut() {
                    if let StageBackend::Ppt(lease) = &mut current.backend {
                        lease.visibility_request = Some((request_id, true));
                        lease.visibility_retry_at = None;
                    }
                }
                Ok(())
            }
            Err(error) => {
                if let Some(current) = self.current.as_mut() {
                    if let StageBackend::Ppt(lease) = &mut current.backend {
                        lease.visibility_attempts = lease.visibility_attempts.saturating_add(1);
                        lease.visibility_retry_at =
                            Some(Instant::now() + Duration::from_millis(400));
                    }
                }
                Err(error)
            }
        }
    }

    fn fail_ppt_open(&mut self, generation: u64, error: String) {
        let payload = match self.current.as_mut() {
            Some(current) if current.generation == generation => {
                let id = current.effect_open.take();
                id.map(|id| {
                    (
                        id,
                        current.group_id,
                        current.material_sha256.clone(),
                    )
                })
            }
            _ => None,
        };
        if let Some((id, group_id, sha)) = payload {
            self.last_error = Some(error.clone());
            self.enqueue_result(id, generation, EffectStatus::Failed, Some(error.clone()));
            self.enqueue_observation(
                generation,
                group_id,
                &sha,
                MaterialKind::PowerPoint,
                PlaybackPhase::Failed,
                None,
            );
            self.ppt.close_generation(generation);
        }
    }

    fn maybe_complete_ppt_open(&mut self, generation: u64) {
        let payload = match self.current.as_mut() {
            Some(current) if current.generation == generation => {
                match &mut current.backend {
                    StageBackend::Ppt(lease) if lease.open_ready => {
                        presentator_diagnostics::jlog!(
                            "[TauriStage] PPT_OPEN_CHECK gen={generation} visible={:?} visibility_pending={} goto_pending={} observed_slide={:?} observed_click={:?} target_slide={:?} target_click={:?}",
                            lease.visible,
                            lease.visibility_request.is_some(),
                            lease.goto_request.is_some(),
                            lease.observed_slide,
                            lease.observed_click,
                            lease.requested_slide,
                            lease.requested_click
                        );
                        let target_ok = match lease.requested_slide {
                            None => true,
                            Some(slide) => {
                                let click_ok = match lease.requested_click {
                                    None => true,
                                    Some(-2) => match (
                                        lease.observed_click,
                                        lease.observed_click_count,
                                    ) {
                                        (Some(click), Some(count)) => click >= count,
                                        _ => false,
                                    },
                                    Some(click) => lease.observed_click == Some(click),
                                };
                                lease.observed_slide == Some(slide) && click_ok
                            }
                        };
                        if lease.visible == Some(true)
                            && lease.goto_request.is_none()
                            && lease.visibility_request.is_none()
                            && target_ok
                        {
                            let position = lease.observed_slide.map(|slide| PlaybackPosition {
                                slide: Some(slide),
                                click: lease.observed_click,
                                click_count: lease.observed_click_count,
                            });
                            current.effect_open.take().map(|id| {
                                (
                                    id,
                                    current.group_id,
                                    current.material_sha256.clone(),
                                    position,
                                )
                            })
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some((id, group_id, sha, position)) = payload {
            self.enqueue_result(id, generation, EffectStatus::Completed, None);
            self.enqueue_observation(
                generation,
                group_id,
                &sha,
                MaterialKind::PowerPoint,
                PlaybackPhase::Active,
                position,
            );
        }
    }

    fn update_ppt_position(
        &mut self,
        generation: u64,
        slide: u32,
        click: Option<i32>,
        click_count: Option<i32>,
    ) {
        let (group_id, sha, position, open_pending) = {
            let Some(current) = self.current.as_mut() else { return };
            if current.generation != generation {
                return;
            }
            let StageBackend::Ppt(lease) = &mut current.backend else {
                return;
            };
            lease.observed_slide = Some(slide.max(1));
            lease.observed_click = click;
            lease.observed_click_count = click_count;
            set_probe_observed_slide(lease.observed_slide);
            let signature = (
                lease.observed_slide.expect("set"),
                lease.observed_click,
                lease.observed_click_count,
            );
            if lease.last_observation == Some(signature) {
                return;
            }
            lease.last_observation = Some(signature);
            (
                current.group_id,
                current.material_sha256.clone(),
                PlaybackPosition {
                    slide: lease.observed_slide,
                    click: lease.observed_click,
                    click_count: lease.observed_click_count,
                },
                current.effect_open.is_some(),
            )
        };
        if open_pending {
            self.maybe_complete_ppt_open(generation);
            return;
        }
        self.enqueue_observation(
            generation,
            group_id,
            &sha,
            MaterialKind::PowerPoint,
            PlaybackPhase::Active,
            Some(position),
        );
    }

    fn complete_close(
        &mut self,
        generation: u64,
        kind: MaterialKind,
        _window: &mut Option<StageWindow>,
    ) {
        let Some(mut closing) = self.closing.take() else {
            if let Some(current) = self.current.take() {
                let id = current.effect_open;
                self.ledger.record_released(generation);
                if let Some(id) = id {
                    self.enqueue_result(
                        id,
                        generation,
                        EffectStatus::Cancelled,
                        Some("PowerPoint закрылся до подтверждения Open".into()),
                    );
                }
                self.enqueue_observation(
                    generation,
                    current.group_id,
                    &current.material_sha256,
                    current.kind,
                    PlaybackPhase::Idle,
                    None,
                );
            }
            return;
        };
        if closing.generation != generation {
            self.closing = Some(closing);
            return;
        }
        if kind == MaterialKind::PowerPoint {
            if let Some(hwnd) = closing.ppt_hwnd.filter(|hwnd| *hwnd != 0) {
                let visible = crate::engines::powerpoint::slideshow_window_visible(hwnd);
                if visible && Instant::now() < closing.deadline {
                    // COM сообщил Closed, но окно ещё видимо: не подтверждаем
                    // освобождение до фактического исчезновения окна.
                    self.closing = Some(closing);
                    return;
                }
                if visible {
                    let effects: Vec<_> = closing.effects.drain(..).collect();
                    for (id, _) in effects {
                        self.enqueue_result(
                            id,
                            generation,
                            EffectStatus::Unconfirmed,
                            Some("PowerPoint window остаётся видимым после Close".into()),
                        );
                    }
                    self.closing = None;
                    return;
                }
                stage_ppt_last_closed_hwnd().store(hwnd, Ordering::SeqCst);
                presentator_diagnostics::jlog!(
                    "[TauriStage] PPT_CLOSE_VERIFIED gen={generation} hwnd={hwnd} visible=false"
                );
            }
        }
        stage_ppt_hwnd().store(0, Ordering::SeqCst);
        stage_ppt_closing_hwnd().store(0, Ordering::SeqCst);
        let effects: Vec<_> = closing.effects.drain(..).collect();
        for (id, _) in effects {
            self.enqueue_close_completion(id, generation);
        }
        self.enqueue_observation(
            generation,
            closing.group_id,
            &closing.material_sha256,
            kind,
            PlaybackPhase::Idle,
            None,
        );
        self.ledger.record_released(generation);
        self.current = None;
    }

    fn drain_video(&mut self) {
        while let Ok((generation, event)) = self.video_events.try_recv() {
            self.on_video_event(generation, event);
        }
    }

    fn tick(&mut self, window: &mut Option<StageWindow>) {
        let now = Instant::now();
        self.drain_pdf(window);
        let visibility_retry = self.current.as_ref().and_then(|current| {
            match &current.backend {
                StageBackend::Ppt(lease)
                    if lease.open_ready
                        && current.effect_open.is_some()
                        && lease.visibility_request.is_none()
                        && lease.visible != Some(true)
                        && lease.visibility_attempts < 6
                        && lease.visibility_retry_at.is_none_or(|at| now >= at) =>
                {
                    Some(current.generation)
                }
                _ => None,
            }
        });
        if let Some(generation) = visibility_retry {
            if self.request_ppt_visibility(generation).is_err() {
                presentator_diagnostics::jlog!(
                    "[TauriStage] PPT_VISIBILITY_RETRY gen={generation} attempt_failed"
                );
            }
        }
        let released = self.closing.as_ref().is_some_and(|closing| {
            closing
                .release_rx
                .as_ref()
                .is_some_and(|rx| rx.try_recv().is_ok())
        });
        if released {
            if let Some(mut closing) = self.closing.take() {
                let effects: Vec<_> = closing.effects.drain(..).collect();
                for (id, _) in effects {
                    self.enqueue_close_completion(id, closing.generation);
                }
                self.enqueue_observation(
                    closing.generation,
                    closing.group_id,
                    &closing.material_sha256,
                    closing.kind,
                    PlaybackPhase::Idle,
                    None,
                );
                self.ledger.record_released(closing.generation);
            }
        }
        let expired_open = self.current.as_mut().and_then(|current| {
            if now >= current.expires_at {
                current
                    .effect_open
                    .take()
                    .map(|id| (id, current.generation))
            } else {
                None
            }
        });
        if let Some((id, generation)) = expired_open {
            self.enqueue_result(
                id,
                generation,
                EffectStatus::Unconfirmed,
                Some("локальный Open не подтверждён до deadline".into()),
            );
        }
        let ppt_closed = self.closing.as_ref().and_then(|closing| {
            if closing.kind == MaterialKind::PowerPoint {
                closing.ppt_hwnd.filter(|hwnd| *hwnd != 0).map(|hwnd| {
                    (
                        closing.generation,
                        !crate::engines::powerpoint::slideshow_window_visible(hwnd),
                    )
                })
            } else {
                None
            }
        });
        if let Some((generation, true)) = ppt_closed {
            self.complete_close(generation, MaterialKind::PowerPoint, window);
        }
        if let Some(closing) = self.closing.as_ref() {
            if now >= closing.deadline {
                let effects = closing.effects.clone();
                let generation = closing.generation;
                let kind = closing.kind;
                if kind == MaterialKind::Video {
                    if let Some(lease) = self.video.take() {
                        if lease.generation == generation {
                            self.retired_video = Some(RetiredVideo {
                                generation,
                                group_id: lease.group_id,
                                material_sha256: lease.material_sha256.clone(),
                            });
                        } else {
                            self.video = Some(lease);
                        }
                    }
                }
                for (id, _) in effects {
                    self.enqueue_result(
                        id,
                        generation,
                        EffectStatus::Unconfirmed,
                        Some("локальный Close не подтверждён до deadline".into()),
                    );
                }
                self.closing = None;
                presentator_diagnostics::jlog!(
                    "[TauriStage] CLOSE_TIMEOUT gen={generation} kind={kind:?} retired={}",
                    self.retired_video.is_some()
                );
            }
        }
        let mut expired_steps = Vec::new();
        let mut index = 0;
        while index < self.pending_steps.len() {
            if self.pending_steps[index].deadline <= now {
                expired_steps.push(self.pending_steps.remove(index));
            } else {
                index += 1;
            }
        }
        for pending in expired_steps {
            self.enqueue_result(
                pending.effect_id,
                pending.generation,
                EffectStatus::Unconfirmed,
                Some("локальный шаг не подтверждён до deadline".into()),
            );
        }
        let mut expired_video = Vec::new();
        let mut index = 0;
        while index < self.pending_video.len() {
            if self.pending_video[index].deadline <= now {
                expired_video.push(self.pending_video.remove(index));
            } else {
                index += 1;
            }
        }
        for pending in expired_video {
            self.enqueue_result(
                pending.effect_id,
                pending.generation,
                EffectStatus::Unconfirmed,
                Some("видео не подтвердило команду до deadline".into()),
            );
        }
        let mut expired_render = Vec::new();
        let mut index = 0;
        while index < self.pending_render.len() {
            if self.pending_render[index].3 <= now {
                expired_render.push(self.pending_render.remove(index));
            } else {
                index += 1;
            }
        }
        for pending in expired_render {
            self.enqueue_result(
                pending.0,
                pending.1,
                EffectStatus::Unconfirmed,
                Some("PDF страница не подготовлена до deadline".into()),
            );
        }
        self.apply_video_surface();
    }

    fn drain_pdf(&mut self, window: &mut Option<StageWindow>) {
        let mut update: Option<(u64, u64, String, u32, u32, u32, Vec<u8>)> = None;
        let mut error = None;
        {
            let Some(current) = self.current.as_mut() else { return };
            let StageBackend::Pdf(lease) = &mut current.backend else {
                return;
            };
            while let Ok(event) = lease.events.try_recv() {
                match event {
                    presentator_engines::pdf::PdfEvent::Page { key, image } => {
                        let page = key.page as u32 + 1;
                        if let Some(want) = lease.want_page {
                            if page != want {
                                continue;
                            }
                        }
                        if let Ok((width, height, rgba)) = image_to_rgba(&image) {
                            lease.image = Some((width, height, rgba.clone()));
                            lease.current = page;
                            if lease.want_page == Some(page) {
                                lease.want_page = None;
                            }
                            set_probe_observed_slide(Some(lease.current));
                            presentator_diagnostics::jlog!(
                                "[TauriStage] PDF_PAGE_OBSERVED generation={} page={} requested={:?}",
                                current.generation,
                                page,
                                lease.want_page,
                            );
                            update = Some((
                                current.generation,
                                current.group_id,
                                current.material_sha256.clone(),
                                lease.current,
                                width,
                                height,
                                rgba,
                            ));
                        }
                    }
                    presentator_engines::pdf::PdfEvent::PageErr { key, msg } => {
                        let page = key.page as u32 + 1;
                        if lease.want_page == Some(page) {
                            lease.want_page = None;
                        }
                        error = Some((current.generation, page, msg));
                    }
                    _ => {}
                }
            }
        }
        if let Some((generation, page, msg)) = error {
            self.last_error = Some(msg.clone());
            if let Some(index) = self
                .pending_render
                .iter()
                .position(|pending| pending.1 == generation && pending.2 == page)
            {
                let pending = self.pending_render.remove(index);
                self.enqueue_result(
                    pending.0,
                    generation,
                    EffectStatus::Failed,
                    Some(msg),
                );
            }
        }
        if let Some((generation, group_id, sha, page, width, height, rgba)) = update {
            if let Some(window) = window.as_mut() {
                window.show_image(width, height, &rgba);
            }
            self.enqueue_observation(
                generation,
                group_id,
                &sha,
                MaterialKind::Pdf,
                PlaybackPhase::Active,
                Some(PlaybackPosition {
                    slide: Some(page),
                    click: None,
                    click_count: None,
                }),
            );
            if let Some(index) = self
                .pending_render
                .iter()
                .position(|pending| pending.1 == generation && pending.2 == page)
            {
                let pending = self.pending_render.remove(index);
                self.enqueue_result(pending.0, generation, EffectStatus::Completed, None);
            }
        }
    }

    fn apply(&mut self, effect: PlatformEffect, window: &mut Option<StageWindow>) {
        match effect {
            PlatformEffect::LocalOpen {
                id,
                generation,
                group_id,
                material_id: _,
                material_sha256,
                size,
                name,
                kind,
                source,
                total_hint,
                standalone,
                target_slide,
                target_click,
                expires_at,
            } => {
                if self.current.is_some() || self.closing.is_some() {
                    self.enqueue_result(
                        id,
                        generation,
                        EffectStatus::Failed,
                        Some("предыдущий локальный ресурс ещё не освобождён".into()),
                    );
                    return;
                }
                if self.video.is_some() || self.retired_video.is_some() {
                    self.enqueue_result(
                        id,
                        generation,
                        EffectStatus::Failed,
                        Some("предыдущий видеоресурс ещё не подтвердил освобождение".into()),
                    );
                    return;
                }
                // Новый материал не наследует кадр предыдущего PDF/Image.
                if let Some(window) = window.as_mut() {
                    window.hide();
                }
                clear_stage_image();
                set_probe_observed_slide(None);
                stage_ppt_hwnd().store(0, Ordering::SeqCst);
                stage_ppt_closing_hwnd().store(0, Ordering::SeqCst);
                stage_ppt_last_closed_hwnd().store(0, Ordering::SeqCst);
                self.enqueue_result(id, generation, EffectStatus::Dispatched, None);
                let lease = CurrentStage {
                    generation,
                    group_id,
                    material_sha256: material_sha256.clone(),
                    kind,
                    standalone,
                    backend: StageBackend::Image,
                    effect_open: Some(id),
                    expires_at,
                };
                self.current = Some(lease);
                let result = match kind {
                    MaterialKind::PowerPoint => self.open_ppt(
                        generation,
                        group_id,
                        &material_sha256,
                        &source,
                        size,
                        &name,
                        total_hint,
                        target_slide,
                        target_click,
                        expires_at,
                        standalone,
                    ),
                    MaterialKind::Pdf => self.open_pdf(
                        generation,
                        group_id,
                        &material_sha256,
                        source,
                        target_slide,
                        window,
                    ),
                    MaterialKind::Image => self.open_image(
                        generation,
                        group_id,
                        &material_sha256,
                        source,
                        window,
                    ),
                    MaterialKind::Video => self.open_video(
                        generation,
                        group_id,
                        &material_sha256,
                        source,
                        window,
                    ),
                    MaterialKind::Audio => Err("локальное аудио не входит в operator stage".into()),
                };
                if let Err(error) = result {
                    if let Some(current) = self.current.take() {
                        self.ledger.record_not_created(
                            current.generation,
                            current.group_id,
                            &current.material_sha256,
                            current.kind,
                        );
                        self.enqueue_result(
                            id,
                            generation,
                            EffectStatus::Failed,
                            Some(error.clone()),
                        );
                        self.enqueue_observation(
                            generation,
                            group_id,
                            &material_sha256,
                            kind,
                            PlaybackPhase::Failed,
                            None,
                        );
                    }
                }
            }
            PlatformEffect::LocalClose {
                id,
                generation,
                group_id,
                material_sha256,
                kind,
                reason,
                expires_at,
            } => {
                self.close_local(
                    id,
                    generation,
                    group_id,
                    &material_sha256,
                    kind,
                    &reason,
                    expires_at,
                    window,
                );
            }
            PlatformEffect::CloseLocalGroup {
                id,
                generation,
                group_id,
                material_sha256,
                ..
            } => {
                if self.current.as_ref().is_some_and(|current| {
                    current.group_id == group_id
                        && current
                            .material_sha256
                            .eq_ignore_ascii_case(&material_sha256)
                }) {
                    let kind = self.current.as_ref().map(|current| current.kind);
                    if let Some(kind) = kind {
                        self.close_local(
                            id,
                            generation,
                            group_id,
                            &material_sha256,
                            kind,
                            "group_close",
                            Instant::now() + Duration::from_secs(45),
                            window,
                        );
                    }
                } else {
                    self.enqueue_close_completion(id, generation);
                }
            }
            PlatformEffect::LocalStep {
                id,
                generation,
                group_id,
                material_sha256,
                kind,
                action,
                trigger,
                expires_at,
            } => {
                if !self.matches(generation, group_id, &material_sha256, Some(kind)) {
                    self.enqueue_result(
                        id,
                        generation,
                        EffectStatus::Cancelled,
                        Some("локальный шаг относится к другому движку".into()),
                    );
                    return;
                }
                match kind {
                    MaterialKind::PowerPoint => {
                        let request_id = self.request_id();
                        let nav = match action {
                            presentator_application::playback::PlaybackNavAction::Next => {
                                NavAction::Next
                            }
                            presentator_application::playback::PlaybackNavAction::Previous => {
                                NavAction::Previous
                            }
                            presentator_application::playback::PlaybackNavAction::GoTo(_) | presentator_application::playback::PlaybackNavAction::GoToLastViewed(_) => {
                                self.enqueue_result(
                                    id,
                                    generation,
                                    EffectStatus::Failed,
                                    Some("временный Native PPTX использует существующий Next/Previous route".into()),
                                );
                                return;
                            }
                            presentator_application::playback::PlaybackNavAction::ActivateTrigger => {
                                self.enqueue_result(
                                    id,
                                    generation,
                                    EffectStatus::Failed,
                                    Some(if trigger.is_some() {
                                        "diagnostic Native Controller не исполняет OOXML trigger".into()
                                    } else {
                                        "trigger identity отсутствует".into()
                                    }),
                                );
                                return;
                            }
                            presentator_application::playback::PlaybackNavAction::MediaControl(_) => {
                                self.enqueue_result(
                                    id,
                                    generation,
                                    EffectStatus::Failed,
                                    Some("media action требует LocalMediaControl".into()),
                                );
                                return;
                            }
                        };
                        match self.ppt.native_action(generation, request_id, nav) {
                            Ok(()) => {
                                self.enqueue_result(id, generation, EffectStatus::Dispatched, None);
                                self.pending_steps.push(PendingStep {
                                    effect_id: id,
                                    generation,
                                    request_id,
                                    deadline: expires_at,
                                });
                            }
                            Err(error) => {
                                self.enqueue_result(id, generation, EffectStatus::Failed, Some(error));
                            }
                        }
                    }
                    MaterialKind::Pdf => {
                        let previous_want = self.current.as_ref().and_then(|current| {
                            match &current.backend {
                                StageBackend::Pdf(lease) => lease.want_page,
                                _ => None,
                            }
                        });
                        let next = self.pdf_step(action);
                        let current_want = self.current.as_ref().and_then(|current| {
                            match &current.backend {
                                StageBackend::Pdf(lease) => lease.want_page,
                                _ => None,
                            }
                        });
                        if previous_want.is_some() && previous_want != current_want {
                            self.cancel_pdf_renders(
                                generation,
                                "PDF render заменён более новым navigation intent",
                            );
                        }
                        match next {
                            Ok(Some(page)) => {
                                self.enqueue_result(id, generation, EffectStatus::Dispatched, None);
                                self.pending_render.push((id, generation, page, expires_at));
                            }
                            Ok(None) => {
                                self.enqueue_result(id, generation, EffectStatus::Completed, None);
                            }
                            Err(error) => {
                                self.enqueue_result(id, generation, EffectStatus::Failed, Some(error));
                            }
                        }
                    }
                    _ => {
                        self.enqueue_result(
                            id,
                            generation,
                            EffectStatus::Cancelled,
                            Some("формат не поддерживает локальную навигацию".into()),
                        );
                    }
                }
            }
            PlatformEffect::LocalMediaControl {
                id,
                generation,
                ..
            } => {
                self.enqueue_result(
                    id,
                    generation,
                    EffectStatus::Failed,
                    Some("Windows StageHost не исполняет OOXML embedded media action".into()),
                );
            }
            PlatformEffect::LocalRebind {
                id,
                generation,
                from_group_id,
                group_id,
                material_sha256,
                standalone,
                ..
            } => {
                let matches = self.current.as_ref().is_some_and(|current| {
                    current.generation == generation
                        && current.group_id == from_group_id
                        && current.material_sha256.eq_ignore_ascii_case(&material_sha256)
                });
                if matches {
                    if let Some(current) = self.current.as_mut() {
                        current.group_id = group_id;
                        current.standalone = standalone;
                        if let StageBackend::Video(lease) = &mut current.backend {
                            lease.group_id = group_id;
                        }
                    }
                    self.enqueue_result(id, generation, EffectStatus::Completed, None);
                } else {
                    self.enqueue_result(
                        id,
                        generation,
                        EffectStatus::Cancelled,
                        Some("rebind относится к другому встроенному ресурсу".into()),
                    );
                }
            }
            PlatformEffect::LocalVideoControl {
                id,
                generation,
                group_id,
                material_sha256,
                control,
                expires_at,
            } => {
                self.video_control(id, generation, Some((group_id, &material_sha256)), control, expires_at);
            }
            PlatformEffect::VideoControl {
                id,
                generation,
                group_id,
                material_sha256,
                control,
                expires_at,
            } => {
                self.video_control(id, generation, Some((group_id, &material_sha256)), control, expires_at);
            }
            PlatformEffect::RasterRecheck { .. } | PlatformEffect::SceneMaterialStarted { .. } => {}
        }
    }

    fn matches(
        &self,
        generation: u64,
        group_id: u64,
        sha: &str,
        kind: Option<MaterialKind>,
    ) -> bool {
        self.current.as_ref().is_some_and(|current| {
            current.generation == generation
                && current.group_id == group_id
                && current.material_sha256.eq_ignore_ascii_case(sha)
                && kind.is_none_or(|kind| current.kind == kind)
        })
    }

    fn close_local(
        &mut self,
        id: EffectId,
        generation: u64,
        group_id: u64,
        sha: &str,
        kind: MaterialKind,
        reason: &str,
        expires_at: Instant,
        window: &mut Option<StageWindow>,
    ) {
        if let Some(closing) = self.closing.as_mut() {
            // Повторный Close того же ресурса не создаёт второй lifecycle:
            // он добавляется в ожидающее подтверждение первого Close.
            if closing.generation == generation
                && closing.group_id == group_id
                && closing.material_sha256.eq_ignore_ascii_case(sha)
                && closing.kind == kind
            {
                closing.effects.push((id, expires_at));
                closing.deadline = closing.deadline.max(expires_at);
                self.enqueue_result(id, generation, EffectStatus::Dispatched, None);
            } else {
                self.enqueue_result(
                    id,
                    generation,
                    EffectStatus::Cancelled,
                    Some("другой локальный ресурс уже освобождается".into()),
                );
            }
            return;
        }
        let current_generation = self
            .current
            .as_ref()
            .map(|current| current.generation)
            .or_else(|| self.closing.as_ref().map(|closing| closing.generation))
            .unwrap_or_else(|| generation.saturating_add(1));
        let Some(current) = self.current.take() else {
            let outcome =
                self.ledger
                    .classify_absent(generation, group_id, sha, kind, current_generation);
            let (status, message) = match outcome {
                presentator_engine_api::ReleaseOutcome::NeverCreated
                | presentator_engine_api::ReleaseOutcome::AlreadyReleased => {
                    (EffectStatus::Completed, None)
                }
                _ => (
                    EffectStatus::Unconfirmed,
                    Some("состояние локального ресурса неизвестно".into()),
                ),
            };
            self.enqueue_result(id, generation, status, message);
            return;
        };
        if current.generation != generation
            || current.group_id != group_id
            || !current.material_sha256.eq_ignore_ascii_case(sha)
            || current.kind != kind
        {
            self.current = Some(current);
            self.enqueue_result(
                id,
                generation,
                EffectStatus::Cancelled,
                Some("Close не соответствует текущему локальному ресурсу".into()),
            );
            return;
        }
        self.cancel_pending_operations(generation);
        let mut release_rx = None;
        let mut immediate = false;
        let ppt_hwnd = match &current.backend {
            StageBackend::Ppt(lease) => Some(lease.hwnd),
            _ => None,
        };
        set_probe_observed_slide(None);
        if let Some(hwnd) = ppt_hwnd.filter(|hwnd| *hwnd != 0) {
            stage_ppt_closing_hwnd().store(hwnd, Ordering::SeqCst);
        }
        if let Some(open_id) = current.effect_open {
            self.enqueue_result(
                open_id,
                generation,
                EffectStatus::Cancelled,
                Some("локальный ресурс закрыт до подтверждения Open".into()),
            );
        }
        match current.backend {
            StageBackend::Ppt(_) => {
                self.ppt.close_generation(generation);
            }
            StageBackend::Pdf(mut lease) => {
                if let Some(window) = window.as_mut() {
                    window.hide();
                }
                clear_stage_image();
                release_rx = lease.renderer.stop_async();
                if release_rx.is_none() {
                    // Renderer не имеет незавершённых worker-потоков: страницы
                    // и документ освобождаются вместе с lease детерминированно.
                    immediate = true;
                }
            }
            StageBackend::Image => {
                if let Some(window) = window.as_mut() {
                    window.hide();
                }
                clear_stage_image();
                immediate = true;
            }
            StageBackend::Video(mut lease) => {
                let _ = lease.video.stop_async();
                self.video = Some(lease);
            }
        }
        if immediate {
            self.enqueue_result(id, generation, EffectStatus::Completed, None);
            self.enqueue_observation(
                generation,
                group_id,
                sha,
                kind,
                PlaybackPhase::Idle,
                None,
            );
            self.ledger.record_present(generation, group_id, sha, kind);
            self.ledger.record_released(generation);
            return;
        }
        self.enqueue_result(id, generation, EffectStatus::Dispatched, None);
        self.closing = Some(ClosingStage {
            generation,
            group_id,
            material_sha256: sha.to_string(),
            kind,
            effects: vec![(id, expires_at)],
            deadline: expires_at,
            release_rx,
            ppt_hwnd,
        });
        self.ledger.record_present(generation, group_id, sha, kind);
        presentator_diagnostics::jlog!(
            "[TauriStage] CLOSE_REQUEST gen={generation} group={group_id} kind={kind:?} reason={reason}"
        );
    }

    fn open_ppt(
        &mut self,
        generation: u64,
        group_id: u64,
        sha: &str,
        source: &PathBuf,
        _size: u64,
        _name: &str,
        _total_hint: Option<u32>,
        target_slide: Option<u32>,
        target_click: Option<i32>,
        expires_at: Instant,
        _standalone: bool,
    ) -> Result<(), String> {
        self.ppt
            .open_operator(generation, source, true, "", None, 0, sha)
            .map_err(|error| {
                self.ledger.record_not_created(generation, group_id, sha, MaterialKind::PowerPoint);
                error
            })?;
        if let Some(current) = self.current.as_mut() {
            current.backend = StageBackend::Ppt(PptLease {
                hwnd: 0,
                total: None,
                observed_slide: None,
                observed_click: None,
                observed_click_count: None,
                last_observation: None,
                requested_slide: target_slide,
                requested_click: target_click,
                open_ready: false,
                visible: None,
                visibility_request: None,
                visibility_attempts: 0,
                visibility_retry_at: None,
                goto_request: None,
            });
            current.expires_at = expires_at;
        }
        Ok(())
    }

    fn open_pdf(
        &mut self,
        generation: u64,
        group_id: u64,
        sha: &str,
        source: PathBuf,
        target_slide: Option<u32>,
        window: &mut Option<StageWindow>,
    ) -> Result<(), String> {
        let (pages, _) = presentator_engines::pdf::inspect_pdf(&source)?;
        if target_slide == Some(0) {
            return Err("PDF страница 0 недопустима".into());
        }
        let target = target_slide.unwrap_or(1).max(1);
        if target as usize > pages {
            return Err(format!(
                "PDF страница {target} вне диапазона 1..{pages}"
            ));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let sink: presentator_engines::pdf::PdfEventSink = Arc::new(move |event| {
            let _ = tx.send(event);
        });
        let renderer = presentator_engines::pdf::Renderer::new(
            sink,
            || {},
            "hayro",
            || Ok(None),
        );
        renderer.prepare(1, source.clone());
        let key = presentator_engines::pdf::PageKey {
            id: target as u64,
            page: (target - 1) as usize,
            w: 1920,
            h: 1080,
            thumb: false,
            view: presentator_engines::pdf::FULL_VIEW,
        };
        renderer.want(&source, vec![key]);
        let mut image = None;
        let mut actual_page = None;
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(presentator_engines::pdf::PdfEvent::Page { key, image: buffer }) => {
                    image = Some(image_to_rgba(&buffer)?);
                    actual_page = Some(key.page as u32 + 1);
                    break;
                }
                Ok(presentator_engines::pdf::PdfEvent::PageErr { msg, .. }) => {
                    return Err(msg);
                }
                Ok(_) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("PDF renderer завершился".into());
                }
            }
        }
        let actual_page = actual_page
            .ok_or_else(|| format!("PDF страница {target} не подготовлена"))?;
        let (width, height, rgba) = image.ok_or_else(|| "PDF page не подготовлена".to_string())?;
        if let Some(window) = window.as_mut() {
            window.show_image(width, height, &rgba);
        }
        if let Some(current) = self.current.as_mut() {
            current.backend = StageBackend::Pdf(PdfLease {
                renderer,
                events: rx,
                pages,
                current: actual_page,
                image: Some((width, height, rgba)),
                want_page: None,
            });
        }
        self.ledger.record_present(generation, group_id, sha, MaterialKind::Pdf);
        set_probe_observed_slide(Some(actual_page));
        if let Some(current) = self.current.as_mut() {
            if let Some(id) = current.effect_open.take() {
                self.enqueue_result(id, generation, EffectStatus::Completed, None);
            }
        }
        self.enqueue_observation(
            generation,
            group_id,
            sha,
            MaterialKind::Pdf,
            PlaybackPhase::Active,
            Some(PlaybackPosition {
                slide: Some(actual_page),
                click: None,
                click_count: None,
            }),
        );
        Ok(())
    }

    fn open_image(
        &mut self,
        generation: u64,
        group_id: u64,
        sha: &str,
        source: PathBuf,
        window: &mut Option<StageWindow>,
    ) -> Result<(), String> {
        let decoded = image::open(&source).map_err(|error| format!("image: {error}"))?;
        let fitted = decoded.resize(1920, 1080, image::imageops::FilterType::Triangle);
        let (width, height) = (fitted.width(), fitted.height());
        let rgba = fitted.to_rgba8().into_raw();
        if let Some(window) = window.as_mut() {
            window.show_image(width, height, &rgba);
        }
        if let Some(current) = self.current.as_mut() {
            current.backend = StageBackend::Image;
        }
        self.ledger.record_present(generation, group_id, sha, MaterialKind::Image);
        set_probe_observed_slide(Some(1));
        if let Some(current) = self.current.as_mut() {
            if let Some(id) = current.effect_open.take() {
                self.enqueue_result(id, generation, EffectStatus::Completed, None);
            }
        }
        self.enqueue_observation(
            generation,
            group_id,
            sha,
            MaterialKind::Image,
            PlaybackPhase::Active,
            Some(PlaybackPosition {
                slide: Some(1),
                click: None,
                click_count: None,
            }),
        );
        Ok(())
    }

    fn open_video(
        &mut self,
        generation: u64,
        group_id: u64,
        sha: &str,
        source: PathBuf,
        _window: &mut Option<StageWindow>,
    ) -> Result<(), String> {
        let video_tx = self.video_tx.clone();
        let event_generation = generation;
        let video = if let Some(parent) = self.operator_parent {
            Video::start_embedded(&source, parent, self.muted, move |event| {
                let _ = video_tx.try_send((event_generation, event));
            })
        } else {
            // Headless executor не имеет главного HWND. Production Controller
            // всегда передаёт parent и использует только embedded surface.
            let video = Video::start_operator(&source, None, self.muted, move |event| {
                let _ = video_tx.try_send((event_generation, event));
            });
            video.set_visible(true);
            video
        };
        self.applied_video_surface = None;
        if let Some(current) = self.current.as_mut() {
            current.backend = StageBackend::Video(VideoLease {
                generation,
                group_id,
                material_sha256: sha.to_string(),
                video,
                phase: PlaybackPhase::Preparing,
                ready: false,
                position: 0.0,
                duration: 0.0,
                playing: false,
                stopped: false,
                muted: None,
                pos_seq: 0,
                stop_seq: 0,
                mute_seq: 0,
            });
        }
        self.ledger.record_present(generation, group_id, sha, MaterialKind::Video);
        Ok(())
    }

    fn pdf_step(
        &mut self,
        action: presentator_application::playback::PlaybackNavAction,
    ) -> Result<Option<u32>, String> {
        let Some(current) = self.current.as_mut() else {
            return Err("PDF не открыт".into());
        };
        let StageBackend::Pdf(lease) = &mut current.backend else {
            return Err("активный ресурс не PDF".into());
        };
        let base = lease.want_page.unwrap_or(lease.current);
        let next = match action {
            presentator_application::playback::PlaybackNavAction::Next => {
                (base as usize + 1).min(lease.pages)
            }
            presentator_application::playback::PlaybackNavAction::Previous => {
                (base as usize).saturating_sub(1).max(1)
            }
            presentator_application::playback::PlaybackNavAction::GoTo(page) => {
                if page == 0 || page as usize > lease.pages {
                    return Err(format!("PDF страница {page} вне диапазона 1..{}", lease.pages));
                }
                page as usize
            }
            presentator_application::playback::PlaybackNavAction::GoToLastViewed(_) => {
                return Err("LastViewed применяется только к OOXML PowerPoint".into());
            }
            presentator_application::playback::PlaybackNavAction::ActivateTrigger => {
                return Err("PDF не поддерживает PPTX trigger".into());
            }
            presentator_application::playback::PlaybackNavAction::MediaControl(_) => {
                return Err("PDF не поддерживает PPTX media action".into());
            }
        } as u32;
        if next == base {
            return Ok(None);
        }
        let cancel_render = next == lease.current;
        let source = self
            .handle
            .snapshot()
            .materials
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(&current.material_sha256))
            })
            .map(|material| material.src.clone())
            .ok_or_else(|| "PDF source потерян".to_string())?;
        let key = presentator_engines::pdf::PageKey {
            id: next as u64,
            page: (next - 1) as usize,
            w: 1920,
            h: 1080,
            thumb: false,
            view: presentator_engines::pdf::FULL_VIEW,
        };
        if cancel_render {
            lease.want_page = None;
            lease.renderer.want(&source, Vec::new());
            return Ok(None);
        }
        lease.want_page = Some(next);
        presentator_diagnostics::jlog!(
            "[TauriStage] PDF_NAV_REQUEST generation={} current={} target={} engine={:?}",
            current.generation,
            lease.current,
            next,
            lease.renderer.engine(),
        );
        lease.renderer.want(&source, vec![key]);
        Ok(Some(next))
    }

    fn cancel_pdf_renders(&mut self, generation: u64, reason: &str) {
        let mut cancelled = Vec::new();
        let mut index = 0;
        while index < self.pending_render.len() {
            if self.pending_render[index].1 == generation {
                cancelled.push(self.pending_render.remove(index).0);
            } else {
                index += 1;
            }
        }
        for id in cancelled {
            self.enqueue_result(id, generation, EffectStatus::Cancelled, Some(reason.into()));
        }
    }

    fn cancel_pending_operations(&mut self, generation: u64) {
        self.cancel_pdf_renders(generation, "операция отменена закрытием локального ресурса");
        let mut steps = Vec::new();
        let mut index = 0;
        while index < self.pending_steps.len() {
            if self.pending_steps[index].generation == generation {
                steps.push(self.pending_steps.remove(index).effect_id);
            } else {
                index += 1;
            }
        }
        for id in steps {
            self.enqueue_result(
                id,
                generation,
                EffectStatus::Cancelled,
                Some("операция отменена закрытием локального ресурса".into()),
            );
        }
        let mut video = Vec::new();
        let mut index = 0;
        while index < self.pending_video.len() {
            if self.pending_video[index].generation == generation {
                video.push(self.pending_video.remove(index).effect_id);
            } else {
                index += 1;
            }
        }
        for id in video {
            self.enqueue_result(
                id,
                generation,
                EffectStatus::Cancelled,
                Some("операция отменена закрытием локального ресурса".into()),
            );
        }
    }

    fn video_control(
        &mut self,
        id: EffectId,
        generation: u64,
        identity: Option<(u64, &str)>,
        control: presentator_fleet::protocol::VideoControl,
        expires_at: Instant,
    ) {
        let valid = self.current.as_ref().is_some_and(|current| {
            current.generation == generation
                && matches!(current.backend, StageBackend::Video(_))
                && identity.is_none_or(|(group_id, sha)| {
                    current.group_id == group_id
                        && current.material_sha256.eq_ignore_ascii_case(sha)
                })
        });
        if !valid {
            self.enqueue_result(
                id,
                generation,
                EffectStatus::Cancelled,
                Some("видео относится к другому показу или поколению".into()),
            );
            return;
        }
        let current = self.current.as_mut().expect("checked");
        let StageBackend::Video(lease) = &mut current.backend else {
            unreachable!("checked video backend");
        };
        let issued_pos_seq = lease.pos_seq;
        let issued_stop_seq = lease.stop_seq;
        let issued_mute_seq = lease.mute_seq;
        let was_playing = lease.playing;
        let was_stopped = lease.stopped;
        let was_muted = lease.muted;
        let start_position = lease.position;
        let result = match control {
            presentator_fleet::protocol::VideoControl::Start
            | presentator_fleet::protocol::VideoControl::Resume => {
                lease.video.resume();
                Ok(())
            }
            presentator_fleet::protocol::VideoControl::Pause => {
                lease.video.pause();
                Ok(())
            }
            presentator_fleet::protocol::VideoControl::Stop => {
                lease.video.stop();
                Ok(())
            }
            presentator_fleet::protocol::VideoControl::Restart => {
                lease.video.restart();
                Ok(())
            }
            presentator_fleet::protocol::VideoControl::Seek(seconds) => {
                if !seconds.is_finite() || !(0.0..=86_400.0).contains(&seconds) {
                    Err("некорректная позиция видео".into())
                } else {
                    lease.video.seek_to(seconds);
                    Ok(())
                }
            }
            presentator_fleet::protocol::VideoControl::SetMuted(muted) => {
                lease.video.set_muted(muted);
                Ok(())
            }
        };
        match result {
            Ok(()) => {
                let immediately_satisfied = match control {
                    presentator_fleet::protocol::VideoControl::Pause => !was_playing,
                    presentator_fleet::protocol::VideoControl::Start
                    | presentator_fleet::protocol::VideoControl::Resume => was_playing,
                    presentator_fleet::protocol::VideoControl::Stop => was_stopped,
                    presentator_fleet::protocol::VideoControl::Restart => start_position <= 1.0,
                    presentator_fleet::protocol::VideoControl::Seek(seconds) => {
                        (start_position - seconds).abs() <= 1.0
                    }
                    presentator_fleet::protocol::VideoControl::SetMuted(muted) => {
                        was_muted == Some(muted)
                    }
                };
                if immediately_satisfied {
                    self.enqueue_result(id, generation, EffectStatus::Completed, None);
                    return;
                }
                self.enqueue_result(id, generation, EffectStatus::Dispatched, None);
                self.pending_video.push(PendingVideoEffect {
                    effect_id: id,
                    generation,
                    control: control.clone(),
                    deadline: expires_at,
                    issued_pos_seq,
                    issued_stop_seq,
                    issued_mute_seq,
                    seek_target: match control {
                        presentator_fleet::protocol::VideoControl::Seek(seconds) => Some(seconds),
                        presentator_fleet::protocol::VideoControl::Restart => Some(0.0),
                        _ => None,
                    },
                });
            }
            Err(error) => self.enqueue_result(id, generation, EffectStatus::Failed, Some(error)),
        }
    }

    fn on_video_event(&mut self, generation: u64, event: VideoEvent) {
        if matches!(event, VideoEvent::Closed) {
            self.on_video_closed(generation);
            return;
        }
        let matches_current = self.current.as_ref().is_some_and(|current| {
            current.generation == generation && matches!(current.backend, StageBackend::Video(_))
        });
        if !matches_current {
            // Позднее событие предыдущего VideoRuntime не меняет новый ресурс.
            return;
        }
        match event {
            VideoEvent::Ready(duration) => {
                let identity = if let Some(current) = self.current.as_mut() {
                    if let StageBackend::Video(lease) = &mut current.backend {
                        lease.ready = true;
                        lease.phase = PlaybackPhase::Active;
                        lease.duration = duration;
                        Some((
                            current.generation,
                            current.group_id,
                            current.material_sha256.clone(),
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some((generation, group_id, sha)) = identity {
                    self.send_video_observation(generation, group_id, &sha, true);
                    self.complete_video_open();
                }
            }
            VideoEvent::Pos { pos, dur, playing } => {
                let playback_changed = self
                    .current_video()
                    .is_some_and(|lease| lease.playing != playing);
                if let Some(lease) = self.current_video() {
                    lease.position = pos;
                    lease.duration = dur;
                    lease.playing = playing;
                    lease.stopped = false;
                    lease.pos_seq = lease.pos_seq.wrapping_add(1);
                    lease.phase = PlaybackPhase::Active;
                }
                let command_pending = !self.pending_video.is_empty();
                self.send_current_video_observation(playback_changed || command_pending);
                self.resolve_video_pending();
            }
            VideoEvent::Stopped => {
                if let Some(lease) = self.current_video() {
                    lease.position = 0.0;
                    lease.playing = false;
                    lease.stopped = true;
                    lease.pos_seq = lease.pos_seq.wrapping_add(1);
                    lease.stop_seq = lease.stop_seq.wrapping_add(1);
                }
                self.send_current_video_observation(true);
                self.resolve_video_pending();
            }
            VideoEvent::Ended => {
                if let Some(lease) = self.current_video() {
                    lease.playing = false;
                    lease.stopped = true;
                    lease.pos_seq = lease.pos_seq.wrapping_add(1);
                }
                self.send_current_video_observation(true);
                self.resolve_video_pending();
            }
            VideoEvent::Mute {
                desired,
                confirmed,
                error,
            } => {
                if let Some(lease) = self.current_video() {
                    if let Some(confirmed) = confirmed {
                        lease.muted = Some(confirmed);
                        lease.mute_seq = lease.mute_seq.wrapping_add(1);
                    }
                }
                if let Some(error) = error {
                    self.fail_video_mute(desired, error);
                }
                self.send_current_video_observation(true);
                self.resolve_video_pending();
            }
            VideoEvent::Error(error) => {
                self.last_error = Some(error.clone());
                let (group_id, sha, effect_open) = match self.current.as_ref() {
                    Some(current) => (
                        current.group_id,
                        current.material_sha256.clone(),
                        current.effect_open,
                    ),
                    None => return,
                };
                if let Some(id) = effect_open {
                    self.enqueue_result(
                        id,
                        generation,
                        EffectStatus::Failed,
                        Some(error.clone()),
                    );
                    if let Some(current) = self.current.as_mut() {
                        current.effect_open = None;
                    }
                    self.enqueue_observation(
                        generation,
                        group_id,
                        &sha,
                        MaterialKind::Video,
                        PlaybackPhase::Failed,
                        None,
                    );
                } else {
                    let video = self.current_video_snapshot().unwrap_or_default();
                    self.enqueue_video_observation(
                        generation,
                        group_id,
                        &sha,
                        PlaybackPhase::Failed,
                        video,
                    );
                }
            }
            VideoEvent::Window(hwnd) => {
                stage_video_generation().store(generation, Ordering::SeqCst);
                stage_video_hwnd().store(hwnd, Ordering::SeqCst);
            }
            VideoEvent::KeySpace => {
                let control = self.current_video().map(|lease| {
                    if lease.playing {
                        presentator_fleet::protocol::VideoControl::Pause
                    } else {
                        presentator_fleet::protocol::VideoControl::Resume
                    }
                });
                if let Some(control) = control {
                    let _ = self.handle.try_submit(AppCommand::VideoControl {
                        agent_id: None,
                        control,
                    });
                }
            }
            VideoEvent::KeySeek(delta) => {
                let target = self.current_video().map(|lease| {
                    (lease.position + f64::from(delta)).clamp(0.0, 86_400.0)
                });
                if let Some(seconds) = target {
                    let _ = self.handle.try_submit(AppCommand::VideoControl {
                        agent_id: None,
                        control: presentator_fleet::protocol::VideoControl::Seek(seconds),
                    });
                }
            }
            VideoEvent::Closed => unreachable!("handled above"),
        }
    }

    fn on_video_closed(&mut self, generation: u64) {
        if stage_video_generation().load(Ordering::SeqCst) == generation {
            stage_video_generation().store(0, Ordering::SeqCst);
            stage_video_hwnd().store(0, Ordering::SeqCst);
        }
        if self.video_surface.as_ref().is_some_and(|surface| surface.generation == generation) {
            self.video_surface = None;
            self.applied_video_surface = None;
        }
        if let Some(retired) = self.retired_video.as_ref() {
            if retired.generation == generation {
                let retired = self.retired_video.take().expect("checked");
                self.ledger.record_released(generation);
                self.enqueue_observation(
                    retired.generation,
                    retired.group_id,
                    &retired.material_sha256,
                    MaterialKind::Video,
                    PlaybackPhase::Idle,
                    None,
                );
                presentator_diagnostics::jlog!(
                    "[TauriStage] VIDEO_LATE_CLOSED gen={generation} released=true"
                );
                return;
            }
        }
        if let Some(closing) = self.closing.as_ref() {
            if closing.generation == generation && closing.kind == MaterialKind::Video {
                let mut closing = self.closing.take().expect("checked closing");
                self.video = None;
                self.retired_video = None;
                let effects: Vec<_> = closing.effects.drain(..).collect();
                for (id, _) in effects {
                    self.enqueue_result(id, generation, EffectStatus::Completed, None);
                }
                self.enqueue_observation(
                    generation,
                    closing.group_id,
                    &closing.material_sha256,
                    MaterialKind::Video,
                    PlaybackPhase::Idle,
                    None,
                );
                self.ledger.record_released(generation);
                self.pending_video.retain(|pending| pending.generation != generation);
                self.current = None;
                return;
            }
        }
        let current_matches = self
            .current
            .as_ref()
            .is_some_and(|current| current.generation == generation);
        if !current_matches {
            return;
        }
        let (group_id, sha) = match self.current.as_ref() {
            Some(current) => (current.group_id, current.material_sha256.clone()),
            None => return,
        };
        let open_effect = self.current.as_ref().and_then(|current| current.effect_open);
        self.video = None;
        self.retired_video = None;
        self.current = None;
        self.pending_video.retain(|pending| pending.generation != generation);
        if let Some(id) = open_effect {
            self.enqueue_result(
                id,
                generation,
                EffectStatus::Cancelled,
                Some("видео закрылось до подтверждения Open".into()),
            );
        }
        self.ledger.record_released(generation);
        self.enqueue_observation(
            generation,
            group_id,
            &sha,
            MaterialKind::Video,
            PlaybackPhase::Idle,
            None,
        );
    }

    fn current_video_snapshot(&mut self) -> Option<VideoObservation> {
        self.current_video().map(|lease| VideoObservation {
            position: lease.position,
            duration: lease.duration,
            playing: lease.playing,
            stopped: lease.stopped,
            muted: lease.muted,
            seek_available: lease.ready,
        })
    }

    fn send_current_video_observation(&mut self, force: bool) {
        let Some((generation, group_id, sha)) = self.current.as_ref().map(|current| {
            (
                current.generation,
                current.group_id,
                current.material_sha256.clone(),
            )
        }) else {
            return;
        };
        self.send_video_observation(generation, group_id, &sha, force);
    }

    fn send_video_observation(
        &mut self,
        generation: u64,
        group_id: u64,
        sha: &str,
        force: bool,
    ) {
        let now = Instant::now();
        if !force
            && now.saturating_duration_since(self.last_video_observation)
                < Duration::from_millis(250)
        {
            return;
        }
        let Some(video) = self.current_video_snapshot() else {
            return;
        };
        self.last_video_observation = now;
        self.enqueue_video_observation(
            generation,
            group_id,
            sha,
            PlaybackPhase::Active,
            video,
        );
    }

    fn complete_video_open(&mut self) {
        let payload = match self.current.as_mut() {
            Some(current) if current.kind == MaterialKind::Video => {
                match &mut current.backend {
                    StageBackend::Video(lease) if lease.ready => current
                        .effect_open
                        .take()
                        .map(|id| (id, current.generation, current.group_id, current.material_sha256.clone())),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some((id, generation, _group_id, _sha)) = payload {
            self.enqueue_result(id, generation, EffectStatus::Completed, None);
        }
    }

    fn fail_video_mute(&mut self, desired: bool, error: String) {
        let mut failed = Vec::new();
        let mut index = 0;
        while index < self.pending_video.len() {
            let matches = matches!(
                self.pending_video[index].control,
                presentator_fleet::protocol::VideoControl::SetMuted(value) if value == desired
            );
            if matches {
                failed.push(self.pending_video.remove(index));
            } else {
                index += 1;
            }
        }
        for pending in failed {
            self.enqueue_result(
                pending.effect_id,
                pending.generation,
                EffectStatus::Failed,
                Some(error.clone()),
            );
        }
    }

    fn current_video(&mut self) -> Option<&mut VideoLease> {
        self.current.as_mut().and_then(|current| {
            if let StageBackend::Video(lease) = &mut current.backend {
                Some(lease)
            } else {
                None
            }
        })
    }

    fn current_sha(&self) -> String {
        self.current
            .as_ref()
            .map(|current| current.material_sha256.clone())
            .unwrap_or_default()
    }

    fn resolve_video_pending(&mut self) {
        let Some((generation, position, playing, stopped, muted, pos_seq, stop_seq, mute_seq)) =
            self.current.as_ref().and_then(|current| match &current.backend {
                StageBackend::Video(lease) => Some((
                    current.generation,
                    lease.position,
                    lease.playing,
                    lease.stopped,
                    lease.muted,
                    lease.pos_seq,
                    lease.stop_seq,
                    lease.mute_seq,
                )),
                _ => None,
            })
        else {
            return;
        };
        let now = Instant::now();
        let pending = std::mem::take(&mut self.pending_video);
        for item in pending {
            if item.generation != generation {
                self.enqueue_result(
                    item.effect_id,
                    item.generation,
                    EffectStatus::Cancelled,
                    Some("команда относится к прежнему видео".into()),
                );
                continue;
            }
            let confirmed = match item.control {
                presentator_fleet::protocol::VideoControl::Pause => {
                    item.issued_pos_seq < pos_seq && !playing
                }
                presentator_fleet::protocol::VideoControl::Start
                | presentator_fleet::protocol::VideoControl::Resume => {
                    item.issued_pos_seq < pos_seq && playing
                }
                presentator_fleet::protocol::VideoControl::Stop => {
                    item.issued_stop_seq < stop_seq && stopped
                }
                presentator_fleet::protocol::VideoControl::Restart => {
                    item.issued_pos_seq < pos_seq
                        && position <= 1.0
                        && item.seek_target.is_some_and(|target| target == 0.0)
                }
                presentator_fleet::protocol::VideoControl::Seek(seconds) => {
                    item.issued_pos_seq < pos_seq && (position - seconds).abs() <= 1.0
                }
                presentator_fleet::protocol::VideoControl::SetMuted(desired) => {
                    item.issued_mute_seq < mute_seq && muted == Some(desired)
                }
            };
            if confirmed {
                self.enqueue_result(
                    item.effect_id,
                    item.generation,
                    EffectStatus::Completed,
                    None,
                );
            } else if item.deadline > now {
                self.pending_video.push(item);
            } else {
                self.enqueue_result(
                    item.effect_id,
                    item.generation,
                    EffectStatus::Unconfirmed,
                    Some("видео не подтвердило команду".into()),
                );
            }
        }
    }

    fn shutdown(&mut self, window: &mut Option<StageWindow>) -> bool {
        if let Some(current) = self.current.as_ref() {
            self.ppt.close_generation(current.generation);
        }
        let mut releases = Vec::new();
        if let Some(mut lease) = self.current.take() {
            if let StageBackend::Video(video) = &mut lease.backend {
                releases.extend(video.video.stop_async());
            }
        }
        if let Some(mut lease) = self.video.take() {
            releases.extend(lease.video.stop_async());
        }
        self.retired_video = None;
        self.video_surface = None;
        self.applied_video_surface = None;
        clear_stage_image();
        set_probe_observed_slide(None);
        stage_ppt_hwnd().store(0, Ordering::SeqCst);
        stage_ppt_closing_hwnd().store(0, Ordering::SeqCst);
        stage_ppt_last_closed_hwnd().store(0, Ordering::SeqCst);
        stage_video_generation().store(0, Ordering::SeqCst);
        stage_video_hwnd().store(0, Ordering::SeqCst);
        if let Some(mut window) = window.take() {
            window.destroy();
        }
        self.flush();
        let mut confirmed = true;
        for release in releases {
            if release.recv_timeout(Duration::from_secs(8)).is_err() {
                presentator_diagnostics::jlog!(
                    "[TauriStage] video worker release не подтверждён за 8 с"
                );
                confirmed = false;
            }
        }
        confirmed
    }
}

fn image_to_rgba(buffer: &presentator_engine_api::ImageBuffer) -> Result<(u32, u32, Vec<u8>), String> {
    let width = buffer.width();
    let height = buffer.height();
    let stride = buffer.row_stride();
    let data = buffer.data();
    if width == 0 || height == 0 || stride < width as usize * 4 || data.len() < stride * height as usize {
        return Err("PDF ImageBuffer имеет неверный размер".into());
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for row in data.chunks(stride).take(height as usize) {
        rgba.extend_from_slice(&row[..width as usize * 4]);
    }
    Ok((width, height, rgba))
}

// The window is a plain GDI window. It is deliberately not a hidden egui App:
// the only shared state is the current RGBA frame and a close flag.
fn stage_image() -> &'static Mutex<Option<(u32, u32, Vec<u8>)>> {
    static IMAGE: OnceLock<Mutex<Option<(u32, u32, Vec<u8>)>>> = OnceLock::new();
    IMAGE.get_or_init(|| Mutex::new(None))
}

fn clear_stage_image() {
    if let Ok(mut image) = stage_image().lock() {
        *image = None;
    }
}

fn stage_window_handle() -> &'static std::sync::atomic::AtomicIsize {
    static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    &HWND
}

/// Диагностика production StageHost без утечки Win32 handles в Application API.
pub fn probe_window_visible() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};
        let raw = stage_window_handle().load(Ordering::SeqCst);
        if raw == 0 {
            return false;
        }
        unsafe {
            let hwnd = HWND(raw as *mut _);
            IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool()
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Диагностика фактического observed slide StageHost.
pub fn probe_observed_slide() -> Option<u32> {
    let slide = stage_observed_slide().load(Ordering::SeqCst);
    (slide != 0).then_some(slide)
}

fn stage_observed_slide() -> &'static std::sync::atomic::AtomicU32 {
    static SLIDE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    &SLIDE
}

fn stage_video_hwnd() -> &'static std::sync::atomic::AtomicIsize {
    static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    &HWND
}

fn stage_video_generation() -> &'static AtomicU64 {
    static GENERATION: AtomicU64 = AtomicU64::new(0);
    &GENERATION
}

/// Диагностика дочерней native video surface; HWND не попадает в public DTO.
pub fn probe_video_surface_visible() -> bool {
    #[cfg(windows)]
    {
        let raw = stage_video_hwnd().load(Ordering::SeqCst);
        if raw == 0 || !crate::engines::video::own_window_valid(raw) {
            return false;
        }
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(
                windows::Win32::Foundation::HWND(raw as *mut _),
            )
            .as_bool()
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn stage_ppt_hwnd() -> &'static std::sync::atomic::AtomicIsize {
    static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    &HWND
}

fn stage_ppt_closing_hwnd() -> &'static std::sync::atomic::AtomicIsize {
    static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    &HWND
}

fn stage_ppt_last_closed_hwnd() -> &'static std::sync::atomic::AtomicIsize {
    static HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    &HWND
}

pub fn probe_ppt_window_visible() -> bool {
    let current = stage_ppt_hwnd().load(Ordering::SeqCst);
    let closing = stage_ppt_closing_hwnd().load(Ordering::SeqCst);
    let last = stage_ppt_last_closed_hwnd().load(Ordering::SeqCst);
    crate::engines::powerpoint::slideshow_window_visible(current)
        || crate::engines::powerpoint::slideshow_window_visible(closing)
        || crate::engines::powerpoint::slideshow_window_visible(last)
}

/// `Some(visible)` — есть фактический HWND закрытого показа; `None` —
/// идентичность недоступна, нельзя считать окно закрытым по нулевому HWND.
pub fn probe_ppt_close_verified() -> Option<bool> {
    let hwnd = stage_ppt_last_closed_hwnd().load(Ordering::SeqCst);
    if hwnd == 0 {
        return None;
    }
    if !crate::engines::powerpoint::slideshow_window_valid(hwnd) {
        return Some(false);
    }
    Some(crate::engines::powerpoint::slideshow_window_visible(hwnd))
}

fn set_probe_observed_slide(slide: Option<u32>) {
    stage_observed_slide().store(slide.unwrap_or(0), Ordering::SeqCst);
}

fn stage_close_requested() -> &'static AtomicBool {
    static FLAG: AtomicBool = AtomicBool::new(false);
    &FLAG
}

struct StageWindow {
    hwnd: windows::Win32::Foundation::HWND,
}

impl StageWindow {
    fn show_image(&mut self, width: u32, height: u32, rgba: &[u8]) {
        use windows::Win32::Graphics::Gdi::InvalidateRect;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetForegroundWindow, ShowWindow, SW_SHOW,
        };
        let mut bgra = Vec::with_capacity(rgba.len());
        for pixel in rgba.chunks_exact(4) {
            bgra.push(pixel[2]);
            bgra.push(pixel[1]);
            bgra.push(pixel[0]);
            bgra.push(pixel[3]);
        }
        if let Ok(mut image) = stage_image().lock() {
            *image = Some((width, height, bgra));
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = InvalidateRect(self.hwnd, None, true);
        }
    }

    fn hide(&self) {
        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn pump(&mut self, host: &StageState) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        };
        if stage_close_requested().swap(false, Ordering::SeqCst) {
            return true;
        }
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            // The focused stage receives these keys instead of WebView2.
            if message.hwnd == self.hwnd
                && message.message == 0x0100 // WM_KEYDOWN
                && matches!(message.wParam.0, 0x25 | 0x27)
                && host.current.as_ref().is_some_and(|c| matches!(&c.backend, StageBackend::Pdf(_)))
            {
                use presentator_application::commands::NavigationCommand;
                let step = if message.wParam.0 == 0x27 {
                    NavigationCommand::Next
                } else {
                    NavigationCommand::Previous
                };
                let _ = host.handle.try_submit(AppCommand::Navigate(step));
                continue;
            }
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        false
    }

    fn destroy(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        stage_window_handle().store(0, Ordering::SeqCst);
        clear_stage_image();
    }
}



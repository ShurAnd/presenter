//! Production Tauri Controller composition.
//!
//! Один Application Runtime создаётся до WebView и принадлежит
//! `ApplicationRuntimeOwner`. Tauri windows/IPC только читают стабильный API,
//! отправляют пользовательские команды и получают event revisions. Второй
//! Runtime, второй AgentRegistry и второй transport не создаются.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use presentator_api::commands::UserWorkflowAdapter;
use presentator_api::lifecycle::ApplicationRuntimeOwner;
use presentator_api::resources::{
    ImageFormatDto, PreviewResource, PreviewResourceMetadata, PreviewResourceRef,
    ThumbnailResource, ThumbnailResourceMetadata, ThumbnailResourceRequest,
};
use presentator_api::{
    ApiError, ApiErrorCode, ApiResult, ApplicationApi, EngineGeneration, GroupId,
    RuntimeInstanceId,
};
use presentator_application::commands::{
    AppCommand, CommandReply, FleetCommand, ShowCommand,
};
use presentator_application::sync::SyncCommand;
use presentator_application::effects::{
    EffectId, EffectStatus, PlatformEffect, PlatformEffectResult,
};
use presentator_application::material_runtime::{MaterialCommand, MaterialEffect};
use presentator_application::runtime::{
    ApplicationDependencies, ApplicationHandle,
};
use sha2::{Digest, Sha256};
use tauri::Manager;

use crate::engines::powerpoint::Host as PptHost;
use crate::ui::tauri::events::EventRegistry;
use crate::ui::tauri::offline_host::{OfflineHost, RasterReadyMap};
use crate::ui::tauri::ooxml::OoxmlHost;
use crate::ui::tauri::preview_host::PreviewHost;
use crate::ui::tauri::players;
use crate::ui::tauri::stage::{StageHost, StageSender, VideoSurfaceUpdate};

mod fleet_setup;

/// Runtime-bounded material and platform effect dispatch. Local platform
/// effects are forwarded to the dedicated Windows stage host thread.
pub struct EffectHost {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<bool>>,
}

impl EffectHost {
    pub fn start(
        handle: Arc<ApplicationHandle>,
        stage: Option<StageSender>,
        ooxml: Option<Arc<OoxmlHost>>,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let (tx, rx) = sync_channel::<MaterialJob>(64);
        let material_handle = handle.clone();
        let mut dispatcher = presentator_api::TrustedEffectDispatcher::new(
            handle.clone(),
            Box::new(TauriPlatformExecutor::new(handle, stage, ooxml.clone())),
            Box::new(TauriMaterialExecutor::new(material_handle.clone(), tx)),
        );
        let thread_stop = stop.clone();
        let thread_done = done.clone();
        let join = std::thread::Builder::new()
            .name("tauri-effect-host".into())
            .spawn(move || {
                // Material workers are bounded; the dispatcher backlog is
                // bounded separately by TrustedEffectDispatcher.
                let material_workers = start_material_workers(rx, material_handle, thread_stop.clone());
                while !thread_stop.load(Ordering::SeqCst) {
                    let report = dispatcher.pump(16);
                    if let Some(ooxml) = &ooxml {
                        ooxml.flush();
                    }
                    if report.platform_effects == 0
                        && report.material_effects == 0
                        && report.pending_results == 0
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    } else {
                        std::thread::yield_now();
                    }
                }
                let mut confirmed = true;
                for worker in material_workers {
                    if worker.join().is_err() {
                        presentator_diagnostics::jlog!(
                            "[TauriMaterial] worker аварийно завершился"
                        );
                        confirmed = false;
                    }
                }
                thread_done.store(true, Ordering::SeqCst);
                confirmed
            })
            .map_err(|error| format!("effect host thread: {error}"))?;
        Ok(Self { stop, done, join: Some(join) })
    }

    pub fn stop(&mut self) -> bool {
        self.stop.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.done.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !self.done.load(Ordering::SeqCst) {
            return false;
        }
        self.join
            .take()
            .is_none_or(|join| join.join().unwrap_or(false))
    }
}

impl Drop for EffectHost {
    fn drop(&mut self) {
        self.stop();
    }
}

struct TauriPlatformExecutor {
    handle: Arc<ApplicationHandle>,
    stage: Option<StageSender>,
    ooxml: Option<Arc<OoxmlHost>>,
}

impl TauriPlatformExecutor {
    fn new(
        handle: Arc<ApplicationHandle>,
        stage: Option<StageSender>,
        ooxml: Option<Arc<OoxmlHost>>,
    ) -> Self {
        Self { handle, stage, ooxml }
    }

    fn result(
        &mut self,
        id: EffectId,
        generation: u64,
        status: EffectStatus,
        error: Option<String>,
    ) -> presentator_api::TrustedExecution {
        presentator_api::TrustedExecution::with_results(vec![presentator_api::TrustedResult::Platform(
            AppCommand::Show(ShowCommand::EffectResult(PlatformEffectResult {
                id,
                generation,
                status,
                error,
            })),
        )])
    }

    fn player_result(
        &mut self,
        id: EffectId,
        generation: u64,
        receipt: presentator_engine_api::PlayerSubmission,
    ) -> presentator_api::TrustedExecution {
        use presentator_engine_api::PlayerSubmission;
        match receipt {
            PlayerSubmission::Accepted | PlayerSubmission::Dispatched => {
                presentator_api::TrustedExecution::deferred()
            }
            PlayerSubmission::Busy(error) | PlayerSubmission::Unconfirmed(error) => {
                self.result(id, generation, EffectStatus::Unconfirmed, Some(error))
            }
            PlayerSubmission::Cancelled(error) => {
                self.result(id, generation, EffectStatus::Cancelled, Some(error))
            }
            PlayerSubmission::Rejected(error)
            | PlayerSubmission::Failed(error)
            | PlayerSubmission::Unsupported(error) => {
                self.result(id, generation, EffectStatus::Failed, Some(error))
            }
        }
    }

    fn submit_raster_recheck(&self, agent_id: &str, material_sha256: &str, slide: u32) -> bool {
        let snapshot = self.handle.snapshot();
        let Some(item) = snapshot
            .materials
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(material_sha256))
            })
        else {
            return false;
        };
        self.handle
            .try_submit(AppCommand::Sync(SyncCommand::RecheckRaster {
                agent_id: agent_id.to_string(),
                material_key: format!("i:{}", item.id),
                profile: presentator_fleet::raster::RASTER_PROFILE_1920X1080.into(),
                export_version: presentator_fleet::raster::RASTER_EXPORT_VERSION,
                slide,
            }))
            .is_ok()
    }
}

impl presentator_api::PlatformEffectExecutor for TauriPlatformExecutor {
    fn execute(&mut self, effect: PlatformEffect) -> presentator_api::TrustedExecution {
        let id = effect.id();
        let generation = effect.generation();
        if let PlatformEffect::CloseLocalGroup { group_id, .. } = &effect {
            presentator_diagnostics::jlog!(
                "[TauriEffects] CLOSE_LOCAL_GROUP_DISPATCH id={id} gen={generation} group={group_id} ooxml_owns={} stage_available={}",
                self.ooxml.as_ref().is_some_and(|ooxml| ooxml.owns(&effect)),
                self.stage.is_some(),
            );
        }
        if let Some(ooxml) = &self.ooxml {
            if ooxml.owns(&effect) {
                let receipt = players::submit_pse(&self.handle, ooxml.clone(), &effect);
                return self.player_result(id, generation, receipt);
            }
        }
        if players::is_player_effect(&effect) {
            if let Some(stage) = &self.stage {
                let receipt = players::submit_stage(&self.handle, stage.clone(), &effect);
                return self.player_result(id, generation, receipt);
            }
            return self.result(
                id,
                generation,
                EffectStatus::Unconfirmed,
                Some("Windows stage host не принял effect; ресурс не подтверждён".into()),
            );
        }
        match effect {
            PlatformEffect::LocalOpen { .. }
            | PlatformEffect::LocalClose { .. }
            | PlatformEffect::LocalStep { .. }
            | PlatformEffect::LocalMediaControl { .. }
            | PlatformEffect::LocalRebind { .. }
            | PlatformEffect::LocalVideoControl { .. }
            | PlatformEffect::VideoControl { .. }
            | PlatformEffect::CloseLocalGroup { .. } => self.result(
                id,
                generation,
                EffectStatus::Unconfirmed,
                Some("Windows stage host недоступен".into()),
            ),
            PlatformEffect::RasterRecheck {
                generation,
                agent_id,
                material_sha256,
                slide,
                ..
            } => {
                let accepted = self.submit_raster_recheck(&agent_id, &material_sha256, slide);
                self.result(
                    id,
                    generation,
                    if accepted {
                        EffectStatus::Completed
                    } else {
                        EffectStatus::Failed
                    },
                    (!accepted).then(|| "Raster recheck не принят trusted sync".into()),
                )
            }
            PlatformEffect::SceneMaterialStarted { generation, .. } => {
                // SceneService уже обработал переход по результату Start.
                self.result(id, generation, EffectStatus::Completed, None)
            }
        }
    }
}

enum MaterialJob {
    Prepare {
        id: u64,
        generation: u64,
        path: PathBuf,
    },
    Hash {
        id: u64,
        generation: u64,
        path: PathBuf,
    },
}

struct TauriMaterialExecutor {
    handle: Arc<ApplicationHandle>,
    jobs: SyncSender<MaterialJob>,
}

impl TauriMaterialExecutor {
    fn new(handle: Arc<ApplicationHandle>, jobs: SyncSender<MaterialJob>) -> Self {
        Self { handle, jobs }
    }

    fn terminal(&self, command: MaterialCommand) -> presentator_api::TrustedExecution {
        // Material worker returns through the dedicated material channel; the
        // dispatcher must not enqueue a duplicate completion.
        deliver_material(&self.handle, command);
        presentator_api::TrustedExecution::deferred()
    }
}

impl presentator_api::MaterialEffectExecutor for TauriMaterialExecutor {
    fn execute(&mut self, effect: MaterialEffect) -> presentator_api::TrustedExecution {
        match effect {
            MaterialEffect::PrepareMaterial {
                id,
                generation,
                path,
                ..
            } => match self.jobs.try_send(MaterialJob::Prepare {
                id,
                generation,
                path,
            }) {
                Ok(()) => presentator_api::TrustedExecution::deferred(),
                Err(TrySendError::Full(job)) | Err(TrySendError::Disconnected(job)) => {
                    let (id, generation) = match job {
                        MaterialJob::Prepare {
                            id, generation, ..
                        }
                        | MaterialJob::Hash {
                            id, generation, ..
                        } => (id, generation),
                    };
                    self.terminal(MaterialCommand::PreparationFinished {
                        id,
                        generation,
                        result: Err("material worker queue заполнена".into()),
                        linked: Vec::new(),
                    })
                }
            },
            MaterialEffect::HashMaterial {
                id,
                generation,
                path,
            } => match self.jobs.try_send(MaterialJob::Hash {
                id,
                generation,
                path,
            }) {
                Ok(()) => presentator_api::TrustedExecution::deferred(),
                Err(TrySendError::Full(job)) | Err(TrySendError::Disconnected(job)) => {
                    let (id, generation) = match job {
                        MaterialJob::Prepare {
                            id, generation, ..
                        }
                        | MaterialJob::Hash {
                            id, generation, ..
                        } => (id, generation),
                    };
                    self.terminal(MaterialCommand::IdentityFailed { id, generation })
                }
            },
        }
    }
}

fn start_material_workers(
    rx: Receiver<MaterialJob>,
    handle: Arc<ApplicationHandle>,
    stop: Arc<AtomicBool>,
) -> Vec<std::thread::JoinHandle<()>> {
    let worker_count = 2usize;
    let rx = Arc::new(Mutex::new(rx));
    let mut workers = Vec::new();
    for index in 0..worker_count {
        let rx = rx.clone();
        let stop = stop.clone();
        let handle = handle.clone();
        match std::thread::Builder::new()
            .name(format!("tauri-material-{index}"))
            .spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let job = {
                        let rx = match rx.lock() {
                            Ok(rx) => rx,
                            Err(error) => error.into_inner(),
                        };
                        rx.recv_timeout(Duration::from_millis(50)).ok()
                    };
                    let Some(job) = job else { continue };
                    run_material_job(job, &handle);
                }
            })
        {
            Ok(worker) => workers.push(worker),
            Err(error) => presentator_diagnostics::jlog!(
                "[TauriMaterial] worker {index} не запущен: {error}"
            ),
        }
    }
    workers
}

fn run_material_job(job: MaterialJob, handle: &Arc<ApplicationHandle>) {
    match job {
        MaterialJob::Hash {
            id,
            generation,
            path,
        } => {
            let command = match hash_file(&path) {
                Ok((sha256, size)) => MaterialCommand::IdentityReady {
                    id,
                    generation,
                    sha256,
                    size,
                },
                Err(error) => {
                    presentator_diagnostics::jlog!(
                        "[TauriMaterial] hash failed id={id} generation={generation}: {error}"
                    );
                    MaterialCommand::IdentityFailed { id, generation }
                }
            };
            deliver_material(handle, command);
        }
        MaterialJob::Prepare {
            id,
            generation,
            path,
        } => {
            let command = match prepare_material(&path) {
                Ok((pdf, pages, linked)) => MaterialCommand::PreparationFinished {
                    id,
                    generation,
                    result: Ok((pdf, pages)),
                    linked,
                },
                Err(error) => MaterialCommand::PreparationFinished {
                    id,
                    generation,
                    result: Err(error),
                    linked: Vec::new(),
                },
            };
            deliver_material(handle, command);
        }
    }
}

fn deliver_material(handle: &Arc<ApplicationHandle>, command: MaterialCommand) {
    let mut command = AppCommand::Material(command);
    for _ in 0..100 {
        match handle.try_submit_material_result(command) {
            Ok(_) => return,
            Err((error, returned)) if error.code == "runtime_busy" => {
                command = returned;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err((error, _)) => {
                presentator_diagnostics::jlog!(
                    "[TauriMaterial] terminal delivery failed code={} message={}",
                    error.code,
                    error.message
                );
                return;
            }
        }
    }
}

fn hash_file(path: &std::path::Path) -> Result<(String, u64), String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("открытие файла для SHA-256: {error}"))?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("чтение файла для SHA-256: {error}"))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total = total.saturating_add(read as u64);
    }
    Ok((format!("{:x}", hasher.finalize()), total))
}

/// Trusted workflows, которые frontend не может заменить: filesystem paths,
/// Fleet transport, recovery decision boundary and resource bytes.
pub struct WorkflowAdapter {
    handle: Arc<ApplicationHandle>,
    slides_root: PathBuf,
    preview_root: PathBuf,
    fleet: Mutex<Option<Arc<presentator_fleet::ControllerHandle>>>,
    setup: Mutex<fleet_setup::FleetSetupState>,
}

impl WorkflowAdapter {
    pub fn new(handle: Arc<ApplicationHandle>) -> Self {
        let work_dir = if crate::storage::profile::is_active() {
            crate::storage::profile::data_dir().join("files")
        } else {
            crate::app_dir().join("presentator_files")
        };
        let slides_root = work_dir.join("slides");
        let preview_root = crate::materials::preview::cache_dir_for_profile();
        Self {
            handle,
            slides_root,
            preview_root,
            fleet: Mutex::new(None),
            setup: Mutex::new(fleet_setup::FleetSetupState::default()),
        }
    }

    fn render_image_fallback(
        &self,
        sha256: &str,
        max_width: u32,
        max_height: u32,
    ) -> Result<(Vec<u8>, u32, u32), ApiError> {
        let snapshot = self.handle.snapshot();
        let material = snapshot
            .materials
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(sha256))
            })
            .ok_or_else(|| {
                ApiError::new(
                    presentator_api::ApiErrorCode::ResourceNotFound,
                    "изображение отсутствует в прикладном списке",
                )
            })?;
        let image = image::open(&material.src).map_err(|error| {
            ApiError::new(
                presentator_api::ApiErrorCode::InternalError,
                format!("изображение preview не читается: {error}"),
            )
        })?;
        let fitted = image.resize(max_width, max_height, image::imageops::FilterType::Triangle);
        let (width, height) = (fitted.width(), fitted.height());
        let mut bytes = Vec::new();
        fitted
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .map_err(|error| {
                ApiError::new(
                    presentator_api::ApiErrorCode::InternalError,
                    format!("PNG preview не создан: {error}"),
                )
            })?;
        Ok((bytes, width, height))
    }

    fn render_pdf_fallback(
        &self,
        sha256: &str,
        page: u32,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, u32, u32), ApiError> {
        let snapshot = self.handle.snapshot();
        let material = snapshot
            .materials
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(sha256))
            })
            .ok_or_else(|| {
                ApiError::new(
                    presentator_api::ApiErrorCode::ResourceNotFound,
                    "PDF отсутствует в прикладном списке",
                )
            })?;
        let path = material.src.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let sink: presentator_engines::pdf::PdfEventSink =
            Arc::new(move |event| {
                let _ = tx.send(event);
            });
        let renderer = presentator_engines::pdf::Renderer::new(
            sink,
            || {},
            "hayro",
            || Ok(None),
        );
        renderer.prepare(1, path.clone());
        let key = presentator_engines::pdf::PageKey {
            id: 1,
            page: page.saturating_sub(1) as usize,
            w: width,
            h: height,
            thumb: false,
            view: presentator_engines::pdf::FULL_VIEW,
        };
        renderer.want(&path, vec![key]);
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(ApiError::new(
                    presentator_api::ApiErrorCode::Timeout,
                    "PDF preview не подготовлен за 20 с",
                ));
            }
            match rx.recv_timeout(remaining.min(Duration::from_secs(1))) {
                Ok(presentator_engines::pdf::PdfEvent::Page { image, .. }) => {
                    let (width, height) = (image.width(), image.height());
                    let data = if image.row_stride() == width as usize * 4 {
                        image.data().to_vec()
                    } else {
                        let mut packed =
                            Vec::with_capacity(width as usize * height as usize * 4);
                        for row in image.data().chunks(image.row_stride()) {
                            packed.extend_from_slice(
                                &row[..(width as usize * 4).min(row.len())],
                            );
                        }
                        packed
                    };
                    let rgba = image::RgbaImage::from_raw(width, height, data).ok_or_else(|| {
                        ApiError::new(
                            presentator_api::ApiErrorCode::InternalError,
                            "PDF page buffer имеет неверный размер",
                        )
                    })?;
                    let mut bytes = Vec::new();
                    image::DynamicImage::ImageRgba8(rgba)
                        .write_to(
                            &mut std::io::Cursor::new(&mut bytes),
                            image::ImageFormat::Jpeg,
                        )
                        .map_err(|error| {
                            ApiError::new(
                                presentator_api::ApiErrorCode::InternalError,
                                format!("PDF preview JPEG не создан: {error}"),
                            )
                        })?;
                    return Ok((bytes, width, height));
                }
                Ok(presentator_engines::pdf::PdfEvent::PageErr { msg, .. }) => {
                    return Err(ApiError::new(
                        presentator_api::ApiErrorCode::InternalError,
                        format!("PDF preview: {msg}"),
                    ));
                }
                Ok(_) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(ApiError::new(
                        presentator_api::ApiErrorCode::InternalError,
                        "PDF renderer завершился без результата",
                    ));
                }
            }
        }
    }

    fn fleet_handle(&self) -> Option<Arc<presentator_fleet::ControllerHandle>> {
        match self.fleet.lock() {
            Ok(guard) => guard.clone(),
            Err(error) => error.into_inner().clone(),
        }
    }

    fn preview_cache_file(
        &self,
        sha256: &str,
        page: u32,
        size: presentator_materials::preview::PreviewSize,
    ) -> Result<(Vec<u8>, u32, u32), ApiError> {
        let key = presentator_materials::preview::PreviewKey::new(
            sha256,
            page.max(1),
            size,
            presentator_materials::preview::PREVIEW_CACHE_VERSION,
        );
        if key.format != presentator_materials::preview::PreviewImageFormat::Jpeg {
            return Err(ApiError::new(
                presentator_api::ApiErrorCode::InternalError,
                "operator cache format не совпадает с ожидаемым",
            ));
        }
        let path = presentator_materials::preview::cache_path_for(&self.preview_root, &key);
        let bytes = std::fs::read(&path).map_err(|_| {
            ApiError::new(
                presentator_api::ApiErrorCode::ResourceNotFound,
                format!("preview cache ещё не готов: {}", path.display()),
            )
        })?;
        let (width, height) = image::image_dimensions(&path).map_err(|error| {
            ApiError::new(
                presentator_api::ApiErrorCode::InternalError,
                format!("размер preview не читается: {error}"),
            )
        })?;
        Ok((bytes, width, height))
    }
}

impl UserWorkflowAdapter for WorkflowAdapter {
    fn slides_root(&self) -> ApiResult<PathBuf> {
        Ok(self.slides_root.clone())
    }

    fn start_fleet(
        &self,
        input: presentator_api::commands::FleetStartInput,
    ) -> ApiResult<AppCommand> {
        if let Some(handle) = self.fleet_handle() {
            if !handle.finished() {
                return Err(ApiError::busy(
                    "Fleet уже запущен или запускается; повторный сервер не создан",
                ));
            }
            let _ = self.handle.submit(AppCommand::Fleet(FleetCommand::Detach { clear: true }));
            match self.fleet.lock() {
                Ok(mut slot) => *slot = None,
                Err(error) => *error.into_inner() = None,
            }
        } else if self.handle.snapshot().fleet.attached {
            return Err(ApiError::busy(
                "Fleet уже привязан к Application Runtime; дождитесь остановки",
            ));
        }
        let cfg_path = crate::fleet::settings_path();
        let mut cfg = crate::fleet::config::load_from(&cfg_path);
        let _ = cfg.ensure_agent_id();
        let controller_cfg = cfg.controller.clone();
        let display_name = match crate::storage::profile::name() {
            Some(profile) => format!("Presentator Controller ({profile})"),
            None => "Presentator Controller".into(),
        };
        let identity = crate::fleet::tls::load_or_create(
            &crate::fleet::identity_file(),
            &display_name,
            controller_cfg.certificate_validity_years,
            &presentator_platform_windows::DpapiSecretProtector,
        )
        .map_err(|error| {
            ApiError::new(
                presentator_api::ApiErrorCode::NotReady,
                format!("TLS-идентичность Controller: {error}"),
            )
        })?;
        let controller_id = identity.info.controller_id.clone();
        if !crate::fleet::trust_file().exists() {
            crate::fleet::trust::SecurityStore::create_empty(
                &crate::fleet::trust_file(),
                &controller_id,
                &presentator_platform_windows::WindowsFileLockProvider,
            )
            .map_err(|error| {
                ApiError::new(
                    ApiErrorCode::NotReady,
                    format!("создание реестра доверия Controller: {error}"),
                )
            })?;
        }
        let security = crate::fleet::trust::SecurityStore::load(
            &crate::fleet::trust_file(),
            &controller_id,
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
        )
        .map_err(|error| {
            ApiError::new(
                presentator_api::ApiErrorCode::NotReady,
                format!("реестр доверия Controller: {error}"),
            )
        })?;
        self.remember_fleet_security(&identity, &security);
        if !self.handle.snapshot().sync.active {
            match self.handle.submit(AppCommand::Sync(SyncCommand::Start {
                max_parallel: input.sync.max_parallel,
                rate_mbit: input.sync.rate_mbit,
            })) {
                CommandReply::Accepted { .. } => {}
                CommandReply::Pending { .. } => {
                    return Err(ApiError::busy(
                        "Application Runtime не подтвердил запуск sync worker",
                    ));
                }
                CommandReply::Rejected(error) => {
                    return Err(ApiError::new(
                        presentator_api::ApiErrorCode::NotReady,
                        error.message,
                    ));
                }
                other => {
                    return Err(ApiError::new(
                        presentator_api::ApiErrorCode::Unconfirmed,
                        format!("StartSync: неожиданный ответ {other:?}"),
                    ));
                }
            }
        }
        let sync_tx = self.handle.sync_sender().ok_or_else(|| {
            ApiError::new(
                presentator_api::ApiErrorCode::NotReady,
                "Application Runtime не создал sync worker",
            )
        })?;
        let (tx, rx) = sync_channel(crate::fleet::controller::EVENT_QUEUE);
        let wake_handle = self.handle.fleet_wake();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || wake_handle.wake());
        let handle = Arc::new(crate::fleet::controller::start_with_sync(
            controller_cfg,
            identity,
            security,
            tx,
            wake,
            Some(sync_tx),
        ));
        match self.fleet.lock() {
            Ok(mut slot) => *slot = Some(handle.clone()),
            Err(error) => *error.into_inner() = Some(handle.clone()),
        }
        Ok(AppCommand::Fleet(FleetCommand::Attach {
            receiver: rx,
            handle: Some(handle),
            reset: true,
        }))
    }

    fn stop_fleet(&self) -> ApiResult<AppCommand> {
        let handle = match self.fleet.lock() {
            Ok(mut slot) => slot.take(),
            Err(error) => error.into_inner().take(),
        };
        if let Some(handle) = &handle {
            handle.stop();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !handle.finished() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if !handle.finished() {
                match self.fleet.lock() {
                    Ok(mut slot) => *slot = Some(handle.clone()),
                    Err(error) => *error.into_inner() = Some(handle.clone()),
                }
                return Err(ApiError::new(
                    presentator_api::ApiErrorCode::Unconfirmed,
                    "Fleet ещё не подтвердил остановку; порт не считается освобождённым",
                ));
            }
        }
        match self.handle.submit(AppCommand::Sync(SyncCommand::Stop)) {
            CommandReply::Accepted { .. } => {}
            CommandReply::Rejected(error) => {
                return Err(ApiError::new(presentator_api::ApiErrorCode::NotReady, error.message));
            }
            other => {
                return Err(ApiError::new(
                    presentator_api::ApiErrorCode::Unconfirmed,
                    format!("StopSync: неожиданный ответ {other:?}"),
                ));
            }
        }
        Ok(AppCommand::Fleet(FleetCommand::Detach { clear: true }))
    }

    fn fleet_setup_snapshot(&self) -> ApiResult<presentator_api::FleetSetupSnapshot> {
        WorkflowAdapter::fleet_setup_snapshot(self)
    }

    fn fleet_setup_execute(
        &self,
        command: presentator_api::FleetSetupCommand,
    ) -> ApiResult<presentator_api::FleetSetupOutcome> {
        WorkflowAdapter::fleet_setup_execute(self, command)
    }

    fn continue_recovery(&self, finish: bool) -> ApiResult<AppCommand> {
        // Prompt остаётся внутри Runtime: одна команда забирает его и сразу
        // применяет RestoreSaved/RecoveryCleanup, поэтому Busy не теряет решение.
        Ok(AppCommand::Show(ShowCommand::ContinueRecovery { finish }))
    }

    fn offline_import(
        &self,
        _package_path: PathBuf,
    ) -> ApiResult<AppCommand> {
        Err(ApiError::unsupported(
            "offline import принадлежит Agent; Tauri Controller его не исполняет",
        ))
    }

    fn cancel_offline_import(&self) -> ApiResult<AppCommand> {
        Err(ApiError::unsupported(
            "offline import принадлежит Agent; Tauri Controller его не исполняет",
        ))
    }

    fn preview_resource(
        &self,
        resource: &PreviewResourceRef,
    ) -> ApiResult<PreviewResource> {
        let cached = self.preview_cache_file(
            &resource.material_sha256,
            resource.page.unwrap_or(1),
            if resource.kind.as_deref() == Some("video") {
                presentator_materials::preview::THUMB_SIZE
            } else {
                presentator_materials::preview::LARGE_SIZE
            },
        );
        let (bytes, width, height) = match cached {
            Ok(value) if resource.kind.as_deref() != Some("image") => value,
            Ok(_) if resource.kind.as_deref() == Some("image") => {
                // Центральный Image resource сохраняет alpha; JPEG thumbnail
                // cache по-прежнему используется для миниатюр.
                self.render_image_fallback(&resource.material_sha256, 1920, 1080)?
            }
            Err(error) if resource.kind.as_deref() == Some("image") => {
                self.render_image_fallback(&resource.material_sha256, 1920, 1080)
                    .map_err(|_| error)?
            }
            Err(error) if resource.kind.as_deref() == Some("pdf") => {
                self.render_pdf_fallback(
                    &resource.material_sha256,
                    resource.page.unwrap_or(1),
                    1920,
                    1080,
                )
                .map_err(|_| error)?
            }
            Err(error) => return Err(error),
            Ok(_) => {
                return Err(ApiError::new(
                    ApiErrorCode::InternalError,
                    "неизвестный тип image resource",
                ));
            }
        };
        Ok(PreviewResource {
            metadata: PreviewResourceMetadata {
                resource: resource.clone(),
                width,
                height,
                format: if resource.kind.as_deref() == Some("image") {
                    ImageFormatDto::Png
                } else {
                    ImageFormatDto::Jpeg
                },
            },
            bytes,
        })
    }

    fn thumbnail_resource(
        &self,
        request: &ThumbnailResourceRequest,
    ) -> ApiResult<ThumbnailResource> {
        let cached = self.preview_cache_file(
            &request.material_sha256,
            request.page,
            if request.full_pdf {
                presentator_materials::preview::LARGE_SIZE
            } else {
                presentator_materials::preview::THUMB_SIZE
            },
        );
        let material_kind = self
            .handle
            .snapshot()
            .materials
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(&request.material_sha256))
            })
            .map(|material| material.kind);
        let (bytes, width, height) = match cached {
            Ok(value) => value,
            Err(error)
                if material_kind == Some(presentator_core::material::MaterialKind::Image) =>
            {
                self.render_image_fallback(&request.material_sha256, 320, 180)
                    .map_err(|_| error)?
            }
            Err(_) if material_kind == Some(presentator_core::material::MaterialKind::Pdf) => {
                let (w, h) = if request.full_pdf { (1920, 1080) } else { (320, 180) };
                self.render_pdf_fallback(&request.material_sha256, request.page, w, h)?
            }
            Err(error) => return Err(error),
        };
        Ok(ThumbnailResource {
            metadata: ThumbnailResourceMetadata {
                material_id: request.material_id.clone(),
                material_sha256: request.material_sha256.to_ascii_lowercase(),
                page: request.page,
                width,
                height,
                format: ImageFormatDto::Jpeg,
                resource_id: format!(
                    "{}:{}:{}:{}:{}",
                    if request.full_pdf { "pdf1" } else { "thb1" },
                    request.runtime_instance_id,
                    request.material_id,
                    request.material_sha256.to_ascii_lowercase(),
                    request.page
                ),
            },
            bytes,
        })
    }

    fn ooxml_resource(
        &self,
        resource: &presentator_api::OoxmlResourceRef,
    ) -> ApiResult<presentator_api::OoxmlResource> {
        let snapshot = self.handle.snapshot();
        let material = snapshot
            .materials
            .materials
            .iter()
            .find(|material| {
                material.id == resource.material_id.to_u64()
                    && material.kind == presentator_core::material::MaterialKind::PowerPoint
                    && material.sha256.as_deref().is_some_and(|sha| {
                        sha.eq_ignore_ascii_case(&resource.material_sha256)
                    })
            })
            .ok_or_else(|| ApiError::new(ApiErrorCode::ResourceNotFound, "PPTX материал не найден"))?;
        let extension = material
            .src
            .extension()
            .map(|value| value.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(extension.as_str(), "pptx" | "ppsx") {
            return Err(ApiError::unsupported(
                "OOXML resource доступен только для .pptx и .ppsx",
            ));
        }
        let metadata = std::fs::metadata(&material.src).map_err(|error| {
            ApiError::new(ApiErrorCode::ResourceNotFound, format!("PPTX недоступен: {error}"))
        })?;
        if metadata.len() == 0
            || metadata.len() > presentator_api::MAX_OOXML_RESOURCE_BYTES as u64
        {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "PPTX превышает предел 256 МиБ или пуст",
            ));
        }
        let bytes = std::fs::read(&material.src).map_err(|error| {
            ApiError::new(ApiErrorCode::InternalError, format!("чтение PPTX: {error}"))
        })?;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|error| {
            ApiError::new(ApiErrorCode::InvalidRequest, format!("повреждённый PPTX ZIP: {error}"))
        })?;
        if archive.len() > 8192 {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "PPTX содержит слишком много ZIP entries",
            ));
        }
        let mut uncompressed = 0u64;
        for index in 0..archive.len() {
            let entry = archive.by_index(index).map_err(|error| {
                ApiError::new(ApiErrorCode::InvalidRequest, format!("PPTX ZIP entry: {error}"))
            })?;
            uncompressed = uncompressed.checked_add(entry.size()).ok_or_else(|| {
                ApiError::new(ApiErrorCode::InvalidRequest, "переполнение размера PPTX")
            })?;
            if entry.size() > 512 * 1024 * 1024
                || (entry.size() > 1024 * 1024
                    && entry.size() > entry.compressed_size().saturating_mul(300))
            {
                return Err(ApiError::new(
                    ApiErrorCode::InvalidRequest,
                    "PPTX превышает предел декомпрессии",
                ));
            }
        }
        if uncompressed > 1024 * 1024 * 1024 {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "PPTX превышает общий предел декомпрессии 1 ГиБ",
            ));
        }
        archive.by_name("ppt/presentation.xml").map_err(|_| {
            ApiError::new(ApiErrorCode::InvalidRequest, "в PPTX отсутствует presentation.xml")
        })?;
        Ok(presentator_api::OoxmlResource {
            reference: resource.clone(),
            bytes,
        })
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VideoSurfaceBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VideoSurfaceRequest {
    pub api_version: u32,
    pub runtime_instance_id: RuntimeInstanceId,
    pub surface_id: String,
    pub generation: EngineGeneration,
    pub group_id: GroupId,
    pub material_sha256: String,
    pub bounds: VideoSurfaceBounds,
    pub visible: bool,
}

/// Отчёт React о фактическом mount и успешном получении snapshot.
/// Используется только диагностическим production probe.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct FrontendReadyReport {
    pub api_version: u32,
    pub runtime_instance_id: String,
    pub snapshot_revision: String,
    pub lifecycle: String,
}

/// Один production Runtime на процесс. Все Tauri windows/IPC используют этот
/// state; reload WebView не вызывает `ControllerState::start` повторно.
pub struct ControllerState {
    pub api: Arc<ApplicationApi>,
    pub workflow: Arc<WorkflowAdapter>,
    handle: Arc<ApplicationHandle>,
    pub events: EventRegistry,
    pub host: Mutex<Option<EffectHost>>,
    pub stage: Mutex<Option<StageHost>>,
    pub preview: Mutex<Option<PreviewHost>>,
    pub offline: Mutex<Option<OfflineHost>>,
    pub ooxml: Arc<OoxmlHost>,
    pub ppt: Arc<PptHost>,
    lab: Mutex<crate::fleet::lab::LabManager>,
    _owner: ApplicationRuntimeOwner,
    shutdown_started: AtomicBool,
    frontend_ready: AtomicBool,
    frontend_report: Mutex<Option<FrontendReadyReport>>,
    wake: Arc<WakeBridge>,
}

struct WakeBridge {
    app: Mutex<Option<tauri::AppHandle>>,
}

#[derive(Default)]
struct ControllerStartupCleanup {
    handle: Option<Arc<ApplicationHandle>>,
    ppt: Option<Arc<PptHost>>,
    stage: Option<StageHost>,
    preview: Option<PreviewHost>,
    offline: Option<OfflineHost>,
    host: Option<EffectHost>,
}

impl Drop for ControllerStartupCleanup {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            host.stop();
        }
        if let Some(mut offline) = self.offline.take() {
            offline.stop();
        }
        if let Some(handle) = self.handle.take() {
            handle.request_shutdown();
            let deadline = Instant::now() + Duration::from_secs(12);
            while !handle.done_flag().load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        if let Some(mut preview) = self.preview.take() {
            preview.stop();
        }
        if let Some(mut stage) = self.stage.take() {
            stage.stop();
        }
        if let Some(ppt) = self.ppt.take() {
            if let Some(release) = ppt.stop_async() {
                let _ = release.recv_timeout(Duration::from_secs(8));
            }
        }
    }
}

impl ControllerState {
    pub(crate) fn runtime_snapshot(&self) -> Arc<presentator_application::snapshot::ApplicationSnapshot> {
        self.handle.snapshot()
    }

    pub fn start(app: tauri::AppHandle) -> Result<Arc<Self>, String> {
        prepare_lab_controller_config()?;
        let mut cleanup = ControllerStartupCleanup::default();
        if let Some(window) = app.get_webview_window("main") {
            window
                .set_title(&format!("Presentator v{}", env!("CARGO_PKG_VERSION")))
                .map_err(|error| error.to_string())?;
            super::geometry::apply_controller_window(&window);
        }
        let wake = Arc::new(WakeBridge {
            app: Mutex::new(Some(app.clone())),
        });
        let wake_for_runtime = wake.clone();
        let dependencies = ApplicationDependencies::new(
            Arc::new(presentator_platform_windows::SystemClock),
            Arc::new(crate::engines::audio::player::PlayerAudioPortFactory),
            Arc::new(presentator_platform_windows::DpapiSecretProtector),
            Arc::new(presentator_platform_windows::WindowsFileLockProvider),
            Arc::new(presentator_platform_windows::WindowsConfigFileLockProvider),
            crate::vinteo::config::settings_path(),
        );
        let recovery_store = crate::fleet::recovery::state_path_for(
            &crate::storage::profile::data_dir(),
        );
        let handle = Arc::new(ApplicationHandle::start(
            presentator_core::AppMode::Controller,
            Some(recovery_store),
            Arc::new(move || wake_for_runtime.wake()),
            dependencies,
        ));
        cleanup.handle = Some(handle.clone());
        let adapter = Arc::new(WorkflowAdapter::new(handle.clone()));
        let owner = ApplicationRuntimeOwner::new();
        let api = owner
            .start_with_handle(adapter.clone(), handle.clone())
            .map_err(|error| format!("Application API: {error}"))?;
        let (stage_ppt_tx, stage_ppt_rx) = sync_channel(512);
        let (preview_ppt_tx, preview_ppt_rx) = sync_channel(512);
        let (video_tx, video_rx) = sync_channel(256);
        let ppt = Arc::new(crate::engines::powerpoint::Host::new(
            move |generation, event| match event {
                event @ (crate::engines::powerpoint::PptEvent::PreviewOpened { .. }
                | crate::engines::powerpoint::PptEvent::PreviewExported { .. }
                | crate::engines::powerpoint::PptEvent::PreviewClosed { .. }) => {
                    let _ = preview_ppt_tx.try_send((generation, event));
                }
                event => {
                    let _ = stage_ppt_tx.try_send((generation, event));
                }
            },
        ));
        cleanup.ppt = Some(ppt.clone());
        let operator_parent = app
            .get_webview_window("main")
            .and_then(|window| window.hwnd().ok())
            .map(|hwnd| hwnd.0 as isize)
            .ok_or_else(|| "главный HWND для встроенного видео недоступен".to_string())?;
        let stage = StageHost::start(
            handle.clone(),
            ppt.clone(),
            stage_ppt_rx,
            video_rx,
            video_tx,
            false,
            Some(operator_parent),
        )?;
        cleanup.stage = Some(stage);
        let raster_ready: RasterReadyMap =
            Arc::new(Mutex::new(std::collections::BTreeMap::new()));
        let preview = PreviewHost::start(
            handle.clone(),
            ppt.clone(),
            preview_ppt_rx,
            Some(raster_ready.clone()),
        )?;
        cleanup.preview = Some(preview);
        let offline = OfflineHost::start(handle.clone(), raster_ready)?;
        cleanup.offline = Some(offline);
        let stage_sender = cleanup.stage.as_ref().map(StageHost::sender);
        let ooxml = OoxmlHost::new(handle.clone());
        let host = EffectHost::start(handle.clone(), stage_sender, Some(ooxml.clone()))?;
        cleanup.host = Some(host);
        // Operator preview remains independent. Local physical stage is an
        // explicit StartShow intent; preview selection alone never opens it.
        let _ = handle.try_submit(AppCommand::Playback(
            presentator_application::playback::PlaybackCommand::SetEnabled(true),
        ));
        let _ = handle.try_submit(AppCommand::Audio(
            presentator_application::audio::AudioCommand::Initialize {
                list: false,
                repeat: false,
                volume: 74,
            },
        ));
        cleanup.handle.take();
        Ok(Arc::new(Self {
            api,
            workflow: adapter,
            handle,
            events: EventRegistry::default(),
            host: Mutex::new(cleanup.host.take()),
            stage: Mutex::new(cleanup.stage.take()),
            preview: Mutex::new(cleanup.preview.take()),
            offline: Mutex::new(cleanup.offline.take()),
            ooxml,
            ppt: cleanup.ppt.take().expect("PPT host initialized"),
            lab: Mutex::new(crate::fleet::lab::LabManager::default()),
            _owner: owner,
            shutdown_started: AtomicBool::new(false),
            frontend_ready: AtomicBool::new(false),
            frontend_report: Mutex::new(None),
            wake,
        }))
    }

    pub fn spawn_lab_agents(&self, count: usize) -> Result<(), String> {
        if !presentator_visual_lab::is_active() {
            return Err("запуск Tauri LabManager без Visual Lab не разрешён этим маршрутом".into());
        }
        let cli = crate::storage::profile::cli();
        let (identity, security) = self
            .workflow
            .security_context()
            .map_err(|error| error.message)?;
        let configured: Vec<String> = cli
            .visual_lab_engines
            .as_deref()
            .unwrap_or("pse,native,raster")
            .split(',')
            .map(|engine| engine.trim().to_ascii_lowercase())
            .filter(|engine| !engine.is_empty())
            .collect();
        if configured.len() != count {
            return Err(format!(
                "Visual Lab engines: получено {}, ожидалось {count}",
                configured.len()
            ));
        }
        let running = self
            .lab
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .agents()
            .iter()
            .map(|agent| agent.profile.clone())
            .collect::<std::collections::HashSet<_>>();
        let requests = (1..=count)
            .filter(|index| {
                let profile = crate::storage::profile::lab_agent_profile_name(
                    crate::storage::profile::name(),
                    *index,
                );
                !running.contains(&profile)
            })
            .map(|index| crate::fleet::lab::SpawnRequest {
                index,
                controller_profile: crate::storage::profile::name().map(str::to_string),
                server: "127.0.0.1".into(),
                port: cli.lab_port.unwrap_or(crate::fleet::protocol::DEFAULT_PORT),
                lab_disconnect_after: cli.lab_disconnect_after,
                visual_lab: cli.visual_lab.clone(),
                engine: configured.get(index - 1).cloned(),
            })
            .collect::<Vec<_>>();
        let cancel = AtomicBool::new(false);
        let results = crate::fleet::lab::spawn_many(
            requests,
            running,
            &cancel,
            &identity,
            &security,
        );
        let mut errors = Vec::new();
        let mut lab = self.lab.lock().unwrap_or_else(|error| error.into_inner());
        for result in results {
            match result.result {
                Ok(spawned) => lab.adopt(spawned),
                Err(error) => errors.push(format!("агент {:02}: {error}", result.index)),
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    fn visual_lab_agent_profile(participant: &str) -> Result<(usize, String), String> {
        let index = participant
            .strip_prefix("agent-")
            .and_then(|index| index.parse::<usize>().ok())
            .filter(|index| (1..=3).contains(index))
            .ok_or_else(|| format!("неизвестный Visual Lab participant: {participant}"))?;
        Ok((
            index,
            crate::storage::profile::lab_agent_profile_name(crate::storage::profile::name(), index),
        ))
    }

    pub fn disconnect_lab_agent(&self, participant: &str) -> Result<u32, String> {
        if !presentator_visual_lab::is_active() {
            return Err("fault injection доступен только внутри активной Visual Lab".into());
        }
        let (_, profile) = Self::visual_lab_agent_profile(participant)?;
        let mut lab = self.lab.lock().unwrap_or_else(|error| error.into_inner());
        let pid = lab
            .agents()
            .iter()
            .find(|agent| agent.profile == profile && agent.running())
            .map(|agent| agent.pid)
            .ok_or_else(|| format!("{participant}: нет принадлежащего LabManager процесса"))?;
        lab.terminate_pid(pid)?;
        Ok(pid)
    }

    pub fn restore_lab_agent(&self, participant: &str, timeout: Duration) -> Result<(u32, u32), String> {
        if !presentator_visual_lab::is_active() {
            return Err("восстановление process fault доступно только внутри Visual Lab".into());
        }
        let (_, profile) = Self::visual_lab_agent_profile(participant)?;
        let previous = self
            .lab
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .agents()
            .iter()
            .find(|agent| agent.profile == profile)
            .map(|agent| agent.pid)
            .ok_or_else(|| format!("{participant}: прежний процесс не зарегистрирован"))?;
        let deadline = Instant::now() + timeout;
        loop {
            let running = {
                let mut lab = self.lab.lock().unwrap_or_else(|error| error.into_inner());
                let _ = lab.poll();
                lab.agents().iter().any(|agent| agent.profile == profile && agent.running())
            };
            if !running {
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!("{participant}: прежний процесс ещё не освобождён"));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        let count = crate::storage::profile::cli().lab_agents.unwrap_or(0);
        self.spawn_lab_agents(count)?;
        let current = self
            .lab
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .agents()
            .iter()
            .find(|agent| agent.profile == profile && agent.running())
            .map(|agent| agent.pid)
            .ok_or_else(|| format!("{participant}: новый процесс не зарегистрирован"))?;
        Ok((previous, current))
    }

    fn shutdown_lab(&self) -> Vec<String> {
        if !presentator_visual_lab::is_active() {
            return Vec::new();
        }
        let count = crate::storage::profile::cli().lab_agents.unwrap_or(0);
        let profiles = (1..=count)
            .map(|index| {
                crate::storage::profile::lab_agent_profile_name(
                    crate::storage::profile::name(),
                    index,
                )
            })
            .collect::<Vec<_>>();
        let security = self.workflow.security_context().ok().map(|(_, security)| security);
        let mut lab = self.lab.lock().unwrap_or_else(|error| error.into_inner());
        crate::fleet::lab::finish_shutdown(&mut lab, None, &profiles, security.as_deref());
        if lab.agents().is_empty() {
            Vec::new()
        } else {
            vec!["LabManager сохранил незавершённые Agent processes".into()]
        }
    }

    pub fn probe_group_agent(&self, material_id: u64) -> Result<(), String> {
        let generation = self
            .handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| material.hash_generation)
            .ok_or_else(|| "OOXML probe material generation отсутствует".to_string())?;
        let readiness = std::collections::BTreeMap::from([(
            "ooxml-probe-agent".to_string(),
            presentator_application::material_snapshot::AgentReadiness {
                ready: true,
                online: true,
                known: true,
                recheck: false,
                error: None,
            },
        )]);
        self.handle
            .try_submit_material_result(AppCommand::Material(
                presentator_application::material_runtime::MaterialCommand::UpdateAgentReadiness {
                    id: material_id,
                    generation,
                    agents: readiness,
                },
            ))
            .map(|_| ())
            .map_err(|(error, _)| error.message)?;
        self.handle
            .try_submit(AppCommand::Show(ShowCommand::Start {
                group_id: 9_012,
                material_id,
                seeds: vec![presentator_application::show_coordinator::ParticipantSeed {
                    agent_id: "ooxml-probe-agent".into(),
                    session_id: u64::MAX - 12,
                    show_id: 1,
                    slide_sync: true,
                    chairman_control: false,
                    raster_show: false,
                    chairman_ack: false,
                }],
                modes: std::collections::BTreeMap::from([(
                    "ooxml-probe-agent".into(),
                    presentator_core::material::DisplayMode::Native,
                )]),
                recovery_hint: None,
            }))
            .map(|_| ())
            .map_err(|error| error.message)
    }

    pub fn update_video_surface(&self, request: VideoSurfaceRequest) -> ApiResult<()> {
        let invalid = |message: &str| ApiError::new(ApiErrorCode::InvalidRequest, message);
        if request.api_version != presentator_api::APPLICATION_API_VERSION {
            return Err(ApiError::new(ApiErrorCode::InvalidVersion, "video surface API version"));
        }
        if request.runtime_instance_id.to_u64() != self.handle.instance_id() {
            return Err(ApiError::stale("video surface относится к прежнему Runtime"));
        }
        if request.surface_id.is_empty()
            || request.surface_id.len() > 128
            || !request
                .surface_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(invalid("некорректная identity native surface"));
        }
        let playback = self.handle.snapshot().show.playback_lifecycle.clone();
        if playback.kind != Some(presentator_core::material::MaterialKind::Video)
            || playback.generation.0 != request.generation.to_u64()
            || playback.group_id != request.group_id.to_u64()
            || !playback
                .material_sha256
                .eq_ignore_ascii_case(&request.material_sha256)
        {
            return Err(ApiError::stale("video surface относится к другому материалу или generation"));
        }
        let b = request.bounds;
        if ![b.x, b.y, b.width, b.height, b.scale]
            .into_iter()
            .all(|value| value.is_finite())
            || !(0.25..=8.0).contains(&b.scale)
            || b.x.abs() > 65_536.0
            || b.y.abs() > 65_536.0
            || b.width < 0.0
            || b.height < 0.0
            || b.width > 32_768.0
            || b.height > 32_768.0
            || (request.visible && (b.width < 1.0 || b.height < 1.0))
        {
            return Err(invalid("некорректные координаты native surface"));
        }
        let coordinate = |value: f64| value.clamp(i32::MIN as f64, i32::MAX as f64).round() as i32;
        let update = VideoSurfaceUpdate {
            surface_id: request.surface_id,
            generation: request.generation.to_u64(),
            group_id: request.group_id.to_u64(),
            material_sha256: request.material_sha256.to_ascii_lowercase(),
            rect: (
                coordinate(b.x * b.scale),
                coordinate(b.y * b.scale),
                coordinate(b.width * b.scale),
                coordinate(b.height * b.scale),
            ),
            visible: request.visible,
        };
        let stage = self.stage.lock().unwrap_or_else(|error| error.into_inner());
        stage
            .as_ref()
            .ok_or_else(|| ApiError::new(ApiErrorCode::NotReady, "StageHost уже остановлен"))?
            .sender()
            .update_video_surface(update)
    }

    pub fn mark_frontend_ready(&self, report: FrontendReadyReport) -> ApiResult<()> {
        presentator_diagnostics::jlog!(
            "[TauriFrontend] READY report api={} runtime={} revision={} lifecycle={}",
            report.api_version,
            report.runtime_instance_id,
            report.snapshot_revision,
            report.lifecycle
        );
        if report.api_version != presentator_api::APPLICATION_API_VERSION {
            presentator_diagnostics::jlog!("[TauriFrontend] READY rejected invalid_version");
            return Err(ApiError {
                code: presentator_api::ApiErrorCode::InvalidVersion,
                message: "React API version не совпадает с Runtime".into(),
                retryable: false,
            });
        }
        if report.runtime_instance_id != self.api.runtime_instance_id().to_string() {
            presentator_diagnostics::jlog!(
                "[TauriFrontend] READY rejected stale_identity current={}",
                self.api.runtime_instance_id()
            );
            return Err(ApiError {
                code: presentator_api::ApiErrorCode::StaleIdentity,
                message: "React snapshot относится к другому RuntimeInstanceId".into(),
                retryable: false,
            });
        }
        if report.snapshot_revision.is_empty() || report.lifecycle.is_empty() {
            presentator_diagnostics::jlog!("[TauriFrontend] READY rejected incomplete");
            return Err(ApiError {
                code: presentator_api::ApiErrorCode::InvalidRequest,
                message: "React readiness report неполон".into(),
                retryable: false,
            });
        }
        if let Ok(mut current) = self.frontend_report.lock() {
            *current = Some(report);
        }
        self.frontend_ready.store(true, Ordering::SeqCst);
        presentator_visual_lab::report_frontend_ready(true);
        presentator_visual_lab::report_stage_ready(true);
        presentator_diagnostics::jlog!("[TauriFrontend] READY accepted");
        Ok(())
    }

    pub fn frontend_ready(&self) -> bool {
        self.frontend_ready.load(Ordering::SeqCst)
    }

    pub fn frontend_report(&self) -> Option<FrontendReadyReport> {
        self.frontend_report
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    pub fn prepare_role_switch(&self) -> Result<(), Vec<String>> {
        if self.close_ooxml() {
            Ok(())
        } else {
            Err(vec!["OOXML player не подтвердил Close перед сменой роли".into()])
        }
    }

    fn close_ooxml(&self) -> bool {
        if self.ooxml.diagnostics().0 == 0 {
            return true;
        }
        let request_id = format!("ooxml-shutdown-{}", self.handle.instance_id());
        let receipt = self.api.submit(presentator_api::CommandRequest {
            api_version: presentator_api::APPLICATION_API_VERSION,
            runtime_instance_id: self.api.runtime_instance_id(),
            request_id,
            frontend_session_id: None,
            client_sequence: None,
            command: presentator_api::UserCommand::CloseShow,
        });
        if let Err(error) = receipt {
            presentator_diagnostics::jlog!("[TauriOoxml] shutdown CloseShow rejected: {error}");
            return false;
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.ooxml.diagnostics().0 > 0 && Instant::now() < deadline {
            self.ooxml.flush();
            std::thread::sleep(Duration::from_millis(20));
        }
        self.ooxml.diagnostics().0 == 0
    }

    pub fn stop_for_role_switch(&self) -> Result<(), Vec<String>> {
        if self.shutdown_started.swap(true, Ordering::SeqCst) {
            return Err(vec!["Controller shutdown уже инициирован другой операцией".into()]);
        }
        let unconfirmed = self.stop_confirmed();
        if unconfirmed.is_empty() {
            Ok(())
        } else {
            Err(unconfirmed)
        }
    }

    fn stop_confirmed(&self) -> Vec<String> {
        let mut unconfirmed = Vec::new();
        self.close_ooxml();
        if let Ok(mut offline) = self.offline.lock() {
            if let Some(mut offline) = offline.take() {
                if !offline.stop() {
                    unconfirmed.push("OfflineHost thread аварийно завершился".into());
                }
            }
        }
        self.events.clear();
        self.api.request_shutdown();
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let status = self.api.lifecycle_status();
            if status.confirmed_stopped || status.lifecycle == presentator_api::RuntimeLifecycleDto::Unconfirmed {
                break;
            }
            if Instant::now() >= deadline {
                unconfirmed.push("Application Runtime thread не завершился за 12 с".into());
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let status = self.api.lifecycle_status();
        let deferred_playback = status
            .shutdown
            .as_ref()
            .is_some_and(|shutdown| {
                shutdown
                    .unconfirmed_reasons
                    .iter()
                    .any(|reason| reason == "playback_resources_unconfirmed")
            });
        if !status.shutdown_confirmed {
            let reasons = status
                .shutdown
                .as_ref()
                .map(|shutdown| shutdown.unconfirmed_reasons.clone())
                .unwrap_or_default();
            let mut has_other = false;
            for reason in reasons {
                if reason != "playback_resources_unconfirmed" {
                    unconfirmed.push(reason);
                    has_other = true;
                }
            }
            if !has_other && !deferred_playback {
                unconfirmed.push("Application ShutdownReport не подтвердил ресурсы".into());
            }
        }
        unconfirmed.extend(self.shutdown_lab());
        if let Ok(mut preview) = self.preview.lock() {
            if let Some(mut preview) = preview.take() {
                if !preview.stop() {
                    unconfirmed.push("PreviewHost thread аварийно завершился".into());
                }
            }
        }
        let mut adapter_release_confirmed = true;
        if !self.ooxml.stop() {
            adapter_release_confirmed = false;
            unconfirmed.push("OOXML player или operations не подтвердили освобождение".into());
        }
        if let Ok(mut stage) = self.stage.lock() {
            if let Some(mut stage) = stage.take() {
                if !stage.stop() {
                    adapter_release_confirmed = false;
                    unconfirmed.push("StageHost или video worker не подтвердил освобождение".into());
                }
            }
        }
        if let Some(release) = self.ppt.stop_async() {
            match release.recv_timeout(Duration::from_secs(8)) {
                Ok(()) => {}
                Err(_) => {
                    adapter_release_confirmed = false;
                    unconfirmed.push("PowerPoint COM release не подтверждён за 8 с".into());
                }
            }
        }
        if let Ok(mut host) = self.host.lock() {
            if let Some(mut host) = host.take() {
                if !host.stop() {
                    unconfirmed.push("EffectHost thread аварийно завершился".into());
                }
            }
        }
        if deferred_playback && !adapter_release_confirmed {
            unconfirmed.push("playback_resources_unconfirmed".into());
        }
        if let Ok(mut wake) = self.wake.app.lock() {
            *wake = None;
        }
        if !unconfirmed.is_empty() {
            presentator_diagnostics::jlog!(
                "[Tauri] shutdown completed with unconfirmed resources: {:?}",
                unconfirmed
            );
        }
        unconfirmed
    }

    pub fn begin_exit_with_code(self: &Arc<Self>, app: tauri::AppHandle, exit_code: i32) {
        if self.shutdown_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = self.clone();
        std::thread::Builder::new()
            .name("tauri-shutdown".into())
            .spawn(move || {
                let _ = state.stop_confirmed();
                app.exit(exit_code);
            })
            .ok();
    }

}

impl WakeBridge {
    fn wake(&self) {
        use tauri::Emitter;
        if let Ok(app) = self.app.lock() {
            if let Some(app) = app.as_ref() {
                let _ = app.emit("presentator://wake", ());
            }
        }
    }
}

fn prepare_lab_controller_config() -> Result<(), String> {
    let cli = crate::storage::profile::cli();
    if !cli.lab || (cli.lab_port.is_none() && cli.lab_agents.is_none()) {
        return Ok(());
    }
    let path = crate::fleet::settings_path();
    let mut config = crate::fleet::config::load_from(&path);
    crate::fleet::lab::apply_lab_controller_defaults(&mut config.controller, cli.lab_port);
    crate::fleet::config::save_to(&path, &config)
}

fn prepare_material(
    path: &std::path::Path,
) -> Result<(Option<PathBuf>, usize, Vec<String>), String> {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "pdf" => {
            let (pages, _) = presentator_engines::pdf::inspect_pdf(path)?;
            Ok((Some(path.to_path_buf()), pages, Vec::new()))
        }
        "pptx" | "ppsx" => {
            let analysis = crate::materials::pptx_analysis::analyze_pptx(path)?;
            let linked = crate::engines::pdf::render::linked_media(path);
            Ok((None, analysis.slide_count, linked))
        }
        _ if presentator_core::material::IMAGE_EXTS.contains(&extension.as_str()) => {
            image::open(path).map_err(|error| format!("изображение не читается: {error}"))?;
            Ok((None, 1, Vec::new()))
        }
        _ if presentator_core::material::VIDEO_EXTS.contains(&extension.as_str()) => {
            if !path.is_file() {
                return Err("видеофайл не найден".into());
            }
            Ok((None, 0, Vec::new()))
        }
        _ => Err(format!(
            "формат файла «{extension}» не поддерживается подготовкой"
        )),
    }
}



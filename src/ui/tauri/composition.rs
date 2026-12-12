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
use presentator_api::{ApiError, ApiResult, ApplicationApi};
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

use crate::engines::powerpoint::Host as PptHost;
use crate::ui::tauri::events::EventRegistry;
use crate::ui::tauri::offline_host::{OfflineHost, RasterReadyMap};
use crate::ui::tauri::preview_host::PreviewHost;
use crate::ui::tauri::stage::{StageHost, StageSender};

/// Runtime-bounded material and platform effect dispatch. Local platform
/// effects are forwarded to the dedicated Windows stage host thread.
pub struct EffectHost {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl EffectHost {
    pub fn start(
        handle: Arc<ApplicationHandle>,
        stage: Option<StageSender>,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = sync_channel::<MaterialJob>(64);
        let material_handle = handle.clone();
        let mut dispatcher = presentator_api::TrustedEffectDispatcher::new(
            handle.clone(),
            Box::new(TauriPlatformExecutor::new(handle, stage)),
            Box::new(TauriMaterialExecutor::new(material_handle.clone(), tx)),
        );
        let thread_stop = stop.clone();
        let join = std::thread::Builder::new()
            .name("tauri-effect-host".into())
            .spawn(move || {
                // Material workers are bounded; the dispatcher backlog is
                // bounded separately by TrustedEffectDispatcher.
                start_material_workers(rx, material_handle, thread_stop.clone());
                while !thread_stop.load(Ordering::SeqCst) {
                    let report = dispatcher.pump(16);
                    if report.platform_effects == 0
                        && report.material_effects == 0
                        && report.pending_results == 0
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    } else {
                        std::thread::yield_now();
                    }
                }
            })
            .map_err(|error| format!("effect host thread: {error}"))?;
        Ok(Self { stop, join: Some(join) })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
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
}

impl TauriPlatformExecutor {
    fn new(handle: Arc<ApplicationHandle>, stage: Option<StageSender>) -> Self {
        Self { handle, stage }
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
        if matches!(
            &effect,
            PlatformEffect::LocalOpen { .. }
                | PlatformEffect::LocalClose { .. }
                | PlatformEffect::LocalStep { .. }
                | PlatformEffect::LocalVideoControl { .. }
                | PlatformEffect::VideoControl { .. }
                | PlatformEffect::CloseLocalGroup { .. }
        ) {
            if let Some(stage) = &self.stage {
                if stage.apply(effect).is_ok() {
                    return presentator_api::TrustedExecution::deferred();
                }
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
) {
    let worker_count = 2usize;
    let rx = Arc::new(Mutex::new(rx));
    for index in 0..worker_count {
        let rx = rx.clone();
        let stop = stop.clone();
        let handle = handle.clone();
        let _ = std::thread::Builder::new()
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
            });
    }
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
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
            .map_err(|error| {
                ApiError::new(
                    presentator_api::ApiErrorCode::InternalError,
                    format!("JPEG preview не создан: {error}"),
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
        let recovery = self.handle.snapshot().recovery.clone();
        if recovery.prompt.is_some() || recovery.load_error.is_some() {
            return Err(ApiError::new(
                presentator_api::ApiErrorCode::NotReady,
                "сначала завершите выбор восстановления мероприятия",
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
        if let Some(handle) = self.fleet_handle() {
            handle.stop();
        }
        let _ = self.handle.submit(AppCommand::Sync(SyncCommand::Stop));
        Ok(AppCommand::Fleet(FleetCommand::Detach { clear: true }))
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
            presentator_materials::preview::LARGE_SIZE,
        );
        let (bytes, width, height) = match cached {
            Ok(value) => value,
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
        };
        Ok(PreviewResource {
            metadata: PreviewResourceMetadata {
                resource: resource.clone(),
                width,
                height,
                format: ImageFormatDto::Jpeg,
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
            presentator_materials::preview::THUMB_SIZE,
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
            Err(error)
                if material_kind == Some(presentator_core::material::MaterialKind::Pdf) =>
            {
                self.render_pdf_fallback(&request.material_sha256, request.page, 320, 180)
                    .map_err(|_| error)?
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
                    "thb1:{}:{}:{}:{}",
                    request.runtime_instance_id,
                    request.material_id,
                    request.material_sha256.to_ascii_lowercase(),
                    request.page
                ),
            },
            bytes,
        })
    }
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
    pub events: EventRegistry,
    pub host: Mutex<Option<EffectHost>>,
    pub stage: Mutex<Option<StageHost>>,
    pub preview: Mutex<Option<PreviewHost>>,
    pub offline: Mutex<Option<OfflineHost>>,
    pub ppt: Arc<PptHost>,
    _owner: ApplicationRuntimeOwner,
    shutdown_started: AtomicBool,
    frontend_ready: AtomicBool,
    frontend_report: Mutex<Option<FrontendReadyReport>>,
    wake: Arc<WakeBridge>,
}

struct WakeBridge {
    app: Mutex<Option<tauri::AppHandle>>,
}

impl ControllerState {
    pub fn start(app: tauri::AppHandle) -> Result<Arc<Self>, String> {
        let wake = Arc::new(WakeBridge {
            app: Mutex::new(Some(app)),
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
        let stage = StageHost::start(
            handle.clone(),
            ppt.clone(),
            stage_ppt_rx,
            video_rx,
            video_tx,
            false,
        )?;
        let raster_ready: RasterReadyMap =
            Arc::new(Mutex::new(std::collections::BTreeMap::new()));
        let preview = PreviewHost::start(
            handle.clone(),
            ppt.clone(),
            preview_ppt_rx,
            Some(raster_ready.clone()),
        )?;
        let offline = OfflineHost::start(handle.clone(), raster_ready)?;
        let host = EffectHost::start(handle.clone(), Some(stage.sender()))?;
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
        Ok(Arc::new(Self {
            api,
            events: EventRegistry::default(),
            host: Mutex::new(Some(host)),
            stage: Mutex::new(Some(stage)),
            preview: Mutex::new(Some(preview)),
            offline: Mutex::new(Some(offline)),
            ppt,
            _owner: owner,
            shutdown_started: AtomicBool::new(false),
            frontend_ready: AtomicBool::new(false),
            frontend_report: Mutex::new(None),
            wake,
        }))
    }

    pub fn request_shutdown(&self) -> bool {
        self.api.request_shutdown();
        true
    }

    pub fn shutdown_started(&self) -> bool {
        self.shutdown_started.load(Ordering::SeqCst)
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

    /// Tauri exit request: остановить Runtime, дождаться подтверждения в
    /// пределах существующей политики и только затем завершить процесс.
    pub fn begin_exit(self: &Arc<Self>, app: tauri::AppHandle) {
        self.begin_exit_with_code(app, 0);
    }

    pub fn begin_exit_with_code(self: &Arc<Self>, app: tauri::AppHandle, exit_code: i32) {
        if self.shutdown_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = self.clone();
        std::thread::Builder::new()
            .name("tauri-shutdown".into())
            .spawn(move || {
                if let Ok(mut offline) = state.offline.lock() {
                    if let Some(offline) = offline.as_mut() {
                        offline.stop();
                    }
                }
                state.api.request_shutdown();
                let deadline = Instant::now() + Duration::from_secs(12);
                loop {
                    let status = state.api.lifecycle_status();
                    if status.confirmed_stopped || status.lifecycle == presentator_api::RuntimeLifecycleDto::Unconfirmed {
                        if !status.shutdown_confirmed {
                            presentator_diagnostics::jlog!(
                                "[Tauri] shutdown completed with unconfirmed resources: {:?}",
                                status
                                    .shutdown
                                    .as_ref()
                                    .map(|shutdown| shutdown.unconfirmed_reasons.clone())
                            );
                        }
                        break;
                    }
                    if Instant::now() >= deadline {
                        presentator_diagnostics::jlog!(
                            "[Tauri] shutdown confirmation timeout; process exit remains explicit"
                        );
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                if let Ok(mut preview) = state.preview.lock() {
                    if let Some(preview) = preview.as_mut() {
                        preview.stop();
                    }
                }
                if let Ok(mut stage) = state.stage.lock() {
                    if let Some(stage) = stage.as_mut() {
                        stage.stop();
                    }
                }
                if let Some(release) = state.ppt.stop_async() {
                    let _ = release.recv_timeout(Duration::from_secs(8));
                }
                if let Ok(mut host) = state.host.lock() {
                    if let Some(host) = host.as_mut() {
                        host.stop();
                    }
                }
                if let Ok(mut wake) = state.wake.app.lock() {
                    *wake = None;
                }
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



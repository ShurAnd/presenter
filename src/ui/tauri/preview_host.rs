//! Headless operator preview, thumbnail and Raster execution host.
//!
//! It owns the existing PreviewEngine/PreviewWorker/PdfPreview/ThumbnailStore
//! and the single shared PowerPoint Host. Application PreviewService/RasterService
//! remain the authoritative owners of target/priority/intent.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use presentator_application::commands::AppCommand;
use presentator_application::material_runtime::MaterialCommand;
use presentator_application::preview::{PreviewCommand, ThumbnailNeed};
use presentator_application::runtime::ApplicationHandle;
use presentator_core::material::MaterialKind;

use crate::engines::powerpoint::{Host as PptHost, PptEvent};
use crate::engines::pdf::preview::{PdfPreview, PdfPreviewEvent};
use crate::materials::preview::{PreviewEngine, PreviewImageFormat, PreviewKey, PreviewWorker};
use crate::materials::preview::{PreviewCache, LARGE_SIZE, THUMB_SIZE, PREVIEW_CACHE_VERSION};
use crate::materials::raster::RasterPreparation;
use crate::ui::tauri::offline_host::{RasterReadyMap, ReadyRasterSet};
use crate::materials::thumbnails::{
    prepared_count, ThumbnailManifest, ThumbnailStore,
};

pub struct PreviewHost {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl PreviewHost {
    pub fn start(
        handle: Arc<ApplicationHandle>,
        ppt: Arc<PptHost>,
        ppt_events: Receiver<(u64, PptEvent)>,
        ready: Option<RasterReadyMap>,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let join = std::thread::Builder::new()
            .name("tauri-preview-host".into())
            .spawn(move || {
                run_preview_host(handle, ppt, ppt_events, ready, thread_stop);
            })
            .map_err(|error| format!("preview host thread: {error}"))?;
        Ok(Self { stop, join: Some(join) })
    }

    pub fn stop(&mut self) -> bool {
        self.stop.store(true, Ordering::SeqCst);
        self.join
            .take()
            .is_none_or(|join| join.join().is_ok())
    }
}

impl Drop for PreviewHost {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_preview_host(
    handle: Arc<ApplicationHandle>,
    ppt: Arc<PptHost>,
    ppt_events: Receiver<(u64, PptEvent)>,
    raster_ready_map: Option<RasterReadyMap>,
    stop: Arc<AtomicBool>,
) {    let cache = match PreviewCache::open_unbounded_quiet(
        crate::materials::preview::cache_dir_for_profile(),
    ) {
        Ok(cache) => cache,
        Err(error) => {
            presentator_diagnostics::jlog!("[TauriPreview] cache unavailable: {error}");
            return;
        }
    };
    let manifest_root = crate::storage::profile::data_dir()
        .join("cache")
        .join("thumbnails")
        .join("v1");
    let store = match ThumbnailStore::open_at(manifest_root) {
        Ok(store) => store,
        Err(error) => {
            presentator_diagnostics::jlog!("[TauriPreview] manifest store unavailable: {error}");
            return;
        }
    };
    let mut engine = PreviewEngine::new(cache);
    let mut raster = RasterPreparation::new(engine.cache().root());
    let (out_tx, out_rx) = std::sync::mpsc::channel();
    let (wake_tx, _wake_rx) = sync_channel::<()>(1);
    let mut worker = PreviewWorker::new(out_tx, move || {
        let _ = wake_tx.try_send(());
    });
    let mut pdf = PdfPreview::new("pdfium");
    let mut video_thumb = crate::materials::video_thumb::VideoThumbnailer::default();
    let mut failed_video_thumbnails = BTreeMap::new();
    let ctx = eframe::egui::Context::default();
    let mut last_sha = String::new();
    let mut last_target = 0u32;
    let mut last_raster_generation = u64::MAX;
    let mut last_raster_readiness: Option<(u64, String, bool, u32)> = None;
    let mut thumb_counter = 0u64;
    let mut last_thumb_attempt = Instant::now() - Duration::from_secs(30);
    let mut last_resource_report: Option<(u64, u64, String, u32)> = None;
    let mut last_resource_probe = Instant::now() - Duration::from_millis(250);

    while !stop.load(Ordering::SeqCst) {
        drain_worker(&mut engine, &ctx, &out_rx);
        drain_pdf(&mut engine, &ctx, &mut pdf);
        while let Ok((generation, event)) = ppt_events.try_recv() {
            match event {
                PptEvent::PreviewOpened { request_id, result } => {
                    presentator_diagnostics::jlog!(
                        "[TauriPreview] PPT_OPENED gen={generation} request={request_id} ok={}",
                        result.is_ok()
                    );
                    engine.on_open(generation, request_id, result);
                }
                PptEvent::PreviewExported {
                    request_id, result, ..
                } => {
                    presentator_diagnostics::jlog!(
                        "[TauriPreview] PPT_EXPORTED gen={generation} request={request_id} ok={}",
                        result.is_ok()
                    );
                    engine.on_export(generation, request_id, result);
                }
                PptEvent::PreviewClosed { request_id, result } => {
                    engine.on_close(generation, request_id, result);
                }
                _ => {}
            }
        }

        let snapshot = handle.snapshot();
        let preview = snapshot.preview.clone();
        if matches!(preview.kind, Some(MaterialKind::Video | MaterialKind::Audio)) {
            if !last_sha.is_empty() && last_sha != preview.sha256 {
                presentator_diagnostics::jlog!(
                    "[TauriPreview] NON_SLIDE_PREVIEW kind={:?} com_open=false",
                    preview.kind
                );
            }
            if engine.material().is_some() {
                engine.clear_material();
            }
            last_sha.clear();
            last_target = 0;
        } else if preview.ready
            && !preview.sha256.is_empty()
            && preview.path.as_ref().is_some_and(|path| path.is_file())
        {
            let total = preview.material_id.and_then(|id| {
                snapshot
                    .materials
                    .get(id)
                    .and_then(|material| u32::try_from(material.pages).ok())
            });
            let changed = last_sha != preview.sha256
                || engine.material().is_none_or(|material| {
                    !material.sha256.eq_ignore_ascii_case(&preview.sha256)
                });
            if changed {
                engine.select_material_with_total(
                    &preview.sha256,
                    &preview.name,
                    preview.path.clone().expect("checked path"),
                    total.unwrap_or(1),
                );
                last_sha = preview.sha256.clone();
                last_target = 0;
            }
            let target = preview.target_slide.unwrap_or(1);
            if target != last_target {
                engine.set_target(target);
                last_target = target;
            }
            engine.set_thumbnail_only(false);
            engine.set_cache_only(false);
            engine.set_com_available(true);
        }

        if let Some(item_id) = snapshot.raster.item_id.or(snapshot.raster.prepare_item) {
            raster.set_active_need(snapshot.raster.active_need);
            if let Some((target_item, slide)) = snapshot
                .raster
                .recovery_target
                .filter(|(target_item, _)| *target_item == item_id)
            {
                raster.set_recovery_target(target_item, slide);
            } else {
                raster.clear_recovery_target();
            }
            raster.set_target_agents(
                snapshot.raster.target_agents.clone(),
                snapshot.raster.all_agents,
            );
            if last_raster_generation != snapshot.raster.prepare_generation {
                if let Some(prepare_id) = snapshot.raster.prepare_item {
                    raster.prepare_all_explicit(prepare_id);
                }
                last_raster_generation = snapshot.raster.prepare_generation;
            }
            raster.tick(Some(item_id), &mut engine, Some(handle.as_ref()));
            let readiness = raster.readiness(item_id, &engine, Some(handle.as_ref()));
            let total = u32::try_from(readiness.total).unwrap_or(0);
            let slides = u32::try_from(readiness.controller_ready).unwrap_or(0);
            let ready = total > 0 && slides >= total;
            let sha256 = snapshot
                .materials
                .get(item_id)
                .and_then(|material| material.sha256.clone())
                .unwrap_or_default();
            if ready {
                if let Some(map) = raster_ready_map.as_ref() {
                    if let Some(slides) = raster.prepared_slides(item_id, &engine) {
                        if let Some((first, _)) = slides.first() {
                            let mut map = map.lock().unwrap_or_else(|error| error.into_inner());
                            if map.len() >= 8 {
                                if let Some(oldest) = map.keys().next().copied() {
                                    map.remove(&oldest);
                                }
                            }
                            map.insert(
                                item_id,
                                ReadyRasterSet {
                                    sha256: first.presentation_sha256.clone(),
                                    profile: first.profile.clone(),
                                    export_version: first.export_version,
                                    total_slides: first.total_slides,
                                    slides,
                                },
                            );
                            presentator_diagnostics::jlog!(
                                "[TauriPreview] RASTER_READY item={item_id} total={total}"
                            );
                        }
                    }
                }
            }
            let observation = (item_id, sha256.clone(), ready, slides);
            if last_raster_readiness.as_ref() != Some(&observation) {
                if handle
                    .try_submit_material_result(AppCommand::Material(
                        MaterialCommand::UpdateRasterReadiness {
                            id: item_id,
                            sha256,
                            ready,
                            slides,
                        },
                    ))
                    .is_ok()
                {
                    last_raster_readiness = Some(observation);
                }
            }
        }

        let actions = engine.tick();
        dispatch_actions(&ppt, &mut engine, &mut worker, &mut pdf, &ctx, actions);

        if let Some(item_id) = preview.material_id.filter(|_| {
            preview.ready && !preview.sha256.is_empty() && preview.kind != Some(MaterialKind::Audio)
        }) {
            let slide = preview.target_slide.unwrap_or(1);
            let size = if preview.kind == Some(MaterialKind::Video) {
                THUMB_SIZE
            } else {
                LARGE_SIZE
            };
            let key = PreviewKey::new(&preview.sha256, slide, size, PREVIEW_CACHE_VERSION);
            let identity = (preview.generation, item_id, preview.sha256.clone(), slide);
            if last_resource_probe.elapsed() >= Duration::from_millis(250)
                && last_resource_report.as_ref() != Some(&identity)
            {
                last_resource_probe = Instant::now();
                let path = crate::materials::preview::cache_path_for(engine.cache().root(), &key);
                let dimensions = image::image_dimensions(&path).ok();
                // Resource API читает именно cache file: состояние движка без
                // читаемых dimensions не подтверждает LARGE readiness.
                let ready = dimensions.is_some();
                if ready {
                    let command = AppCommand::Preview(PreviewCommand::ObserveResourceReady {
                        generation: preview.generation,
                        item_id,
                        sha256: preview.sha256.clone(),
                        slide,
                    });
                    if handle.try_submit(command).is_ok() {
                        last_resource_report = Some(identity);
                        presentator_diagnostics::jlog!(
                            "[TauriPreview] PREVIEW_RESOURCE_READY generation={} item={} slide={} dimensions={:?}",
                            preview.generation,
                            item_id,
                            slide,
                            dimensions
                        );
                    }
                }
            }
        }

        if last_thumb_attempt.elapsed() >= Duration::from_secs(5) {
            if let Some(need) = choose_thumbnail_task(
                &snapshot,
                &store,
                &mut engine,
                &failed_video_thumbnails,
            ) {
                last_thumb_attempt = Instant::now();
                let rebind_active_document = need.kind == MaterialKind::PowerPoint;
                prepare_thumbnails(
                    &handle,
                    &ppt,
                    &mut engine,
                    &store,
                    need,
                    &ppt_events,
                    &mut thumb_counter,
                    &mut video_thumb,
                    &mut failed_video_thumbnails,
                    &stop,
                );
                if rebind_active_document {
                    engine.rebind_document_for_active_show();
                }
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let _ = handle.try_submit(AppCommand::Material(
        MaterialCommand::UpdateRasterReadiness {
            id: 0,
            sha256: String::new(),
            ready: false,
            slides: 0,
        },
    ));
    let _ = worker.stop_async();
    let _ = pdf.stop_async();
    let _ = video_thumb.stop_async();
}

fn drain_worker(
    engine: &mut PreviewEngine,
    ctx: &eframe::egui::Context,
    out_rx: &Receiver<crate::engines::pdf::render::Out>,
) {
    while let Ok(out) = out_rx.try_recv() {
        match out {
            crate::engines::pdf::render::Out::PreviewDecoded {
                generation,
                request_id,
                key,
                result,
            } => engine.on_decode(
                generation,
                request_id,
                ctx,
                &key,
                result.and_then(crate::ui::common::image::into_color_image),
            ),
            crate::engines::pdf::render::Out::PreviewRasterVerified {
                generation,
                request_id,
                key,
                result,
            } => engine.on_raster_verified(generation, request_id, &key, result),
            crate::engines::pdf::render::Out::PreviewWorkerDown { reason } => {
                engine.on_worker_down(&reason)
            }
            _ => {}
        }
    }
}

fn drain_pdf(
    engine: &mut PreviewEngine,
    ctx: &eframe::egui::Context,
    pdf: &mut PdfPreview,
) {
    for event in pdf.poll() {
        match event {
            PdfPreviewEvent::Opened {
                generation,
                request_id,
                result,
            } => engine.on_open(generation, request_id, result),
            PdfPreviewEvent::Rendered {
                generation,
                request_id,
                key,
                result,
            } => engine.on_rendered(generation, request_id, ctx, &key, result),
            PdfPreviewEvent::Closed {
                generation,
                request_id,
                result,
            } => engine.on_close(generation, request_id, result),
        }
    }
}

fn dispatch_actions(
    ppt: &PptHost,
    engine: &mut PreviewEngine,
    worker: &mut PreviewWorker,
    pdf: &mut PdfPreview,
    ctx: &eframe::egui::Context,
    actions: Vec<crate::materials::preview::PreviewAction>,
) {
    use crate::materials::preview::PreviewAction;
    for action in actions {
        match action {
            PreviewAction::Open {
                generation,
                request_id,
                path,
                sha256,
            } => {
                presentator_diagnostics::jlog!(
                    "[TauriPreview] OPEN gen={generation} request={request_id}"
                );
                let kind = engine
                    .material()
                    .and_then(|material| MaterialKind::from_name(&material.name));
                let result: Result<(), String> = match kind {
                    Some(MaterialKind::Image) => image::image_dimensions(&path)
                        .map(|(width, height)| {
                            engine.on_open(
                                generation,
                                request_id,
                                Ok((1, width as f64, height as f64)),
                            );
                        })
                        .map_err(|error| format!("image: {error}")),
                    Some(MaterialKind::Pdf) => pdf.open(generation, request_id, path),
                    Some(MaterialKind::Video | MaterialKind::Audio) => {
                        engine.on_open(
                            generation,
                            request_id,
                            Err("video/audio не используют слайдовый PreviewOpen".into()),
                        );
                        Ok(())
                    }
                    _ => ppt.preview_open(generation, request_id, &path, &sha256),
                };
                if let Err(error) = result {
                    engine.on_open(generation, request_id, Err(error));
                }
            }
            PreviewAction::Export {
                generation,
                request_id,
                slide,
                width,
                height,
                format,
                path,
            } => {
                presentator_diagnostics::jlog!(
                    "[TauriPreview] EXPORT gen={generation} request={request_id} slide={slide} size={width}x{height}"
                );
                let kind = engine
                    .material()
                    .and_then(|material| MaterialKind::from_name(&material.name));
                match kind {
                    Some(MaterialKind::Image) => {
                        if let Some(key) = engine.pending_export_key(generation, request_id) {
                            engine.on_rendered(
                                generation,
                                request_id,
                                ctx,
                                &key,
                                Err("image decoded without COM".into()),
                            );
                        }
                    }
                    Some(MaterialKind::Video | MaterialKind::Audio) => {
                        if let Some(key) = engine.pending_export_key(generation, request_id) {
                            engine.on_rendered(
                                generation,
                                request_id,
                                ctx,
                                &key,
                                Err("video/audio не используют слайдовый PreviewExport".into()),
                            );
                        }
                    }
                    Some(MaterialKind::Pdf) => {
                        let key = engine.pending_export_key(generation, request_id);
                        let source = engine.material().map(|material| material.path.clone());
                        if let (Some(key), Some(source)) = (key, source) {
                            if let Err(error) = pdf.render(
                                generation,
                                request_id,
                                key.clone(),
                                source,
                                slide.saturating_sub(1) as usize,
                                width,
                                height,
                            ) {
                                engine.on_rendered(
                                    generation,
                                    request_id,
                                    ctx,
                                    &key,
                                    Err(error),
                                );
                            }
                        }
                    }
                    _ => {
                        if let Err(error) = ppt.preview_export(
                            generation,
                            request_id,
                            slide as usize,
                            width,
                            height,
                            format,
                            &path,
                        ) {
                            engine.on_export(generation, request_id, Err(error));
                        }
                    }
                }
            }
            PreviewAction::VerifyRaster {
                generation,
                request_id,
                key,
                path,
                expected_size,
                total_slides,
            } => {
                if !worker.verify_raster(
                    generation,
                    request_id,
                    key.clone(),
                    path,
                    expected_size,
                    total_slides,
                ) {
                    engine.on_raster_verified(
                        generation,
                        request_id,
                        &key,
                        Err("preview worker rejected raster verification".into()),
                    );
                }
            }
            PreviewAction::Close {
                generation,
                request_id,
            } => {
                if pdf.owns(generation) {
                    engine.cancel_rendered(generation);
                    if let Err(error) = pdf.close(generation, request_id) {
                        engine.on_close(generation, request_id, Err(error));
                    }
                } else if let Err(error) = ppt.preview_close(generation, request_id) {
                    engine.on_close(generation, request_id, Err(error));
                } else if engine.material().is_none() {
                    engine.on_close(generation, request_id, Ok(()));
                }
            }
            PreviewAction::Decode {
                generation,
                request_id,
                key,
                path,
            } => {
                if !worker.decode(generation, request_id, key.clone(), path) {
                    engine.on_decode(
                        generation,
                        request_id,
                        ctx,
                        &key,
                        Err("preview worker rejected decode".into()),
                    );
                }
            }
        }
    }
}

fn choose_thumbnail_task(
    snapshot: &presentator_application::snapshot::ApplicationSnapshot,
    store: &ThumbnailStore,
    engine: &mut PreviewEngine,
    failed_video: &BTreeMap<String, crate::materials::video_thumb::VideoThumbIdentity>,
) -> Option<ThumbnailNeed> {
    for need in &snapshot.preview.thumbnails {
        if need.expected == 0
            || matches!(need.kind, MaterialKind::Pdf | MaterialKind::Audio)
        {
            // PDF/image thumbnails have a trusted source fallback in the Tauri
            // resource adapter; PowerPoint uses the shared COM host and video
            // uses the existing Media Foundation worker below.
            continue;
        }
        let Some(sha) = need.sha256.clone() else { continue };
        if need.kind == MaterialKind::Video
            && crate::materials::video_thumb::VideoThumbIdentity::from_path(&need.path)
                .is_some_and(|identity| failed_video.get(&sha) == Some(&identity))
        {
            continue;
        }
        let manifest = store.load(&sha);
        let complete = manifest.as_ref().is_some_and(|manifest| {
            manifest.complete
                && prepared_count(engine.cache_mut(), &sha, manifest.expected)
                    >= manifest.expected
        });
        if !complete {
            return Some(need.clone());
        }
    }
    None
}

fn remember_failed_video_thumbnail(
    failed: &mut BTreeMap<String, crate::materials::video_thumb::VideoThumbIdentity>,
    sha256: String,
    identity: crate::materials::video_thumb::VideoThumbIdentity,
) {
    if failed.len() >= 128 && !failed.contains_key(&sha256) {
        if let Some(oldest) = failed.keys().next().cloned() {
            failed.remove(&oldest);
        }
    }
    failed.insert(sha256, identity);
}

fn prepare_thumbnails(
    handle: &ApplicationHandle,
    ppt: &PptHost,
    engine: &mut PreviewEngine,
    store: &ThumbnailStore,
    need: ThumbnailNeed,
    ppt_events: &Receiver<(u64, PptEvent)>,
    counter: &mut u64,
    video_thumb: &mut crate::materials::video_thumb::VideoThumbnailer,
    failed_video: &mut BTreeMap<String, crate::materials::video_thumb::VideoThumbIdentity>,
    stop: &AtomicBool,
) {
    let Some(sha) = need.sha256.clone() else { return };
    let expected = need.expected;
    let mut manifest = store
        .load(&sha)
        .unwrap_or_else(|| {
            ThumbnailManifest::new(
                &sha,
                material_size(handle, need.item_id),
                material_kind_name(need.kind),
                &need.path,
                expected,
            )
        });
    manifest.expected = expected;
    manifest.complete = false;
    manifest.touch();
    let _ = store.save(&manifest);
    let mut completed = prepared_count(engine.cache_mut(), &sha, expected);
    match need.kind {
        MaterialKind::PowerPoint => {
            engine.suspend_for_preparation();
            *counter = counter.wrapping_add(1).max(1);
            let generation = (1u64 << 63) | *counter;
            let open_request = generation.wrapping_add(1);
            if let Err(error) = ppt.preview_open(generation, open_request, &need.path, &sha) {
                presentator_diagnostics::jlog!("[TauriPreview] PPTX thumb open: {error}");
                return;
            }
            if wait_ppt_event(ppt_events, generation, open_request, 20_000, stop)
                .is_none()
            {
                presentator_diagnostics::jlog!("[TauriPreview] PPTX thumb open timeout");
                let _ = ppt.preview_close(generation, open_request.wrapping_add(1));
                return;
            }
            for slide in 1..=expected {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let key = PreviewKey::new(&sha, slide, THUMB_SIZE, PREVIEW_CACHE_VERSION);
                if engine.cache_mut().lookup(&key).is_some() {
                    completed = completed.saturating_add(1);
                    continue;
                }
                let Ok(path) = engine.cache_mut().prepare_path(&key) else {
                    continue;
                };
                *counter = counter.wrapping_add(1).max(1);
                let request = generation.wrapping_add(*counter);
                if ppt
                    .preview_export(
                        generation,
                        request,
                        slide as usize,
                        THUMB_SIZE.width,
                        THUMB_SIZE.height,
                        PreviewImageFormat::Jpeg,
                        &path,
                    )
                    .is_err()
                {
                    continue;
                }
                let Some(PptEvent::PreviewExported { result, .. }) =
                    wait_ppt_event(ppt_events, generation, request, 20_000, stop)
                else {
                    continue;
                };
                if result.is_ok() {
                    if engine.cache_mut().note_written(&key).is_some() {
                        completed = completed.saturating_add(1);
                    }
                }
                if slide % 10 == 0 || slide == expected {
                    manifest.completed = completed.min(expected);
                    manifest.touch();
                    let _ = store.save(&manifest);
                }
            }
            *counter = counter.wrapping_add(1).max(1);
            let close_request = generation.wrapping_add(*counter);
            let _ = ppt.preview_close(generation, close_request);
            let _ = wait_ppt_event(ppt_events, generation, close_request, 10_000, stop);
        }
        MaterialKind::Pdf | MaterialKind::Image => {
            if let Ok(decoded) = image::open(&need.path) {
                let fitted = decoded.resize(
                    THUMB_SIZE.width,
                    THUMB_SIZE.height,
                    image::imageops::FilterType::Triangle,
                );
                let key = PreviewKey::new(&sha, 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
                if let Ok(path) = engine.cache_mut().prepare_path(&key) {
                    let mut bytes = Vec::new();
                    if fitted
                        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
                        .is_ok()
                        && std::fs::write(&path, bytes).is_ok()
                    {
                        if engine.cache_mut().note_written(&key).is_some() {
                            completed = completed.max(1);
                        }
                    }
                }
            }
        }
        MaterialKind::Video => {
            use crate::materials::video_thumb::VideoThumbIdentity;
            let Some(identity) = VideoThumbIdentity::from_path(&need.path) else {
                return;
            };
            let request = video_thumb.request(identity.clone());
            let deadline = Instant::now() + Duration::from_secs(15);
            let mut thumb = None;
            while Instant::now() < deadline && !stop.load(Ordering::SeqCst) {
                for result in video_thumb.poll() {
                    if result.request_id == request && result.identity == identity {
                        match result.result {
                            Ok(frame) => thumb = Some(frame),
                            Err(error) => {
                                presentator_diagnostics::jlog!("[TauriPreview] video frame: {error}");
                                remember_failed_video_thumbnail(failed_video, sha.clone(), identity.clone());
                                return;
                            }
                        }
                    }
                }
                if thumb.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let Some(thumb) = thumb else {
                remember_failed_video_thumbnail(failed_video, sha.clone(), identity.clone());
                return;
            };
            failed_video.remove(&sha);
            let Some(rgba) = image::RgbaImage::from_raw(thumb.width, thumb.height, thumb.rgba)
            else {
                return;
            };
            let fitted = image::DynamicImage::ImageRgba8(rgba).resize(
                THUMB_SIZE.width,
                THUMB_SIZE.height,
                image::imageops::FilterType::Triangle,
            );
            let key = PreviewKey::new(&sha, 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
            let Ok(path) = engine.cache_mut().prepare_path(&key) else {
                return;
            };
            let mut bytes = Vec::new();
            if image::DynamicImage::ImageRgb8(fitted.to_rgb8())
                .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
                .is_ok()
                && std::fs::write(&path, bytes).is_ok()
                && engine.cache_mut().note_written(&key).is_some()
            {
                completed = completed.max(1);
            }
        }
        MaterialKind::Audio => return,
    }
    manifest.completed = completed.min(expected);
    manifest.complete = manifest.completed >= expected;
    manifest.touch();
    let _ = store.save(&manifest);
}

fn wait_ppt_event(
    rx: &Receiver<(u64, PptEvent)>,
    expected_generation: u64,
    request: u64,
    timeout_ms: u64,
    stop: &AtomicBool,
) -> Option<PptEvent> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    while Instant::now() < deadline && !stop.load(Ordering::SeqCst) {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok((generation, event)) if generation == expected_generation => {
                let matches = matches!(
                    &event,
                    PptEvent::PreviewOpened { request_id, .. }
                        | PptEvent::PreviewExported { request_id, .. }
                        | PptEvent::PreviewClosed { request_id, .. }
                        if *request_id == request
                );
                if matches {
                    return Some(event);
                }
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }
    None
}

fn material_size(handle: &ApplicationHandle, item_id: u64) -> u64 {
    handle
        .snapshot()
        .materials
        .get(item_id)
        .and_then(|material| material.size)
        .unwrap_or(0)
}

fn material_kind_name(kind: MaterialKind) -> &'static str {
    match kind {
        MaterialKind::PowerPoint => "powerpoint",
        MaterialKind::Pdf => "pdf",
        MaterialKind::Image => "image",
        MaterialKind::Video => "video",
        MaterialKind::Audio => "audio",
    }
}

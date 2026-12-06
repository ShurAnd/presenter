//! FIX №6.5.7: предварительная подготовка всех миниатюр материала.
//!
//! Очередь использует существующие механизмы:
//! * PowerPoint — COM `PreviewOpen/PreviewExport` в том же worker, что и
//!   предпросмотр;
//! * PDF — существующий `PdfPreview` (PDFium/Hayro);
//! * видео — `video_thumb`;
//! * изображения — существующий декодер `image`.
//!
//! Подготовка не создаёт видимых окон и уступает любому показу.

use super::*;
use crate::preview::{PreviewCache, PreviewKey, PreviewImageFormat, PREVIEW_CACHE_VERSION, THUMB_SIZE};
use crate::thumbnails::{
    manifest_complete_for, remove_preview_thumbnails, ThumbnailManifest,
};
use std::collections::VecDeque;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub(crate) struct PrepTask {
    pub item_id: u64,
    pub sha256: String,
    pub size: u64,
    pub kind: crate::material::MaterialKind,
    #[allow(dead_code)]
    pub name: String,
    pub path: PathBuf,
    pub expected: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PrepStatus {
    pub completed: u32,
    pub expected: u32,
    pub complete: bool,
    pub failed: bool,
    pub deferred: bool,
}

impl PrepStatus {
    pub fn label(&self) -> String {
        if self.failed {
            return "ошибка подготовки".into();
        }
        if self.complete {
            return "миниатюры готовы".into();
        }
        if self.deferred {
            return "подготовка отложена".into();
        }
        if self.expected > 0 {
            return format!("{}/{}", self.completed, self.expected);
        }
        "подготовка".into()
    }
}

pub(crate) enum PrepActive {
    Pptx {
        task: PrepTask,
        cache: PreviewCache,
        generation: u64,
        #[allow(dead_code)]
        request_seq: u64,
        open_request: u64,
        opened: bool,
        total: u32,
        aspect: f32,
        next_slide: u32,
        export: Option<(u64, u32)>,
        completed: u32,
        failed: u32,
        error_run: u8,
        manifest: ThumbnailManifest,
        last_saved_completed: u32,
    },
    Pdf {
        task: PrepTask,
        cache: PreviewCache,
        pdf: pdf_preview::PdfPreview,
        generation: u64,
        request_seq: u64,
        open_request: u64,
        opened: bool,
        total: u32,
        aspect: f32,
        next_page: u32,
        render: Option<(u64, u32)>,
        completed: u32,
        failed: u32,
        manifest: ThumbnailManifest,
        last_saved_completed: u32,
    },
    Video {
        task: PrepTask,
        cache: PreviewCache,
        thumbs: video_thumb::VideoThumbnailer,
        request: Option<u64>,
        manifest: ThumbnailManifest,
    },
    Image {
        task: PrepTask,
        cache: PreviewCache,
        rx: std::sync::mpsc::Receiver<Result<(), String>>,
        manifest: ThumbnailManifest,
    },
}

impl PrepActive {
    pub fn task(&self) -> &PrepTask {
        match self {
            Self::Pptx { task, .. }
            | Self::Pdf { task, .. }
            | Self::Video { task, .. }
            | Self::Image { task, .. } => task,
        }
    }

    fn completed(&self) -> u32 {
        match self {
            Self::Pptx { completed, .. } => *completed,
            Self::Pdf { completed, .. } => *completed,
            Self::Video { manifest, .. } | Self::Image { manifest, .. } => manifest.completed,
        }
    }
}

#[derive(Default)]
pub(crate) struct ThumbnailPrep {
    pub queue: VecDeque<PrepTask>,
    pub active: Option<PrepActive>,
    pub request_seq: u64,
    pub deferred_logged: Option<(u64, String)>,
    /// Очистка после успешного восстановления списка ждёт подтверждённых SHA.
    pub startup_cleanup_pending: bool,
    /// Удаление комплектов, отложенное до завершения активного показа.
    pub pending_cleanup: std::collections::BTreeSet<String>,
    /// Подтверждённые SHA и ожидаемое число миниатюр по item_id для лёгкой
    /// индикации в списке без обращения к диску на каждом кадре.
    pub known: std::collections::HashMap<u64, (String, u32)>,
    /// Задачи, уже запускавшиеся в этом сеансе. Неудачная/частичная
    /// подготовка не ставится в бесконечный цикл; следующий запуск повторит.
    pub attempted: std::collections::HashSet<(u64, String)>,
    /// Manifest-кэш в памяти, чтобы список материалов не читал JSON с диска
    /// на каждом кадре.
    pub manifests: std::collections::HashMap<String, ThumbnailManifest>,
    pub sync_after: Option<std::time::Instant>,
    /// Ожидающий запуск оператора после асинхронной проверки SHA.
    pub pending_operator_open: Option<u64>,
}

impl ThumbnailPrep {
    fn next_request(&mut self) -> u64 {
        self.request_seq = self.request_seq.wrapping_add(1).max(1);
        self.request_seq
    }

    pub fn status(&self, sha256: &str) -> Option<PrepStatus> {
        if let Some(active) = self.active.as_ref() {
            let task = active.task();
            if task.sha256.eq_ignore_ascii_case(sha256) {
                let expected = match active {
                    PrepActive::Pptx { total, .. } | PrepActive::Pdf { total, .. }
                        if *total > 0 => *total,
                    _ => task.expected,
                };
                return Some(PrepStatus {
                    completed: active.completed(),
                    expected,
                    complete: false,
                    failed: false,
                    deferred: false,
                });
            }
        }
        if self.queue.iter().any(|task| task.sha256.eq_ignore_ascii_case(sha256)) {
            return Some(PrepStatus {
                completed: 0,
                expected: 0,
                complete: false,
                failed: false,
                deferred: true,
            });
        }
        None
    }
}

impl App {
    fn thumbnail_kind_name(kind: crate::material::MaterialKind) -> &'static str {
        match kind {
            crate::material::MaterialKind::PowerPoint => "pptx",
            crate::material::MaterialKind::Pdf => "pdf",
            crate::material::MaterialKind::Video => "video",
            crate::material::MaterialKind::Image => "image",
            crate::material::MaterialKind::Audio => "audio",
        }
    }

    fn thumbnail_expected_for(item: &Item) -> u32 {
        match crate::material::MaterialKind::from_name(&item.name)
            .or_else(|| crate::material::MaterialKind::from_path(&item.src))
        {
            Some(crate::material::MaterialKind::Image | crate::material::MaterialKind::Video) => 1,
            Some(crate::material::MaterialKind::PowerPoint | crate::material::MaterialKind::Pdf) => {
                u32::try_from(item.pages).unwrap_or(0)
            }
            _ => 0,
        }
    }

    fn thumbnail_manifest(
        &self,
        task: &PrepTask,
        expected: u32,
    ) -> ThumbnailManifest {
        let mut manifest = self
            .thumb_prep
            .manifests
            .get(&task.sha256)
            .cloned()
            .or_else(|| {
                self.thumbnail_store
                    .as_ref()
                    .and_then(|store| store.load(&task.sha256))
            })
            .unwrap_or_else(|| {
                ThumbnailManifest::new(
                    &task.sha256,
                    task.size,
                    Self::thumbnail_kind_name(task.kind),
                    &task.path,
                    expected,
                )
            });
        manifest.expected = expected;
        manifest.size = task.size;
        manifest.kind = Self::thumbnail_kind_name(task.kind).into();
        manifest
    }

    fn thumbnail_manifest_cached(&mut self, sha256: &str) -> Option<ThumbnailManifest> {
        if let Some(manifest) = self.thumb_prep.manifests.get(sha256) {
            return Some(manifest.clone());
        }
        let loaded = self
            .thumbnail_store
            .as_ref()
            .and_then(|store| store.load(sha256))?;
        self.thumb_prep
            .manifests
            .insert(sha256.to_ascii_lowercase(), loaded.clone());
        Some(loaded)
    }

    fn thumbnail_prep_cache(&self) -> Option<PreviewCache> {
        PreviewCache::open_unbounded_quiet(crate::thumbnails::thumbnail_cache_path()).ok()
    }

    /// Синхронизировать очередь с текущим списком. Идентичность берётся только
    /// из подтверждённого SHA-256; при отсутствии запрашивается асинхронно.
    pub(crate) fn thumbnail_prep_sync_queue(&mut self) {
        let items: Vec<(u64, String, PathBuf, u64)> = self
            .session
            .items
            .iter()
            .filter_map(|item| {
                if !matches!(item.status, Status::Ready) {
                    return None;
                }
                let kind = crate::material::MaterialKind::from_name(&item.name)
                    .or_else(|| crate::material::MaterialKind::from_path(&item.src))?;
                matches!(
                    kind,
                    crate::material::MaterialKind::PowerPoint
                        | crate::material::MaterialKind::Pdf
                        | crate::material::MaterialKind::Video
                        | crate::material::MaterialKind::Image
                )
                .then(|| (item.id, item.name.clone(), item.src.clone(), item.pages as u64))
            })
            .collect();

        for (item_id, name, path, _pages) in items {
            let Some(identity) = self.material_identity.get(item_id, &path) else {
                self.material_identity
                    .request(&mut self.preview_worker, item_id, &path);
                continue;
            };
            let kind = crate::material::MaterialKind::from_name(&name)
                .or_else(|| crate::material::MaterialKind::from_path(&path));
            let Some(kind) = kind else { continue };
            let item = self.session.items.iter().find(|item| item.id == item_id);
            let expected = item.map(Self::thumbnail_expected_for).unwrap_or(0);
            self.thumb_prep
                .known
                .insert(item_id, (identity.sha256.clone(), expected));
            let complete = self
                .thumbnail_manifest_cached(&identity.sha256)
                .is_some_and(|manifest| {
                    manifest_complete_for(
                        &manifest,
                        Self::thumbnail_kind_name(kind),
                        &identity.sha256,
                        expected,
                    )
                });
            if complete {
                self.thumb_prep
                    .attempted
                    .remove(&(item_id, identity.sha256));
                continue;
            }
            if self
                .thumb_prep
                .attempted
                .contains(&(item_id, identity.sha256.clone()))
            {
                continue;
            }
            if self
                .thumb_prep
                .active
                .as_ref()
                .is_some_and(|active| active.task().item_id == item_id)
                || self.thumb_prep.queue.iter().any(|task| task.item_id == item_id)
            {
                continue;
            }
            self.thumb_prep.queue.push_back(PrepTask {
                item_id,
                sha256: identity.sha256,
                size: identity.size,
                kind,
                name,
                path,
                expected,
            });
        }

        // Удалить из очереди материалы, которых больше нет в списке.
        let ids: std::collections::HashSet<u64> =
            self.session.items.iter().map(|item| item.id).collect();
        self.thumb_prep.queue.retain(|task| ids.contains(&task.item_id));
    }

    pub(crate) fn thumbnail_prep_tick(&mut self, ctx: &egui::Context) {
        // Без служебного manifest-хранилища подготовка не запускается: это
        // также изолирует unit-тесты от рабочего кэша пользователя.
        if self.thumbnail_store.is_none() {
            return;
        }
        let now = std::time::Instant::now();
        if self
            .thumb_prep
            .sync_after
            .is_none_or(|after| now >= after)
        {
            self.thumbnail_startup_reconcile();
            self.thumbnail_prep_sync_queue();
            self.thumb_prep.sync_after = Some(now + std::time::Duration::from_millis(400));
        }

        let busy = self.show_control.active().is_some()
            || self.session.show.is_some()
            || self.operator_runtime.has_backend()
            || self.operator_runtime.material.is_some();
        if busy {
            if self.thumb_prep.active.is_some() {
                self.thumbnail_prep_pause("show_active");
            }
            self.thumbnail_prep_deferred_log("show_active");
            return;
        }

        if self.thumb_prep.active.is_none() {
            let Some(task) = self.thumb_prep.queue.pop_front() else {
                self.thumbnail_cleanup_tick();
                return;
            };
            self.thumbnail_prep_start(task);
        }
        self.thumbnail_prep_active_tick(ctx);
        self.thumbnail_cleanup_tick();
        ctx.request_repaint_after(std::time::Duration::from_millis(80));
    }

    fn thumbnail_prep_deferred_log(&mut self, reason: &str) {
        let Some(task) = self.thumb_prep.queue.front() else { return };
        let key = (task.item_id, reason.to_string());
        if self.thumb_prep.deferred_logged.as_ref() == Some(&key) {
            return;
        }
        self.thumb_prep.deferred_logged = Some(key);
        crate::jlog!(
            "[Thumbnails] MATERIAL_PREPARATION_DEFERRED item={} sha={} reason={reason}",
            task.item_id,
            &task.sha256[..task.sha256.len().min(12)]
        );
    }

    fn thumbnail_prep_pause(&mut self, reason: &str) {
        let Some(active) = self.thumb_prep.active.take() else { return };
        let task = active.task().clone();
        self.thumbnail_save_partial(&active);
        self.thumb_prep.queue.push_front(task.clone());
        // Остановить асинхронные PDF/video workers; image decode завершится
        // сам и не публикует результат после снятия активной задачи.
        match active {
            PrepActive::Pdf { mut pdf, .. } => {
                let _ = pdf.stop_async();
            }
            PrepActive::Video { mut thumbs, .. } => {
                let _ = thumbs.stop_async();
            }
            _ => {}
        }
        // COM-документ закроет/заменит открытие показа; отдельный Close не
        // отправляем, чтобы не конкурировать с приоритетной командой.
        let _ = self.preview.rebind_document_for_active_show();
        crate::jlog!(
            "[Thumbnails] MATERIAL_PREPARATION_DEFERRED item={} sha={} reason={reason}",
            task.item_id,
            &task.sha256[..task.sha256.len().min(12)]
        );
    }

    fn thumbnail_save_partial(&self, active: &PrepActive) {
        let Some(store) = self.thumbnail_store.as_ref() else { return };
        let manifest = match active {
            PrepActive::Pptx { manifest, .. }
            | PrepActive::Pdf { manifest, .. }
            | PrepActive::Video { manifest, .. }
            | PrepActive::Image { manifest, .. } => manifest.clone(),
        };
        if let Err(error) = store.save(&manifest) {
            crate::jlog!(
                "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=manifest error={error}",
                active.task().item_id
            );
        }
    }

    fn thumbnail_prep_start(&mut self, task: PrepTask) {
        self.thumb_prep
            .attempted
            .insert((task.item_id, task.sha256.clone()));
        let Some(cache) = self.thumbnail_prep_cache() else {
            crate::jlog!(
                "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=cache_unavailable",
                task.item_id
            );
            return;
        };
        match task.kind {
            crate::material::MaterialKind::PowerPoint => self.thumbnail_prep_start_ppt(task, cache),
            crate::material::MaterialKind::Pdf => self.thumbnail_prep_start_pdf(task, cache),
            crate::material::MaterialKind::Video => self.thumbnail_prep_start_video(task, cache),
            crate::material::MaterialKind::Image => self.thumbnail_prep_start_image(task, cache),
            crate::material::MaterialKind::Audio => {}
        }
    }

    fn thumbnail_prep_start_ppt(&mut self, task: PrepTask, cache: PreviewCache) {
        let manifest = self.thumbnail_manifest(&task, task.expected);
        // Отдельное пространство поколений: события подготовки не должны
        // совпадать с поколениями PreviewEngine/операторского runtime.
        let generation = self.thumb_prep.next_request() | (1u64 << 63);
        let open_request = self.thumb_prep.next_request();
        let _ = self.preview.suspend_for_preparation();
        self.preview.set_cache_only(true);
        let request = match task.expected {
            0 => self.ppt.host.preview_open(
                generation,
                open_request,
                &task.path,
                &task.sha256,
            ),
            _ => self.ppt.host.preview_open(
                generation,
                open_request,
                &task.path,
                &task.sha256,
            ),
        };
        if let Err(error) = request {
            crate::jlog!(
                "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=open_post error={error}",
                task.item_id
            );
            return;
        }
        crate::jlog!(
            "[Thumbnails] MATERIAL_PREPARATION_STARTED item={} kind=pptx sha={} expected={}",
            task.item_id,
            &task.sha256[..task.sha256.len().min(12)],
            task.expected
        );
        self.thumb_prep.active = Some(PrepActive::Pptx {
            task,
            cache,
            generation,
            request_seq: open_request,
            open_request,
            opened: false,
            total: 0,
            aspect: 16.0 / 9.0,
            next_slide: 1,
            export: None,
            completed: 0,
            failed: 0,
            error_run: 0,
            manifest,
            last_saved_completed: 0,
        });
    }

    fn thumbnail_prep_start_pdf(&mut self, task: PrepTask, cache: PreviewCache) {
        let manifest = self.thumbnail_manifest(&task, task.expected);
        let generation = self.thumb_prep.next_request();
        let open_request = self.thumb_prep.next_request();
        let mut pdf = pdf_preview::PdfPreview::new(&self.cfg.pdf_engine);
        if let Err(error) = pdf.open(generation, open_request, task.path.clone()) {
            crate::jlog!(
                "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=pdf_open error={error}",
                task.item_id
            );
            return;
        }
        crate::jlog!(
            "[Thumbnails] MATERIAL_PREPARATION_STARTED item={} kind=pdf sha={} expected={}",
            task.item_id,
            &task.sha256[..task.sha256.len().min(12)],
            task.expected
        );
        self.thumb_prep.active = Some(PrepActive::Pdf {
            task,
            cache,
            pdf,
            generation,
            request_seq: open_request,
            open_request,
            opened: false,
            total: 0,
            aspect: 16.0 / 9.0,
            next_page: 0,
            render: None,
            completed: 0,
            failed: 0,
            manifest,
            last_saved_completed: 0,
        });
    }

    fn thumbnail_prep_start_video(&mut self, task: PrepTask, cache: PreviewCache) {
        let manifest = self.thumbnail_manifest(&task, 1);
        let mut thumbs = video_thumb::VideoThumbnailer::default();
        let Some(identity) = video_thumb::VideoThumbIdentity::from_path(&task.path) else {
            crate::jlog!(
                "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=video_identity",
                task.item_id
            );
            return;
        };
        let request = thumbs.request(identity);
        crate::jlog!(
            "[Thumbnails] MATERIAL_PREPARATION_STARTED item={} kind=video sha={}",
            task.item_id,
            &task.sha256[..task.sha256.len().min(12)]
        );
        self.thumb_prep.active = Some(PrepActive::Video {
            task,
            cache,
            thumbs,
            request: Some(request),
            manifest,
        });
    }

    fn thumbnail_prep_start_image(&mut self, task: PrepTask, cache: PreviewCache) {
        let manifest = self.thumbnail_manifest(&task, 1);
        let (tx, rx) = std::sync::mpsc::channel();
        let source = task.path.clone();
        let dest = cache
            .prepare_path(&PreviewKey::new(
                &task.sha256,
                1,
                THUMB_SIZE,
                PREVIEW_CACHE_VERSION,
            ))
            .ok();
        std::thread::spawn(move || {
            let result = (|| -> Result<(), String> {
                let dest = dest.ok_or_else(|| "не удалось получить путь миниатюры".to_string())?;
                save_image_thumbnail(&source, &dest)
            })();
            let _ = tx.send(result);
        });
        crate::jlog!(
            "[Thumbnails] MATERIAL_PREPARATION_STARTED item={} kind=image sha={}",
            task.item_id,
            &task.sha256[..task.sha256.len().min(12)]
        );
        self.thumb_prep.active = Some(PrepActive::Image {
            task,
            cache,
            rx,
            manifest,
        });
    }

    fn thumbnail_prep_active_tick(&mut self, ctx: &egui::Context) {
        let Some(mut active) = self.thumb_prep.active.take() else { return };
        let keep = 'tick: {
        match &mut active {
            PrepActive::Pptx {
                task,
                cache,
                generation,
                open_request: _,
                opened,
                total,
                aspect,
                next_slide,
                export,
                completed,
                failed,
                error_run,
                manifest,
                last_saved_completed,
                ..
            } => {
                if !*opened {
                    // Результат Open приходит через общий маршрут PptEvent.
                    break 'tick true;
                }
                if *total == 0 {
                    crate::jlog!(
                        "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=no_slides",
                        task.item_id
                    );
                    break 'tick false;
                }
                if let Some((_request, _slide)) = *export {
                    break 'tick true;
                }
                if *next_slide > *total {

                    if self.thumbnail_prep_finish_ppt(
                        task,
                        cache,
                        *generation,
                        total,
                        completed,
                        failed,
                        manifest,
                    ) {
                        break 'tick false;
                    }
                    break 'tick false;
                }
                let slide = *next_slide;
                let key = PreviewKey::new(&task.sha256, slide, THUMB_SIZE, PREVIEW_CACHE_VERSION);
                if cache.lookup(&key).is_some() {
                    *completed = completed.saturating_add(1);
                    *next_slide += 1;
                    *error_run = 0;
                } else {
                    let path = match cache.prepare_path(&key) {
                        Ok(path) => path,
                        Err(error) => {
                            crate::jlog!(
                                "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} slide={slide} error={error}",
                                task.item_id
                            );
                            *failed += 1;
                            *next_slide += 1;
                            break 'tick true;
                        }
                    };
                    let (width, height) = crate::preview::fit_size(THUMB_SIZE, *aspect);
                    let request = self.thumb_prep.next_request();
                    if let Err(error) = self.ppt.host.preview_export(
                        *generation,
                        request,
                        slide as usize,
                        width,
                        height,
                        PreviewImageFormat::Jpeg,
                        &path,
                    ) {
                        crate::jlog!(
                            "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} slide={slide} error={error}",
                            task.item_id
                        );
                        *failed += 1;
                        *next_slide += 1;
                    } else {
                        *export = Some((request, slide));
                    }
                }
                if *completed > *last_saved_completed
                    && (*completed - *last_saved_completed >= 10 || *next_slide > *total)
                {
                    manifest.completed = *completed;
                    manifest.expected = *total;
                    manifest.touch();
                    self.thumbnail_save_manifest(manifest);
                    *last_saved_completed = *completed;
                    crate::jlog!(
                        "[Thumbnails] MATERIAL_PREPARATION_PROGRESS item={} sha={} {completed}/{total}",
                        task.item_id,
                        &task.sha256[..task.sha256.len().min(12)]
                    );
                }
                break 'tick true;
            }
            PrepActive::Pdf {
                task,
                cache,
                pdf,
                generation,
                open_request,
                opened,
                total,
                aspect,
                next_page,
                render,
                completed,
                failed,
                manifest,
                last_saved_completed,
                request_seq,
            } => {
                for event in pdf.poll() {
                    match event {
                        pdf_preview::PdfPreviewEvent::Opened { generation: event_gen, request_id, result }
                            if event_gen == *generation && request_id == *open_request =>
                        {
                            match result {
                                Ok((pages, width, height)) => {
                                    *opened = true;
                                    *total = pages as u32;
                                    *aspect = if width > 0.0 && height > 0.0 {
                                        (width / height) as f32
                                    } else {
                                        16.0 / 9.0
                                    };
                                    manifest.expected = *total;
                                    *completed = 0;
                                    *next_page = 1;
                                    if let Some(item) = self
                                        .session
                                        .items
                                        .iter_mut()
                                        .find(|item| item.id == task.item_id)
                                    {
                                        item.pages = *total as usize;
                                    }
                                    crate::jlog!(
                                        "[Thumbnails] MATERIAL_PREPARATION_PROGRESS item={} sha={} {}/{}",
                                        task.item_id,
                                        &task.sha256[..task.sha256.len().min(12)],
                                        completed,
                                        total
                                    );
                                }
                                Err(error) => {
                                    crate::jlog!(
                                        "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=pdf_open error={error}",
                                        task.item_id
                                    );
                                    break 'tick false;
                                }
                            }
                        }
                        pdf_preview::PdfPreviewEvent::Rendered { generation: event_gen, request_id, key, result }
                            if event_gen == *generation
                                && render.is_some_and(|(request, _)| request == request_id) =>
                        {
                            let slide = render.map(|(_, slide)| slide).unwrap_or(0);
                            *render = None;
                            match result {
                                Ok(image) => {
                                    if let Err(error) = save_color_image_thumbnail( &cache.path(&key), &image) {
                                        crate::jlog!(
                                            "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} slide={slide} error={error}",
                                            task.item_id
                                        );
                                        *failed += 1;
                                    } else {
                                        let _ = cache.note_written(&key);
                                        *completed = completed.saturating_add(1);
                                    }
                                }
                                Err(error) => {
                                    *failed += 1;
                                    crate::jlog!(
                                        "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} slide={slide} error={error}",
                                        task.item_id
                                    );
                                }
                            }
                            *next_page = slide.saturating_add(1);
                            manifest.completed = *completed;
                            manifest.expected = *total;
                            manifest.touch();
                            self.thumbnail_save_manifest(manifest);
                            *last_saved_completed = *completed;
                        }
                        _ => {}
                    }
                }
                if !*opened {
                    break 'tick true;
                }
                if *next_page > *total {
                    let request = self.thumb_prep.next_request();
                    let _ = pdf.close(*generation, request);
                    manifest.completed = *completed;
                    manifest.expected = *total;
                    manifest.failed = *failed;
                    manifest.complete = *failed == 0 && *completed >= *total;
                    manifest.touch();
                    self.thumb_prep
                        .manifests
                        .insert(manifest.sha256.clone(), manifest.clone());
                    self.thumbnail_save_manifest(manifest);
                    crate::jlog!(
                        "[Thumbnails] MATERIAL_PREPARATION_COMPLETED item={} sha={} count={} failed={}",
                        task.item_id,
                        &task.sha256[..task.sha256.len().min(12)],
                        completed,
                        failed
                    );
                    break 'tick false;
                }
                if render.is_some() {
                    break 'tick true;
                }
                let page = *next_page;
                let key = PreviewKey::new(&task.sha256, page, THUMB_SIZE, PREVIEW_CACHE_VERSION);
                if cache.lookup(&key).is_some() {
                    *completed = completed.saturating_add(1);
                    *next_page += 1;
                    break 'tick true;
                }
                if let Err(error) = cache.prepare_path(&key) {
                    crate::jlog!(
                        "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} page={page} error={error}",
                        task.item_id
                    );
                    *failed += 1;
                    *next_page += 1;
                    break 'tick true;
                }
                let (width, height) = crate::preview::fit_size(THUMB_SIZE, *aspect);
                let request = self.thumb_prep.next_request();
                if let Err(error) = pdf.render(
                    *generation,
                    request,
                    key,
                    task.path.clone(),
                    page.saturating_sub(1) as usize,
                    width,
                    height,
                ) {
                    crate::jlog!(
                        "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} page={page} error={error}",
                        task.item_id
                    );
                    *failed += 1;
                    *next_page += 1;
                } else {
                    *render = Some((request, page));
                    *request_seq = request;
                }
                break 'tick true;
            }
            PrepActive::Video { task, cache, thumbs, request, manifest } => {
                if let Some(result) = thumbs.poll().into_iter().next() {
                    *request = None;
                    match result.result {
                        Ok(thumb) => {
                            let key = PreviewKey::new(
                                &task.sha256,
                                1,
                                THUMB_SIZE,
                                PREVIEW_CACHE_VERSION,
                            );
                            let path = match cache.prepare_path(&key) {
                                Ok(path) => path,
                                Err(error) => {
                                    crate::jlog!(
                                        "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} error={error}",
                                        task.item_id
                                    );
                                    break 'tick false;
                                }
                            };
                            if let Err(error) = save_rgba_thumbnail(
                                &path,
                                thumb.width,
                                thumb.height,
                                &thumb.rgba,
                            ) {
                                crate::jlog!(
                                    "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} error={error}",
                                    task.item_id
                                );
                                break 'tick false;
                            }
                            let _ = cache.note_written(&key);
                            manifest.completed = 1;
                            manifest.expected = 1;
                            manifest.complete = true;
                            manifest.touch();
                            self.thumb_prep.manifests.insert(task.sha256.clone(), manifest.clone());
                            self.thumbnail_save_manifest(manifest);
                            crate::jlog!(
                                "[Thumbnails] MATERIAL_PREPARATION_COMPLETED item={} sha={} count=1",
                                task.item_id,
                                &task.sha256[..task.sha256.len().min(12)]
                            );
                            let _ = request;
                            // Активный элемент не возвращаем: задача завершена.
                            break 'tick false;
                        }
                        Err(error) => {
                            crate::jlog!(
                                "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} error={error}",
                                task.item_id
                            );
                            break 'tick false;
                        }
                    }
                }

                break 'tick true;
            }
            PrepActive::Image { task, cache, rx, manifest } => {
                match rx.try_recv() {
                    Ok(Ok(())) => {
                        let key = PreviewKey::new(
                            &task.sha256,
                            1,
                            THUMB_SIZE,
                            PREVIEW_CACHE_VERSION,
                        );
                        let _ = cache.note_written(&key);
                        manifest.completed = 1;
                        manifest.expected = 1;
                        manifest.complete = true;
                        manifest.touch();
                        self.thumb_prep.manifests.insert(task.sha256.clone(), manifest.clone());
                        self.thumbnail_save_manifest(manifest);
                        crate::jlog!(
                            "[Thumbnails] MATERIAL_PREPARATION_COMPLETED item={} sha={} count=1",
                            task.item_id,
                            &task.sha256[..task.sha256.len().min(12)]
                        );
                        break 'tick false;
                    }
                    Ok(Err(error)) => {
                        crate::jlog!(
                            "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} error={error}",
                            task.item_id
                        );
                        break 'tick false;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        break 'tick true;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        crate::jlog!(
                            "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=worker_down",
                            task.item_id
                        );
                        break 'tick false;
                    }
                }
            }
        };
        };
        if keep {
            self.thumb_prep.active = Some(active);
        }
        let _ = ctx;
    }

    fn thumbnail_save_manifest(&self, manifest: &ThumbnailManifest) {
        if let Some(store) = self.thumbnail_store.as_ref() {
            if let Err(error) = store.save(manifest) {
                crate::jlog!(
                    "[Thumbnails] MATERIAL_PREPARATION_FAILED sha={} reason=manifest error={error}",
                    &manifest.sha256[..manifest.sha256.len().min(12)]
                );
            }
        }
    }

    /// Завершение PPTX-подготовки: сохранить manifest, закрыть только документ
    /// подготовки и разрешить UI снова пользоваться COM при необходимости.
    fn thumbnail_prep_finish_ppt(
        &mut self,
        task: &PrepTask,
        cache: &mut PreviewCache,
        generation: u64,
        total: &u32,
        completed: &u32,
        failed: &u32,
        manifest: &mut ThumbnailManifest,
    ) -> bool {
        manifest.expected = *total;
        manifest.completed = *completed;
        manifest.failed = *failed;
        manifest.complete = *failed == 0 && *completed >= *total;
        manifest.touch();
        self.thumb_prep
            .manifests
            .insert(manifest.sha256.clone(), manifest.clone());
        self.thumbnail_save_manifest(manifest);
        let request = self.thumb_prep.next_request();
        let _ = self.ppt.host.preview_close(generation, request);
        let _ = cache;
        crate::jlog!(
            "[Thumbnails] MATERIAL_PREPARATION_COMPLETED item={} sha={} count={} failed={}",
            task.item_id,
            &task.sha256[..task.sha256.len().min(12)],
            completed,
            failed
        );
        let _ = self.preview.rebind_document_for_active_show();
        true
    }

    /// Маршрутизация COM-событий подготовки. Возвращает true, если событие
    /// принадлежит ей и не должно попадать в предпросмотр/операторский runtime.
    pub(crate) fn thumbnail_prep_on_ppt(&mut self, gen: u64, event: &ppt::PptEvent) -> bool {
        let mut finish = false;
        let Some(active) = self.thumb_prep.active.as_mut() else { return false };
        let (generation, open_request) = match active {
            PrepActive::Pptx { generation, open_request, .. }
            | PrepActive::Pdf { generation, open_request, .. } => (*generation, *open_request),
            _ => return false,
        };
        if gen != generation {
            return false;
        }
        let handled = match event {
            ppt::PptEvent::PreviewOpened { request_id, result } if *request_id == open_request => {
                let PrepActive::Pptx {
                    opened,
                    total,
                    aspect,
                    next_slide,
                    completed,
                    task,
                    manifest,
                    ..
                } = active
                else {
                    return true;
                };
                match result {
                    Ok((slides, width, height)) => {
                        *opened = true;
                        *total = *slides as u32;
                        *aspect = if *width > 0.0 && *height > 0.0 {
                            (*width / *height) as f32
                        } else {
                            16.0 / 9.0
                        };
                        manifest.expected = *total;
                        *completed = 0;
                        *next_slide = 1;
                        if let Some(item) = self
                            .session
                            .items
                            .iter_mut()
                            .find(|item| item.id == task.item_id)
                        {
                            item.pages = *total as usize;
                        }
                        crate::jlog!(
                            "[Thumbnails] MATERIAL_PREPARATION_PROGRESS item={} sha={} {}/{}",
                            task.item_id,
                            &task.sha256[..task.sha256.len().min(12)],
                            completed,
                            total
                        );
                    }
                    Err(error) => {
                        crate::jlog!(
                            "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=open error={error}",
                            task.item_id
                        );
                        finish = true;
                    }
                }
                true
            }
            ppt::PptEvent::PreviewExported { request_id, slide, result } => {
                let PrepActive::Pptx {
                    cache,
                    export,
                    next_slide,
                    completed,
                    failed,
                    error_run,
                    total,
                    task,
                    manifest,
                    last_saved_completed,
                    ..
                } = active
                else {
                    return false;
                };
                if export.is_none_or(|(expected, _)| expected != *request_id) {
                    return false;
                }
                *export = None;
                let page = *slide as u32;
                match result {
                    Ok(()) => {
                        let key = PreviewKey::new(
                            &task.sha256,
                            page,
                            THUMB_SIZE,
                            PREVIEW_CACHE_VERSION,
                        );
                        let _ = cache.note_written(&key);
                        *completed = completed.saturating_add(1);
                        *error_run = 0;
                    }
                    Err(error) => {
                        *failed = failed.saturating_add(1);
                        *error_run += 1;
                        crate::jlog!(
                            "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} slide={page} error={error}",
                            task.item_id
                        );
                    }
                }
                *next_slide = page.saturating_add(1);
                manifest.completed = *completed;
                manifest.expected = *total;
                manifest.touch();
                if *completed > *last_saved_completed
                    && (*completed - *last_saved_completed >= 10 || *next_slide > *completed + *failed)
                {
                    if let Some(store) = self.thumbnail_store.as_ref() {
                        let _ = store.save(manifest);
                    }
                    *last_saved_completed = *completed;
                }
                if *error_run >= 3 {
                    crate::jlog!(
                        "[Thumbnails] MATERIAL_PREPARATION_FAILED item={} reason=consecutive_com_errors",
                        task.item_id
                    );
                }
                true
            }
            ppt::PptEvent::PreviewClosed { .. } => {
                let task = active.task().clone();
                crate::jlog!(
                    "[Thumbnails] MATERIAL_PREPARATION_COMPLETED item={} sha={}",
                    task.item_id,
                    &task.sha256[..task.sha256.len().min(12)]
                );
                finish = true;
                true
            }
            _ => false,
        };
        if finish {
            self.thumb_prep.active = None;
            let _ = self.preview.rebind_document_for_active_show();
        }
        handled
    }

    pub(crate) fn thumbnail_prep_status(&self, item_id: u64) -> Option<PrepStatus> {
        let (sha, expected_hint) = self.thumb_prep.known.get(&item_id)?.clone();
        if let Some(status) = self.thumb_prep.status(&sha) {
            let mut status = status;
            if status.expected == 0 {
                status.expected = expected_hint;
            }
            return Some(status);
        }
        let manifest = self.thumb_prep.manifests.get(&sha)?.clone();
        Some(PrepStatus {
            completed: manifest.completed,
            expected: manifest.expected,
            complete: manifest.complete,
            failed: manifest.failed > 0,
            deferred: false,
        })
    }

    pub(crate) fn thumbnail_prep_shutdown(
        &mut self,
    ) -> Vec<(&'static str, std::sync::mpsc::Receiver<()>)> {
        let mut done = Vec::new();
        let Some(active) = self.thumb_prep.active.take() else {
            self.thumb_prep.queue.clear();
            return done;
        };
        self.thumbnail_save_partial(&active);
        crate::jlog!(
            "[Thumbnails] MATERIAL_PREPARATION_CANCELLED item={} sha={} reason=shutdown",
            active.task().item_id,
            &active.task().sha256[..active.task().sha256.len().min(12)]
        );
        match active {
            PrepActive::Pdf { mut pdf, .. } => {
                if let Some(rx) = pdf.stop_async() {
                    done.push(("ThumbnailPdf", rx));
                }
            }
            PrepActive::Video { mut thumbs, .. } => {
                if let Some(rx) = thumbs.stop_async() {
                    done.push(("ThumbnailVideo", rx));
                }
            }
            _ => {}
        }
        self.thumb_prep.queue.clear();
        self.thumb_prep.pending_cleanup.clear();
        self.thumb_prep.pending_operator_open = None;
        done
    }

    /// Удалить подготовленный комплект при удалении последней ссылки.
    pub(crate) fn thumbnail_prep_remove_item(&mut self, item_id: u64, sha256: Option<&str>) {
        self.material_identity.remove(item_id);
        if self.thumb_prep.pending_operator_open == Some(item_id) {
            self.thumb_prep.pending_operator_open = None;
        }
        self.thumb_prep.known.remove(&item_id);
        self.thumb_prep
            .attempted
            .retain(|(task_item, _)| *task_item != item_id);
        self.thumb_prep.queue.retain(|task| task.item_id != item_id);
        if self
            .thumb_prep
            .active
            .as_ref()
            .is_some_and(|active| active.task().item_id == item_id)
        {
            if let Some(active) = self.thumb_prep.active.take() {
                match active {
                    PrepActive::Pdf { mut pdf, .. } => {
                        let _ = pdf.stop_async();
                    }
                    PrepActive::Video { mut thumbs, .. } => {
                        let _ = thumbs.stop_async();
                    }
                    _ => {}
                }
            }
        }
        let Some(sha) = sha256.map(|sha| sha.to_ascii_lowercase()) else { return };
        if self.session.items.iter().any(|item| item.id != item_id) {
            // Остальные ссылки проверяем по подтверждённой идентичности. Если
            // SHA ещё не известен, удаление откладываем: нельзя удалить общий
            // комплект по одному лишь совпадению/различию пути.
            let unresolved = self
                .session
                .items
                .iter()
                .filter(|item| item.id != item_id)
                .any(|item| self.material_identity.get(item.id, &item.src).is_none());
            if unresolved {
                self.thumb_prep.pending_cleanup.insert(sha.clone());
                crate::jlog!(
                    "[Thumbnails] THUMBNAIL_CACHE_CLEANUP_DEFERRED sha={} reason=identity_pending",
                    &sha[..sha.len().min(12)]
                );
                return;
            }
            if self
                .session
                .items
                .iter()
                .filter(|item| item.id != item_id)
                .any(|item| {
                    self.material_identity
                        .get(item.id, &item.src)
                        .is_some_and(|identity| identity.sha256.eq_ignore_ascii_case(&sha))
                })
            {
                crate::jlog!(
                    "[Thumbnails] THUMBNAIL_CACHE_RETAINED sha={} reason=another_reference",
                    &sha[..sha.len().min(12)]
                );
                return;
            }
        }
        let active_show = self.show_control.active().is_some_and(|active| {
            active.material.sha256.eq_ignore_ascii_case(&sha)
        });
        if active_show || self.thumb_prep.active.is_some() {
            self.thumb_prep.pending_cleanup.insert(sha.clone());
            crate::jlog!(
                "[Thumbnails] THUMBNAIL_CACHE_CLEANUP_DEFERRED sha={} reason=in_use",
                &sha[..sha.len().min(12)]
            );
            return;
        }
        self.thumbnail_remove_sha(&sha);
    }

    fn thumbnail_remove_sha(&mut self, sha: &str) {
        if let Some(store) = self.thumbnail_store.as_ref() {
            if let Err(error) = store.remove(sha) {
                crate::jlog!(
                    "[Thumbnails] THUMBNAIL_CACHE_CLEANUP_DEFERRED sha={} error={error}",
                    &sha[..sha.len().min(12)]
                );
                return;
            }
        }
        self.thumb_prep.manifests.remove(sha);
        self.thumb_prep
            .attempted
            .retain(|(_, task_sha)| !task_sha.eq_ignore_ascii_case(sha));
        let removed = self
            .thumbnail_prep_cache()
            .map(|mut cache| remove_preview_thumbnails(&mut cache, sha))
            .unwrap_or(0);
        crate::jlog!(
            "[Thumbnails] THUMBNAIL_CACHE_REMOVED sha={} files={removed}",
            &sha[..sha.len().min(12)]
        );
    }

    fn thumbnail_cleanup_tick(&mut self) {
        if self.thumb_prep.pending_cleanup.is_empty() {
            return;
        }
        let active_show = self
            .show_control
            .active()
            .map(|active| active.material.sha256.to_ascii_lowercase());
        let pending: Vec<String> = self.thumb_prep.pending_cleanup.iter().cloned().collect();
        for sha in pending {
            if active_show.as_deref() == Some(sha.as_str()) {
                continue;
            }
            let another_ref = self.session.items.iter().any(|item| {
                self.material_identity
                    .get(item.id, &item.src)
                    .is_some_and(|identity| identity.sha256.eq_ignore_ascii_case(&sha))
            });
            let unresolved = self.session.items.iter().any(|item| {
                self.material_identity.get(item.id, &item.src).is_none()
            });
            if unresolved {
                continue;
            }
            if another_ref {
                self.thumb_prep.pending_cleanup.remove(&sha);
                continue;
            }
            self.thumb_prep.pending_cleanup.remove(&sha);
            self.thumbnail_remove_sha(&sha);
        }
    }

    pub(crate) fn thumbnail_list_restored(&mut self) {
        self.thumb_prep.startup_cleanup_pending = true;
    }

    fn thumbnail_startup_reconcile(&mut self) {
        if !self.thumb_prep.startup_cleanup_pending {
            return;
        }
        let supported: Vec<(u64, PathBuf)> = self
            .session
            .items
            .iter()
            .filter_map(|item| {
                let kind = crate::material::MaterialKind::from_name(&item.name)
                    .or_else(|| crate::material::MaterialKind::from_path(&item.src))?;
                matches!(
                    kind,
                    crate::material::MaterialKind::PowerPoint
                        | crate::material::MaterialKind::Pdf
                        | crate::material::MaterialKind::Video
                        | crate::material::MaterialKind::Image
                )
                .then(|| (item.id, item.src.clone()))
            })
            .collect();
        for (item_id, path) in &supported {
            if self.material_identity.get(*item_id, path).is_none() {
                self.material_identity
                    .request(&mut self.preview_worker, *item_id, path);
            }
        }
        if supported
            .iter()
            .any(|(item_id, path)| self.material_identity.get(*item_id, path).is_none())
        {
            return;
        }
        let active: std::collections::HashSet<String> = supported
            .iter()
            .filter_map(|(item_id, path)| {
                self.material_identity
                    .get(*item_id, path)
                    .map(|identity| identity.sha256)
            })
            .collect();
        if let Some(store) = self.thumbnail_store.as_ref() {
            let mut prep_cache = self.thumbnail_prep_cache();
            for mut manifest in store.list() {
                if active.contains(&manifest.sha256) && manifest.complete {
                    let present = prep_cache
                        .as_mut()
                        .map(|cache| {
                            crate::thumbnails::prepared_count(
                                cache,
                                &manifest.sha256,
                                manifest.expected,
                            )
                        })
                        .unwrap_or(0);
                    if present < manifest.expected {
                        manifest.complete = false;
                        manifest.completed = present;
                        manifest.touch();
                        let _ = store.save(&manifest);
                        self.thumb_prep
                            .manifests
                            .insert(manifest.sha256.clone(), manifest.clone());
                        crate::jlog!(
                            "[Thumbnails] MATERIAL_PREPARATION_DEFERRED sha={} reason=incomplete_files {present}/{}",
                            &manifest.sha256[..manifest.sha256.len().min(12)],
                            manifest.expected
                        );
                    }
                }
            }
            for manifest in store.list() {
                if active.contains(&manifest.sha256) {
                    continue;
                }
                match store.remove(&manifest.sha256) {
                    Ok(()) => {
                        if let Some(cache) = prep_cache.as_mut() {
                            remove_preview_thumbnails(cache, &manifest.sha256);
                        }
                        crate::jlog!(
                            "[Thumbnails] THUMBNAIL_CACHE_REMOVED sha={} reason=startup_orphan",
                            &manifest.sha256[..manifest.sha256.len().min(12)]
                        );
                    }
                    Err(error) => crate::jlog!(
                        "[Thumbnails] THUMBNAIL_CACHE_CLEANUP_DEFERRED sha={} error={error}",
                        &manifest.sha256[..manifest.sha256.len().min(12)]
                    ),
                }
            }
        }
        self.thumb_prep.startup_cleanup_pending = false;
        crate::jlog!(
            "[Thumbnails] THUMBNAIL_CACHE_STARTUP_RECONCILED active={}",
            active.len()
        );
    }
}

fn save_image_thumbnail(source: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    let image = image::open(source).map_err(|e| format!("не удалось прочитать изображение: {e}"))?;
    let thumb = image.thumbnail(THUMB_SIZE.width, THUMB_SIZE.height);
    let rgb = thumb.to_rgb8();
    let mut file = std::fs::File::create(dest)
        .map_err(|e| format!("не удалось создать миниатюру: {e}"))?;
    use std::io::Write as _;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 82);
    encoder
        .encode_image(&image::DynamicImage::ImageRgb8(rgb))
        .map_err(|e| format!("не удалось записать JPEG-миниатюру: {e}"))?;
    file.flush()
        .map_err(|e| format!("не удалось завершить JPEG-миниатюру: {e}"))
}

fn save_color_image_thumbnail(dest: &std::path::Path, image: &egui::ColorImage) -> Result<(), String> {
    let width = image.size[0] as u32;
    let height = image.size[1] as u32;
    let mut rgba = Vec::with_capacity(image.pixels.len() * 4);
    for pixel in &image.pixels {
        rgba.extend_from_slice(&pixel.to_array());
    }
    save_rgba_thumbnail(dest, width, height, &rgba)
}

fn save_rgba_thumbnail(
    dest: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), String> {
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected || width == 0 || height == 0 {
        return Err("некорректный размер RGBA-кадра".into());
    }
    let image = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "не удалось собрать RGBA-изображение".to_string())?;
    let thumb = image::DynamicImage::ImageRgba8(image)
        .thumbnail(THUMB_SIZE.width, THUMB_SIZE.height)
        .to_rgb8();
    let mut file = std::fs::File::create(dest)
        .map_err(|e| format!("не удалось создать миниатюру: {e}"))?;
    use std::io::Write as _;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 82);
    encoder
        .encode_image(&image::DynamicImage::ImageRgb8(thumb))
        .map_err(|e| format!("не удалось записать JPEG-миниатюру: {e}"))?;
    file.flush()
        .map_err(|e| format!("не удалось завершить JPEG-миниатюру: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_reconcile_removes_only_orphan_manifests() {
        let dir = std::env::temp_dir().join("presentator-tests").join(format!(
            "prep-reconcile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let store = crate::thumbnails::ThumbnailStore::open_at(&dir).unwrap();
        let orphan = "a".repeat(64);
        let mut manifest =
            ThumbnailManifest::new(&orphan, 10, "pptx", std::path::Path::new("x.pptx"), 1);
        manifest.complete = true;
        manifest.completed = 1;
        store.save(&manifest).unwrap();
        let mut app = crate::commands::flow_tests::test_app();
        app.thumbnail_store = Some(store);
        app.thumb_prep.startup_cleanup_pending = true;
        app.thumbnail_startup_reconcile();
        assert!(
            app.thumbnail_store
                .as_ref()
                .unwrap()
                .load(&orphan)
                .is_none(),
            "осиротевший manifest удалён только после успешного восстановления"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn preparation_status_is_compact_and_never_zero_complete() {
        assert_eq!(
            PrepStatus { completed: 12, expected: 19, complete: false, failed: false, deferred: false }.label(),
            "12/19"
        );
        assert_eq!(
            PrepStatus { completed: 0, expected: 0, complete: false, failed: false, deferred: false }.label(),
            "подготовка"
        );
        assert_eq!(
            PrepStatus { completed: 19, expected: 19, complete: true, failed: false, deferred: false }.label(),
            "миниатюры готовы"
        );
    }
}
//! Связь движка предпросмотра с Controller: события COM/PDF renderer,
//! проверенный снимок материала, фоновая загрузка и синхронизация целевой
//! позиции с `ShowCoordinator`. Временная панель 5.2.1 доступна только в lab-режиме.

use crate::*;
use crate::materials::preview::{PreviewAction, PreviewState};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

impl App {
    pub(crate) fn preview_snapshot(&self) -> crate::application::preview::PreviewSnapshot {
        self.application.snapshot().preview.clone()
    }

    /// Единственный production-путь изменения выбранного preview: прикладная
    /// команда. Локальное поле — только проекция до следующего snapshot.
    pub(crate) fn preview_select_intent(&mut self, id: Option<u64>) {
        self.preview_selected = id;
        let _ = self.application.submit(
            crate::application::commands::AppCommand::Preview(
                crate::application::preview::PreviewCommand::SelectMaterial(id),
            ),
        );
    }

    fn preview_report_observations(&mut self) {
        let snapshot = self.preview_snapshot();
        let mut cache_report = None;
        if let (Some(id), Some(store)) = (snapshot.material_id, self.thumbnail_store.as_ref()) {
            if let Some(sha) = snapshot.path.as_ref().and_then(|_| {
                self.material_snapshot
                    .get(id)
                    .and_then(|material| material.sha256.clone())
            }) {
                if let Some(manifest) = store.load(&sha).filter(|manifest| manifest.expected > 0) {
                    cache_report = Some((id, sha, manifest.expected));
                }
            }
        }
        if let Some(report) = cache_report {
            if self.preview_cache_reported.as_ref() != Some(&report) {
                let reply = self.application.submit(
                    crate::application::commands::AppCommand::Preview(
                        crate::application::preview::PreviewCommand::ObserveCache {
                            item_id: report.0,
                            sha256: report.1.clone(),
                            expected: report.2,
                        },
                    ),
                );
                if matches!(
                    reply,
                    crate::application::commands::CommandReply::Accepted { .. }
                ) {
                    self.preview_cache_reported = Some(report);
                }
            }
        }
        if let (Some(sha), Some(position)) = (
            self.operator_runtime_showing_material_sha(),
            self.operator_runtime_local_position(),
        ) {
            let Some(item_id) = self
                .material_snapshot
                .materials
                .iter()
                .find(|material| {
                    material
                        .sha256
                        .as_deref()
                        .is_some_and(|current| current.eq_ignore_ascii_case(&sha))
                })
                .map(|material| material.id)
            else {
                return;
            };
            let engine_generation = self
                .application
                .snapshot()
                .show
                .playback
                .engine_generation
                .0;
            let report = (
                item_id,
                sha.to_ascii_lowercase(),
                engine_generation,
                position.slide.max(1),
            );
            if self.preview_slide_reported.as_ref() != Some(&report) {
                let reply = self.application.submit(
                    crate::application::commands::AppCommand::Preview(
                        crate::application::preview::PreviewCommand::ObserveLocalSlide {
                            item_id: report.0,
                            sha256: report.1.clone(),
                            engine_generation: report.2,
                            slide: report.3,
                        },
                    ),
                );
                if matches!(
                    reply,
                    crate::application::commands::CommandReply::Accepted { .. }
                ) {
                    self.preview_slide_reported = Some(report);
                }
            }
        }
    }

    /// Обработать событие COM, относящееся к предпросмотру. Возвращает true,
    /// если событие не должно попадать в обработчик показа.
    pub(crate) fn preview_on_ppt(&mut self, gen: u64, event: ppt::PptEvent) -> bool {
        match event {
            ppt::PptEvent::PreviewOpened { request_id, result } => {
                self.preview.on_open(gen, request_id, result);
                true
            }
            ppt::PptEvent::PreviewExported { request_id, slide, result } => {
                if let Err(error) = &result {
                    jlog!("[Preview] slide {slide}: экспорт не удался: {error}");
                }
                self.preview.on_export(gen, request_id, result);
                true
            }
            ppt::PptEvent::PreviewClosed { request_id, result } => {
                let ok = result.is_ok();
                self.preview.on_close(gen, request_id, result);
                if ok {
                    self.preview_cleanup_retired_snapshots();
                }
                true
            }
            _ => false,
        }
    }

    fn pdf_preview_poll(&mut self, ctx: &egui::Context) {
        for event in self.pdf_preview.poll() {
            match event {
                pdf_preview::PdfPreviewEvent::Opened { generation, request_id, result } => {
                    self.preview.on_open(generation, request_id, result);
                }
                pdf_preview::PdfPreviewEvent::Rendered { generation, request_id, key, result } => {
                    self.preview.on_rendered(generation, request_id, ctx, &key, result);
                }
                pdf_preview::PdfPreviewEvent::Closed { generation, request_id, result } => {
                    let released = result.is_ok();
                    self.preview.on_close(generation, request_id, result);
                    if released {
                        self.preview_cleanup_retired_snapshots();
                    }
                }
            }
        }
    }

    /// Синхронизировать предпросмотр с активной группой и выполнить очередь.
    /// Целевой слайд и идентичность материала остаются у `ShowCoordinator`;
    /// движок не хранит состояние группы.
    pub(crate) fn preview_tick(&mut self, ctx: &egui::Context) {
        self.thumbnail_prep_tick(ctx);
        self.pptx_analysis_tick();
        self.pdf_preview_poll(ctx);
        // Лабораторный режим: диагностическая панель сразу получает первый
        // PPTX, чтобы проверять движок без ручной настройки. Обычный Controller
        // ничего не выбирает автоматически.
        if crate::storage::profile::is_lab()
            && !self.preview_lab_auto
            && self.show.active().is_none()
            && self.preview_selected.is_none()
            && self.preview.material().is_none()
        {
            if let Some(id) = self.session.items.iter().find(|item| item.kind == "PPTX").map(|item| item.id) {
                self.preview_lab_auto = true;
                self.preview_select_item(id);
            }
        }

        self.preview_report_observations();
        // Прикладной target/priority/thumbnail plan определяет Runtime.
        let preview = self.preview_snapshot();
        let mut desired: Option<(String, String, PathBuf, Option<u32>, bool)> = None;
        match preview.mode {
            crate::application::preview::PreviewMode::ActiveGroup => {
                if preview.kind == Some(crate::core::material::MaterialKind::Video) {
                    // Активное видео не является слайдовым материалом: никаких
                    // фиктивных PreviewOpen/PPTX/PDF total и миниатюр слайдов.
                    self.preview_group_source = None;
                    self.preview_material_error = None;
                    if self
                        .preview
                        .material()
                        .is_some_and(|material| material.sha256.eq_ignore_ascii_case(&preview.sha256))
                    {
                        self.preview.clear_material();
                    }
                } else if let Some(path) = preview.path.clone() {
                    self.preview_group_source = Some(PreviewGroupSource {
                        sha256: preview.sha256.clone(),
                        name: preview.name.clone(),
                        path: path.clone(),
                    });
                    self.preview_material_error = preview.error.clone();
                    desired = Some((
                        preview.sha256.clone(),
                        preview.name.clone(),
                        path,
                        preview.target_slide,
                        true,
                    ));
                } else {
                    self.preview_group_source = None;
                    self.preview_material_error = preview
                        .error
                        .clone()
                        .or_else(|| Some("локальный исходник активной группы недоступен".into()));
                }
            }
            crate::application::preview::PreviewMode::Standalone => {
                if preview.kind == Some(crate::core::material::MaterialKind::Video) {
                    self.preview_group_source = None;
                    self.preview_material_error = None;
                    if self
                        .preview
                        .material()
                        .is_some_and(|material| material.sha256.eq_ignore_ascii_case(&preview.sha256))
                    {
                        self.preview.clear_material();
                    }
                } else if let Some(path) = preview.path.clone() {
                    self.preview_group_source = Some(PreviewGroupSource {
                        sha256: preview.sha256.clone(),
                        name: preview.name.clone(),
                        path: path.clone(),
                    });
                    self.preview_material_error = preview.error.clone();
                    desired = Some((
                        preview.sha256.clone(),
                        preview.name.clone(),
                        path,
                        preview.target_slide,
                        true,
                    ));
                } else {
                    self.preview_group_source = None;
                    self.preview_material_error = Some(
                        "локальный исходник самостоятельного показа недоступен".into(),
                    );
                }
            }
            crate::application::preview::PreviewMode::Selected => {
                self.preview_group_source = None;
                self.preview_material_error = preview.error.clone();
                if let Some(path) = preview.path.clone() {
                    desired = Some((
                        preview.sha256.clone(),
                        preview.name.clone(),
                        path,
                        preview.target_slide,
                        false,
                    ));
                }
            }
            crate::application::preview::PreviewMode::None => {
                self.preview_group_source = None;
                self.preview_material_error = None;
            }
        }
        if self.preview_selected != preview.selected_material {
            self.preview_selected = preview.selected_material;
        }
        // Проверенный снимок обязан оставаться неизменным. Для диагностики
        // также сверяется исходник; у активной группы идентичность задаёт SHA-256,
        // и замена локального файла не подменяет уже проверенные изображения.
        self.preview_invalidate_changed_material();

        if let Some((expected_sha, name, path, target, is_group)) = desired {
            // В cache-only режиме готовый диск является источником изображений:
            // не требуем PreviewOpen и не сбрасываем материал из-за отсутствия COM.
            let cache_only_desired = self.preview.cache_only()
                && self.preview.material().is_some_and(|material| {
                    (expected_sha.is_empty()
                        || material.sha256.eq_ignore_ascii_case(&expected_sha))
                        && (expected_sha.is_empty() || material.path == path)
                });
            if cache_only_desired {
                if let Some(target) = target {
                    self.preview.set_target(target);
                }
                return self.preview_finish_tick(ctx);
            }
            let source_fingerprint = preview_material_fingerprint(&path);
            let verified = self.preview_verified.as_ref().is_some_and(|verified| {
                (expected_sha.is_empty() || verified.sha256.eq_ignore_ascii_case(&expected_sha))
                    && verified.source_path == path
                    && preview_material_fingerprint(&verified.path) == Some(verified.fingerprint)
            });
            if verified {
                self.preview_material_error = None;
                if let Some(verified) = self.preview_verified.clone() {
                    let same = self
                        .preview
                        .material()
                        .is_some_and(|m| m.sha256 == verified.sha256 && m.path == verified.path);
                    if !same && (is_group || self.show.active().is_none()) {
                        self.preview.select_material(&verified.sha256, &name, verified.path);
                    }
                }
                if let Some(target) = target {
                    self.preview.set_target(target);
                }
            } else if source_fingerprint.is_none() {
                self.preview.clear_material();
                self.preview_material_error =
                    Some("исходник предпросмотра недоступен; удалённое управление сохранено".into());
            } else {
                // Не показываем старый материал под новой идентичностью.
                if self.preview.material().is_some_and(|m| {
                    self.preview_verified.as_ref().is_none_or(|verified| {
                        m.path != verified.path
                            || (!expected_sha.is_empty()
                                && !m.sha256.eq_ignore_ascii_case(&expected_sha))
                    })
                }) {
                    self.preview.clear_material();
                }
                if self.preview_material_error.is_none()
                    && !self.preview_hash.as_ref().is_some_and(|job| {
                        job.path == path
                            && match &job.purpose {
                                PreviewHashPurpose::Group { sha256, .. } => {
                                    sha256.eq_ignore_ascii_case(&expected_sha)
                                }
                                PreviewHashPurpose::Diagnostic { .. } => !is_group,
                            }
                    })
                {
                    let purpose = if is_group {
                        PreviewHashPurpose::Group { sha256: expected_sha.clone(), name: name.clone() }
                    } else if let Some(item_id) = self.preview_selected {
                        PreviewHashPurpose::Diagnostic { item_id }
                    } else {
                        return self.preview_finish_tick(ctx);
                    };
                    let expected = is_group.then_some(expected_sha);
                    self.start_preview_snapshot(path, expected, purpose);
                }
            }
        } else {
            self.preview.clear_material();
            self.preview_material_error = None;
        }

        self.preview_finish_tick(ctx);
    }

    fn preview_invalidate_changed_material(&mut self) -> bool {
        let Some(verified) = self.preview_verified.clone() else { return false };
        if preview_material_fingerprint(&verified.path) != Some(verified.fingerprint) {
            // Сам проверенный снимок повреждён или удалён: старые картинки не
            // выдаём за активный материал, повторная подготовка — по кнопке.
            self.preview_verified = None;
            self.preview.clear_material();
            self.preview_material_error = Some(
                "проверенный снимок предпросмотра изменился или удалён; подготовка остановлена".into(),
            );
            return true;
        }
        // Активная группа определяется SHA-256, а снимок — её неизменяемой
        // копией. Замена исходника не делает такой снимок чужим. Для
        // диагностического предпросмотра актуален именно текущий исходник.
        let group_uses_snapshot = self.show.active().is_some_and(|active| {
            active.material.sha256.eq_ignore_ascii_case(&verified.sha256)
        });
        if !group_uses_snapshot
            && preview_material_fingerprint(&verified.source_path) != verified.source_fingerprint
        {
            self.preview_verified = None;
            self.preview.clear_material();
            self.preview_material_error = None;
            return true;
        }
        false
    }

    fn preview_cached_total_for_sha(&self, sha256: &str) -> Option<u32> {
        self.thumbnail_store
            .as_ref()
            .and_then(|store| store.load(sha256))
            .map(|manifest| manifest.expected)
            .filter(|expected| *expected > 0)
    }

    fn preview_finish_tick(&mut self, ctx: &egui::Context) {
        // Пока идёт локальный PowerPoint, предпросмотр закрывает свой документ
        // и не начинает экспорт. Это не относится к удалённому показу.
        let local_ppt = self
            .session
            .show
            .as_ref()
            .is_some_and(|show| matches!(show.kind, ShowKind::Ppt(_)));
        let visual_without_com = self.preview.material().is_some_and(|material| {
            matches!(
                crate::core::material::MaterialKind::from_name(&material.name),
                Some(crate::core::material::MaterialKind::Pdf | crate::core::material::MaterialKind::Image)
            )
        });
        // У одиночного изображения позиция всегда 1; иначе после PPTX/PDF
        // target оставался прежним, и current_key не совпадал с декодированным.
        let image_show = self.session.show.as_ref().is_some_and(|show| {
            matches!(show.kind, ShowKind::Image(_))
        }) || self
            .show
            .active()
            .is_some_and(|active| active.kind == Some(crate::core::material::MaterialKind::Image));
        if image_show {
            self.preview.set_target(1);
        }
        // Controller больше не рисует большое статическое превью: движок
        // готовит только миниатюры, Raster и явные экспорты.
        self.preview.set_thumbnail_only(true);
        let manifest_ready = self
            .preview
            .material()
            .and_then(|material| {
                self.thumbnail_store
                    .as_ref()
                    .and_then(|store| store.load(&material.sha256))
                    .filter(|manifest| manifest.expected > 0)
            })
            .is_some();
        self.preview
            .set_cache_only(
                manifest_ready
                    || self.thumb_prep.active.is_some()
                    || self.show.active().is_some()
                    || self.operator_runtime.has_backend()
                    || self.session.show.is_some(),
            );
        self.preview.set_com_available(preview_com_available(
            local_ppt,
            visual_without_com,
        ));
        let actions = self.preview.tick();
        self.preview_dispatch(ctx, actions);
        for sha in self.preview.take_repair_requests() {
            self.thumbnail_request_repair(&sha);
        }
        // Application Runtime определяет необходимость и приоритет Raster.
        // GUI только исполняет платформенную подготовку.
        let raster = self.application.snapshot().raster.clone();
        let _raster_generation = raster.generation;
        self.raster.set_active_need(raster.active_need);
        self.raster
            .set_target_agents(raster.target_agents.clone(), raster.all_agents);
        if raster.prepare_generation != self.raster_prepare_generation_reported {
            if let Some(id) = raster.prepare_item {
                self.raster.prepare_all_explicit(id);
            }
            self.raster_prepare_generation_reported = raster.prepare_generation;
        }
        let item_id = self.raster_current_item();
        self.raster.tick(
            item_id,
            &mut self.preview,
            Some(&self.application),
        );
        if let Some(id) = item_id {
            let readiness = self.raster.readiness(
                id,
                &self.preview,
                Some(&self.application),
            );
            let total = u32::try_from(readiness.total).unwrap_or(0);
            let slides = u32::try_from(readiness.controller_ready).unwrap_or(0);
            let ready = total > 0 && slides >= total;
            let sha256 = self
                .material_snapshot
                .get(id)
                .and_then(|material| material.sha256.clone())
                .unwrap_or_default();
            self.queue_material_command(
                crate::application::material_runtime::MaterialCommand::UpdateRasterReadiness {
                    id,
                    sha256,
                    ready,
                    slides,
                },
            );
        }
    }

    fn raster_current_item(&self) -> Option<u64> {
        self.application.snapshot().raster.item_id
    }

    pub(crate) fn raster_prepare_item(&mut self, item_id: u64) {
        let Some(item) = self.session.items.iter().find(|item| item.id == item_id) else {
            return;
        };
        if crate::core::material::MaterialKind::from_name(&item.name)
            != Some(crate::core::material::MaterialKind::PowerPoint)
        {
            self.ui.status = "Изображения слайдов подготавливаются только для PowerPoint".into();
            return;
        }
        let _ = self.application.submit(
            crate::application::commands::AppCommand::Raster(
                crate::application::raster::RasterCommand::PrepareItem(item_id),
            ),
        );
        self.preview_select_item(item_id);
        if self.show.active().is_some() && self.raster_current_item() != Some(item_id) {
            self.ui.status = "Подготовка всех изображений начнётся после завершения активной группы".into();
        } else {
            self.ui.status = "Подготавливаются изображения всех слайдов; готовые PNG передаются через Fleet".into();
        }
    }

    #[allow(dead_code)] // подробная диагностика Raster доступна через API/журнал
    pub(crate) fn raster_status_text(&self, item_id: u64) -> String {
        let readiness = self.raster.readiness(
            item_id,
            &self.preview,
            Some(&self.application),
        );
        let agents = if readiness.agents.is_empty() {
            "нет подключённых Raster Agent".to_string()
        } else {
            readiness
                .agents
                .iter()
                .map(|(agent, status)| {
                    format!("{agent}: {}/{}", status.ready, status.total)
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let state = if let Some(error) = readiness.last_error {
            format!("ошибка: {error}")
        } else if readiness.total == 0 {
            "ожидание проверенного исходника и числа слайдов".into()
        } else if readiness.preparing {
            "подготовка на Controller".into()
        } else if readiness.controller_ready == readiness.total {
            "подготовка на Controller завершена".into()
        } else {
            "точечная подготовка текущего и соседних слайдов".into()
        };
        format!(
            "Raster: {state}; PNG {}/{}; {agents}",
            readiness.controller_ready, readiness.total
        )
    }

    fn start_preview_snapshot(
        &mut self,
        source: PathBuf,
        expected: Option<String>,
        purpose: PreviewHashPurpose,
    ) {
        if let Some(job) = self.preview_hash.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        self.preview_hash_seq = self.preview_hash_seq.saturating_add(1);
        let request_id = self.preview_hash_seq;
        let namespace = self.preview_snapshot_namespace();
        let root = self.preview_snapshot_root();
        if let Some(temp) = &self.preview_temp {
            if let Err(error) = temp.ensure_session_dir() {
                self.preview_material_error = Some(error);
                return;
            }
        } else if let Err(error) = std::fs::create_dir_all(&root) {
            self.preview_material_error =
                Some(format!("не удалось создать каталог снимков: {error}"));
            return;
        }
        let dest = preview_snapshot_path(
            &root,
            &source,
            expected.as_deref(),
            &purpose,
            request_id,
            &namespace,
        );
        let cancel = Arc::new(AtomicBool::new(false));
        let accepted = self.preview_worker.snapshot(
            request_id,
            source.clone(),
            dest.clone(),
            expected.clone(),
            cancel.clone(),
        );
        if accepted {
            self.preview_hash = Some(PreviewHashJob {
                request_id,
                path: source,
                dest,
                cancel,
                purpose,
            });
            self.ui.status = "Предпросмотр: создаётся проверенный снимок материала…".into();
        } else {
            self.preview_material_error = Some("worker проверки исходника недоступен".into());
            self.ui.status = "Не удалось запустить проверку исходника для предпросмотра".into();
        }
    }

    /// Немедленно уступить COM локальному показу (вызывается перед Open).
    pub(crate) fn preview_pause_for_local_show(&mut self, ctx: &egui::Context) {
        let visual_without_com = self.preview.material().is_some_and(|material| {
            matches!(
                crate::core::material::MaterialKind::from_name(&material.name),
                Some(crate::core::material::MaterialKind::Pdf | crate::core::material::MaterialKind::Image)
            )
        });
        self.preview.set_com_available(visual_without_com);
        let actions = self.preview.tick();
        self.preview_dispatch(ctx, actions);
    }

    pub(crate) fn preview_dispatch(&mut self, ctx: &egui::Context, actions: Vec<PreviewAction>) {
        for action in actions {
            match action {
                PreviewAction::Open { generation, request_id, path, sha256 } => {
                    let kind = self
                        .preview
                        .material()
                        .and_then(|material| crate::core::material::MaterialKind::from_name(&material.name));
                    let result = match kind {
                        Some(crate::core::material::MaterialKind::Image) => {
                            self.image_preview_generations.insert(generation);
                            match image::image_dimensions(&path) {
                                Ok((width, height)) => {
                                    self.preview.on_open(
                                        generation,
                                        request_id,
                                        Ok((1, width as f64, height as f64)),
                                    );
                                    Ok(())
                                }
                                Err(error) => Err(format!("не удалось прочитать изображение: {error}")),
                            }
                        }
                        Some(crate::core::material::MaterialKind::Pdf) => {
                            self.pdf_preview.open(generation, request_id, path)
                        }
                        _ => self
                            .ppt
                            .host
                            .preview_open(generation, request_id, &path, &sha256),
                    };
                    if let Err(error) = result {
                        self.preview.on_open(generation, request_id, Err(error));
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
                    let kind = self.preview.material().and_then(|material| {
                        crate::core::material::MaterialKind::from_name(&material.name)
                    });
                    if kind == Some(crate::core::material::MaterialKind::Image) {
                        if let Some(key) = self.preview.pending_export_key(generation, request_id) {
                            self.preview.on_rendered(
                                generation,
                                request_id,
                                ctx,
                                &key,
                                Err("изображение декодируется без COM-экспорта".into()),
                            );
                        } else {
                            self.preview.on_export(generation, request_id, Err("потеряна идентичность изображения".into()));
                        }
                    } else if kind == Some(crate::core::material::MaterialKind::Pdf) {
                        let key = self.preview.pending_export_key(generation, request_id);
                        let source = self.preview.material().map(|material| material.path.clone());
                        if let (Some(key), Some(source)) = (key.clone(), source) {
                            if let Err(error) = self.pdf_preview.render(
                                generation,
                                request_id,
                                key.clone(),
                                source,
                                slide.saturating_sub(1) as usize,
                                width,
                                height,
                            ) {
                                self.preview.on_rendered(generation, request_id, ctx, &key, Err(error));
                            }
                        } else {
                            self.preview.on_export(generation, request_id, Err("PDF предпросмотр потерял идентичность запроса".into()));
                        }
                    } else if let Err(error) = self.ppt.host.preview_export(
                        generation,
                        request_id,
                        slide as usize,
                        width,
                        height,
                        format,
                        &path,
                    ) {
                        self.preview.on_export(generation, request_id, Err(error));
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
                    if !self.preview_worker.verify_raster(
                        generation,
                        request_id,
                        key.clone(),
                        path,
                        expected_size,
                        total_slides,
                    ) {
                        self.preview.on_raster_verified(
                            generation,
                            request_id,
                            &key,
                            Err("worker предпросмотра не принял проверку PNG".into()),
                        );
                    }
                }
                PreviewAction::Close {
                    generation,
                    request_id,
                } => {
                    if self.image_preview_generations.remove(&generation) {
                        self.preview.on_close(generation, request_id, Ok(()));
                    } else if self.pdf_preview.owns(generation) {
                        self.preview.cancel_rendered(generation);
                        if let Err(error) = self.pdf_preview.close(generation, request_id) {
                            self.preview.on_close(generation, request_id, Err(error));
                        }
                    } else if let Err(error) = self.ppt.host.preview_close(generation, request_id) {
                        self.preview.on_close(generation, request_id, Err(error));
                    }
                }
                PreviewAction::Decode { generation, request_id, key, path } => {
                    if !self
                        .preview_worker
                        .decode(generation, request_id, key.clone(), path)
                    {
                        self.preview.on_decode(
                            generation,
                            request_id,
                            ctx,
                            &key,
                            Err("worker предпросмотра не принял запрос".into()),
                        );
                    }
                }
            }
        }
    }

    /// Найти локальный исходник материала по SHA-256. Список презентаций —
    /// единственный источник истины; кэш предпросмотра им не является.
    pub(crate) fn preview_source_for_sha(&mut self, sha: &str) -> Option<PathBuf> {
        // Прикладной список — единственный источник истины. Совпадение SHA
        // проверяется по MaterialSnapshot, а не по копии sync-статуса.
        self.material_snapshot
            .materials
            .iter()
            .find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|candidate| candidate.eq_ignore_ascii_case(sha))
            })
            .map(|material| material.src.clone())
    }

    /// Выбрать презентацию из списка для диагностического предпросмотра.
    /// FileMeta больше не считается доказательством: SHA-256 перепроверяется.
    pub(crate) fn preview_select_item(&mut self, id: u64) {
        crate::jlog!("[Preview] select item id={id}");
        let Some(item) = self.session.items.iter().find(|item| item.id == id) else { return };
        let supported = crate::core::material::MaterialKind::from_name(&item.name)
            .or_else(|| crate::core::material::MaterialKind::from_path(&item.src))
            .is_some_and(|kind| {
                matches!(
                    kind,
                    crate::core::material::MaterialKind::PowerPoint
                        | crate::core::material::MaterialKind::Pdf
                        | crate::core::material::MaterialKind::Image
                )
            });
        if !supported {
            self.ui.status = "Предпросмотр оператора поддерживает PowerPoint, PDF и изображения".into();
            return;
        }
        let (name, path) = (item.name.clone(), item.src.clone());
        // 6.6.4: активный показ фиксирует источник предпросмотра. Выбор другой
        // строки сохраняется только как будущий выбор и не подменяет центральную
        // область, ленту и зелёную рамку.
        let active_source = self.show.active().map(|active| {
            (active.material.sha256.clone(), active.material.name.clone())
        });
        if let Some((active_sha, active_name)) = active_source {
            let active_path = self.preview_source_for_sha(&active_sha);
            let same_material = active_path.as_ref().is_some_and(|active_path| *active_path == path)
                || (active_path.is_none() && active_name == name);
            if !same_material {
                self.preview_select_intent(Some(id));
                self.preview_material_error = None;
                crate::jlog!(
                    "[Preview] ACTIVE_SOURCE_LOCKED item={id} active_sha={} selected_sha={}",
                    &active_sha[..active_sha.len().min(12)],
                    self.material_identity
                        .get(id, &path)
                        .map_or("unknown".into(), |identity| {
                            identity.sha256[..identity.sha256.len().min(12)].to_string()
                        })
                );
                return;
            }
        }
        // Запуск уже подготовленного материала не является сменой источника:
        // сохраняем PreviewEngine, диск/GPU-текстуры и готовые миниатюры.
        let reuse_verified = self.preview_verified.as_ref().is_some_and(|verified| {
            verified.source_path == path
                && preview_material_fingerprint(&path) == verified.source_fingerprint
                && preview_material_fingerprint(&verified.path) == Some(verified.fingerprint)
                && self.preview.material().is_some_and(|material| {
                    material.sha256.eq_ignore_ascii_case(&verified.sha256)
                        && material.path == verified.path
                })
        });
        if reuse_verified {
            self.preview_select_intent(Some(id));
            self.preview_material_error = None;
            let verified_sha = self
                .preview_verified
                .as_ref()
                .map(|verified| verified.sha256.clone())
                .unwrap_or_default();
            if let Some(target) = self.show.active().and_then(|active| {
                active
                    .material
                    .sha256
                    .eq_ignore_ascii_case(&verified_sha)
                    .then(|| active.target_slide.index())
                    .flatten()
            }) {
                self.preview.set_target(target);
            }
            crate::jlog!(
                "[Preview] PREVIEW_REUSED_ON_LAUNCH item={id} sha={}",
                self.preview_verified
                    .as_ref()
                    .map_or("", |verified| verified.sha256.as_str())
            );
            return;
        }
        // Готовый постоянный комплект читается с диска без COM и без нового
        // снимка. Это путь A→B→A во время показа A.
        if let Some(identity) = self.material_identity.get(id, &path) {
            if let Some(manifest) = self
                .thumbnail_store
                .as_ref()
                .and_then(|store| store.load(&identity.sha256))
                .filter(|manifest| manifest.expected > 0)
            {
                self.preview_select_intent(Some(id));
                self.preview_material_error = None;
                self.preview.select_material_with_total(
                    &identity.sha256,
                    &name,
                    path,
                    manifest.expected,
                );
                self.preview.set_cache_only(true);
                if let Some(target) = self.show.active().and_then(|active| {
                    active
                        .material
                        .sha256
                        .eq_ignore_ascii_case(&identity.sha256)
                        .then(|| active.target_slide.index())
                        .flatten()
                }) {
                    self.preview.set_target(target);
                }
                crate::jlog!(
                    "[Preview] THUMBNAIL_CACHE_HIT item={id} sha={} total={}",
                    &identity.sha256[..identity.sha256.len().min(12)],
                    manifest.expected
                );
                return;
            }
        }
        self.preview_select_intent(Some(id));
        self.preview_material_error = None;
        if self.show.active().is_none() {
            self.preview_verified = None;
            if preview_material_fingerprint(&path).is_some() {
                self.start_preview_snapshot(
                    path,
                    None,
                    PreviewHashPurpose::Diagnostic { item_id: id },
                );
                self.ui.status = format!("Предпросмотр: создаётся проверенный снимок «{name}»…");
            } else {
                self.preview.clear_material();
                self.preview_material_error =
                    Some("исходник предпросмотра недоступен; удалённое управление сохранено".into());
            }
        }
    }

    pub(crate) fn preview_clear_selection(&mut self) {
        if let Some(job) = self.preview_hash.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        self.preview_select_intent(None);
        self.preview_material_error = None;
        if self.show.active().is_none() {
            self.preview.clear_material();
        }
    }

    /// Повторная проверка исходника после явной ошибки (кнопка диагностики).
    pub(crate) fn preview_retry_material(&mut self) {
        self.preview_material_error = None;
        self.preview_verified = None;
        if self.show.active().is_some() {
            self.preview_group_source = None;
        } else if let Some(id) = self.preview_selected {
            self.preview_select_item(id);
        }
    }

    pub(crate) fn preview_cancel_pending(&mut self) {
        if let Some(job) = self.preview_hash.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub(crate) fn preview_worker_unavailable(&mut self, reason: &str) {
        if let Some(job) = self.preview_hash.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        self.preview.on_worker_down(reason);
        self.preview_material_error = Some(format!("worker предпросмотра недоступен: {reason}"));
        self.ui.status = format!("Предпросмотр: worker недоступен: {reason}");
    }

    pub(crate) fn preview_handle_snapshot(
        &mut self,
        request_id: u64,
        source: PathBuf,
        snapshot: PathBuf,
        result: Result<crate::materials::preview::PreparedSnapshot, String>,
    ) {
        // Сначала проверяем, что это текущий запрос. take() до проверки
        // снимал бы с учёта более новый выполняющийся запрос B.
        let current = self.preview_hash.as_ref().is_some_and(|job| {
            job.request_id == request_id && job.path == source && job.dest == snapshot
        });
        if !current {
            // Устаревший результат A не может снять с учёта B. Удаляем только
            // файл, который этот worker действительно создал; ошибка ничего
            // не разрешает удалять.
            if let Ok(prepared) = result {
                if prepared.created {
                    self.record_created_snapshot(&snapshot, prepared.snapshot_fingerprint);
                    self.discard_unused_snapshot(&snapshot);
                }
            }
            return;
        }
        let Some(job) = self.preview_hash.take() else { return };
        match result {
            Ok(prepared) => {
                if prepared.created {
                    self.record_created_snapshot(&snapshot, prepared.snapshot_fingerprint);
                }
                let actual = prepared.sha256;
                let Some(fingerprint) = preview_material_fingerprint(&snapshot) else {
                    self.discard_unused_snapshot(&snapshot);
                    self.preview.clear_material();
                    self.preview_verified = None;
                    self.preview_material_error =
                        Some("проверенный снимок предпросмотра не найден".into());
                    return;
                };
                if let Some(expected) = prepared.snapshot_fingerprint {
                    if Some(expected) != Some(fingerprint) {
                        // Файл подменён между публикацией и обработкой события:
                        // не удаляем его и не выдаём за проверенный снимок.
                        self.preview.clear_material();
                        self.preview_verified = None;
                        self.preview_material_error = Some(
                            "снимок предпросмотра изменён после создания; подготовка остановлена"
                                .into(),
                        );
                        return;
                    }
                }
                match &job.purpose {
                    PreviewHashPurpose::Group { sha256, name } => {
                        if self.show.active().is_none()
                            || !self
                                .preview_group_source
                                .as_ref()
                                .is_some_and(|source| {
                                    source.sha256.eq_ignore_ascii_case(sha256)
                                        && source.path == job.path
                                })
                        {
                            self.discard_unused_snapshot(&snapshot);
                            return;
                        }
                        if !actual.eq_ignore_ascii_case(sha256) {
                            self.discard_unused_snapshot(&snapshot);
                            self.preview.clear_material();
                            self.preview_verified = None;
                            self.preview_material_error = Some(
                                "SHA-256 снимка не совпадает с материалом активной группы; предпросмотр остановлен".into(),
                            );
                            return;
                        }
                        self.retire_preview_snapshot(&snapshot);
                        self.preview_snapshot = Some(snapshot.clone());
                        self.preview_verified = Some(PreviewVerified {
                            sha256: actual.clone(),
                            source_path: job.path,
                            path: snapshot.clone(),
                            fingerprint,
                            source_fingerprint: prepared.source_fingerprint,
                        });
                        if let Some(total) = self.preview_cached_total_for_sha(&actual) {
                            self.preview.select_material_with_total(
                                &actual,
                                name,
                                snapshot,
                                total,
                            );
                        } else {
                            self.preview.select_material(&actual, name, snapshot);
                        }
                        self.preview.set_cache_only(true);
                        if let Some(target) = self.show.active().and_then(|active| active.target_slide.index()) {
                            self.preview.set_target(target);
                        }
                        self.preview_material_error = None;
                        if self
                            .show
                            .active()
                            .is_none_or(|active| active.kind != Some(crate::core::material::MaterialKind::Video))
                        {
                            self.ui.status = format!("Предпросмотр группы: «{name}»");
                        }
                    }
                    PreviewHashPurpose::Diagnostic { item_id } => {
                        if self.show.active().is_some() || self.preview_selected != Some(*item_id) {
                            self.discard_unused_snapshot(&snapshot);
                            return;
                        }
                        let Some((item_name, item_src)) = self
                            .session
                            .items
                            .iter()
                            .find(|item| item.id == *item_id)
                            .map(|item| (item.name.clone(), item.src.clone()))
                        else {
                            self.discard_unused_snapshot(&snapshot);
                            return;
                        };
                        if item_src != job.path {
                            self.discard_unused_snapshot(&snapshot);
                            return;
                        }
                        // Исходник изменился сразу после снимка: не выдаём
                        // снимок за актуальный материал, следующий тик начнёт заново.
                        if preview_material_fingerprint(&job.path) != prepared.source_fingerprint {
                            self.discard_unused_snapshot(&snapshot);
                            self.preview.clear_material();
                            self.preview_verified = None;
                            self.preview_material_error = None;
                            return;
                        }
                        self.retire_preview_snapshot(&snapshot);
                        self.preview_snapshot = Some(snapshot.clone());
                        let source_path = job.path.clone();
                        self.preview_verified = Some(PreviewVerified {
                            sha256: actual.clone(),
                            source_path: source_path.clone(),
                            path: snapshot.clone(),
                            fingerprint,
                            source_fingerprint: prepared.source_fingerprint,
                        });
                        if let Some(total) = self.preview_cached_total_for_sha(&actual) {
                            self.preview.select_material_with_total(
                                &actual,
                                &item_name,
                                snapshot,
                                total,
                            );
                        } else {
                            self.preview.select_material(&actual, &item_name, snapshot);
                        }
                        self.preview_material_error = None;
                        self.ui.status = format!("Предпросмотр: «{item_name}»");
                        if let Ok(meta) = std::fs::metadata(&source_path) {
                            self.material_identity.seed(
                                *item_id,
                                &source_path,
                                &actual,
                                meta.len(),
                            );
                        }
                    }
                }
            }
            Err(error) => {
                // Ошибка не даёт права удалять путь: там мог быть чужой файл,
                // который prepare_snapshot отказался перезаписывать. Свой
                // временный файл worker уже убрал сам.
                if error.contains("отменено") {
                    return;
                }
                self.preview.clear_material();
                self.preview_verified = None;
                self.preview_material_error =
                    Some(format!("не удалось подготовить снимок предпросмотра: {error}"));
                self.ui.status = format!("Предпросмотр: подготовка снимка не удалась: {error}");
            }
        }
    }

    fn record_created_snapshot(
        &mut self,
        snapshot: &Path,
        fingerprint: Option<(u64, SystemTime)>,
    ) {
        let Some((len, modified)) = fingerprint.or_else(|| preview_material_fingerprint(snapshot))
        else {
            return;
        };
        self.preview_created_snapshots.insert(
            snapshot.to_path_buf(),
            SnapshotIdentity { len, modified },
        );
    }

    fn discard_unused_snapshot(&mut self, snapshot: &Path) {
        // Удалять можно только путь, созданный этим процессом и учтённый в
        // наборе. Проверка по имени профиля/PID недостаточна: чужой файл мог
        // случайно получить такое же имя.
        if !self.preview_created_snapshots.contains_key(snapshot) {
            return;
        }
        let active = self.preview_snapshot.as_deref() == Some(snapshot);
        let retired = self
            .preview_retired_snapshots
            .iter()
            .any(|path| path == snapshot);
        let pending = self
            .preview_hash
            .as_ref()
            .is_some_and(|job| job.dest == snapshot);
        let selected = self
            .preview
            .material()
            .is_some_and(|material| material.path == snapshot);
        if !active && !retired && !pending && !selected {
            self.remove_owned_snapshot(snapshot);
        }
    }

    /// Удалить снимок только если он был создан этим процессом (учтён в
    /// `preview_created_snapshots`) и является обычным файлом. Чужие файлы,
    /// symlink/reparse point и файлы неизвестного происхождения не трогаются.
    fn remove_owned_snapshot(&mut self, snapshot: &Path) -> bool {
        let Some(expected) = self.preview_created_snapshots.get(snapshot).copied() else {
            return false;
        };
        if !snapshot.exists() {
            self.preview_created_snapshots.remove(snapshot);
            return true;
        }
        if self
            .preview
            .material()
            .is_some_and(|material| material.path == snapshot)
        {
            return false;
        }
        if !crate::materials::preview::snapshot_is_regular_file(snapshot) {
            return false;
        }
        let Some(current) = preview_material_fingerprint(snapshot) else {
            return false;
        };
        if current != (expected.len, expected.modified) {
            // По этому пути уже другой файл: принадлежность не подтверждена,
            // оставляем его на диске.
            return false;
        }
        if std::fs::remove_file(snapshot).is_ok() {
            self.preview_created_snapshots.remove(snapshot);
            true
        } else {
            false
        }
    }

    /// Уникальное пространство имён снимков: профиль (каталог дискового кэша)
    /// плюс одноразовый идентификатор процесса. Два экземпляра и два профиля
    /// не используют одинаковые имена файлов.
    /// Каталог снимков текущего экземпляра. В обычном Controller это
    /// служебная область профиля; тесты без `PreviewTemp` получают отдельный
    /// подкаталог дискового кэша, но никогда не исходную папку материала.
    fn preview_snapshot_root(&self) -> PathBuf {
        self.preview_temp
            .as_ref()
            .map(|temp| temp.session_dir().to_path_buf())
            .unwrap_or_else(|| self.preview.cache().root().join("preview-temp"))
    }

    fn preview_snapshot_namespace(&self) -> String {
        static PROCESS_NONCE: OnceLock<String> = OnceLock::new();
        let nonce = PROCESS_NONCE.get_or_init(|| {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            format!(
                "{:x}",
                (nanos as u64) ^ ((u64::from(std::process::id())) << 40)
            )
        });
        let root = self
            .preview
            .cache()
            .root()
            .to_string_lossy()
            .to_ascii_lowercase();
        let digest = Sha256::digest(root.as_bytes());
        let profile = crate::fleet::transfer::hex(&digest);
        // PID и nonce нужны только для уникальности имён; автоматическая
        // очистка чужих снимков по ним не выполняется.
        format!("{}-{}-{}", &profile[..8], std::process::id(), nonce)
    }

    fn retire_preview_snapshot(&mut self, new_snapshot: &Path) {
        if let Some(old) = self.preview_snapshot.take() {
            if old != new_snapshot {
                self.preview_retired_snapshots.push(old);
            }
        }
    }

    pub(crate) fn preview_cleanup_retired_snapshots(&mut self) {
        let mut keep = Vec::new();
        let retired = std::mem::take(&mut self.preview_retired_snapshots);
        for path in retired {
            if path == self.preview_snapshot.as_deref().unwrap_or(Path::new("")) {
                continue;
            }
            if !self.preview_created_snapshots.contains_key(&path) {
                // Не наш/неизвестный путь: файл не удаляем и больше не держим
                // в списке, чтобы не пытаться снова.
                continue;
            }
            if self.remove_owned_snapshot(&path) || !path.exists() {
                continue;
            }
            // Не подтверждённое удаление (файл занят) оставляем до следующей
            // подтверждённой попытки.
            keep.push(path);
        }
        self.preview_retired_snapshots = keep;
    }

    /// Best-effort удаление собственных снимков при завершении Controller.
    /// Пользовательские файлы и дисковый кэш предпросмотра не затрагиваются.
    /// Возвращает true только после подтверждённой остановки worker и
    /// освобождения COM-документа предпросмотра.
    pub(crate) fn preview_cleanup_all_snapshots(&mut self) -> bool {
        // Не удаляем файлы, которые ещё может использовать живой worker.
        if self.preview_worker.is_alive() {
            crate::jlog!(
                "[Preview] PREVIEW_SNAPSHOT_CLEANUP_DEFERRED reason=worker_alive"
            );
            return false;
        }
        // Снимок нельзя удалять, пока не подтверждено физическое освобождение
        // документа предпросмотра в COM. Тайм-аут не считается закрытием.
        if !self
            .ppt
            .host
            .preview_release_flag()
            .load(Ordering::SeqCst)
        {
            crate::jlog!(
                "[Preview] PREVIEW_SNAPSHOT_CLEANUP_DEFERRED reason=release_unconfirmed"
            );
            return false;
        }
        self.preview_cleanup_retired_snapshots();
        if let Some(snapshot) = self.preview_snapshot.take() {
            self.remove_owned_snapshot(&snapshot);
        }
        // Убираем из учёта только пути, которых уже нет; оставшиеся файлы
        // сохраняем и не удаляем при следующем запуске автоматически.
        self.preview_created_snapshots.retain(|path, _| path.exists());
        true
    }

    /// FIX №6.5.1: удалить временную область текущего экземпляра после
    /// освобождения документов предпросмотра. Занятый файл не ждём бесконечно:
    /// каталог останется, а следующий запуск удалит его по освобождённому mutex.
    pub(crate) fn preview_temp_finish(&mut self) {
        // Повторный вызов on_exit не должен обходить решение об отложенной
        // очистке, если worker/COM ещё не подтвердили завершение.
        if self.preview_worker.is_alive() {
            crate::jlog!(
                "[Preview] PREVIEW_TEMP_CLEANUP_DEFERRED reason=worker_alive"
            );
            return;
        }
        if !self
            .ppt
            .host
            .preview_release_flag()
            .load(Ordering::SeqCst)
        {
            crate::jlog!(
                "[Preview] PREVIEW_TEMP_CLEANUP_DEFERRED reason=release_unconfirmed"
            );
            return;
        }
        let Some(temp) = self.preview_temp.take() else { return };
        if let Err(error) = temp.finish() {
            crate::jlog!("[Preview] PREVIEW_TEMP_CLEANUP_DEFERRED reason={error}");
        }
    }

    /// Временная диагностическая панель этапа 5.2.1.
    pub(crate) fn preview_diagnostic_panel(&mut self, ui: &mut egui::Ui) {
        if self.preview.take_cache_clear_done() {
            self.ui.status = "Кэш предпросмотра очищен".into();
        }
        egui::CollapsingHeader::new(RichText::new("Предпросмотр (диагностика 5.2.1)").size(13.0))
            .default_open(crate::storage::profile::is_lab())
            .show(ui, |ui| {
                let mut select = None;
                let selected = self.ui.selected.or(self.preview_selected);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(selected.is_some(), cbutton("Выбранная презентация", GRAY))
                        .on_hover_text("Подготовить предпросмотр выбранного в списке материала")
                        .clicked()
                    {
                        select = selected;
                    }
                    if ui.add(cbutton("Очистить кэш", RED)).clicked() {
                        match self.preview.clear_cache() {
                            Ok(()) => self.ui.status = "Кэш предпросмотра очищен".into(),
                            Err(error) => self.ui.status = format!("Кэш предпросмотра: {error}"),
                        }
                    }
                    if ui.add(cbutton("Сбросить", GRAY)).clicked() {
                        self.preview_clear_selection();
                    }
                    if self.preview_material_error.is_some()
                        && ui.add(cbutton("Проверить снова", GRAY)).clicked()
                    {
                        self.preview_retry_material();
                    }
                    if self.preview.close_error().is_some()
                        && ui.add(cbutton("Повторить закрытие", GRAY)).clicked()
                    {
                        self.preview.retry_close();
                    }
                });
                if let Some(id) = select {
                    self.preview_select_item(id);
                }

                let material = self.preview.material().cloned();
                let total = self.preview.total_slides();
                let target = self.preview.target_slide();
                match &material {
                    Some(material) => {
                        ui.label(
                            RichText::new(format!(
                                "Материал: {} · SHA-256 {}… · слайд {} / {}",
                                material.name,
                                &material.sha256[..material.sha256.len().min(12)],
                                target.unwrap_or(0),
                                total.map_or_else(|| "?".into(), |total| total.to_string())
                            ))
                            .size(11.0)
                            .color(ui_ink()),
                        );
                    }
                    None => {
                        ui.label(
                            RichText::new("Материал не выбран. Выберите презентацию в списке и нажмите кнопку выше.")
                                .size(11.0)
                                .color(ui_muted()),
                        );
                    }
                }
                if let Some(error) = self
                    .preview_cache_error
                    .as_deref()
                    .or_else(|| self.preview.last_error())
                {
                    ui.label(RichText::new(error).size(10.5).color(RED));
                }
                if let Some(error) = self.preview_material_error.as_deref() {
                    ui.label(
                        RichText::new(format!("Предпросмотр: {error}; удалённое управление сохранено"))
                            .size(10.5)
                            .color(RED),
                    );
                }
                if self.preview.cache_clear_pending() {
                    ui.label(
                        RichText::new("Очистка кэша будет выполнена после текущей операции")
                            .size(10.5)
                            .color(INSERT),
                    );
                }
                if let Some(reason) = self.preview.unavailable_reason() {
                    ui.label(
                        RichText::new(format!("Предпросмотр недоступен: {reason}; удалённый показ не затронут"))
                            .size(10.5)
                            .color(INSERT),
                    );
                }
                if let Some(error) = self.preview.close_error() {
                    ui.label(RichText::new(format!("COM предпросмотра не освобождён: {error}")).size(10.5).color(RED));
                }
                if !self.preview_worker.is_alive() && self.preview_hash.is_some() {
                    ui.label(RichText::new("Worker предпросмотра не запущен").size(10.5).color(RED));
                }
                let stats = self.preview.stats();
                ui.label(
                    RichText::new(format!(
                        "Документ: {} · Worker: {} · Кэш: {} файлов, {:.1} МиБ · попаданий: {} · промахов: {} · текстур: {} ({:.1} МиБ)",
                        if self.preview.is_ready() { "открыт" } else { "не открыт" },
                        if self.preview_worker.is_alive() { "активен" } else { "не запущен" },
                        stats.cache.files,
                        stats.cache.bytes as f64 / (1024.0 * 1024.0),
                        stats.cache_hits,
                        stats.cache_misses,
                        stats.textures,
                        stats.texture_bytes as f64 / (1024.0 * 1024.0),
                    ))
                    .size(10.5)
                    .color(ui_muted()),
                );
                if self.preview.last_cache_hit().is_some() {
                    ui.label(RichText::new("Последнее изображение взято из дискового кэша").size(10.5).color(GREEN));
                }

                // Полноразмерные текущий/следующий кадры больше не рисуются
                // в Controller. Оставляем только компактное состояние
                // подготовки текущей миниатюры и повтор ошибки.
                if let Some(key) = self.preview.current_key() {
                    let state = self.preview.state(&key);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Текущий слайд {}: {}",
                                key.slide,
                                state.label()
                            ))
                            .size(10.5)
                            .color(if state == PreviewState::Ready {
                                GREEN
                            } else {
                                ui_muted()
                            }),
                        )
                        .on_hover_text(
                            state
                                .error()
                                .unwrap_or("Состояние подготовки изображения"),
                        );
                        if matches!(state, PreviewState::Failed(_))
                            && ui.add(cbutton("Повторить подготовку", GRAY)).clicked()
                        {
                            self.preview.retry_failed();
                        }
                    });
                }
                if let (Some(target), Some(total)) = (target, total) {
                    ui.label(
                        RichText::new(format!(
                            "Диагностика: цель {} / {}; изображения ленты готовятся по видимой области",
                            target, total
                        ))
                        .size(10.0)
                        .color(ui_muted()),
                    );
                }
            });
    }
}

/// Размер и время изменения исходника: дешёвая проверка, что проверенный
/// SHA-256 всё ещё относится к тому же файлу. Полный SHA-256 проверяется
/// отдельно worker-потоком.
///
/// Путь проверенного снимка рядом с исходником: сохраняет относительные ссылки
/// PowerPoint и не меняет оригинал. Имя содержит пространство имён процесса и
/// профиля, номер запроса и тег материала, поэтому два экземпляра, два профиля
/// и повторные подготовки не сталкиваются между собой. Существующий файл по
/// этому пути никогда не удаляется и не перезаписывается.
fn preview_snapshot_path(
    root: &Path,
    source: &Path,
    expected: Option<&str>,
    purpose: &PreviewHashPurpose,
    request_id: u64,
    namespace: &str,
) -> PathBuf {
    let file = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("presentation.pptx");
    let extension = source
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("pptx");
    let stem = file
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(file);
    let stem: String = stem.chars().take(64).collect();
    let tag = expected
        .map(|sha| sha.chars().take(12).collect::<String>())
        .unwrap_or_else(|| match purpose {
            PreviewHashPurpose::Diagnostic { item_id } => format!("diag-{item_id}"),
            PreviewHashPurpose::Group { .. } => "group".to_string(),
        });
    // Снимок всегда живёт в служебном каталоге экземпляра, а не рядом с
    // исходным материалом. Имя по-прежнему уникально для профиля, запроса и
    // процесса, поэтому два экземпляра не сталкиваются.
    let long = root.join(format!(
        "{}{namespace}-{request_id}-{tag}-{stem}.{extension}",
        crate::materials::preview::SNAPSHOT_PREFIX
    ));
    if long.as_os_str().len() <= 240 {
        long
    } else {
        root.join(format!(
            "{}{namespace}-{request_id}-{tag}.{extension}",
            crate::materials::preview::SNAPSHOT_PREFIX
        ))
    }
}

pub(crate) fn preview_material_fingerprint(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some((meta.len(), meta.modified().ok()?))
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::protocol::FileMeta;
    use crate::application::show_coordinator::ParticipantSeed;

    static NEXT_FILE: AtomicU64 = AtomicU64::new(1);

    fn temp_file(name: &str, content: &[u8]) -> PathBuf {
        let n = NEXT_FILE.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "presentator_preview_app_{}_{}",
            std::process::id(),
            n
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn sha_of(path: &Path) -> String {
        crate::fleet::transfer::sha256_file_cancellable(path, &AtomicBool::new(false)).unwrap()
    }

    fn app_with_item(name: &str, path: &Path) -> (App, u64) {
        let mut app = crate::test_support::test_app();
        let id = app.session.next_id;
        app.session.next_id += 1;
        app.session.items.push(Item {
            id,
            name: name.into(),
            kind: "PPTX".into(),
            src: path.to_path_buf(),
            pdf: None,
            pages: 5,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        (app, id)
    }

    fn start_group(app: &mut App, sha: &str, name: &str, path: &Path) {
        app.show.transitional_mut().start(
            7,
            FileMeta { sha256: sha.into(), size: 1, name: name.into() },
            vec![ParticipantSeed {
                agent_id: "agent-1".into(),
                session_id: 1,
                show_id: 11,
                slide_sync: true,
                chairman_control: false, raster_show: false, chairman_ack: false,
            }],
        );
        app.preview_group_source = Some(PreviewGroupSource {
            sha256: sha.into(),
            name: name.into(),
            path: path.to_path_buf(),
        });
    }

    fn make_snapshot(source: &Path, tag: &str) -> PathBuf {
        let dest = source.parent().unwrap().join(format!(".snapshot-{tag}.pptx"));
        std::fs::copy(source, &dest).unwrap();
        dest
    }

    fn prepared(source: &Path, sha: &str) -> crate::materials::preview::PreparedSnapshot {
        crate::materials::preview::PreparedSnapshot {
            sha256: sha.into(),
            source_fingerprint: preview_material_fingerprint(source),
            snapshot_fingerprint: None,
            created: true,
        }
    }

    fn set_snapshot_job(
        app: &mut App,
        request_id: u64,
        source: &Path,
        dest: &Path,
        purpose: PreviewHashPurpose,
        _expected: Option<String>,
    ) {
        app.preview_hash = Some(PreviewHashJob {
            request_id,
            path: source.to_path_buf(),
            dest: dest.to_path_buf(),
            cancel: Arc::new(AtomicBool::new(false)),
            purpose,
        });
    }

    #[test]
    fn matching_group_snapshot_selects_material() {
        let path = temp_file("group.pptx", b"old");
        let sha = sha_of(&path);
        let snapshot = make_snapshot(&path, "a");
        let (mut app, _) = app_with_item("group.pptx", &path);
        let dir = std::env::temp_dir().join("presentator-tests").join(format!(
            "preview-group-total-{}-{}",
            std::process::id(),
            app.preview_hash_seq
        ));
        let store = crate::materials::thumbnails::ThumbnailStore::open_at(&dir).unwrap();
        let mut manifest = crate::materials::thumbnails::ThumbnailManifest::new(
            &sha,
            std::fs::metadata(&path).unwrap().len(),
            "pptx",
            &path,
            4,
        );
        manifest.completed = 4;
        manifest.complete = true;
        store.save(&manifest).unwrap();
        app.thumbnail_store = Some(store);
        start_group(&mut app, &sha, "group.pptx", &path);
        set_snapshot_job(
            &mut app,
            1,
            &path,
            &snapshot,
            PreviewHashPurpose::Group { sha256: sha.clone(), name: "group.pptx".into() },
            Some(sha.clone()),
        );
        app.preview_handle_snapshot(
            1,
            path.clone(),
            snapshot.clone(),
            Ok(prepared(&path, &sha)),
        );
        assert!(app
            .preview
            .material()
            .is_some_and(|m| m.sha256 == sha && m.path == snapshot));
        assert_eq!(app.preview.total_slides(), Some(4));
        assert!(app.preview.cache_only());
        assert!(app.preview_material_error.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn changed_group_snapshot_is_not_shown_as_active_material() {
        let path = temp_file("changed.pptx", b"old");
        let old_sha = sha_of(&path);
        let (mut app, _) = app_with_item("changed.pptx", &path);
        start_group(&mut app, &old_sha, "changed.pptx", &path);
        std::fs::write(&path, b"new content with another hash").unwrap();
        let new_sha = sha_of(&path);
        let snapshot = make_snapshot(&path, "new");
        let new_prepared = prepared(&path, &new_sha);
        set_snapshot_job(
            &mut app,
            2,
            &path,
            &snapshot,
            PreviewHashPurpose::Group { sha256: old_sha.clone(), name: "changed.pptx".into() },
            Some(old_sha),
        );
        app.preview_handle_snapshot(2, path.clone(), snapshot, Ok(new_prepared));
        assert!(app.preview.material().is_none());
        assert!(app.preview_material_error.is_some());
        assert!(app.show.active().is_some(), "remote group remains active");
    }

    #[test]
    fn group_snapshot_survives_source_replacement() {
        let path = temp_file("stable.pptx", b"old");
        let sha = sha_of(&path);
        let snapshot = make_snapshot(&path, "stable");
        let fingerprint = preview_material_fingerprint(&snapshot).unwrap();
        let source_fingerprint = preview_material_fingerprint(&path);
        let (mut app, _) = app_with_item("stable.pptx", &path);
        start_group(&mut app, &sha, "stable.pptx", &path);
        app.preview_snapshot = Some(snapshot.clone());
        app.preview_verified = Some(PreviewVerified {
            sha256: sha.clone(),
            source_path: path.clone(),
            path: snapshot.clone(),
            fingerprint,
            source_fingerprint,
        });
        app.preview.select_material(&sha, "stable.pptx", &snapshot);
        std::fs::write(&path, b"replacement with same name").unwrap();
        assert!(!app.preview_invalidate_changed_material());
        assert!(app.preview.material().is_some_and(|m| m.path == snapshot));
        assert!(app.show.active().is_some());
    }

    #[test]
    fn launching_verified_material_reuses_snapshot_and_textures() {
        let path = temp_file("relaunch.pptx", b"same content");
        let sha = sha_of(&path);
        let snapshot = make_snapshot(&path, "relaunch");
        let fingerprint = preview_material_fingerprint(&snapshot).unwrap();
        let source_fingerprint = preview_material_fingerprint(&path);
        let (mut app, id) = app_with_item("relaunch.pptx", &path);
        app.preview_selected = Some(id);
        app.preview_snapshot = Some(snapshot.clone());
        app.preview_verified = Some(PreviewVerified {
            sha256: sha.clone(),
            source_path: path.clone(),
            path: snapshot.clone(),
            fingerprint,
            source_fingerprint,
        });
        app.preview.select_material(&sha, "relaunch.pptx", &snapshot);
        // Запуск уже выбранного материала не создаёт новую проверку/снимок.
        app.preview_select_item(id);
        assert!(app.preview_hash.is_none(), "повторный снимок не создаётся");
        assert_eq!(app.preview.material().map(|m| m.path.clone()), Some(snapshot));
        assert_eq!(app.preview.material().map(|m| m.sha256.clone()), Some(sha));
        assert_eq!(app.preview_selected, Some(id));
    }

    #[test]
    fn selecting_prepared_material_uses_disk_cache_without_com() {
        let path = temp_file("cached.pptx", b"cached bytes");
        let sha = sha_of(&path);
        let (mut app, id) = app_with_item("cached.pptx", &path);
        let dir = std::env::temp_dir().join("presentator-tests").join(format!(
            "preview-cache-only-{}-{}",
            std::process::id(),
            app.preview_hash_seq
        ));
        let store = crate::materials::thumbnails::ThumbnailStore::open_at(&dir).unwrap();
        let mut manifest = crate::materials::thumbnails::ThumbnailManifest::new(
            &sha,
            std::fs::metadata(&path).unwrap().len(),
            "pptx",
            &path,
            5,
        );
        manifest.completed = 5;
        manifest.complete = true;
        store.save(&manifest).unwrap();
        app.thumbnail_store = Some(store);
        app.material_identity
            .seed(id, &path, &sha, std::fs::metadata(&path).unwrap().len());
        app.preview_select_item(id);
        assert!(app.preview.cache_only(), "готовый диск не требует COM");
        assert_eq!(
            app.preview.material().map(|material| material.sha256.clone()),
            Some(sha)
        );
        assert_eq!(app.preview.total_slides(), Some(5));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn selected_preview_target_separates_demonstrated_and_other_material() {
        let path_a = temp_file("shown-a.pptx", b"a bytes");
        let path_b = temp_file("selected-b.pdf", b"b bytes");
        let sha_a = sha_of(&path_a);
        let sha_b = sha_of(&path_b);
        let (mut app, id_a) = app_with_item("shown-a.pptx", &path_a);
        let id_b = app.session.next_id;
        app.session.next_id += 1;
        app.session.items.push(Item {
            id: id_b,
            name: "selected-b.pdf".into(),
            kind: "PDF".into(),
            src: path_b.clone(),
            pdf: None,
            pages: 5,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        let dir = std::env::temp_dir().join("presentator-tests").join(format!(
            "preview-selection-{}-{}",
            std::process::id(),
            app.preview_hash_seq
        ));
        let store = crate::materials::thumbnails::ThumbnailStore::open_at(&dir).unwrap();
        for (sha, path) in [(&sha_a, &path_a), (&sha_b, &path_b)] {
            let mut manifest = crate::materials::thumbnails::ThumbnailManifest::new(
                sha,
                std::fs::metadata(path).unwrap().len(),
                "pptx",
                path,
                5,
            );
            manifest.completed = 5;
            manifest.complete = true;
            store.save(&manifest).unwrap();
        }
        app.thumbnail_store = Some(store);
        app.material_identity
            .seed(id_a, &path_a, &sha_a, std::fs::metadata(&path_a).unwrap().len());
        app.material_identity
            .seed(id_b, &path_b, &sha_b, std::fs::metadata(&path_b).unwrap().len());

        start_group(&mut app, &sha_a, "shown-a.pptx", &path_a);
        app.show
            .go_to(3, Instant::now(), &mut || 1)
            .unwrap();
        let ctx = egui::Context::default();

        app.preview_select_item(id_a);
        app.preview_tick(&ctx);
        assert_eq!(
            app.preview.material().map(|material| material.sha256.clone()),
            Some(sha_a.clone())
        );
        assert_eq!(
            app.preview.target_slide(),
            Some(3),
            "рамка следует фактической цели демонстрируемого материала"
        );

        app.preview_select_item(id_b);
        app.preview_tick(&ctx);
        assert_eq!(
            app.preview.material().map(|material| material.sha256.clone()),
            Some(sha_a.clone()),
            "выбор B не меняет источник активного предпросмотра A"
        );
        assert_eq!(
            app.preview.target_slide(),
            Some(3),
            "зелёная рамка остаётся на активном материале A"
        );

        app.show = crate::application::show::ShowSnapshot::default();
        app.preview_tick(&ctx);
        assert_eq!(
            app.preview.material().map(|material| material.sha256.clone()),
            Some(sha_b.clone()),
            "после закрытия показа предпросмотр возвращается к выбранному B"
        );
        assert_eq!(app.preview.target_slide(), Some(1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn active_video_never_becomes_slide_preview_material() {
        let path = temp_file("clip.mp4", b"not-a-real-video");
        let sha = sha_of(&path);
        let mut app = crate::test_support::test_app();
        app.show.transitional_mut().start(
            8,
            FileMeta {
                sha256: sha.clone(),
                size: 1,
                name: "clip.mp4".into(),
            },
            vec![ParticipantSeed {
                agent_id: "agent-1".into(),
                session_id: 1,
                show_id: 12,
                slide_sync: true,
                chairman_control: false,
                raster_show: false,
                chairman_ack: false,
            }],
        );
        app.preview_group_source = Some(PreviewGroupSource {
            sha256: sha,
            name: "clip.mp4".into(),
            path,
        });
        let ctx = egui::Context::default();
        app.preview_tick(&ctx);
        assert!(
            app.preview_group_source.is_none(),
            "активное видео не является источником слайдового предпросмотра"
        );
        assert!(
            app.preview.material().is_none(),
            "старые слайдовые миниатюры не остаются под видео"
        );
        assert!(
            app.preview_hash.is_none(),
            "снимок/total видео не запускаются"
        );
        assert_eq!(app.preview.total_slides(), None);
    }

    #[test]
    fn controller_preview_tick_never_requests_fullsize_static_images() {
        let mut app = crate::test_support::test_app();
        app.preview_finish_tick(&egui::Context::default());
        assert!(
            app.preview.is_thumbnail_only(),
            "Controller после FIX №6.5 готовит только миниатюры"
        );
    }

    #[test]
    fn diagnostic_snapshot_is_invalidated_when_source_is_replaced() {
        let path = temp_file("diag-stable.pptx", b"old");
        let sha = sha_of(&path);
        let snapshot = make_snapshot(&path, "diag-stable");
        let fingerprint = preview_material_fingerprint(&snapshot).unwrap();
        let source_fingerprint = preview_material_fingerprint(&path);
        let (mut app, id) = app_with_item("diag-stable.pptx", &path);
        app.preview_selected = Some(id);
        app.preview_snapshot = Some(snapshot.clone());
        app.preview_verified = Some(PreviewVerified {
            sha256: sha.clone(),
            source_path: path.clone(),
            path: snapshot.clone(),
            fingerprint,
            source_fingerprint,
        });
        app.preview.select_material(&sha, "diag-stable.pptx", &snapshot);
        std::fs::write(&path, b"replacement with same name").unwrap();
        assert!(app.preview_invalidate_changed_material());
        assert!(app.preview.material().is_none());
        assert!(app.preview_verified.is_none());
    }

    #[test]
    fn canceled_stale_snapshot_does_not_remove_running_job() {
        let path = temp_file("canceled.pptx", b"bytes");
        let snapshot = make_snapshot(&path, "canceled");
        let (mut app, id) = app_with_item("canceled.pptx", &path);
        app.preview_selected = Some(id);
        set_snapshot_job(
            &mut app,
            2,
            &path,
            &snapshot,
            PreviewHashPurpose::Diagnostic { item_id: id },
            None,
        );
        app.preview_handle_snapshot(
            1,
            path.clone(),
            path.join("stale-snapshot.pptx"),
            Err("создание снимка отменено".into()),
        );
        assert_eq!(
            app.preview_hash.as_ref().map(|job| job.request_id),
            Some(2),
            "отменённый A не снимает с учёта выполняющийся B"
        );
    }

    #[test]
    fn stale_snapshot_result_does_not_remove_new_job_a_b_c() {
        let path = temp_file("abc.pptx", b"abc");
        let sha = sha_of(&path);
        let snapshot_a = make_snapshot(&path, "a");
        let snapshot_b = make_snapshot(&path, "b");
        let snapshot_c = make_snapshot(&path, "c");
        let (mut app, id) = app_with_item("abc.pptx", &path);
        app.preview_selected = Some(id);

        set_snapshot_job(&mut app, 2, &path, &snapshot_b, PreviewHashPurpose::Diagnostic { item_id: id }, None);
        app.preview_handle_snapshot(1, path.clone(), snapshot_a.clone(), Ok(prepared(&path, &sha)));
        assert_eq!(
            app.preview_hash.as_ref().map(|job| job.request_id),
            Some(2),
            "stale A must not remove running B"
        );

        set_snapshot_job(&mut app, 3, &path, &snapshot_c, PreviewHashPurpose::Diagnostic { item_id: id }, None);
        app.preview_handle_snapshot(2, path.clone(), snapshot_b.clone(), Ok(prepared(&path, &sha)));
        assert_eq!(
            app.preview_hash.as_ref().map(|job| job.request_id),
            Some(3),
            "stale B must not remove running C"
        );

        app.preview_handle_snapshot(3, path.clone(), snapshot_c.clone(), Ok(prepared(&path, &sha)));
        assert!(app.preview_hash.is_none());
        assert!(app.preview.material().is_some_and(|m| m.path == snapshot_c));
    }

    #[test]
    fn late_diagnostic_snapshot_does_not_replace_active_group_a() {
        let path_a = temp_file("a.pptx", b"a");
        let path_b = temp_file("b.pptx", b"b");
        let sha_a = sha_of(&path_a);
        let sha_b = sha_of(&path_b);
        let snapshot_b = make_snapshot(&path_b, "b");
        let (mut app, id_b) = app_with_item("b.pptx", &path_b);
        start_group(&mut app, &sha_a, "a.pptx", &path_a);
        app.preview.select_material(&sha_a, "a.pptx", &path_a);
        app.preview_selected = Some(id_b);
        set_snapshot_job(&mut app, 4, &path_b, &snapshot_b, PreviewHashPurpose::Diagnostic { item_id: id_b }, None);
        app.preview_handle_snapshot(4, path_b.clone(), snapshot_b, Ok(prepared(&path_b, &sha_b)));
        assert!(app.preview.material().is_some_and(|m| m.sha256 == sha_a));
        assert!(app.show.active().is_some());
    }

    #[test]
    fn snapshot_name_is_unique_per_profile_request_and_instance() {
        let source = temp_file("deck.pptx", b"bytes");
        let sha = sha_of(&source);
        let group = PreviewHashPurpose::Group {
            sha256: sha.clone(),
            name: "deck.pptx".into(),
        };
        let root = std::env::temp_dir().join("presentator_preview_snapshot_root");
        std::fs::create_dir_all(&root).unwrap();
        let a = preview_snapshot_path(&root, &source, Some(&sha), &group, 1, "instance-a");
        let b = preview_snapshot_path(&root, &source, Some(&sha), &group, 2, "instance-a");
        let c = preview_snapshot_path(&root, &source, Some(&sha), &group, 1, "instance-b");
        assert_ne!(a, b, "повторная подготовка получает новое имя");
        assert_ne!(a, c, "два экземпляра/профиля не используют одно имя");
        let name = a.file_name().unwrap().to_string_lossy();
        assert!(name.starts_with(".presentator-preview-instance-a-1-"), "{name}");
        assert_eq!(a.parent(), Some(root.as_path()), "снимок живёт в служебной папке");
        assert_ne!(
            a.parent(),
            source.parent(),
            "снимок не создаётся рядом с исходной презентацией"
        );
    }

    #[test]
    fn snapshot_namespaces_differ_for_two_profiles() {
        let a = crate::test_support::test_app();
        let b = crate::test_support::test_app();
        assert_ne!(
            a.preview_snapshot_namespace(),
            b.preview_snapshot_namespace(),
            "изолированные кэши профилей дают разные пространства имён"
        );
    }

    #[test]
    fn preview_temp_finish_waits_for_confirmed_release() {
        let mut app = crate::test_support::test_app();
        let data = std::env::temp_dir().join(format!(
            "presentator_preview_temp_gate_{}",
            crate::network::net::unique_prefix()
        ));
        let temp = crate::storage::preview_temp::PreviewTemp::open_in(&data).unwrap();
        let session = temp.session_dir().to_path_buf();
        std::fs::write(session.join("snapshot.pptx"), b"bytes").unwrap();
        app.preview_temp = Some(temp);
        let release = app.ppt.host.preview_release_flag();
        release.store(false, Ordering::SeqCst);
        assert!(!app.preview_cleanup_all_snapshots());
        app.preview_temp_finish();
        assert!(session.exists(), "неподтверждённый shutdown оставляет снимки");
        release.store(true, Ordering::SeqCst);
        assert!(app.preview_cleanup_all_snapshots());
        app.preview_temp_finish();
        assert!(!session.exists(), "подтверждённый shutdown очищает каталог");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn cleanup_never_removes_foreign_file_or_active_snapshot() {
        let mut app = crate::test_support::test_app();
        let source = temp_file("deck.pptx", b"bytes");
        let namespace = app.preview_snapshot_namespace();
        let owned = source.parent().unwrap().join(format!(
            ".presentator-preview-{namespace}-1-a-deck.pptx"
        ));
        std::fs::write(&owned, b"snapshot").unwrap();
        let foreign = source.parent().unwrap().join("user-deck.pptx");
        std::fs::write(&foreign, b"user").unwrap();
        let sha = sha_of(&source);
        let identity = preview_material_fingerprint(&owned).unwrap();
        app.preview_created_snapshots.insert(
            owned.clone(),
            SnapshotIdentity {
                len: identity.0,
                modified: identity.1,
            },
        );
        app.preview_snapshot = Some(owned.clone());
        app.preview.select_material(&sha, "deck.pptx", &owned);
        // Активный снимок COM не удаляется даже при очистке.
        app.preview_cleanup_all_snapshots();
        assert!(owned.exists(), "снимок, выбранный движком, ещё используется");
        // Чужой файл не принадлежит пространству имён и не удаляется.
        app.discard_unused_snapshot(&foreign);
        assert!(foreign.exists(), "чужой пользовательский файл не трогается");
    }

    #[test]
    fn deleted_source_without_snapshot_is_reported() {
        let path = temp_file("deleted.pptx", b"data");
        let (mut app, id) = app_with_item("deleted.pptx", &path);
        std::fs::remove_file(&path).unwrap();
        app.preview_select_item(id);
        assert!(app.preview.material().is_none());
        assert!(app.preview_material_error.is_some());
    }

    #[test]
    fn replaced_created_snapshot_is_not_deleted() {
        let mut app = crate::test_support::test_app();
        let source = temp_file("replaced-own.pptx", b"source");
        let snapshot = source.parent().unwrap().join(".presentator-preview-owned.pptx");
        std::fs::write(&snapshot, b"our snapshot").unwrap();
        let identity = preview_material_fingerprint(&snapshot).unwrap();
        app.preview_created_snapshots.insert(
            snapshot.clone(),
            SnapshotIdentity {
                len: identity.0,
                modified: identity.1,
            },
        );
        app.preview_snapshot = Some(snapshot.clone());
        // Другой обычный файл с тем же путём и другим содержимым.
        std::fs::write(&snapshot, b"another user file with other bytes").unwrap();
        app.preview_cleanup_all_snapshots();
        assert_eq!(
            std::fs::read(&snapshot).unwrap(),
            b"another user file with other bytes",
            "подменённый файл не удаляется: принадлежность не подтверждена"
        );
    }

    #[test]
    fn foreign_file_at_snapshot_path_survives_full_worker_path() {
        let path = temp_file("foreign-full.pptx", b"source bytes");
        let (mut app, id) = app_with_item("foreign-full.pptx", &path);
        app.preview_hash_seq = 0;
        let purpose = PreviewHashPurpose::Diagnostic { item_id: id };
        let namespace = app.preview_snapshot_namespace();
        let root = app.preview_snapshot_root();
        std::fs::create_dir_all(&root).unwrap();
        let dest = preview_snapshot_path(&root, &path, None, &purpose, 1, &namespace);
        std::fs::write(&dest, b"user file").unwrap();

        app.start_preview_snapshot(path.clone(), None, purpose);
        let (request_id, source, snapshot, result) = loop {
            match app.bus.rx.recv_timeout(Duration::from_secs(5)) {
                Ok(crate::engines::pdf::render::Out::PreviewSnapshot {
                    request_id,
                    source,
                    snapshot,
                    result,
                }) => break (request_id, source, snapshot, result),
                Ok(_) => continue,
                Err(error) => panic!("timeout waiting for snapshot event: {error}"),
            }
        };
        assert!(
            result.as_ref().is_err(),
            "существующий чужой файл не должен становиться снимком"
        );
        app.preview_handle_snapshot(request_id, source, snapshot, result);
        assert_eq!(
            std::fs::read(&dest).unwrap(),
            b"user file",
            "ошибка worker не даёт права удалить существовавший файл"
        );
        assert!(
            app.preview_created_snapshots.is_empty(),
            "чужой файл не попал в учёт созданных"
        );
        app.preview_worker.stop();
    }

    #[test]
    fn same_content_in_different_paths_uses_same_preview_key() {
        let path_a = temp_file("same-a.pptx", b"identical bytes");
        let path_b = temp_file("same-b.pptx", b"identical bytes");
        let sha = sha_of(&path_a);
        assert_eq!(sha, sha_of(&path_b));
        let key_a = crate::materials::preview::PreviewKey::new(&sha, 1, crate::materials::preview::THUMB_SIZE, crate::materials::preview::PREVIEW_CACHE_VERSION);
        let key_b = crate::materials::preview::PreviewKey::new(&sha, 1, crate::materials::preview::THUMB_SIZE, crate::materials::preview::PREVIEW_CACHE_VERSION);
        assert_eq!(key_a, key_b);
    }
}

/// COM-экспорт разрешён, если локального показа нет или материал не требует COM
/// (PDF/изображение). Локальный PowerPoint больше не одалживается предпросмотру.
pub(crate) fn preview_com_available(local_ppt: bool, visual_without_com: bool) -> bool {
    visual_without_com || !local_ppt
}

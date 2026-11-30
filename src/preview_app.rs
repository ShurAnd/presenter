//! Связь движка предпросмотра с Controller: события COM, проверенный снимок
//! материала, фоновая загрузка и синхронизация целевого слайда с
//! `ShowCoordinator`. Временная панель 5.2.1 доступна только в lab-режиме.

use super::*;
use crate::preview::{PreviewAction, PreviewState};

impl App {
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

    /// Синхронизировать предпросмотр с активной группой и выполнить очередь.
    /// Целевой слайд и идентичность материала остаются у `ShowCoordinator`;
    /// движок не хранит состояние группы.
    pub(crate) fn preview_tick(&mut self, ctx: &egui::Context) {
        // Лабораторный режим: диагностическая панель сразу получает первый
        // PPTX, чтобы проверять движок без ручной настройки. Обычный Controller
        // ничего не выбирает автоматически.
        if crate::profile::is_lab()
            && !self.preview_lab_auto
            && self.show_control.active().is_none()
            && self.preview_selected.is_none()
            && self.preview.material().is_none()
        {
            if let Some(id) = self.session.items.iter().find(|item| item.kind == "PPTX").map(|item| item.id) {
                self.preview_lab_auto = true;
                self.preview_select_item(id);
            }
        }

        let active = self.show_control.active().map(|active| {
            (
                active.material.sha256.clone(),
                active.material.name.clone(),
                active.target_slide,
                active.closing,
            )
        });

        // Желаемый материал: активная группа имеет приоритет над диагностикой.
        let mut desired: Option<(String, String, PathBuf, Option<u32>, bool)> = None;
        if let Some((sha, name, target, closing)) = active {
            if self
                .preview_group_source
                .as_ref()
                .is_none_or(|source| !source.sha256.eq_ignore_ascii_case(&sha))
            {
                if let Some(path) = self.preview_source_for_sha(&sha) {
                    self.preview_group_source = Some(PreviewGroupSource { sha256: sha.clone(), name: name.clone(), path });
                    self.preview_material_error = None;
                } else {
                    self.preview_group_source = None;
                    if self.preview.material().is_some_and(|m| m.sha256 != sha) {
                        self.preview.clear_material();
                    }
                    self.preview_material_error =
                        Some("локальный исходник активной группы недоступен; предпросмотр недоступен".into());
                }
            }
            if let Some(source) = self.preview_group_source.clone() {
                desired = Some((
                    sha,
                    source.name,
                    source.path,
                    (!closing).then_some(target),
                    true,
                ));
            }
        } else {
            self.preview_group_source = None;
            if self.preview_selected.is_some() {
                if let Some(item) = self
                    .preview_selected
                    .and_then(|id| self.session.items.iter().find(|item| item.id == id))
                {
                    desired = Some((String::new(), item.name.clone(), item.src.clone(), None, false));
                } else {
                    self.preview_selected = None;
                }
            }
        }

        // Проверенный снимок обязан оставаться неизменным. Для диагностики
        // также сверяется исходник; у активной группы идентичность задаёт SHA-256,
        // и замена локального файла не подменяет уже проверенные изображения.
        self.preview_invalidate_changed_material();

        if let Some((expected_sha, name, path, target, is_group)) = desired {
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
                    if !same && (is_group || self.show_control.active().is_none()) {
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
        let group_uses_snapshot = self.show_control.active().is_some_and(|active| {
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

    fn preview_finish_tick(&mut self, ctx: &egui::Context) {
        // Пока идёт локальный PowerPoint, предпросмотр закрывает свой документ
        // и не начинает экспорт. Это не относится к удалённому показу.
        let local_ppt = self
            .session
            .show
            .as_ref()
            .is_some_and(|show| matches!(show.kind, ShowKind::Ppt(_)));
        self.preview.set_com_available(!local_ppt);
        let actions = self.preview.tick();
        self.preview_dispatch(ctx, actions);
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
        let dest = preview_snapshot_path(&source, expected.as_deref(), &purpose, request_id);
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
        self.preview.set_com_available(false);
        let actions = self.preview.tick();
        self.preview_dispatch(ctx, actions);
    }

    pub(crate) fn preview_dispatch(&mut self, ctx: &egui::Context, actions: Vec<PreviewAction>) {
        for action in actions {
            match action {
                PreviewAction::Open { generation, request_id, path } => {
                    if let Err(error) = self.ppt.host.preview_open(generation, request_id, &path) {
                        self.preview.on_open(generation, request_id, Err(error));
                    }
                }
                PreviewAction::Export { generation, request_id, slide, width, height, path } => {
                    if let Err(error) = self.ppt.host.preview_export(
                        generation,
                        request_id,
                        slide as usize,
                        width,
                        height,
                        &path,
                    ) {
                        self.preview.on_export(generation, request_id, Err(error));
                    }
                }
                PreviewAction::Close { generation, request_id } => {
                    if let Err(error) = self.ppt.host.preview_close(generation, request_id) {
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
    fn preview_source_for_sha(&mut self, sha: &str) -> Option<PathBuf> {
        let Some(sync) = &self.fleet.controller.sync else { return None };
        let snapshot = sync.snapshot();
        for item in &self.session.items {
            let key = format!("i:{}", item.id);
            if snapshot
                .materials
                .get(&key)
                .and_then(|m| m.file.as_ref())
                .is_some_and(|file| file.sha256.eq_ignore_ascii_case(sha))
            {
                return Some(item.src.clone());
            }
        }
        None
    }

    /// Выбрать презентацию из списка для диагностического предпросмотра.
    /// FileMeta больше не считается доказательством: SHA-256 перепроверяется.
    pub(crate) fn preview_select_item(&mut self, id: u64) {
        crate::jlog!("[Preview] select item id={id}");
        let Some(item) = self.session.items.iter().find(|item| item.id == id) else { return };
        if item.kind != "PPTX" {
            self.ui.status = "Предпросмотр оператора поддерживает только PowerPoint".into();
            return;
        }
        let (name, path) = (item.name.clone(), item.src.clone());
        self.preview_selected = Some(id);
        self.preview_material_error = None;
        if self.show_control.active().is_none() {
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
        self.preview_selected = None;
        self.preview_material_error = None;
        if self.show_control.active().is_none() {
            self.preview.clear_material();
        }
    }

    /// Повторная проверка исходника после явной ошибки (кнопка диагностики).
    pub(crate) fn preview_retry_material(&mut self) {
        self.preview_material_error = None;
        self.preview_verified = None;
        if self.show_control.active().is_some() {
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
        result: Result<crate::preview::PreparedSnapshot, String>,
    ) {
        // Сначала проверяем, что это текущий запрос. take() до проверки
        // снимал бы с учёта более новый выполняющийся запрос B.
        let current = self.preview_hash.as_ref().is_some_and(|job| {
            job.request_id == request_id && job.path == source && job.dest == snapshot
        });
        if !current {
            // Устаревший результат A не может снять с учёта B, но и его
            // собственный снимок не должен остаться мусором рядом с исходником.
            self.discard_unused_snapshot(&snapshot);
            return;
        }
        let Some(job) = self.preview_hash.take() else { return };
        match result {
            Ok(prepared) => {
                let actual = prepared.sha256;
                let Some(fingerprint) = preview_material_fingerprint(&snapshot) else {
                    self.discard_unused_snapshot(&snapshot);
                    self.preview.clear_material();
                    self.preview_verified = None;
                    self.preview_material_error =
                        Some("проверенный снимок предпросмотра не найден".into());
                    return;
                };
                match &job.purpose {
                    PreviewHashPurpose::Group { sha256, name } => {
                        if self.show_control.active().is_none()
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
                        self.preview.select_material(&actual, name, snapshot);
                        if let Some(active) = self.show_control.active() {
                            self.preview.set_target(active.target_slide);
                        }
                        self.preview_material_error = None;
                        self.ui.status = format!("Предпросмотр группы: «{name}»");
                    }
                    PreviewHashPurpose::Diagnostic { item_id } => {
                        if self.show_control.active().is_some() || self.preview_selected != Some(*item_id) {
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
                        self.preview_verified = Some(PreviewVerified {
                            sha256: actual.clone(),
                            source_path: job.path,
                            path: snapshot.clone(),
                            fingerprint,
                            source_fingerprint: prepared.source_fingerprint,
                        });
                        self.preview.select_material(&actual, &item_name, snapshot);
                        self.preview_material_error = None;
                        self.ui.status = format!("Предпросмотр: «{item_name}»");
                    }
                }
            }
            Err(error) => {
                if error.contains("отменено") {
                    self.discard_unused_snapshot(&snapshot);
                    return;
                }
                self.discard_unused_snapshot(&snapshot);
                self.preview.clear_material();
                self.preview_verified = None;
                self.preview_material_error =
                    Some(format!("не удалось подготовить снимок предпросмотра: {error}"));
                self.ui.status = format!("Предпросмотр: подготовка снимка не удалась: {error}");
            }
        }
    }

    fn discard_unused_snapshot(&self, snapshot: &Path) {
        let active = self.preview_snapshot.as_deref() == Some(snapshot);
        let retired = self
            .preview_retired_snapshots
            .iter()
            .any(|path| path == snapshot);
        // Текущий запрос может использовать тот же детерминированный путь
        // (повторная подготовка того же материала), его файл не трогаем.
        let pending = self
            .preview_hash
            .as_ref()
            .is_some_and(|job| job.dest == snapshot);
        if !active && !retired && !pending {
            let _ = std::fs::remove_file(snapshot);
        }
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
        for path in self.preview_retired_snapshots.drain(..) {
            if path == self.preview_snapshot.as_deref().unwrap_or(Path::new("")) {
                continue;
            }
            if std::fs::remove_file(&path).is_err() && path.exists() {
                keep.push(path);
            }
        }
        self.preview_retired_snapshots = keep;
    }

    /// Best-effort удаление собственных снимков при завершении Controller.
    /// Пользовательские файлы и дисковый кэш предпросмотра не затрагиваются.
    pub(crate) fn preview_cleanup_all_snapshots(&mut self) {
        self.preview_cleanup_retired_snapshots();
        if let Some(snapshot) = self.preview_snapshot.take() {
            let _ = std::fs::remove_file(snapshot);
        }
    }

    /// Временная диагностическая панель этапа 5.2.1.
    pub(crate) fn preview_diagnostic_panel(&mut self, ui: &mut egui::Ui) {
        if self.preview.take_cache_clear_done() {
            self.ui.status = "Кэш предпросмотра очищен".into();
        }
        egui::CollapsingHeader::new(RichText::new("Предпросмотр (диагностика 5.2.1)").size(13.0))
            .default_open(crate::profile::is_lab())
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

                let mut step = 0i32;
                let mut target_change = None;
                let mut retry = false;
                ui.horizontal(|ui| {
                    if ui.add(cbutton("Назад", GRAY)).clicked() {
                        step = -1;
                    }
                    if ui.add(cbutton("Вперёд", GRAY)).clicked() {
                        step = 1;
                    }
                    let failed = self
                        .preview
                        .current_key()
                        .is_some_and(|key| matches!(self.preview.state(&key), PreviewState::Failed(_)));
                    if failed && ui.add(cbutton("Повторить подготовку", GRAY)).clicked() {
                        retry = true;
                    }
                    if let (Some(target), Some(total)) = (target, total) {
                        let mut value = target;
                        if ui
                            .add(egui::DragValue::new(&mut value).range(1..=total).speed(1.0))
                            .changed()
                        {
                            target_change = Some(value);
                        }
                    }
                });
                if retry {
                    self.preview.retry_failed();
                }
                if step != 0 {
                    if self.show_control.active().is_some() {
                        if step < 0 {
                            self.show_prev();
                        } else {
                            self.show_next();
                        }
                    } else if let Some(target) = target {
                        let next = if step < 0 {
                            target.saturating_sub(1).max(1)
                        } else {
                            target.saturating_add(1)
                        };
                        self.preview.set_target(next);
                    }
                }
                if let Some(value) = target_change {
                    if self.show_control.active().is_some() {
                        self.show_go_to(value);
                    } else {
                        self.preview.set_target(value);
                    }
                }

                if let (Some(current), Some(next)) = (self.preview.current_key(), self.preview.next_key()) {
                    let states = [
                        ("Текущий", current.clone()),
                        ("Следующий", next),
                    ];
                    ui.horizontal(|ui| {
                        for (title, key) in states {
                            ui.vertical(|ui| {
                                let state = self.preview.state(&key);
                                ui.label(
                                    RichText::new(format!("{title} — слайд {} · {}", key.slide, state.label()))
                                        .size(10.5)
                                        .color(if state == PreviewState::Ready { GREEN } else { ui_muted() }),
                                )
                                .on_hover_text(state.error().unwrap_or("Состояние подготовки изображения"));
                                let frame = egui::vec2(160.0, 90.0);
                                let (rect, _) = ui.allocate_exact_size(frame, egui::Sense::hover());
                                let painter = ui.painter();
                                painter.rect_filled(rect, 3.0, ui_bg());
                                let texture = self.preview.texture(&key).map(|texture| (texture.id(), texture.size_vec2()));
                                match texture {
                                    Some((id, size)) => {
                                        let k = (frame.x / size.x.max(1.0)).min(frame.y / size.y.max(1.0));
                                        let image_rect = egui::Rect::from_center_size(rect.center(), size * k);
                                        painter.image(
                                            id,
                                            image_rect,
                                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    }
                                    None => {
                                        let text = match &state {
                                            PreviewState::Failed(error) | PreviewState::Unavailable(error) => error.as_str(),
                                            _ => "готовится…",
                                        };
                                        painter.text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            text,
                                            egui::FontId::proportional(10.0),
                                            GRAY,
                                        );
                                    }
                                }
                                painter.rect_stroke(rect, 3.0, egui::Stroke::new(1.0_f32, ui_line()), egui::StrokeKind::Outside);
                            });
                        }
                    });
                }

                // Несколько миниатюр: целевой слайд и соседние.
                if let (Some(target), Some(total)) = (target, total) {
                    let from = target.saturating_sub(2).max(1);
                    let to = target.saturating_add(2).min(total);
                    self.preview.set_thumbnail_range(from, to);
                    ui.horizontal(|ui| {
                        for slide in from..=to {
                            let Some(key) = self.preview.thumbnail_key(slide) else { continue };
                            let state = self.preview.state(&key);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(format!("{slide}")).size(9.5).color(ui_muted()));
                                let frame = egui::vec2(80.0, 45.0);
                                let (rect, _) = ui.allocate_exact_size(frame, egui::Sense::hover());
                                let painter = ui.painter();
                                painter.rect_filled(rect, 2.0, ui_bg());
                                if let Some(texture) = self.preview.texture(&key) {
                                    let size = texture.size_vec2();
                                    let id = texture.id();
                                    let k = (frame.x / size.x.max(1.0)).min(frame.y / size.y.max(1.0));
                                    painter.image(
                                        id,
                                        egui::Rect::from_center_size(rect.center(), size * k),
                                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                        Color32::WHITE,
                                    );
                                } else {
                                    painter.text(
                                        rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        state.label(),
                                        egui::FontId::proportional(8.5),
                                        GRAY,
                                    );
                                }
                                painter.rect_stroke(
                                    rect,
                                    2.0,
                                    egui::Stroke::new(1.0_f32, if state == PreviewState::Ready { GREEN } else { ui_line() }),
                                    egui::StrokeKind::Outside,
                                );
                            });
                        }
                    });
                }
            });
    }
}

/// Размер и время изменения исходника: дешёвая проверка, что проверенный
/// SHA-256 всё ещё относится к тому же файлу. Полный SHA-256 проверяется
/// отдельно worker-потоком.
/// Путь проверенного снимка рядом с исходником: сохраняет относительные ссылки
/// PowerPoint и не меняет оригинал. Для группы имя детерминировано по SHA-256.
fn preview_snapshot_path(
    source: &Path,
    expected: Option<&str>,
    purpose: &PreviewHashPurpose,
    request_id: u64,
) -> PathBuf {
    let file = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("presentation.pptx");
    let tag = expected
        .map(|sha| sha.chars().take(16).collect::<String>())
        .unwrap_or_else(|| match purpose {
            PreviewHashPurpose::Diagnostic { item_id } => format!("diag-{item_id}"),
            PreviewHashPurpose::Group { .. } => format!("req-{request_id}"),
        });
    source
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".presentator-preview-{tag}-{file}"))
}

fn preview_material_fingerprint(path: &Path) -> Option<(u64, SystemTime)> {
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
    use crate::show_coordinator::ParticipantSeed;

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
        let mut app = crate::commands::flow_tests::test_app();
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
        app.show_control.start(
            7,
            FileMeta { sha256: sha.into(), size: 1, name: name.into() },
            vec![ParticipantSeed {
                agent_id: "agent-1".into(),
                session_id: 1,
                show_id: 11,
                slide_sync: true,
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

    fn prepared(source: &Path, sha: &str) -> crate::preview::PreparedSnapshot {
        crate::preview::PreparedSnapshot {
            sha256: sha.into(),
            source_fingerprint: preview_material_fingerprint(source),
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
        assert!(app.preview_material_error.is_none());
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
        assert!(app.show_control.active().is_some(), "remote group remains active");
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
        assert!(app.show_control.active().is_some());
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
        assert!(app.show_control.active().is_some());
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
    fn same_content_in_different_paths_uses_same_preview_key() {
        let path_a = temp_file("same-a.pptx", b"identical bytes");
        let path_b = temp_file("same-b.pptx", b"identical bytes");
        let sha = sha_of(&path_a);
        assert_eq!(sha, sha_of(&path_b));
        let key_a = crate::preview::PreviewKey::new(&sha, 1, crate::preview::THUMB_SIZE, crate::preview::PREVIEW_CACHE_VERSION);
        let key_b = crate::preview::PreviewKey::new(&sha, 1, crate::preview::THUMB_SIZE, crate::preview::PREVIEW_CACHE_VERSION);
        assert_eq!(key_a, key_b);
    }
}

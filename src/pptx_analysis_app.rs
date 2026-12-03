use super::*;
use crate::pptx_analysis::{MediaKind, PptxAnalysis};
use crate::preview_app::preview_material_fingerprint;
use crate::ui_operator::warn_text_color;
use std::collections::BTreeSet;

const MAX_RUNNING_ANALYSES: usize = 2;
const MAX_CACHED_ANALYSES: usize = 64;

#[derive(Clone, Debug)]
pub(crate) struct AnalysisCandidate {
    pub item_id: u64,
    pub path: PathBuf,
    pub sha256: Option<String>,
    pub fingerprint: Option<(u64, SystemTime)>,
    pub supported: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AnalysisRequest {
    pub item_id: u64,
    pub request_id: u64,
    pub path: PathBuf,
    pub expected_sha256: Option<String>,
    pub fingerprint: (u64, SystemTime),
}

#[derive(Clone, Debug)]
pub(crate) enum AnalysisStatus {
    Pending,
    Running,
    Ready(Arc<PptxAnalysis>),
    Unsupported(String),
    Failed(String),
}

#[derive(Clone, Debug)]
struct AnalysisEntry {
    path: PathBuf,
    sha256: Option<String>,
    fingerprint: Option<(u64, SystemTime)>,
    request_id: u64,
    status: AnalysisStatus,
}

#[derive(Default)]
pub(crate) struct PptxAnalysisBook {
    entries: HashMap<u64, AnalysisEntry>,
    cache: HashMap<(String, PathBuf), Arc<PptxAnalysis>>,
    next_request: u64,
}

impl PptxAnalysisBook {
    pub fn status(&self, item_id: u64) -> Option<&AnalysisStatus> {
        self.entries.get(&item_id).map(|entry| &entry.status)
    }

    fn matches(entry: &AnalysisEntry, candidate: &AnalysisCandidate) -> bool {
        entry.path == candidate.path
            && entry.fingerprint == candidate.fingerprint
            && match (&entry.sha256, &candidate.sha256) {
                (_, None) => true,
                (Some(actual), Some(expected)) => actual.eq_ignore_ascii_case(expected),
                (None, Some(_)) => false,
            }
    }

    fn prepare(&mut self, candidates: &[AnalysisCandidate]) -> Vec<AnalysisRequest> {
        let ids: HashSet<u64> = candidates.iter().map(|candidate| candidate.item_id).collect();
        self.entries.retain(|id, _| ids.contains(id));
        for candidate in candidates {
            let replace = self
                .entries
                .get(&candidate.item_id)
                .is_none_or(|entry| !Self::matches(entry, candidate));
            if replace {
                self.entries.insert(
                    candidate.item_id,
                    AnalysisEntry {
                        path: candidate.path.clone(),
                        sha256: candidate.sha256.clone(),
                        fingerprint: candidate.fingerprint,
                        request_id: 0,
                        status: if candidate.supported {
                            AnalysisStatus::Pending
                        } else {
                            AnalysisStatus::Unsupported(
                                "Анализ старых бинарных PPT/PPS без PowerPoint не поддерживается".into(),
                            )
                        },
                    },
                );
            }
            if !candidate.supported {
                continue;
            }
            let (Some(sha256), Some(_)) = (&candidate.sha256, candidate.fingerprint) else {
                continue;
            };
            let cached = self
                .cache
                .get(&(sha256.to_ascii_lowercase(), candidate.path.clone()))
                .cloned();
            if let Some(analysis) = cached {
                if let Some(entry) = self.entries.get_mut(&candidate.item_id) {
                    if !matches!(entry.status, AnalysisStatus::Running) {
                        entry.sha256 = Some(sha256.clone());
                        entry.status = AnalysisStatus::Ready(analysis);
                    }
                }
            }
        }

        let mut running = self
            .entries
            .values()
            .filter(|entry| matches!(entry.status, AnalysisStatus::Running))
            .count();
        let mut requests = Vec::new();
        for candidate in candidates {
            if running >= MAX_RUNNING_ANALYSES {
                break;
            }
            let ready = matches!(
                self.entries.get(&candidate.item_id).map(|entry| &entry.status),
                Some(AnalysisStatus::Pending)
            );
            if !ready || !candidate.supported {
                continue;
            }
            let Some(fingerprint) = candidate.fingerprint else {
                continue;
            };
            self.next_request = self.next_request.saturating_add(1);
            let request = AnalysisRequest {
                item_id: candidate.item_id,
                request_id: self.next_request,
                path: candidate.path.clone(),
                expected_sha256: candidate.sha256.clone(),
                fingerprint,
            };
            if let Some(entry) = self.entries.get_mut(&candidate.item_id) {
                entry.request_id = request.request_id;
                entry.status = AnalysisStatus::Running;
            }
            requests.push(request);
            running += 1;
        }
        requests
    }

    fn queue_failed(&mut self, request: &AnalysisRequest) {
        if let Some(entry) = self.entries.get_mut(&request.item_id) {
            if entry.request_id == request.request_id {
                entry.status = AnalysisStatus::Pending;
            }
        }
    }

    fn invalidate(&mut self, item_id: u64) {
        self.entries.remove(&item_id);
    }

    fn complete(
        &mut self,
        request: &AnalysisRequest,
        actual_sha256: String,
        result: Result<PptxAnalysis, String>,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(&request.item_id) else {
            return false;
        };
        if entry.request_id != request.request_id
            || entry.path != request.path
            || entry.fingerprint != Some(request.fingerprint)
            || !matches!(entry.status, AnalysisStatus::Running)
        {
            return false;
        }
        if request
            .expected_sha256
            .as_deref()
            .is_some_and(|expected| !expected.eq_ignore_ascii_case(&actual_sha256))
        {
            entry.status = AnalysisStatus::Failed(
                "SHA-256 изменился во время анализа; содержимое презентации не проверено".into(),
            );
            return true;
        }
        entry.sha256 = Some(actual_sha256.clone());
        match result {
            Ok(analysis) => {
                let analysis = Arc::new(analysis);
                if self.cache.len() >= MAX_CACHED_ANALYSES {
                    if let Some(key) = self.cache.keys().next().cloned() {
                        self.cache.remove(&key);
                    }
                }
                self.cache
                    .insert((actual_sha256.to_ascii_lowercase(), request.path.clone()), analysis.clone());
                entry.status = AnalysisStatus::Ready(analysis);
            }
            Err(error) => entry.status = AnalysisStatus::Failed(error),
        }
        true
    }

    fn fail_running(&mut self, reason: &str) {
        for entry in self.entries.values_mut() {
            if matches!(entry.status, AnalysisStatus::Running) {
                entry.status = AnalysisStatus::Failed(reason.to_string());
            }
        }
    }

    fn retry(&mut self, item_id: u64) {
        if let Some(entry) = self.entries.get_mut(&item_id) {
            if matches!(entry.status, AnalysisStatus::Failed(_)) {
                entry.status = AnalysisStatus::Pending;
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn set_ready(&mut self, item_id: u64, path: PathBuf, sha256: &str, analysis: PptxAnalysis) {
        self.entries.insert(
            item_id,
            AnalysisEntry {
                path,
                sha256: Some(sha256.into()),
                fingerprint: None,
                request_id: 0,
                status: AnalysisStatus::Ready(Arc::new(analysis)),
            },
        );
    }
}

impl App {
    pub(crate) fn pptx_analysis_tick(&mut self) {
        let snapshot = self.fleet.controller.sync.as_ref().map(|sync| sync.snapshot());
        let candidates: Vec<_> = self
            .session
            .items
            .iter()
            .filter(|item| item.kind == "PPTX")
            .map(|item| {
                let extension = item
                    .src
                    .extension()
                    .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                AnalysisCandidate {
                    item_id: item.id,
                    path: item.src.clone(),
                    sha256: snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.materials.get(&format!("i:{}", item.id)))
                        .and_then(|material| material.file.as_ref())
                        .map(|file| file.sha256.clone()),
                    fingerprint: preview_material_fingerprint(&item.src),
                    supported: matches!(extension.as_str(), "pptx" | "ppsx"),
                }
            })
            .collect();
        let requests = self.pptx_analysis.prepare(&candidates);
        for request in requests {
            if !self.preview_worker.analyze_pptx(request.clone()) {
                self.pptx_analysis.queue_failed(&request);
            }
        }
    }

    pub(crate) fn pptx_analysis_handle(
        &mut self,
        request: AnalysisRequest,
        actual_sha256: String,
        result: Result<PptxAnalysis, String>,
    ) {
        let current = self.session.items.iter().find(|item| item.id == request.item_id);
        let current_sha = self
            .fleet
            .controller
            .sync
            .as_ref()
            .map(|sync| sync.snapshot())
            .and_then(|snapshot| {
                snapshot
                    .materials
                    .get(&format!("i:{}", request.item_id))
                    .and_then(|material| material.file.clone())
                    .map(|file| file.sha256)
            });
        let valid = current.is_some_and(|item| {
            item.src == request.path
                && preview_material_fingerprint(&item.src) == Some(request.fingerprint)
                && current_sha.as_deref().is_none_or(|sha| sha.eq_ignore_ascii_case(&actual_sha256))
        });
        if !valid {
            self.pptx_analysis.invalidate(request.item_id);
            return;
        }
        self.pptx_analysis.complete(&request, actual_sha256, result);
    }

    pub(crate) fn pptx_analysis_worker_down(&mut self, reason: &str) {
        self.pptx_analysis
            .fail_running(&format!("Содержимое презентации не проверено: {reason}"));
    }

    pub(crate) fn pptx_analysis_indicator(&self, item_id: u64) -> Option<(String, Color32, String)> {
        let item = self.session.items.iter().find(|item| item.id == item_id)?;
        if item.kind != "PPTX" {
            return None;
        }
        let (short, color, detail) = match self.pptx_analysis.status(item_id) {
            Some(AnalysisStatus::Ready(analysis)) => {
                let warnings = analysis.warnings();
                if warnings.is_empty() {
                    (
                        "PPT: статич.".to_string(),
                        GREEN,
                        format!("Анимации и медиаконтент не обнаружены. Слайдов: {}", analysis.slide_count),
                    )
                } else {
                    ("PPT: !".into(), INSERT, warnings.join("\n"))
                }
            }
            Some(AnalysisStatus::Failed(error)) => (
                "PPT: ?".into(),
                RED,
                format!("Содержимое презентации не проверено.\n{error}"),
            ),
            Some(AnalysisStatus::Unsupported(reason)) => (
                "PPT: ?".into(),
                ui_muted(),
                format!("Содержимое презентации не проверено.\n{reason}"),
            ),
            Some(AnalysisStatus::Running) => (
                "PPT: …".into(),
                ui_muted(),
                "Выполняется фоновый анализ PPTX".into(),
            ),
            Some(AnalysisStatus::Pending) | None => (
                "PPT: …".into(),
                ui_muted(),
                "Ожидание фонового анализа и SHA-256 PPTX".into(),
            ),
        };
        Some((short, color, detail))
    }

    pub(crate) fn pptx_analysis_details(&mut self, ui: &mut egui::Ui, item_id: u64) {
        let Some((indicator, color, hover)) = self.pptx_analysis_indicator(item_id) else {
            return;
        };
        let status = self.pptx_analysis.status(item_id).cloned();
        let mut retry = false;
        egui::CollapsingHeader::new(RichText::new(format!("Анализ PowerPoint · {indicator}")).size(11.0).color(color))
            .id_salt(("pptx-analysis", item_id))
            .default_open(false)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("pptx-analysis-details", item_id))
                    .max_height(220.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match status {
                        Some(AnalysisStatus::Ready(analysis)) => show_analysis(ui, &analysis),
                        Some(AnalysisStatus::Failed(error)) => {
                            ui.label(RichText::new("Содержимое презентации не проверено").color(RED));
                            ui.label(RichText::new(error).size(10.0).color(ui_muted()));
                            retry = ui.add(cbutton("Проверить снова", GRAY)).clicked();
                        }
                        Some(AnalysisStatus::Unsupported(reason)) => {
                            ui.label("Содержимое презентации не проверено");
                            ui.label(RichText::new(reason).size(10.0).color(ui_muted()));
                            ui.label(RichText::new("Обычное воспроизведение старого формата сохранено").size(10.0).color(ui_muted()));
                        }
                        Some(AnalysisStatus::Running) => {
                            ui.label("Анализ выполняется в фоне; запуск презентации не блокируется");
                        }
                        Some(AnalysisStatus::Pending) | None => {
                            ui.label("Анализ ожидает очереди и чтения метаданных; запуск презентации не блокируется");
                        }
                    });
            })
            .header_response
            .on_hover_text(hover);
        if retry {
            self.pptx_analysis.retry(item_id);
        }
    }
}

fn show_analysis(ui: &mut egui::Ui, analysis: &PptxAnalysis) {
    ui.label(format!("Слайдов: {}", analysis.slide_count));
    let warnings = analysis.warnings();
    if warnings.is_empty() {
        ui.label(RichText::new("Анимации и медиаконтент не обнаружены").color(GREEN));
    } else {
        for warning in warnings {
            ui.label(RichText::new(warning).size(10.5).color(warn_text_color()));
        }
    }

    show_slide_set(ui, "Анимации объектов", &analysis.animation_slides);
    show_slide_set(ui, "Пошаговые анимации", &analysis.stepped_animation_slides);
    show_slide_set(ui, "Автоматические анимации", &analysis.automatic_animation_slides);
    show_slide_set(ui, "Триггеры анимации", &analysis.trigger_animation_slides);
    show_slide_set(ui, "Переходы между слайдами", &analysis.transition_slides);
    show_slide_set(ui, "Автоматическая смена слайдов", &analysis.automatic_transition_slides);

    for (kind, title) in [(MediaKind::Video, "Встроенное видео"), (MediaKind::Audio, "Встроенное аудио")] {
        let summary = analysis.embedded_media(kind);
        if summary.objects > 0 {
            ui.label(format!(
                "{title}: объектов {}; уникальных файлов {}; слайдов {} ({})",
                summary.objects,
                summary.unique_files,
                summary.slides,
                slide_numbers(&analysis.embedded_media_slides(kind))
            ));
        }
    }

    if !analysis.external_dependencies.is_empty() {
        ui.label(RichText::new("Внешние зависимости").strong());
        for dependency in &analysis.external_dependencies {
            let slide = dependency.slide.map_or_else(|| "презентация".into(), |slide| format!("слайд {slide}"));
            ui.label(
                RichText::new(format!(
                    "{slide} · {} · {}\n{}",
                    dependency.kind.label(),
                    dependency.status.label(),
                    dependency.target
                ))
                .size(10.0)
                .color(if dependency.status == crate::pptx_analysis::ExternalStatus::LocalExists {
                    ui_muted()
                } else {
                    warn_text_color()
                }),
            );
        }
    }
    if !analysis.web_links.is_empty() {
        let targets = analysis
            .web_links
            .iter()
            .map(|link| format!("слайд {:?}: {}", link.slide, link.target))
            .collect::<Vec<_>>()
            .join("\n");
        ui.label(format!("Обычные ссылки на сайты: {}", analysis.web_links.len()))
            .on_hover_text(targets);
    }

    let recommendation = if analysis.has_embedded_media() {
        "Native: встроенным медиа можно управлять вручную. Автозапуск при GotoSlide, сложные триггеры и точная временная синхронизация не гарантируются"
    } else if !analysis.animation_slides.is_empty() {
        "Native сохраняет обычные пошаговые анимации; сложные триггеры, автоматические эффекты и запуск медиа внутри эффекта не гарантируются"
    } else if !analysis.external_dependencies.is_empty() {
        "Связанные материалы автоматически не передаются на Agent; проверьте их доступность на каждом устройстве"
    } else {
        "Native выбран по умолчанию; Raster назначается вручную. Структурный анализ не гарантирует полную визуальную идентичность режимов"
    };
    ui.label(RichText::new(recommendation).size(10.0).color(ui_muted()));
}

fn show_slide_set(ui: &mut egui::Ui, title: &str, slides: &BTreeSet<u32>) {
    if !slides.is_empty() {
        ui.label(format!("{title}: слайды {}", slide_numbers(slides)));
    }
}

fn slide_numbers(slides: &BTreeSet<u32>) -> String {
    let mut values = slides.iter().take(30).map(u32::to_string).collect::<Vec<_>>();
    if slides.len() > 30 {
        values.push("…".into());
    }
    values.join(", ")
}

pub(crate) fn analyze_request(
    request: &AnalysisRequest,
    cancel: &AtomicBool,
) -> (String, Result<PptxAnalysis, String>) {
    let result = (|| {
        if cancel.load(Ordering::SeqCst) {
            return Err("анализ отменён".into());
        }
        if preview_material_fingerprint(&request.path) != Some(request.fingerprint) {
            return Err("исходник изменился до анализа".into());
        }
        let sha256 = match &request.expected_sha256 {
            Some(sha256) => sha256.clone(),
            None => crate::fleet::transfer::sha256_file_cancellable(&request.path, cancel)?,
        };
        if cancel.load(Ordering::SeqCst) {
            return Err("анализ отменён".into());
        }
        let analysis = crate::pptx_analysis::analyze_pptx(&request.path)?;
        if preview_material_fingerprint(&request.path) != Some(request.fingerprint) {
            return Err("исходник изменился во время анализа".into());
        }
        Ok((sha256, analysis))
    })();
    match result {
        Ok((sha256, analysis)) => (sha256, Ok(analysis)),
        Err(error) => (request.expected_sha256.clone().unwrap_or_default(), Err(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: u64, sha: Option<&str>, fingerprint: (u64, SystemTime)) -> AnalysisCandidate {
        AnalysisCandidate {
            item_id: id,
            path: PathBuf::from(format!("deck-{id}.pptx")),
            sha256: sha.map(str::to_string),
            fingerprint: Some(fingerprint),
            supported: true,
        }
    }

    fn request(book: &mut PptxAnalysisBook, candidate: AnalysisCandidate) -> AnalysisRequest {
        book.prepare(&[candidate]).remove(0)
    }

    #[test]
    fn cache_is_reused_only_for_same_content_and_path() {
        let mut book = PptxAnalysisBook::default();
        let fingerprint = (10, SystemTime::UNIX_EPOCH);
        let first = request(&mut book, candidate(1, Some("abc"), fingerprint));
        assert!(book.complete(&first, "abc".into(), Ok(PptxAnalysis::default())));
        let requests = book.prepare(&[candidate(1, Some("abc"), fingerprint)]);
        assert!(requests.is_empty());
        assert!(matches!(book.status(1), Some(AnalysisStatus::Ready(_))));

        book.invalidate(1);
        let requests = book.prepare(&[candidate(1, Some("abc"), fingerprint)]);
        assert!(requests.is_empty(), "тот же SHA-256 и путь берутся из кэша");
        assert!(matches!(book.status(1), Some(AnalysisStatus::Ready(_))));

        let other = candidate(2, Some("def"), fingerprint);
        assert_eq!(request(&mut book, other).expected_sha256.as_deref(), Some("def"));
    }

    #[test]
    fn changed_fingerprint_or_sha_invalidates_old_analysis() {
        let mut book = PptxAnalysisBook::default();
        let old_time = SystemTime::UNIX_EPOCH;
        let old = request(&mut book, candidate(1, Some("old"), (10, old_time)));
        book.complete(&old, "old".into(), Ok(PptxAnalysis::default()));

        let changed = candidate(1, Some("new"), (11, old_time));
        let new = request(&mut book, changed);
        assert_ne!(new.request_id, old.request_id);
        assert_eq!(new.expected_sha256.as_deref(), Some("new"));
        assert!(matches!(book.status(1), Some(AnalysisStatus::Running)));
    }

    #[test]
    fn stale_result_cannot_replace_new_material_request() {
        let mut book = PptxAnalysisBook::default();
        let old = request(&mut book, candidate(1, Some("old"), (10, SystemTime::UNIX_EPOCH)));
        let new = request(&mut book, candidate(1, Some("new"), (11, SystemTime::UNIX_EPOCH)));
        assert!(!book.complete(&old, "old".into(), Ok(PptxAnalysis::default())));
        assert!(matches!(book.status(1), Some(AnalysisStatus::Running)));
        assert!(book.complete(&new, "new".into(), Ok(PptxAnalysis::default())));
        assert!(matches!(book.status(1), Some(AnalysisStatus::Ready(_))));
    }

    #[test]
    fn analysis_error_is_not_cached_or_presented_as_success() {
        let mut book = PptxAnalysisBook::default();
        let request = request(&mut book, candidate(1, Some("bad"), (1, SystemTime::UNIX_EPOCH)));
        assert!(book.complete(&request, "bad".into(), Err("broken XML".into())));
        assert!(matches!(book.status(1), Some(AnalysisStatus::Failed(error)) if error == "broken XML"));
        assert!(book.cache.is_empty());
    }

    #[test]
    fn parallel_analysis_requests_are_limited() {
        let mut book = PptxAnalysisBook::default();
        let candidates = (1..=5)
            .map(|id| candidate(id, Some(&sha(id)), (id, SystemTime::UNIX_EPOCH)))
            .collect::<Vec<_>>();
        assert_eq!(book.prepare(&candidates).len(), MAX_RUNNING_ANALYSES);
        assert!(book.prepare(&candidates).is_empty());
    }

    #[test]
    fn legacy_ppt_is_explicitly_unsupported_without_worker_request() {
        let mut book = PptxAnalysisBook::default();
        let mut legacy = candidate(1, None, (1, SystemTime::UNIX_EPOCH));
        legacy.path = PathBuf::from("legacy.ppt");
        legacy.supported = false;
        assert!(book.prepare(&[legacy]).is_empty());
        assert!(matches!(book.status(1), Some(AnalysisStatus::Unsupported(_))));
    }

    #[test]
    fn preview_worker_computes_missing_sha_and_preserves_source() {
        let dir = crate::pptx_analysis::fixtures::scratch("worker");
        let path = dir.join("static.pptx");
        crate::pptx_analysis::fixtures::write_pptx(
            &path,
            &[crate::pptx_analysis::fixtures::TestSlide::new("ppt/slides/slide1.xml")],
        );
        let original = std::fs::read(&path).unwrap();
        let request = AnalysisRequest {
            item_id: 1,
            request_id: 9,
            path: path.clone(),
            expected_sha256: None,
            fingerprint: preview_material_fingerprint(&path).unwrap(),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let mut worker = crate::preview::PreviewWorker::new(tx, || {});
        assert!(worker.analyze_pptx(request));
        let (sha256, result) = loop {
            match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
                crate::render::Out::PptxAnalyzed { sha256, result, .. } => break (sha256, result),
                _ => continue,
            }
        };
        assert_eq!(result.unwrap().slide_count, 1);
        assert_eq!(
            sha256,
            crate::fleet::transfer::sha256_file_cancellable(&path, &AtomicBool::new(false)).unwrap()
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
        worker.stop();
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn sha(id: u64) -> String {
        format!("{id:064x}")
    }
}

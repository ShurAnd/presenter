use super::*;
use crate::pptx_analysis::{MediaKind, PptxAnalysis};
use crate::preview_app::preview_material_fingerprint;
use crate::ui_operator::warn_text_color;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Write;

const MAX_RUNNING_ANALYSES: usize = 2;
const MAX_CACHED_ANALYSES: usize = 64;
const ANALYSIS_SCHEMA_VERSION: u32 = 2;

fn analysis_cache_key(sha256: &str) -> String {
    format!("{ANALYSIS_SCHEMA_VERSION}:{}", sha256.to_ascii_lowercase())
}

#[derive(serde::Serialize, serde::Deserialize)]
struct AnimationCacheFile {
    version: u32,
    slide_count: usize,
    animations: BTreeMap<u32, crate::pptx_analysis::SlideAnimationInfo>,
}

fn animation_cache_dir() -> PathBuf {
    #[cfg(test)]
    {
        std::env::temp_dir()
            .join("presentator-tests")
            .join("pptx-animations")
    }
    #[cfg(not(test))]
    {
        crate::profile::data_dir()
            .join("cache")
            .join("pptx-animations")
    }
}

#[cfg(test)]
fn load_animation_cache_for_book(_sha256: &str) -> Option<Arc<PptxAnalysis>> {
    None
}

#[cfg(not(test))]
fn load_animation_cache_for_book(sha256: &str) -> Option<Arc<PptxAnalysis>> {
    load_animation_cache(sha256)
}

fn load_animation_cache(sha256: &str) -> Option<Arc<PptxAnalysis>> {
    if sha256.is_empty() {
        return None;
    }
    let path = animation_cache_dir().join(format!(
        "{}.json",
        sha256.to_ascii_lowercase()
    ));
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 4 * 1024 * 1024 {
        return None;
    }
    let file: AnimationCacheFile = serde_json::from_slice(&bytes).ok()?;
    if file.version != ANALYSIS_SCHEMA_VERSION {
        return None;
    }
    Some(Arc::new(PptxAnalysis {
        slide_count: file.slide_count,
        slide_animations: file.animations,
        ..PptxAnalysis::default()
    }))
}

fn store_animation_cache(sha256: &str, analysis: &PptxAnalysis) {
    if sha256.is_empty() {
        return;
    }
    let dir = animation_cache_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let file = AnimationCacheFile {
        version: ANALYSIS_SCHEMA_VERSION,
        slide_count: analysis.slide_count,
        animations: analysis.slide_animations.clone(),
    };
    let Ok(bytes) = serde_json::to_vec(&file) else { return };
    let path = dir.join(format!("{}.json", sha256.to_ascii_lowercase()));
    let part = path.with_extension("part");
    let Ok(mut handle) = std::fs::File::create(&part) else { return };
    if handle.write_all(&bytes).is_err() || handle.flush().is_err() {
        let _ = std::fs::remove_file(&part);
        return;
    }
    drop(handle);
    if std::fs::rename(&part, &path).is_err() {
        // Windows не заменяет существующий файл через rename.
        let _ = std::fs::remove_file(&path);
        if std::fs::rename(&part, &path).is_err() {
            let _ = std::fs::remove_file(&part);
        }
    }
}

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
    /// Ключ — только SHA-256 содержимого и версия схемы анализа. Имя/путь не
    /// входят в ключ: одинаковое содержимое переиспользует карту.
    cache: HashMap<String, Arc<PptxAnalysis>>,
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

    fn ready_entry_matches(
        entry: &AnalysisEntry,
        sha256: &str,
        analysis: &Arc<PptxAnalysis>,
    ) -> bool {
        entry
            .sha256
            .as_deref()
            .is_some_and(|actual| actual.eq_ignore_ascii_case(sha256))
            && matches!(
                &entry.status,
                AnalysisStatus::Ready(current) if Arc::ptr_eq(current, analysis)
            )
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
            if candidate.fingerprint.is_none() {
                continue;
            }
            // SHA может быть ещё неизвестен для только что добавленного
            // локального файла: worker вычислит его сам и запустит анализ.
            if let Some(sha256) = &candidate.sha256 {
                let cached = self.cache.get(&analysis_cache_key(sha256)).cloned();
                if let Some(analysis) = cached {
                    if let Some(entry) = self.entries.get_mut(&candidate.item_id) {
                        if !matches!(entry.status, AnalysisStatus::Running) {
                            if Self::ready_entry_matches(entry, sha256, &analysis) {
                                // Тот же материал уже показывает эту карту:
                                // повторный GUI-тик не является cache hit.
                                continue;
                            }
                            entry.sha256 = Some(sha256.clone());
                            entry.status = AnalysisStatus::Ready(analysis);
                            crate::jlog!(
                                "[PptxAnalysis] PPTX_ANIMATION_ANALYSIS_CACHE_HIT item={} sha={}",
                                candidate.item_id,
                                &sha256[..sha256.len().min(12)]
                            );
                        }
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
            crate::jlog!(
                "[PptxAnalysis] PPTX_ANIMATION_ANALYSIS_STARTED item={} request={} path={}",
                request.item_id,
                request.request_id,
                request.path.display()
            );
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
                    .insert(analysis_cache_key(&actual_sha256), analysis.clone());
                store_animation_cache(&actual_sha256, &analysis);
                crate::jlog!(
                    "[PptxAnalysis] PPTX_ANIMATION_ANALYSIS_COMPLETED item={} sha={} slides={} animations={}",
                    request.item_id,
                    &actual_sha256[..actual_sha256.len().min(12)],
                    analysis.slide_count,
                    analysis.slide_animations.len()
                );
                entry.status = AnalysisStatus::Ready(analysis);
            }
            Err(error) => {
                crate::jlog!(
                    "[PptxAnalysis] PPTX_ANIMATION_ANALYSIS_FAILED item={} reason={error}",
                    request.item_id
                );
                entry.status = AnalysisStatus::Failed(error);
            }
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

    /// Готовая XML-карта по SHA-256 содержимого. Используется операторским
    /// runtime без запуска PowerPoint и без второго анализатора.
    pub(crate) fn analysis_for_sha(&self, sha256: &str) -> Option<Arc<PptxAnalysis>> {
        self.cache
            .get(&analysis_cache_key(sha256))
            .cloned()
            .or_else(|| load_animation_cache_for_book(sha256))
            .or_else(|| {
                self.entries.values().find_map(|entry| {
                    if entry.sha256.as_deref().is_some_and(|sha| sha.eq_ignore_ascii_case(sha256)) {
                        match &entry.status {
                            AnalysisStatus::Ready(analysis) => Some(analysis.clone()),
                            _ => None,
                        }
                    } else {
                        None
                    }
                })
            })
    }

    /// Готовая карта по исходному пути материала (для standalone, где
    /// операторская идентичность файла является fingerprint, а не SHA).
    pub(crate) fn analysis_for_path(&self, path: &Path) -> Option<Arc<PptxAnalysis>> {
        let current_fingerprint = crate::preview_app::preview_material_fingerprint(path);
        self.entries.values().find_map(|entry| {
            if entry.path == path {
                if entry.fingerprint != current_fingerprint {
                    crate::jlog!(
                        "[PptxAnalysis] PPTX_ANIMATION_IDENTITY_REJECTED path={} reason=file_changed",
                        path.display()
                    );
                    return None;
                }
                match &entry.status {
                    AnalysisStatus::Ready(analysis) => Some(analysis.clone()),
                    _ => None,
                }
            } else {
                None
            }
        })
    }

    /// Удалить постоянную карту конкретного SHA после удаления последнего
    /// владельца материала. RAM-кэш ограничен отдельно.
    pub(crate) fn remove_persistent(&mut self, sha256: &str) {
        let sha = sha256.to_ascii_lowercase();
        self.cache.remove(&analysis_cache_key(&sha));
        let dir = animation_cache_dir();
        let path = dir.join(format!("{sha}.json"));
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && !meta.file_type().is_symlink() => {
                match std::fs::remove_file(&path) {
                    Ok(()) => crate::jlog!(
                        "[PptxAnalysis] PPTX_ANIMATION_CACHE_REMOVED sha={} reason=material_removed",
                        &sha[..sha.len().min(12)]
                    ),
                    Err(error) => crate::jlog!(
                        "[PptxAnalysis] PPTX_ANIMATION_CACHE_CLEANUP_DEFERRED sha={} error={error}",
                        &sha[..sha.len().min(12)]
                    ),
                }
            }
            Ok(_) => {}
            Err(_) => {}
        }
        let part = dir.join(format!("{sha}.part"));
        let _ = std::fs::remove_file(part);
    }

    /// Startup-reconcile постоянных карт. Вызывается только после успешного
    /// восстановления списка и подтверждения SHA всех поддерживаемых материалов.
    pub(crate) fn reconcile_persistent(&mut self, active: &HashSet<String>) -> usize {
        let dir = animation_cache_dir();
        let Ok(entries) = std::fs::read_dir(&dir) else { return 0 };
        let mut removed = 0;
        let mut remaining = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if !kind.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let Some(stem) = name.strip_suffix(".json") else { continue };
            if stem.len() != 64 || !stem.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                continue;
            }
            let sha = stem.to_ascii_lowercase();
            if active.contains(&sha) {
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    removed += 1;
                    self.cache.remove(&analysis_cache_key(&sha));
                    crate::jlog!(
                        "[PptxAnalysis] PPTX_ANIMATION_CACHE_REMOVED sha={} reason=startup_orphan",
                        &sha[..sha.len().min(12)]
                    );
                }
                Err(_) => remaining += 1,
            }
        }
        if removed > 0 || remaining > 0 {
            crate::jlog!(
                "[PptxAnalysis] PPTX_ANIMATION_CACHE_STARTUP_RECONCILED removed={removed} remaining={remaining}"
            );
        }
        removed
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
        self.pptx_analysis.complete(&request, actual_sha256.clone(), result);
        if let Some(item) = current {
            if item.src == request.path {
                let size = std::fs::metadata(&item.src).map(|meta| meta.len()).unwrap_or(0);
                self.material_identity
                    .seed(item.id, &item.src, &actual_sha256, size);
            }
        }
        self.refresh_animation_expectations_for_sha(&actual_sha256);
    }

    /// Передать активной группе независимую XML-оценку шагов. Значения
    /// используются только при неизвестном фактическом ClickCount и не
    /// передаются Agent как подтверждённая телеметрия.
    pub(crate) fn refresh_animation_expectations_for_sha(&mut self, sha256: &str) {
        let Some(active) = self.show.active() else { return };
        if active.kind != Some(crate::material::MaterialKind::PowerPoint) {
            return;
        }
        if !active.material.sha256.eq_ignore_ascii_case(sha256) {
            return;
        }
        let Some(analysis) = self.pptx_analysis.analysis_for_sha(sha256) else {
            return;
        };
        let expectations: BTreeMap<u32, u32> = analysis
            .slide_animations
            .iter()
            .filter_map(|(slide, info)| {
                info.navigation_steps()
                    .filter(|steps| *steps > 0)
                    .map(|steps| (*slide, steps))
            })
            .collect();
        if !expectations.is_empty() {
            crate::jlog!(
                "[PptxAnalysis] PPTX_ANIMATION_EXPECTATIONS_APPLIED sha={} slides={}",
                &sha256[..sha256.len().min(12)],
                expectations.len()
            );
        }
        let _ = self.submit_show(
            crate::application::commands::ShowCommand::SetAnimationExpectations(expectations),
        );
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

    if !analysis.slide_animations.is_empty() {
        let estimated = analysis
            .slide_animations
            .values()
            .filter(|info| info.estimated_steps.is_some_and(|steps| steps > 0))
            .count();
        ui.label(format!(
            "Карта анимаций: {} слайдов, предварительные шаги на {} слайдах (уточняются COM)",
            analysis.slide_animations.len(),
            estimated
        ));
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

    /// Тесты, которые сканируют реальный тестовый каталог карт анимаций,
    /// сериализуются: иначе очистка осиротевших карт одного теста удаляет
    /// карты, только что записанные другим.
    static ANIMATION_CACHE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn animation_cache_test_guard() -> std::sync::MutexGuard<'static, ()> {
        ANIMATION_CACHE_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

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
    fn repeated_cache_hit_for_same_analysis_is_not_new_state() {
        let sha = "a".repeat(64);
        let analysis = Arc::new(PptxAnalysis::default());
        let entry = AnalysisEntry {
            path: PathBuf::from("deck.pptx"),
            sha256: Some(sha.clone()),
            fingerprint: Some((1, SystemTime::UNIX_EPOCH)),
            request_id: 1,
            status: AnalysisStatus::Ready(analysis.clone()),
        };
        assert!(PptxAnalysisBook::ready_entry_matches(&entry, &sha, &analysis));
        let other = Arc::new(PptxAnalysis::default());
        assert!(!PptxAnalysisBook::ready_entry_matches(&entry, &sha, &other));
        assert!(!PptxAnalysisBook::ready_entry_matches(&entry, &"b".repeat(64), &analysis));
    }

    #[test]
    fn cache_is_reused_by_content_regardless_of_path() {
        let mut book = PptxAnalysisBook::default();
        let fingerprint = (10, SystemTime::UNIX_EPOCH);
        let first = request(&mut book, candidate(1, Some("abc"), fingerprint));
        assert!(book.complete(&first, "abc".into(), Ok(PptxAnalysis::default())));
        let requests = book.prepare(&[candidate(1, Some("abc"), fingerprint)]);
        assert!(requests.is_empty());
        assert!(matches!(book.status(1), Some(AnalysisStatus::Ready(_))));

        book.invalidate(1);
        let requests = book.prepare(&[candidate(1, Some("abc"), fingerprint)]);
        assert!(requests.is_empty(), "тот же SHA-256 берётся из кэша");
        assert!(matches!(book.status(1), Some(AnalysisStatus::Ready(_))));

        let mut copy = candidate(2, Some("abc"), fingerprint);
        copy.path = PathBuf::from("copy-of-deck.pptx");
        assert!(
            book.prepare(&[copy]).is_empty(),
            "одинаковое содержимое по другому пути переиспользует карту"
        );
        assert!(matches!(book.status(2), Some(AnalysisStatus::Ready(_))));

        let other = candidate(3, Some("def"), fingerprint);
        assert_eq!(request(&mut book, other).expected_sha256.as_deref(), Some("def"));
    }

    #[test]
    fn animation_map_disk_cache_roundtrip() {
        let _guard = animation_cache_test_guard();
        let sha = format!("disk-{}", crate::net::unique_prefix());
        let mut analysis = PptxAnalysis {
            slide_count: 2,
            ..Default::default()
        };
        analysis.slide_animations.insert(
            2,
            crate::pptx_analysis::SlideAnimationInfo {
                slide: 2,
                estimated_steps: Some(3),
                confidence: crate::pptx_analysis::AnimationConfidence::Estimated,
                ..Default::default()
            },
        );
        store_animation_cache(&sha, &analysis);
        let ready = load_animation_cache(&sha).expect("постоянная карта найдена по SHA");
        assert_eq!(
            ready.slide_animation(2).and_then(|info| info.estimated_steps),
            Some(3)
        );
    }

    #[test]
    fn persistent_animation_maps_are_not_limited_to_64_files() {
        let _guard = animation_cache_test_guard();
        let base = 10_000u64;
        let mut shas = Vec::new();
        for id in 0..70u64 {
            let sha = sha(base + id);
            store_animation_cache(&sha, &PptxAnalysis { slide_count: 1, ..Default::default() });
            shas.push(sha);
        }
        for sha in &shas {
            assert!(
                load_animation_cache(sha).is_some(),
                "актуальная карта не вытесняется дисковым лимитом 64"
            );
        }
        for sha in &shas {
            let _ = std::fs::remove_file(animation_cache_dir().join(format!("{sha}.json")));
        }
    }

    #[test]
    fn animation_map_reconcile_and_remove_follow_material_owners() {
        let _guard = animation_cache_test_guard();
        // Изолированный каталог: убираем карты предыдущих прогонов, иначе
        // проверка точного количества удалённых файлов была бы нестабильной.
        let _ = std::fs::remove_dir_all(animation_cache_dir());
        let keep = sha(20_001);
        let orphan = sha(20_002);
        store_animation_cache(&keep, &PptxAnalysis::default());
        store_animation_cache(&orphan, &PptxAnalysis::default());
        let active: HashSet<String> = [keep.clone()].into_iter().collect();
        let mut book = PptxAnalysisBook::default();
        assert_eq!(book.reconcile_persistent(&active), 1);
        assert!(load_animation_cache(&keep).is_some());
        assert!(load_animation_cache(&orphan).is_none());
        book.remove_persistent(&keep);
        assert!(load_animation_cache(&keep).is_none());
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

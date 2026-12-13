//! Application-owned preview target, priority and thumbnail plan.
//!
//! Платформенный `PreviewEngine`/COM/PDFium/image decoder остаются в GUI: они
//! владеют texture cache и техническими worker'ами. Runtime владеет только
//! прикладным решением, какой материал и какая позиция должны быть показаны,
//! какой материал выбран пользователем и что готовить в фоне.

use std::collections::BTreeMap;
use std::path::PathBuf;

use presentator_core::material::MaterialKind;

use super::material_snapshot::MaterialSnapshot;
use super::playback::PlaybackLifecycleSnapshot;
use super::show::ShowSnapshot;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewMode {
    #[default]
    None,
    /// Центральная область показывает активную Fleet-группу.
    ActiveGroup,
    /// Нет Fleet-группы, но открыт самостоятельный локальный показ.
    Standalone,
    /// Активного показа нет: показывается выбранный пользователем материал.
    Selected,
}

impl PreviewMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ActiveGroup => "active-group",
            Self::Standalone => "standalone",
            Self::Selected => "selected",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PreviewPriority {
    #[default]
    Idle,
    Selected,
    Standalone,
    ActiveGroup,
}

/// Материал, для которого приложение требует подготовку миниатюр.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThumbnailNeed {
    pub item_id: u64,
    pub name: String,
    pub path: PathBuf,
    pub kind: MaterialKind,
    pub sha256: Option<String>,
    pub expected: u32,
    pub priority: PreviewPriority,
}

/// Read-only прикладной snapshot предпросмотра. Не содержит TextureHandle,
/// egui Context, COM/HWND или больших графических данных.
#[derive(Clone, Debug, Default)]
pub struct PreviewSnapshot {
    pub revision: u64,
    pub generation: u64,
    pub mode: PreviewMode,
    pub priority: PreviewPriority,
    /// Последний явный выбор строки списка. Сохраняется, пока активен показ.
    pub selected_material: Option<u64>,
    pub material_id: Option<u64>,
    pub sha256: String,
    pub name: String,
    pub path: Option<PathBuf>,
    pub kind: Option<MaterialKind>,
    pub target_slide: Option<u32>,
    pub cache_ready: bool,
    pub ready: bool,
    pub resource_ready: bool,
    /// WebView подтвердил onLoad именно текущего resource, а не получение URL.
    pub presented: bool,
    pub error: Option<String>,
    /// Прикладной план подготовки миниатюр: активный материал первым,
    /// выбранный следующим, остальные — в порядке списка.
    pub thumbnails: Vec<ThumbnailNeed>,
}

#[derive(Clone, Debug)]
pub enum PreviewCommand {
    /// Пользователь выбрал строку списка. Не меняет активный центральный
    /// preview, пока идёт показ.
    SelectMaterial(Option<u64>),
    /// Явный выбор слайда статического preview; не является командой показа.
    SelectSlide { item_id: u64, slide: u32 },
    /// Платформенный thumbnail cache сообщил готовый manifest.
    ObserveCache {
        item_id: u64,
        sha256: String,
        expected: u32,
    },
    /// Наблюдение фактической позиции standalone-показа.
    ObserveLocalSlide {
        item_id: u64,
        sha256: String,
        engine_generation: u64,
        slide: u32,
    },
    /// Trusted frontend adapter подтвердил фактически декодированный ресурс.
    ObservePresented {
        generation: u64,
        sha256: String,
        slide: Option<u32>,
    },
    /// Платформенный cache подтвердил полноразмерный resource текущего preview.
    ObserveResourceReady {
        generation: u64,
        item_id: u64,
        sha256: String,
        slide: u32,
    },
    /// Ошибка платформенного preview для конкретного поколения.
    ReportError {
        generation: u64,
        message: String,
    },
}

pub struct PreviewService {
    selected: Option<u64>,
    selected_slide: Option<(u64, u32)>,
    cache: BTreeMap<u64, (String, u32)>,
    local_slide: Option<(u64, String, u64, u32)>,
    presented: Option<(u64, String, Option<u32>)>,
    resource_ready: Option<(u64, String, u32)>,
    error: Option<String>,
    generation: u64,
    snapshot: PreviewSnapshot,
    last_selected: Option<u64>,
    last_cache: BTreeMap<u64, (String, u32)>,
    last_local_slide: Option<(u64, String, u64, u32)>,
    dirty: bool,
}

impl Default for PreviewService {
    fn default() -> Self {
        Self {
            selected: None,
            selected_slide: None,
            cache: BTreeMap::new(),
            local_slide: None,
            presented: None,
            resource_ready: None,
            error: None,
            generation: 0,
            snapshot: PreviewSnapshot::default(),
            last_selected: None,
            last_cache: BTreeMap::new(),
            last_local_slide: None,
            dirty: true,
        }
    }
}

impl PreviewService {
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn snapshot(&self) -> PreviewSnapshot {
        self.snapshot.clone()
    }

    /// Отменить ещё не исполненные прикладные preview intents. Платформенные
    /// texture/COM/PDF resources освобождаются adapter'ом в ShutdownBarrier.
    pub fn shutdown(&mut self) -> usize {
        let cancelled = usize::from(self.selected.is_some())
            + usize::from(!self.snapshot.sha256.is_empty());
        self.selected = None;
        self.selected_slide = None;
        self.local_slide = None;
        self.presented = None;
        self.resource_ready = None;
        self.cache.clear();
        self.snapshot = PreviewSnapshot::default();
        self.dirty = true;
        cancelled
    }

    pub fn handle(&mut self, command: PreviewCommand) {
        match command {
            PreviewCommand::SelectMaterial(id) => {
                if self.selected != id {
                    self.selected = id;
                    self.selected_slide = None;
                    self.error = None;
                    self.dirty = true;
                }
            }
            PreviewCommand::SelectSlide { item_id, slide } => {
                let slide = slide.max(1);
                if self.selected != Some(item_id)
                    || self.selected_slide != Some((item_id, slide))
                {
                    self.selected = Some(item_id);
                    self.selected_slide = Some((item_id, slide));
                    self.error = None;
                    self.dirty = true;
                }
            }
            PreviewCommand::ObserveCache {
                item_id,
                sha256,
                expected,
            } => {
                self.cache.insert(item_id, (sha256, expected));
                self.dirty = true;
            }
            PreviewCommand::ObserveLocalSlide {
                item_id,
                sha256,
                engine_generation,
                slide,
            } => {
                let accept = self.local_slide.as_ref().is_none_or(
                    |(current_item, _, current_engine, _)| {
                        *current_item != item_id || engine_generation >= *current_engine
                    },
                );
                if accept {
                    let slide = slide.max(1);
                    self.local_slide = Some((
                        item_id,
                        sha256.to_ascii_lowercase(),
                        engine_generation,
                        slide,
                    ));
                    self.selected_slide = Some((item_id, slide));
                    self.dirty = true;
                }
            }
            PreviewCommand::ObservePresented {
                generation,
                sha256,
                slide,
            } => {
                self.presented = Some((generation, sha256.to_ascii_lowercase(), slide));
                self.dirty = true;
            }
            PreviewCommand::ObserveResourceReady {
                generation,
                item_id,
                sha256,
                slide,
            } => {
                if generation == self.generation
                    && self.snapshot.material_id == Some(item_id)
                    && self.snapshot.sha256.eq_ignore_ascii_case(&sha256)
                    && self.snapshot.target_slide.unwrap_or(1) == slide
                {
                    self.resource_ready = Some((item_id, sha256.to_ascii_lowercase(), slide));
                    self.dirty = true;
                }
            }
            PreviewCommand::ReportError {
                generation,
                message,
            } => {
                if generation == self.generation {
                    self.error = Some(message);
                    self.dirty = true;
                }
            }
        }
    }

    /// Пересчитать прикладной target. Вызывается в потоке Runtime до
    /// публикации snapshot, а не из отрисовки окна.
    pub fn update(
        &mut self,
        materials: &MaterialSnapshot,
        show: &ShowSnapshot,
        playback: &PlaybackLifecycleSnapshot,
    ) {
        let mut next = PreviewSnapshot {
            selected_material: self.selected,
            error: self.error.clone(),
            ..PreviewSnapshot::default()
        };
        let mut selected_valid = true;
        if let Some(id) = self.selected {
            if materials.get(id).is_none() {
                selected_valid = false;
            }
        }
        if !selected_valid {
            self.selected = None;
            next.selected_material = None;
        }
        self.cache
            .retain(|id, _| materials.get(*id).is_some());
        if playback.standalone && playback.phase == super::playback::PlaybackPhase::Active {
            if let (Some(item_id), Some(slide)) = (playback.material_id, playback.position.slide) {
                self.local_slide = Some((
                    item_id,
                    playback.material_sha256.to_ascii_lowercase(),
                    playback.generation.0,
                    slide,
                ));
            }
        }

        let active = show.active().filter(|active| !active.material.sha256.is_empty());
        if let Some(active) = active {
            next.mode = PreviewMode::ActiveGroup;
            next.priority = PreviewPriority::ActiveGroup;
            next.sha256 = active.material.sha256.to_ascii_lowercase();
            next.name = active.material.name.clone();
            next.kind = active.kind;
            let material = materials
                .materials
                .iter()
                .find(|material| {
                    material
                        .sha256
                        .as_deref()
                        .is_some_and(|sha| sha.eq_ignore_ascii_case(&active.material.sha256))
                });
            next.material_id = material.map(|material| material.id);
            next.path = material.map(|material| material.src.clone());
            next.cache_ready = material
                .map(|material| material.id)
                .and_then(|id| self.cache.get(&id))
                .is_some_and(|(sha, expected)| {
                    sha.eq_ignore_ascii_case(&active.material.sha256) && *expected > 0
                });
            if active.kind == Some(MaterialKind::Video) {
                // Видео не имеет слайдовой семантики и не создаёт фиктивный
                // PreviewOpen/PPTX/PDF total.
                next.target_slide = None;
                next.ready = material.is_some();
            } else {
                next.target_slide = if active.closing {
                    None
                } else if active.kind == Some(MaterialKind::Image) {
                    Some(1)
                } else {
                    show.playback
                        .operator_observed
                        .and_then(|position| position.slide)
                        .or_else(|| {
                            self.local_slide.as_ref().and_then(|(_, sha, _, slide)| {
                                sha.eq_ignore_ascii_case(&active.material.sha256).then_some(*slide)
                            })
                        })
                        .or(Some(1))
                };
                next.ready = material.is_some() && next.path.as_ref().is_some_and(|path| path.is_file());
            }
            if material.is_none() && active.kind != Some(MaterialKind::Video) {
                next.error = Some(
                    "локальный исходник активной группы недоступен; предпросмотр недоступен"
                        .into(),
                );
            }
        } else if playback.standalone
            && playback.phase != super::playback::PlaybackPhase::Idle
            && !playback.material_sha256.is_empty()
        {
            next.mode = PreviewMode::Standalone;
            next.priority = PreviewPriority::Standalone;
            next.sha256 = playback.material_sha256.to_ascii_lowercase();
            let material = materials.materials.iter().find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(&playback.material_sha256))
            });
            next.material_id = material.map(|material| material.id);
            next.name = material.map(|material| material.name.clone()).unwrap_or_default();
            next.path = material.map(|material| material.src.clone());
            next.kind = playback.kind;
            next.target_slide = if matches!(
                playback.kind,
                Some(MaterialKind::Video | MaterialKind::Audio)
            ) {
                None
            } else if playback.kind == Some(MaterialKind::Pdf) {
                // The standalone PDF stage confirms renders through the playback lease.
                playback.position.slide.or(Some(1))
            } else if playback.kind == Some(MaterialKind::Image) {
                Some(1)
            } else {
                self.local_slide
                    .as_ref()
                    .filter(|(item_id, sha, engine, _)| {
                        material.is_some_and(|material| material.id == *item_id)
                            && sha.eq_ignore_ascii_case(&playback.material_sha256)
                            && *engine == playback.generation.0
                    })
                    .map(|(_, _, _, slide)| *slide)
                    .or(Some(1))
            };
            next.cache_ready = material
                .map(|material| material.id)
                .and_then(|id| self.cache.get(&id))
                .is_some_and(|(sha, expected)| {
                    sha.eq_ignore_ascii_case(&playback.material_sha256) && *expected > 0
                });
            next.ready = material.is_some() && next.path.as_ref().is_some_and(|path| path.is_file());
        } else if let Some(id) = self.selected {
            if let Some(material) = materials.get(id) {
                next.mode = PreviewMode::Selected;
                next.priority = PreviewPriority::Selected;
                next.material_id = Some(id);
                next.sha256 = material.sha256.clone().unwrap_or_default();
                next.name = material.name.clone();
                next.path = Some(material.src.clone());
                next.kind = Some(material.kind);
                next.target_slide = if material.kind == MaterialKind::Image {
                    Some(1)
                } else if let Some((slide_item, slide)) = self.selected_slide {
                    (slide_item == id).then_some(slide)
                } else {
                    self.local_slide
                        .as_ref()
                        .filter(|(item_id, sha, engine, _)| {
                            *item_id == id
                                && !sha.is_empty()
                                && material
                                    .sha256
                                    .as_deref()
                                    .is_some_and(|current| current.eq_ignore_ascii_case(sha))
                                && (!playback.standalone
                                    || *engine == playback.generation.0)
                        })
                        .map(|(_, _, _, slide)| *slide)
                };
                if let Some(pages) = u32::try_from(material.pages).ok().filter(|pages| *pages > 0) {
                    next.target_slide = next.target_slide.map(|slide| slide.min(pages));
                }
                next.cache_ready = self
                    .cache
                    .get(&id)
                    .is_some_and(|(sha, expected)| {
                        *expected > 0
                            && material
                                .sha256
                                .as_deref()
                                .is_none_or(|current| current.eq_ignore_ascii_case(sha))
                    });
                next.ready =
                    material.sha256.is_some() && material.src.is_file();
            }
        }

        next.resource_ready = self.resource_ready.as_ref().is_some_and(|(item_id, sha, slide)| {
            next.material_id == Some(*item_id)
                && next.sha256.eq_ignore_ascii_case(sha)
                && next.target_slide.unwrap_or(1) == *slide
        });
        next.generation = self.generation;
        next.presented = self.presented.as_ref().is_some_and(|(generation, sha, slide)| {
            *generation == next.generation
                && sha.eq_ignore_ascii_case(&next.sha256)
                && *slide == next.target_slide
        });
        next.thumbnails = thumbnail_plan(materials, next.mode, next.material_id, self.selected);
        next.revision = self.snapshot.revision.saturating_add(1);
        let changed = next.mode != self.snapshot.mode
            || next.priority != self.snapshot.priority
            || next.material_id != self.snapshot.material_id
            || !next.sha256.eq_ignore_ascii_case(&self.snapshot.sha256)
            || next.target_slide != self.snapshot.target_slide
            || next.selected_material != self.snapshot.selected_material
            || next.ready != self.snapshot.ready
            || next.resource_ready != self.snapshot.resource_ready
            || next.cache_ready != self.snapshot.cache_ready
            || next.thumbnails != self.snapshot.thumbnails
            || next.error != self.snapshot.error;
        if changed
            || self.selected != self.last_selected
            || self.cache != self.last_cache
            || self.local_slide != self.last_local_slide
        {
            self.generation = self.generation.wrapping_add(1).max(1);
            self.last_selected = self.selected;
            self.last_cache = self.cache.clone();
            self.last_local_slide = self.local_slide.clone();
            self.dirty = true;
        }
        next.generation = self.generation;
        if next.presented != self.snapshot.presented {
            // Presentation observation не меняет resource identity и не
            // запускает повторную загрузку того же изображения.
            self.dirty = true;
        }
        self.snapshot = next;
    }
}

fn thumbnail_expected(kind: MaterialKind, pages: usize) -> u32 {
    match kind {
        MaterialKind::PowerPoint | MaterialKind::Pdf => {
            u32::try_from(pages).unwrap_or(u32::MAX).max(1)
        }
        MaterialKind::Video | MaterialKind::Image => 1,
        MaterialKind::Audio => 0,
    }
}

fn thumbnail_plan(
    materials: &MaterialSnapshot,
    _mode: PreviewMode,
    active: Option<u64>,
    selected: Option<u64>,
) -> Vec<ThumbnailNeed> {
    let priority_for = |id: u64| -> PreviewPriority {
        if active == Some(id) {
            return PreviewPriority::ActiveGroup;
        }
        if selected == Some(id) {
            return PreviewPriority::Selected;
        }
        PreviewPriority::Idle
    };
    let mut plan: Vec<ThumbnailNeed> = materials
        .materials
        .iter()
        .filter(|material| material.ready())
        .filter_map(|material| {
            let expected = thumbnail_expected(material.kind, material.pages);
            (expected > 0).then(|| ThumbnailNeed {
                item_id: material.id,
                name: material.name.clone(),
                path: material.src.clone(),
                kind: material.kind,
                sha256: material.sha256.clone(),
                expected,
                priority: priority_for(material.id),
            })
        })
        .collect();
    plan.sort_by_key(|need| {
        let rank = match need.priority {
            PreviewPriority::ActiveGroup => 0,
            PreviewPriority::Standalone => 1,
            PreviewPriority::Selected => 2,
            PreviewPriority::Idle => 3,
        };
        (rank, need.item_id)
    });
    plan
}

#[test]
fn standalone_pdf_tracks_confirmed_page() {
    let mut preview = PreviewService::default();
    let mut playback = PlaybackLifecycleSnapshot {
        standalone: true,
        phase: super::playback::PlaybackPhase::Active,
        kind: Some(MaterialKind::Pdf),
        material_sha256: "a".repeat(64),
        ..Default::default()
    };
    let mut generation = 0;
    for page in [1, 2, 3, 2, 1] {
        playback.position.slide = Some(page);
        preview.update(&MaterialSnapshot::default(), &ShowSnapshot::default(), &playback);
        let snapshot = preview.snapshot();
        assert_eq!(snapshot.target_slide, Some(page));
        assert!(snapshot.generation > generation);
        generation = snapshot.generation;
    }
}


#[test]
fn selected_static_slide_updates_target_and_rejects_stale_readiness() {
    let material = crate::material_snapshot::MaterialView {
        id: 7,
        revision: 1,
        name: "deck.pptx".into(),
        kind: MaterialKind::PowerPoint,
        src: std::env::current_exe().unwrap(),
        pdf: None,
        pages: 5,
        status: crate::material_snapshot::PreparationStatus::Ready,
        slides: None,
        repeat: false,
        linked: Vec::new(),
        sha256: Some("a".repeat(64)),
        size: Some(1),
        hash_generation: 1,
        native_ready: true,
        raster_ready: false,
        raster_slides: 0,
        transfer: crate::material_snapshot::TransferStatus::Ready,
        transfer_progress: 100,
        transfer_error: None,
        agents: BTreeMap::new(),
        readiness_generation: 1,
    };
    let materials = MaterialSnapshot {
        materials: std::sync::Arc::new(vec![material]),
        ..Default::default()
    };
    let playback = PlaybackLifecycleSnapshot::default();
    let show = ShowSnapshot::default();
    let mut preview = PreviewService::default();
    let mut previous_generation = 0;
    for slide in [1, 3, 2] {
        preview.handle(PreviewCommand::SelectSlide { item_id: 7, slide });
        preview.update(&materials, &show, &playback);
        let snapshot = preview.snapshot();
        assert_eq!(snapshot.material_id, Some(7));
        assert_eq!(snapshot.target_slide, Some(slide));
        assert!(snapshot.generation > previous_generation);
        previous_generation = snapshot.generation;
    }
    preview.handle(PreviewCommand::ObserveResourceReady {
        generation: previous_generation - 1,
        item_id: 7,
        sha256: "a".repeat(64),
        slide: 1,
    });
    preview.update(&materials, &show, &playback);
    assert!(!preview.snapshot().resource_ready);
    preview.handle(PreviewCommand::ObserveResourceReady {
        generation: previous_generation,
        item_id: 7,
        sha256: "a".repeat(64),
        slide: 2,
    });
    preview.update(&materials, &show, &playback);
    assert!(preview.snapshot().resource_ready);
}

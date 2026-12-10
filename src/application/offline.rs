//! Application-owned offline export request/plan and independent Agent import
//! lifecycle. Длительные ZIP-операции исполняются существующими worker'ами:
//! Controller export запускается GUI/platform adapter по плану Runtime, Agent
//! import использует существующий `offline::ImportJob` без Controller Runtime.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::fleet::offline;

use super::material_snapshot::MaterialSnapshot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OfflineExportMaterial {
    pub(crate) item_id: u64,
    pub(crate) name: String,
    pub(crate) path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OfflineExportPlan {
    pub(crate) generation: u64,
    pub(crate) destination: PathBuf,
    pub(crate) materials: Vec<OfflineExportMaterial>,
    pub(crate) raster_ids: Vec<u64>,
    pub(crate) include_original: bool,
    pub(crate) include_raster: bool,
    pub(crate) warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum OfflineExportState {
    #[default]
    Idle,
    Planned,
    WaitingForRaster,
    ReadyToExport,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OfflineExportProgress {
    pub(crate) phase: String,
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) bytes: u64,
    pub(crate) message: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OfflineExportSummary {
    pub(crate) path: PathBuf,
    pub(crate) bytes: u64,
    pub(crate) materials: usize,
    pub(crate) objects: usize,
    pub(crate) raster_slides: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OfflineExportSnapshot {
    pub(crate) revision: u64,
    pub(crate) generation: u64,
    pub(crate) state: OfflineExportState,
    pub(crate) plan: Option<OfflineExportPlan>,
    pub(crate) progress: Option<OfflineExportProgress>,
    pub(crate) summary: Option<OfflineExportSummary>,
    pub(crate) warnings: Vec<String>,
    pub(crate) error: Option<String>,
    pub(crate) shutdown_cancelled_before_start: bool,
    pub(crate) cancel_requested: bool,
    pub(crate) cancelled_before_start: bool,
    pub(crate) raster_pending: Vec<u64>,
    pub(crate) raster_current: Option<u64>,
    pub(crate) raster_ready: usize,
    pub(crate) raster_total: usize,
}

#[derive(Clone, Debug)]
pub(crate) enum OfflineExportCommand {
    Export {
        destination: PathBuf,
        selected: Vec<u64>,
        include_original: bool,
        include_raster: bool,
    },
    /// Платформенный анализ PPTX: внешние зависимости.
    ObserveAnalysis {
        item_id: u64,
        external: usize,
        pending: bool,
    },
    Started {
        generation: u64,
    },
    Progress {
        generation: u64,
        phase: String,
        done: usize,
        total: usize,
        bytes: u64,
        message: String,
    },
    Finished {
        generation: u64,
        result: Result<offline::ExportSummary, String>,
    },
    /// Платформенный adapter подготовил PNG-набор конкретного материала.
    RasterReady {
        generation: u64,
        item_id: u64,
    },
    Cancel {
        generation: Option<u64>,
    },
}

pub(crate) struct OfflineExportService {
    analysis: BTreeMap<u64, (usize, bool)>,
    snapshot: OfflineExportSnapshot,
    dirty: bool,
}

impl Default for OfflineExportService {
    fn default() -> Self {
        Self {
            analysis: BTreeMap::new(),
            snapshot: OfflineExportSnapshot::default(),
            dirty: true,
        }
    }
}

impl OfflineExportService {
    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn snapshot(&self) -> OfflineExportSnapshot {
        self.snapshot.clone()
    }

    /// Runtime не владеет ZIP worker'ом, но обязан сохранить terminal state:
    /// запланированный/выполняемый export при shutdown становится Cancelled,
    /// а не «успешно завершённым».
    pub(crate) fn shutdown(&mut self) -> OfflineExportState {
        let state = self.snapshot.state;
        if matches!(
            state,
            OfflineExportState::Planned
                | OfflineExportState::WaitingForRaster
                | OfflineExportState::ReadyToExport
                | OfflineExportState::Running
        ) {
            self.snapshot.cancel_requested = true;
            self.snapshot.state = OfflineExportState::Cancelled;
            self.snapshot.raster_current = None;
            // Для уже выполняющегося ZIP worker shutdown лишь запрашивает
            // отмену; доказательством завершения это не является.
            if state == OfflineExportState::Planned
                || state == OfflineExportState::WaitingForRaster
            {
                self.snapshot.shutdown_cancelled_before_start = true;
                self.snapshot.cancelled_before_start = true;
            }
            self.dirty = true;
        }
        self.snapshot.state
    }

    pub(crate) fn handle(
        &mut self,
        command: OfflineExportCommand,
        materials: &MaterialSnapshot,
    ) {
        match command {
            OfflineExportCommand::Export {
                destination,
                selected,
                include_original,
                include_raster,
            } => {
                if matches!(
                    self.snapshot.state,
                    OfflineExportState::Planned
                        | OfflineExportState::WaitingForRaster
                        | OfflineExportState::ReadyToExport
                        | OfflineExportState::Running
                ) {
                    self.snapshot.error =
                        Some("предыдущий экспорт ещё не завершён".into());
                    self.dirty = true;
                    return;
                }
                self.snapshot.error = None;
                self.snapshot.summary = None;
                self.snapshot.progress = None;
                self.snapshot.plan = None;
                self.snapshot.cancel_requested = false;
                self.snapshot.cancelled_before_start = false;
                self.snapshot.shutdown_cancelled_before_start = false;
                self.snapshot.raster_pending.clear();
                self.snapshot.raster_current = None;
                self.snapshot.raster_ready = 0;
                self.snapshot.raster_total = 0;
                if include_raster && !include_original {
                    self.snapshot.state = OfflineExportState::Failed;
                    self.snapshot.error =
                        Some("Raster-слайды экспортируются вместе с оригиналами".into());
                    self.dirty = true;
                    return;
                }
                let destination = if destination
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(offline::PACK_EXTENSION))
                {
                    destination
                } else {
                    destination.with_extension(offline::PACK_EXTENSION)
                };
                let selected: std::collections::BTreeSet<u64> = selected.into_iter().collect();
                let mut export_materials = Vec::new();
                let mut raster_ids = Vec::new();
                let mut warnings = Vec::new();
                for material in materials.materials.iter() {
                    if !selected.contains(&material.id) {
                        continue;
                    }
                    if include_original && material.kind.has_remote_runtime() {
                        export_materials.push(OfflineExportMaterial {
                            item_id: material.id,
                            name: material.name.clone(),
                            path: material.src.clone(),
                        });
                    }
                    if include_raster && material.kind == crate::core::material::MaterialKind::PowerPoint
                    {
                        raster_ids.push(material.id);
                    }
                    if material.kind == crate::core::material::MaterialKind::PowerPoint {
                        let mut external = material.linked.len();
                        let analysis_pending;
                        match self.analysis.get(&material.id) {
                            Some((count, pending)) => {
                                external = external.saturating_add(*count);
                                analysis_pending = *pending;
                            }
                            None => analysis_pending = true,
                        }
                        if external > 0 {
                            warnings.push(format!(
                                "{}: внешних зависимостей — {external}; перенос ссылки на другой компьютер не гарантируется",
                                material.name
                            ));
                        }
                        if analysis_pending {
                            warnings.push(format!(
                                "{}: анализ PPTX ещё не завершён, внешние зависимости могут быть не учтены",
                                material.name
                            ));
                        }
                    }
                }
                if export_materials.is_empty() && raster_ids.is_empty() {
                    self.snapshot.state = OfflineExportState::Failed;
                    self.snapshot.error = Some("не выбраны поддерживаемые материалы".into());
                    self.dirty = true;
                    return;
                }
                self.snapshot.generation = self.snapshot.generation.wrapping_add(1).max(1);
                self.snapshot.raster_total = raster_ids.len();
                self.snapshot.raster_pending = raster_ids.clone();
                self.snapshot.raster_current = self.snapshot.raster_pending.first().copied();
                self.snapshot.plan = Some(OfflineExportPlan {
                    generation: self.snapshot.generation,
                    destination,
                    materials: export_materials,
                    raster_ids,
                    include_original,
                    include_raster,
                    warnings: warnings.clone(),
                });
                self.snapshot.warnings = warnings;
                self.snapshot.state = OfflineExportState::Planned;
                self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                self.dirty = true;
            }
            OfflineExportCommand::ObserveAnalysis {
                item_id,
                external,
                pending,
            } => {
                self.analysis.insert(item_id, (external, pending));
            }
            OfflineExportCommand::Started { generation } => {
                if generation == self.snapshot.generation && !self.snapshot.cancel_requested {
                    if self.snapshot.state == OfflineExportState::Planned {
                        self.snapshot.state = if self.snapshot.raster_pending.is_empty() {
                            OfflineExportState::Running
                        } else {
                            OfflineExportState::WaitingForRaster
                        };
                        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                        self.dirty = true;
                    } else if self.snapshot.state == OfflineExportState::ReadyToExport {
                        self.snapshot.state = OfflineExportState::Running;
                        self.snapshot.raster_current = None;
                        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                        self.dirty = true;
                    }
                }
            }
            OfflineExportCommand::RasterReady { generation, item_id } => {
                if generation == self.snapshot.generation
                    && self.snapshot.state == OfflineExportState::WaitingForRaster
                    && self.snapshot.raster_current == Some(item_id)
                    && !self.snapshot.cancel_requested
                {
                    self.snapshot.raster_pending.retain(|id| *id != item_id);
                    self.snapshot.raster_ready = self.snapshot.raster_ready.saturating_add(1);
                    self.snapshot.raster_current =
                        self.snapshot.raster_pending.first().copied();
                    self.snapshot.state = if self.snapshot.raster_pending.is_empty() {
                        OfflineExportState::ReadyToExport
                    } else {
                        OfflineExportState::WaitingForRaster
                    };
                    self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                    self.dirty = true;
                }
            }
            OfflineExportCommand::Progress {
                generation,
                phase,
                done,
                total,
                bytes,
                message,
            } => {
                if generation == self.snapshot.generation
                    && !self.snapshot.cancel_requested
                    && !matches!(
                        self.snapshot.state,
                        OfflineExportState::Done
                            | OfflineExportState::Failed
                            | OfflineExportState::Cancelled
                    )
                {
                    self.snapshot.progress = Some(OfflineExportProgress {
                        phase,
                        done,
                        total,
                        bytes,
                        message,
                    });
                    self.snapshot.state = OfflineExportState::Running;
                    self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                    self.dirty = true;
                }
            }
            OfflineExportCommand::Finished { generation, result } => {
                if generation != self.snapshot.generation {
                    return;
                }
                if matches!(
                    self.snapshot.state,
                    OfflineExportState::Done | OfflineExportState::Failed
                ) {
                    // Duplicate/late terminal result не переписывает исход.
                    return;
                }
                match result {
                    Ok(summary) => {
                        // Успешный файл мог быть завершён до применения Cancel;
                        // это подтверждённый Done, а не отмена.
                        self.snapshot.summary = Some(OfflineExportSummary {
                            path: summary.path,
                            bytes: summary.bytes,
                            materials: summary.materials,
                            objects: summary.objects,
                            raster_slides: summary.raster_slides,
                        });
                        self.snapshot.warnings = summary.warnings;
                        self.snapshot.state = OfflineExportState::Done;
                        self.snapshot.error = None;
                        self.snapshot.raster_current = None;
                    }
                    Err(error) => {
                        if !self.snapshot.cancel_requested {
                            self.snapshot.state = OfflineExportState::Failed;
                        }
                        self.snapshot.raster_current = None;
                        self.snapshot.error = Some(error);
                    }
                }
                self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                self.dirty = true;
            }
            OfflineExportCommand::Cancel { generation } => {
                if generation.is_none_or(|generation| generation == self.snapshot.generation)
                    && !matches!(
                        self.snapshot.state,
                        OfflineExportState::Done | OfflineExportState::Failed
                    )
                {
                    self.snapshot.cancel_requested = true;
                    if matches!(
                        self.snapshot.state,
                        OfflineExportState::Planned | OfflineExportState::WaitingForRaster
                    ) {
                        self.snapshot.cancelled_before_start = true;
                    }
                    self.snapshot.raster_current = None;
                    self.snapshot.state = OfflineExportState::Cancelled;
                    self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                    self.dirty = true;
                }
            }
        }
    }
}

/// Независимый Agent import service. Не требует Controller Runtime и не
/// создаёт второй SharedCache: используется переданный существующий cache.
pub(crate) struct OfflineImportService {
    job: Option<offline::ImportJob>,
    snapshot: OfflineImportSnapshot,
    dirty: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OfflineImportSnapshot {
    pub(crate) revision: u64,
    pub(crate) running: bool,
    pub(crate) progress: Option<offline::ImportProgress>,
    pub(crate) summary: Option<offline::ImportSummary>,
    pub(crate) error: Option<String>,
    pub(crate) shutdown_requested: bool,
}

impl Default for OfflineImportService {
    fn default() -> Self {
        Self {
            job: None,
            snapshot: OfflineImportSnapshot::default(),
            dirty: true,
        }
    }
}

impl OfflineImportService {
    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn snapshot(&self) -> OfflineImportSnapshot {
        self.snapshot.clone()
    }

    pub(crate) fn start(
        &mut self,
        cache: crate::fleet::transfer::SharedCache,
        paths: Vec<PathBuf>,
    ) -> bool {
        if self.job.is_some() {
            self.snapshot.error = Some("импорт уже выполняется".into());
            self.dirty = true;
            return false;
        }
        self.snapshot.progress = None;
        self.snapshot.summary = None;
        self.snapshot.error = None;
        self.snapshot.running = true;
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.job = Some(offline::start_import(cache, paths));
        self.dirty = true;
        true
    }

    pub(crate) fn poll(&mut self) {
        let Some(job) = self.job.as_ref() else { return };
        loop {
            match job.rx.try_recv() {
                Ok(offline::ImportEvent::Progress(progress)) => {
                    self.snapshot.progress = Some(progress);
                    self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                    self.dirty = true;
                }
                Ok(offline::ImportEvent::Finished(summary)) => {
                    self.snapshot.summary = Some(summary);
                    self.snapshot.running = false;
                    self.job = None;
                    self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                    self.dirty = true;
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.snapshot.error =
                        Some("import worker завершился без terminal result".into());
                    self.snapshot.running = false;
                    self.job = None;
                    self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                    self.dirty = true;
                    break;
                }
            }
        }
    }

    pub(crate) fn cancel(&mut self, reason: &str) {
        if let Some(job) = self.job.as_ref() {
            job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        self.snapshot.error = Some(reason.into());
        self.snapshot.running = false;
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.dirty = true;
    }

    /// Неблокирующий ShutdownBarrier: Stop posted, но подтверждение — только
    /// `done_flag`.
    pub(crate) fn request_stop(&mut self, reason: &str) {
        if let Some(job) = self.job.as_ref() {
            job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        self.snapshot.shutdown_requested = true;
        self.snapshot.error = Some(reason.into());
        self.dirty = true;
    }

    pub(crate) fn done_flag(&self) -> Option<Arc<std::sync::atomic::AtomicBool>> {
        self.job.as_ref().map(|job| job.done.clone())
    }

    pub(crate) fn is_running(&self) -> bool {
        self.job.is_some()
    }

    /// Shutdown: stop posted + bounded wait, но timeout не выдаётся за
    /// подтверждённое освобождение.
    pub(crate) fn shutdown(&mut self, timeout: Duration) -> bool {
        let Some(job) = self.job.take() else {
            self.snapshot.shutdown_requested = true;
            return false;
        };
        job.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        let deadline = std::time::Instant::now() + timeout;
        while !job.done.load(std::sync::atomic::Ordering::SeqCst)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        let confirmed = job.done.load(std::sync::atomic::Ordering::SeqCst);
        self.snapshot.shutdown_requested = true;
        if !confirmed {
            self.snapshot.error = Some("import worker не подтвердил остановку".into());
        }
        self.dirty = true;
        confirmed
    }
}

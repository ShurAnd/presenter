//! Offline export execution host for the Tauri Controller.
//!
//! Application `OfflineExportService` owns the request/plan/lifecycle. This host
//! is the platform adapter that executes the existing ZIP worker, feeds
//! Progress/Finished, and drives the existing RasterPreparation through
//! `RasterCommand::PrepareItem` while WaitingForRaster. It does not create a
//! second plan or a second Raster pipeline.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use presentator_application::commands::AppCommand;
use presentator_application::offline::{
    OfflineExportCommand, OfflineExportPlan, OfflineExportState,
};
use presentator_application::raster::RasterCommand;
use presentator_application::runtime::ApplicationHandle;
use presentator_fleet::offline;
use presentator_fleet::raster::RasterSlideMetadata;

const TICK: Duration = Duration::from_millis(100);
const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub struct ReadyRasterSet {
    pub sha256: String,
    pub profile: String,
    pub export_version: u32,
    pub total_slides: u32,
    pub slides: Vec<(RasterSlideMetadata, PathBuf)>,
}

pub type RasterReadyMap = Arc<Mutex<BTreeMap<u64, ReadyRasterSet>>>;

pub struct OfflineHost {
    stop: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl OfflineHost {
    pub fn start(handle: Arc<ApplicationHandle>, ready: RasterReadyMap) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let join = std::thread::Builder::new()
            .name("tauri-offline-host".into())
            .spawn(move || {
                let mut state = HostState::default();
                while !thread_stop.load(Ordering::SeqCst) {
                    state.tick(&handle, &ready);
                    std::thread::sleep(TICK);
                }
                state.shutdown(&handle);
            })
            .map_err(|error| format!("offline host thread: {error}"))?;
        Ok(Self {
            stop,
            join: Some(join),
        })
    }

    pub fn stop(&mut self) -> bool {
        self.stop.store(true, Ordering::SeqCst);
        self.join
            .take()
            .is_none_or(|join| join.join().is_ok())
    }
}

impl Drop for OfflineHost {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Default)]
struct HostState {
    generation: u64,
    plan: Option<OfflineExportPlan>,
    raster_sets: Vec<offline::ExportRasterSet>,
    raster_done: BTreeSet<u64>,
    requested_raster: Option<u64>,
    pending_raster_ready: Option<u64>,
    started_sent: bool,
    job: Option<offline::ExportJob>,
    job_launched: bool,
    pending_progress: Option<OfflineExportCommand>,
    pending_terminal: Option<(u64, Result<offline::ExportSummary, String>)>,
    active: bool,
}

impl HostState {
    fn reset(&mut self, generation: u64) {
        self.generation = generation;        self.plan = None;
        self.raster_sets.clear();
        self.raster_done.clear();
        self.requested_raster = None;
        self.pending_raster_ready = None;
        self.started_sent = false;
        self.job = None;
        self.job_launched = false;
        self.pending_progress = None;
        self.pending_terminal = None;
        self.active = true;
        presentator_diagnostics::jlog!("[TauriOffline] PLAN gen={generation}");
    }

    fn tick(&mut self, handle: &ApplicationHandle, ready: &RasterReadyMap) {
        let snapshot = handle.snapshot();
        let export = snapshot.offline_export.clone();
        if export.generation != 0 && export.generation != self.generation {
            self.reset(export.generation);
        }
        if !self.active {
            return;
        }
        if export.cancel_requested || export.state == OfflineExportState::Cancelled {
            self.cancel();
        }
        if let Some(item_id) = self.pending_raster_ready {
            if self.submit(
                handle,
                OfflineExportCommand::RasterReady {
                    generation: self.generation,
                    item_id,
                },
            ) {
                self.pending_raster_ready = None;
            }
        }
        match export.state {
            OfflineExportState::Planned => {
                if self.plan.is_none() {
                    self.plan = export.plan.clone();
                }
                if !self.started_sent
                    && self.submit(handle, OfflineExportCommand::Started {
                        generation: self.generation,
                    })
                {
                    self.started_sent = true;
                }
            }
            OfflineExportState::WaitingForRaster | OfflineExportState::ReadyToExport => {
                if self.plan.is_none() {
                    self.plan = export.plan.clone();
                }
                if !self.started_sent
                    && self.submit(handle, OfflineExportCommand::Started {
                        generation: self.generation,
                    })
                {
                    self.started_sent = true;
                }
                if let Some(item_id) = export.raster_current {
                    self.prepare_raster(handle, item_id);
                    self.take_ready_raster(handle, ready, item_id);
                } else if self.requested_raster.is_some() {
                    // OfflineExportService назначил следующий материал.
                    self.requested_raster = None;
                }
                if export.state == OfflineExportState::ReadyToExport {
                    // ReadyToExport -> Running требует отдельного Started,
                    // даже если первый Started уже перевёл план в WaitingForRaster.
                    let _ = self.submit(
                        handle,
                        OfflineExportCommand::Started {
                            generation: self.generation,
                        },
                    );
                }
            }
            OfflineExportState::Running => {}
            OfflineExportState::Idle => {
                if self.job.is_none() {
                    self.active = false;
                }
            }
            OfflineExportState::Done
            | OfflineExportState::Failed
            | OfflineExportState::Cancelled => {
                if self.job.is_some() {
                    self.cancel();
                }
            }
        }
        if export.state == OfflineExportState::Running && !self.job_launched {
            self.start_job();
        }
        self.drain_job(handle);
        self.flush(handle);
    }

    fn prepare_raster(&mut self, handle: &ApplicationHandle, item_id: u64) {
        if self.requested_raster == Some(item_id) || self.raster_done.contains(&item_id) {
            return;
        }
        if let Err(error) = handle.try_submit(AppCommand::Raster(RasterCommand::PrepareItem(
            item_id,
        ))) {
            presentator_diagnostics::jlog!(
                "[TauriOffline] Raster PrepareItem busy: {}",
                error.message
            );
            return;
        }
        self.requested_raster = Some(item_id);
        presentator_diagnostics::jlog!("[TauriOffline] RASTER_REQUEST item={item_id}");
    }

    fn take_ready_raster(
        &mut self,
        handle: &ApplicationHandle,
        ready: &RasterReadyMap,
        item_id: u64,
    ) {
        let Some(plan) = self.plan.as_ref() else { return };
        if !plan.materials.iter().any(|material| material.item_id == item_id) {
            return;
        }
        let expected_sha = handle
            .snapshot()
            .materials
            .get(item_id)
            .and_then(|material| material.sha256.clone())
            .unwrap_or_default();
        let entry = ready
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&item_id);
        let Some(entry) = entry else { return };
        if !expected_sha.is_empty() && !entry.sha256.eq_ignore_ascii_case(&expected_sha) {
            return;
        }
        if self.raster_done.contains(&item_id) {
            return;
        }
        self.raster_sets.push(offline::ExportRasterSet {
            profile: entry.profile,
            export_version: entry.export_version,
            total_slides: entry.total_slides,
            slides: entry.slides,
        });
        self.raster_done.insert(item_id);
        self.requested_raster = None;
        if !self.submit(
            handle,
            OfflineExportCommand::RasterReady {
                generation: self.generation,
                item_id,
            },
        ) {
            self.pending_raster_ready = Some(item_id);
        }
    }

    fn start_job(&mut self) {
        let Some(plan) = self.plan.as_ref() else { return };
        let materials = plan
            .materials
            .iter()
            .map(|material| offline::ExportMaterial {
                name: material.name.clone(),
                path: material.path.clone(),
            })
            .collect();
        let request = offline::ExportRequest {
            materials,
            raster: std::mem::take(&mut self.raster_sets),
            warnings: plan.warnings.clone(),
        };
        self.job = Some(offline::start_export(plan.destination.clone(), request));
        self.job_launched = true;
    }

    fn drain_job(&mut self, _handle: &ApplicationHandle) {
        let mut finished = None;
        if let Some(job) = self.job.as_ref() {
            loop {
                match job.rx.try_recv() {
                    Ok(offline::ExportEvent::Progress(progress)) => {
                        self.pending_progress = Some(OfflineExportCommand::Progress {
                            generation: self.generation,
                            phase: progress.phase.label().into(),
                            done: progress.done,
                            total: progress.total,
                            bytes: progress.bytes,
                            message: progress.message,
                        });
                    }
                    Ok(offline::ExportEvent::Finished(result)) => {
                        finished = Some(result);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        finished = Some(Err("export worker завершился без результата".into()));
                        break;
                    }
                }
            }
        }
        if let Some(result) = finished {
            self.job = None;
            self.pending_terminal = Some((self.generation, result));
        }
    }

    fn submit(&mut self, handle: &ApplicationHandle, command: OfflineExportCommand) -> bool {
        match handle.try_submit(AppCommand::OfflineExport(command)) {
            Ok(_) => true,
            Err(error) => {
                if error.code != "runtime_busy" {
                    presentator_diagnostics::jlog!(
                        "[TauriOffline] submit failed: {}",
                        error.message
                    );
                }
                false
            }
        }
    }

    fn flush(&mut self, handle: &ApplicationHandle) {
        if let Some((generation, result)) = self.pending_terminal.clone() {
            let command = OfflineExportCommand::Finished {
                generation,
                result,
            };
            if self.submit(handle, command) {
                self.pending_terminal = None;
                self.pending_progress = None;
                return;
            }
        }
        if let Some(progress) = self.pending_progress.take() {
            if !self.submit(handle, progress.clone()) {
                self.pending_progress = Some(progress);
            }
        }
    }

    fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        self.job_launched = true;
        self.pending_progress = None;
    }

    fn shutdown(&mut self, handle: &ApplicationHandle) {
        let _ = handle.try_submit(AppCommand::OfflineExport(
            OfflineExportCommand::Cancel {
                generation: Some(self.generation),
            },
        ));
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::SeqCst);
            let deadline = Instant::now() + SHUTDOWN_WAIT;
            while !job.done.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        self.pending_terminal = None;
        self.pending_progress = None;
    }
}

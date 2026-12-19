//! Прикладной владелец Fleet-синхронизации материалов.
//!
//! Runtime владеет lifecycle sync handle, desired set материала+аудио,
//! поколениями публикации, transfer policy, progress, retry/cancel,
//! readiness и session identity. GUI отправляет только намерения и читает
//! опубликованный snapshot; самостоятельно определять готовность участника к
//! запуску группы он не должен.
//!
//! Транспорт (`fleet::sync`) не переписан: используется существующий worker.
//! Fleet Protocol 4 не меняется; поколения — внутренний контракт worker'а.

use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};

use presentator_fleet::sync;

use super::material_runtime::{MaterialCommand, MaterialSyncSource};
use super::material_snapshot::{AgentReadiness, TransferStatus};

#[derive(Clone, Debug)]
pub enum SyncCommand {
    Start {
        max_parallel: u8,
        rate_mbit: u32,
    },
    Stop,
    Retry,
    SetNetworkLimits {
        max_parallel: u8,
        rate_mbit: u32,
    },
    RecheckRaster {
        agent_id: String,
        material_key: String,
        profile: String,
        export_version: u32,
        slide: u32,
    },
}

/// Read-only прикладной снимок синхронизации. Содержит только data-структуры
/// worker'а: sender, поток и кэш принадлежат runtime.
#[derive(Clone, Debug, Default)]
pub struct SyncSnapshot {
    pub active: bool,
    pub revision: u64,
    /// Поколение Controller, к которому привязан текущий handle.
    pub controller_generation: u64,
    /// Поколение, для которого предназначен worker; `None` — свежий worker
    /// ещё не привязан к Attach.
    pub worker_generation: Option<u64>,
    pub lifecycle: SyncLifecycle,
    pub desired: Vec<MaterialSyncSource>,
    pub snapshot: Option<sync::Snapshot>,
    pub last_error: Option<String>,
    pub stop_posted: bool,
    pub stop_confirmed: bool,
    pub observations: u64,
}

impl SyncSnapshot {
    /// Принадлежит ли отчёт поколению текущего desired set. Иначе результат
    /// старого запроса нельзя считать актуальным.
    pub fn generation_matches(&self, key: &str) -> bool {
        let Some(desired) = self.desired.iter().find(|material| material.key == key) else {
            return false;
        };
        self.snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.materials.get(key))
            .is_some_and(|status| status.generation == desired.generation)
    }

    /// SHA материала только при совпадении поколения публикации.
    pub fn material_file(&self, key: &str) -> Option<&presentator_fleet::protocol::FileMeta> {
        if !self.generation_matches(key) {
            return None;
        }
        self.snapshot.as_ref()?.materials.get(key)?.file.as_ref()
    }

    pub fn agent_ready(&self, key: &str, agent_id: &str) -> bool {
        if !self.generation_matches(key) {
            return false;
        }
        self.snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.materials.get(key))
            .and_then(|status| status.agents.get(agent_id))
            .is_some_and(|agent| agent.ready)
    }

    pub fn raster_slide(
        &self,
        material_key: &str,
        presentation_sha256: &str,
        profile: &str,
        export_version: u32,
        agent_id: &str,
        slide: u32,
    ) -> Option<&sync::RasterSlideTransferState> {
        self.snapshot.as_ref()?.raster_slide_checked(
            material_key,
            presentation_sha256,
            profile,
            export_version,
            agent_id,
            slide,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncLifecycle {
    #[default]
    NeverStarted,
    Running,
    StopPending,
    ConfirmedStopped,
    Unconfirmed,
}

impl SyncLifecycle {
    pub fn label(self) -> &'static str {
        match self {
            Self::NeverStarted => "never-started",
            Self::Running => "running",
            Self::StopPending => "stop-pending",
            Self::ConfirmedStopped => "confirmed-stopped",
            Self::Unconfirmed => "unconfirmed",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SyncShutdownReport {
    pub was_active: bool,
    pub desired_materials: usize,
    pub stop_posted: bool,
    /// Фактическое состояние worker'а. Отсутствие handle не является
    /// подтверждённой остановкой.
    pub lifecycle: SyncLifecycle,
    /// Worker подтвердил фактический выход. Stop posted сам по себе этого не
    /// доказывает.
    pub release_confirmed: bool,
    /// Сколько передач было активно/незавершено на момент остановки.
    pub active_transfers: usize,
    pub last_error: Option<String>,
}

pub struct SyncService {
    handle: Option<sync::Handle>,
    /// Controller generation, для которого предназначен текущий worker.
    /// `None` — свежий worker ещё не привязан к Attach.
    worker_binding: Option<u64>,
    lifecycle: SyncLifecycle,
    port: Arc<Mutex<Option<sync::InputSender>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    desired: Vec<MaterialSyncSource>,
    applied_identity: BTreeMap<(String, u64), String>,
    applied_readiness: BTreeMap<(String, u64), BTreeMap<String, AgentReadiness>>,
    applied_transfer: BTreeMap<String, (TransferStatus, u8, Option<String>)>,
    last_snapshot: sync::Snapshot,
    snapshot: SyncSnapshot,
    stop_rx: Option<Receiver<()>>,
    /// Ревизия desired set, для которой readiness уже очищена при отсутствии
    /// активного worker'а.
    cleared_readiness_revision: u64,
    republish_pending: bool,
    dirty: bool,
}

impl SyncService {
    pub fn new(
        port: Arc<Mutex<Option<sync::InputSender>>>,
        wake: Arc<dyn Fn() + Send + Sync>,
        controller_generation: u64,
    ) -> Self {
        let mut snapshot = SyncSnapshot::default();
        snapshot.controller_generation = controller_generation;
        Self {
            handle: None,
            worker_binding: None,
            lifecycle: SyncLifecycle::NeverStarted,
            port,
            wake,
            desired: Vec::new(),
            applied_identity: BTreeMap::new(),
            applied_readiness: BTreeMap::new(),
            applied_transfer: BTreeMap::new(),
            last_snapshot: sync::Snapshot::default(),
            snapshot,
            stop_rx: None,
            cleared_readiness_revision: 0,
            republish_pending: false,
            dirty: true,
        }
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn snapshot(&mut self) -> SyncSnapshot {
        self.poll_stop();
        self.snapshot.active = self.handle.is_some();
        self.snapshot.desired = self.desired.clone();
        self.snapshot.worker_generation = self.worker_binding;
        self.snapshot.lifecycle = self.lifecycle;
        self.snapshot.revision = self.snapshot.revision.max(1);
        self.snapshot.clone()
    }

    pub fn start(&mut self, max_parallel: u8, rate_mbit: u32) -> Result<(), String> {
        if self.handle.is_some() {
            return Err("Fleet sync уже запущен".into());
        }
        if self.stop_rx.is_some() && self.lifecycle != SyncLifecycle::ConfirmedStopped {
            return Err("предыдущий sync worker ещё не подтвердил остановку".into());
        }
        if matches!(
            self.lifecycle,
            SyncLifecycle::StopPending | SyncLifecycle::Unconfirmed
        ) {
            return Err("предыдущий sync worker имеет неподтверждённую остановку".into());
        }
        let handle = sync::Handle::start_with_limits(self.wake.clone(), max_parallel, rate_mbit);
        let sender = handle.sender();
        match self.port.lock() {
            Ok(mut port) => *port = Some(sender),
            Err(error) => *error.into_inner() = Some(sender),
        }
        self.handle = Some(handle);
        self.stop_rx = None;
        self.worker_binding = None;
        self.lifecycle = SyncLifecycle::Running;
        self.last_snapshot = sync::Snapshot::default();
        self.snapshot.snapshot = None;
        self.applied_identity.clear();
        self.applied_readiness.clear();
        self.applied_transfer.clear();
        self.snapshot.active = true;
        self.snapshot.stop_posted = false;
        self.snapshot.stop_confirmed = false;
        self.snapshot.lifecycle = self.lifecycle;
        self.snapshot.last_error = None;
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.dirty = true;
        self.republish();
        presentator_diagnostics::jlog!(
            "[SyncService] START parallel={max_parallel} rate_mbit={rate_mbit} generation={}",
            self.snapshot.controller_generation
        );
        Ok(())
    }

    pub fn stop(&mut self) -> bool {
        let Some(handle) = self.handle.take() else {
            return false;
        };
        match self.port.lock() {
            Ok(mut port) => *port = None,
            Err(error) => *error.into_inner() = None,
        }
        self.stop_rx = handle.stop_async();
        self.worker_binding = None;
        self.lifecycle = SyncLifecycle::StopPending;
        self.last_snapshot = sync::Snapshot::default();
        self.snapshot.snapshot = None;
        self.applied_identity.clear();
        self.applied_readiness.clear();
        self.applied_transfer.clear();
        self.snapshot.active = false;
        self.snapshot.stop_posted = true;
        self.snapshot.stop_confirmed = false;
        self.snapshot.lifecycle = self.lifecycle;
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.dirty = true;
        presentator_diagnostics::jlog!(
            "[SyncService] STOP_POSTED generation={} transfers={}",
            self.snapshot.controller_generation,
            self.last_snapshot.active_transfers
        );
        true
    }

    pub fn shutdown(&mut self) -> SyncShutdownReport {
        let was_active = self.handle.is_some();
        let active_transfers = self.last_snapshot.active_transfers;
        self.stop();
        if let Some(rx) = self.stop_rx.take() {
            // Runtime завершается последним среди подсистем. Ждём фактического
            // выхода worker'а, но timeout не выдаём за подтверждение.
            match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                Ok(()) => {
                    self.lifecycle = SyncLifecycle::ConfirmedStopped;
                    self.snapshot.stop_confirmed = true;
                }
                Err(_) => {
                    self.lifecycle = SyncLifecycle::Unconfirmed;
                    self.snapshot.stop_confirmed = false;
                    self.snapshot.last_error =
                        Some("sync worker не подтвердил остановку за 5 с".into());
                }
            }
        } else if self.lifecycle == SyncLifecycle::ConfirmedStopped {
            // Подтверждение уже было получено ранее; отсутствие handle само по
            // себе не является подтверждением.
            self.snapshot.stop_confirmed = true;
        } else if self.lifecycle == SyncLifecycle::NeverStarted {
            self.snapshot.stop_confirmed = false;
        } else if self.lifecycle != SyncLifecycle::ConfirmedStopped {
            self.lifecycle = SyncLifecycle::Unconfirmed;
            self.snapshot.stop_confirmed = false;
        }
        self.snapshot.lifecycle = self.lifecycle;
        SyncShutdownReport {
            was_active,
            desired_materials: self.desired.len(),
            stop_posted: was_active,
            lifecycle: self.lifecycle,
            release_confirmed: self.lifecycle == SyncLifecycle::ConfirmedStopped,
            active_transfers,
            last_error: self.snapshot.last_error.clone(),
        }
    }

    /// Привязка к поколению Controller. Свежий worker (`worker_binding ==
    /// None`) принимает поколение нового Controller; worker предыдущего
    /// Controller останавливается, а не перепривязывается.
    pub fn bind_controller_generation(&mut self, generation: u64) {
        if self.handle.is_some() {
            match self.worker_binding {
                None => {
                    self.worker_binding = Some(generation);
                    self.snapshot.worker_generation = Some(generation);
                    self.snapshot.controller_generation = generation;
                    self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                    self.dirty = true;
                    presentator_diagnostics::jlog!(
                        "[SyncService] BIND generation={generation} fresh_worker=true"
                    );
                    return;
                }
                Some(bound) if bound == generation => {
                    self.snapshot.controller_generation = generation;
                    return;
                }
                Some(bound) => {
                    presentator_diagnostics::jlog!(
                        "[SyncService] BIND_MISMATCH generation={generation} worker_generation={bound}; stopping old worker"
                    );
                    self.stop();
                    self.snapshot.last_error = Some(
                        "поколение Controller изменилось; sync handle остановлен".into(),
                    );
                }
            }
        }
        self.snapshot.controller_generation = generation;
        self.snapshot.worker_generation = self.worker_binding;
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.dirty = true;
    }

    pub fn set_desired(&mut self, materials: Vec<MaterialSyncSource>) {
        if self.desired == materials {
            return;
        }
        self.desired = materials;
        self.snapshot.desired = self.desired.clone();
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.dirty = true;
        self.publish_desired();
    }

    /// Повторная публикация без изменения состава (Republish/Retry).
    pub fn republish(&mut self) {
        self.snapshot.revision = self.snapshot.revision.saturating_add(1);
        self.dirty = true;
        self.publish_desired();
    }

    fn publish_desired(&mut self) {
        let Some(handle) = self.handle.as_ref() else { return };
        let sources: Vec<sync::MaterialSource> = self
            .desired
            .iter()
            .map(|material| sync::MaterialSource {
                key: material.key.clone(),
                name: material.name.clone(),
                path: material.path.clone(),
            })
            .collect();
        let generations = self
            .desired
            .iter()
            .map(|material| (material.key.clone(), material.generation))
            .collect();
        match handle.set_materials_with_generations(sources, generations) {
            Ok(()) => {
                self.republish_pending = false;
                self.snapshot.last_error = None;
                presentator_diagnostics::jlog!(
                    "[SyncService] DESIRED materials={} generation={}",
                    self.desired.len(),
                    self.snapshot.controller_generation
                );
            }
            Err(error) => {
                self.republish_pending = true;
                self.snapshot.last_error = Some(error.clone());
                self.dirty = true;
                presentator_diagnostics::jlog!("[SyncService] DESIRED_DEFERRED reason={error}");
            }
        }
    }

    pub fn handle(&mut self, command: SyncCommand) -> Result<(), String> {
        match command {
            SyncCommand::Start {
                max_parallel,
                rate_mbit,
            } => self.start(max_parallel, rate_mbit),
            SyncCommand::Stop => {
                self.stop();
                Ok(())
            }
            SyncCommand::Retry => {
                if let Some(handle) = self.handle.as_ref() {
                    handle.retry()?;
                }
                self.publish_desired();
                Ok(())
            }
            SyncCommand::SetNetworkLimits {
                max_parallel,
                rate_mbit,
            } => {
                if let Some(handle) = self.handle.as_ref() {
                    handle.set_network_limits(max_parallel, rate_mbit)?;
                }
                Ok(())
            }
            SyncCommand::RecheckRaster {
                agent_id,
                material_key,
                profile,
                export_version,
                slide,
            } => {
                if let Some(handle) = self.handle.as_ref() {
                    handle.recheck_raster_slide(
                        agent_id,
                        material_key,
                        profile,
                        export_version,
                        slide,
                    )?;
                }
                Ok(())
            }
        }
    }

    /// Наблюдение sync worker → MaterialService. Возвращает адресные
    /// observation-команды; решения о готовности уже проверены по поколению.
    pub fn observe(&mut self) -> Vec<MaterialCommand> {
        self.poll_stop();
        if self.republish_pending {
            self.publish_desired();
        }
        let Some(handle) = self.handle.as_ref() else {
            // Нет активного worker'а: readiness нельзя показывать как
            // актуальную. Очистка выполняется один раз на ревизию desired set.
            if self.cleared_readiness_revision == self.snapshot.revision {
                return Vec::new();
            }
            self.cleared_readiness_revision = self.snapshot.revision;
            return self
                .desired
                .iter()
                .filter_map(|desired| {
                    let id = desired
                        .key
                        .strip_prefix("i:")
                        .and_then(|id| id.parse::<u64>().ok())?;
                    Some(MaterialCommand::UpdateAgentReadiness {
                        id,
                        generation: desired.generation,
                        agents: BTreeMap::new(),
                    })
                })
                .collect();
        };
        let snapshot = handle.snapshot();
        if snapshot != self.last_snapshot {
            self.last_snapshot = snapshot.clone();
            self.snapshot.snapshot = Some(snapshot.clone());
            self.snapshot.observations = self.snapshot.observations.saturating_add(1);
            self.snapshot.revision = self.snapshot.revision.saturating_add(1);
            self.dirty = true;
            self.observe_materials(&snapshot)
        } else {
            Vec::new()
        }
    }

    fn poll_stop(&mut self) {
        let Some(rx) = self.stop_rx.as_ref() else { return };
        match rx.try_recv() {
            Ok(()) => {
                self.lifecycle = SyncLifecycle::ConfirmedStopped;
                self.snapshot.stop_confirmed = true;
                self.snapshot.lifecycle = self.lifecycle;
                self.stop_rx = None;
                self.snapshot.revision = self.snapshot.revision.saturating_add(1);
                self.dirty = true;
                presentator_diagnostics::jlog!("[SyncService] STOP_CONFIRMED");
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.mark_stop_unconfirmed("sync worker завершился без подтверждения остановки");
            }
        }
    }

    fn mark_stop_unconfirmed(&mut self, reason: &str) {
        // Канал закрылся без подтверждения: это не успех и не повод считать
        // отсутствие handle подтверждённой остановкой.
        self.lifecycle = SyncLifecycle::Unconfirmed;
        self.snapshot.stop_confirmed = false;
        self.snapshot.lifecycle = self.lifecycle;
        self.stop_rx = None;
        self.snapshot.last_error = Some(reason.into());
        self.dirty = true;
    }

    /// Диагностика probe: воспроизвести потерю подтверждения остановки без
    /// физического падения worker-потока.
    #[cfg(debug_assertions)]
    pub fn diagnostic_stop_unconfirmed(&mut self) {
        self.mark_stop_unconfirmed("probe: stop confirmation lost");
    }

    fn observe_materials(&mut self, snapshot: &sync::Snapshot) -> Vec<MaterialCommand> {
        let mut commands = Vec::new();
        for desired in &self.desired {
            let Some(id) = desired
                .key
                .strip_prefix("i:")
                .and_then(|id| id.parse::<u64>().ok())
            else {
                continue;
            };
            let Some(status) = snapshot.materials.get(&desired.key) else {
                continue;
            };
            if status.generation != desired.generation {
                // Результат относится к другой публикации: не выдаём его за
                // актуальный SHA или readiness.
                continue;
            }
            if let Some(file) = status.file.as_ref() {
                let key = (desired.key.clone(), desired.generation);
                if self.applied_identity.get(&key) != Some(&file.sha256) {
                    self.applied_identity.insert(key, file.sha256.clone());
                    commands.push(MaterialCommand::IdentityObserved {
                        id,
                        generation: desired.generation,
                        sha256: file.sha256.clone(),
                        size: file.size,
                    });
                }
            }
            let transfer = transfer_status(snapshot.files.get(&desired.key));
            let signature = (transfer, snapshot.files.get(&desired.key).map_or(0, |file| file.percent), snapshot.files.get(&desired.key).and_then(|file| file.last_error.clone()));
            if self.applied_transfer.get(&desired.key) != Some(&signature) {
                self.applied_transfer.insert(desired.key.clone(), signature);
                commands.push(MaterialCommand::UpdateTransferState {
                    id,
                    sha256: status
                        .file
                        .as_ref()
                        .map(|file| file.sha256.clone())
                        .unwrap_or_default(),
                    status: transfer,
                    progress: snapshot.files.get(&desired.key).map_or(0, |file| file.percent),
                    error: snapshot
                        .files
                        .get(&desired.key)
                        .and_then(|file| file.last_error.clone()),
                });
            }
            let mut readiness = BTreeMap::new();
            for (agent_id, agent) in &status.agents {
                readiness.insert(
                    agent_id.clone(),
                    AgentReadiness {
                        ready: agent.ready,
                        online: agent.online,
                        known: agent.known,
                        recheck: agent.recheck,
                        error: agent.error.clone(),
                    },
                );
            }
            let key = (desired.key.clone(), desired.generation);
            if self.applied_readiness.get(&key) != Some(&readiness) {
                self.applied_readiness.insert(key, readiness.clone());
                commands.push(MaterialCommand::UpdateAgentReadiness {
                    id,
                    generation: desired.generation,
                    agents: readiness,
                });
            }
        }
        commands
    }
}

fn transfer_status(status: Option<&sync::FileStatus>) -> TransferStatus {
    let Some(status) = status else {
        return TransferStatus::Missing;
    };
    if status.local_error || status.failed > 0 {
        TransferStatus::Failed
    } else if status.active || (status.percent > 0 && status.percent < 100) {
        TransferStatus::Transferring
    } else if status.total > 0 && status.ready >= status.total {
        TransferStatus::Ready
    } else if status.hashing || status.ready == 0 {
        TransferStatus::Queued
    } else {
        TransferStatus::Transferring
    }
}

//! Иммутабельный снимок прикладного состояния для GUI.
//!
//! Snapshot не содержит egui/COM/HWND/worker handles и секретов. Он заменяется
//! целиком при изменении ревизии; GUI не изменяет полученные данные.

use std::sync::Arc;

use presentator_core::AppMode;
use presentator_recovery::SavedActiveShow;

use super::fleet::FleetSnapshot;
use super::operations::OperationView;
use super::show::ShowSnapshot;

#[derive(Clone, Copy, Debug, Default)]
pub struct RuntimeMetrics {
    pub iterations: u64,
    pub commands: u64,
    pub observations: u64,
    pub deadline_fires: u64,
    pub snapshots: u64,
    /// Сколько раз очередь событий GUI была переполнена.
    pub event_gaps: u64,
}

#[derive(Clone, Debug)]
pub struct RecoveryView {
    pub enabled: bool,
    pub prompt: Option<Arc<SavedActiveShow>>,
    pub load_error: Option<String>,
    pub finish_pending: bool,
    pub source_error: Option<String>,
    pub chairman_hint: Option<String>,
    pub material_source: Option<String>,
    pub material_item_id: Option<u64>,
    pub write_disabled: bool,
    pub store_error: Option<String>,
    pub last_saved_at: Option<u64>,
    pub tracking: bool,
}

impl Default for RecoveryView {
    fn default() -> Self {
        Self {
            enabled: false,
            prompt: None,
            load_error: None,
            finish_pending: false,
            source_error: None,
            chairman_hint: None,
            material_source: None,
            material_item_id: None,
            write_disabled: false,
            store_error: None,
            last_saved_at: None,
            tracking: false,
        }
    }
}

/// Итог остановки runtime. Ошибка финальной recovery-записи не скрывается и
/// не превращается в подтверждённую остановку.
#[derive(Clone, Debug)]
pub struct ShutdownReport {
    pub flush_error: Option<String>,
    pub material_save_error: Option<String>,
    pub cancelled_commands: usize,
    pub unflushed_forward_events: usize,
    pub playback: super::playback::PlaybackShutdownReport,
    pub audio: super::audio::AudioShutdownReport,
    pub sync: super::sync::SyncShutdownReport,
    /// Отменённые прикладные preview/raster/offline операции.
    pub preview_requests_cancelled: usize,
    pub raster_plan_cancelled: bool,
    pub offline_export_state: super::offline::OfflineExportState,
    pub vinteo: super::vinteo::VinteoShutdownReport,
    pub scene: super::scene::SceneShutdownReport,
}

#[derive(Clone, Debug)]
pub struct ApplicationSnapshot {
    pub revision: u64,
    pub instance_id: u64,
    pub mode: AppMode,
    pub shutting_down: bool,
    pub shutdown: Option<ShutdownReport>,
    pub fleet: FleetSnapshot,
    pub recovery: RecoveryView,
    pub show: ShowSnapshot,
    /// Авторитетная политика участия Agent в показе (show_enabled) и
    /// незавершённые изменения. Не второй AgentRegistry.
    pub participation: super::participation::ParticipationSnapshot,
    pub audio: super::audio::AudioSnapshot,
    /// Application-owned preview target/selection/thumbnail plan.
    pub preview: super::preview::PreviewSnapshot,
    /// Application-owned Raster request/priority.
    pub raster: super::raster::RasterSnapshot,
    /// Application-owned offline export plan/progress.
    pub offline_export: super::offline::OfflineExportSnapshot,
    /// Application-owned Vinteo state (без секретов и worker handles).
    pub vinteo: super::vinteo::VinteoSnapshot,
    /// Application-owned scene projection (local screen/timer и remote targets).
    pub scene: super::scene::SceneSnapshot,
    /// Application-owned Fleet sync: desired set, progress и readiness.
    pub sync: super::sync::SyncSnapshot,
    pub materials: super::material_snapshot::MaterialSnapshot,
    pub event: super::material_snapshot::EventSnapshot,
    pub operations: Vec<OperationView>,
    pub metrics: RuntimeMetrics,
}

impl ApplicationSnapshot {
    pub fn initial(
        instance_id: u64,
        mode: AppMode,
        fleet: FleetSnapshot,
        recovery: RecoveryView,
    ) -> Self {
        Self {
            revision: 0,
            instance_id,
            mode,
            shutting_down: false,
            shutdown: None,
            fleet,
            recovery,
            show: ShowSnapshot::default(),
            participation: Default::default(),
            audio: Default::default(),
            preview: Default::default(),
            raster: Default::default(),
            offline_export: Default::default(),
            vinteo: Default::default(),
            scene: Default::default(),
            sync: Default::default(),
            materials: Default::default(),
            event: Default::default(),
            operations: Vec::new(),
            metrics: RuntimeMetrics::default(),
        }
    }

    /// Помощник адаптера: показ нельзя запускать до решения о восстановлении.
    pub fn recovery_blocks_show(&self) -> bool {
        self.recovery.prompt.is_some() || self.recovery.load_error.is_some()
    }
}

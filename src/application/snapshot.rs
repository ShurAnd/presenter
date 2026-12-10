//! Иммутабельный снимок прикладного состояния для GUI.
//!
//! Snapshot не содержит egui/COM/HWND/worker handles и секретов. Он заменяется
//! целиком при изменении ревизии; GUI не изменяет полученные данные.

use std::sync::Arc;

use crate::fleet::AppMode;
use crate::fleet::recovery::SavedActiveShow;

use super::fleet::FleetSnapshot;
use super::operations::OperationView;
use super::show::ShowSnapshot;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RuntimeMetrics {
    pub(crate) iterations: u64,
    pub(crate) commands: u64,
    pub(crate) observations: u64,
    pub(crate) deadline_fires: u64,
    pub(crate) snapshots: u64,
    /// Сколько раз очередь событий GUI была переполнена.
    pub(crate) event_gaps: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct RecoveryView {
    pub(crate) enabled: bool,
    pub(crate) prompt: Option<Arc<SavedActiveShow>>,
    pub(crate) load_error: Option<String>,
    pub(crate) finish_pending: bool,
    pub(crate) source_error: Option<String>,
    pub(crate) chairman_hint: Option<String>,
    pub(crate) material_source: Option<String>,
    pub(crate) material_item_id: Option<u64>,
    pub(crate) write_disabled: bool,
    pub(crate) store_error: Option<String>,
    pub(crate) last_saved_at: Option<u64>,
    pub(crate) tracking: bool,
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
pub(crate) struct ShutdownReport {
    pub(crate) flush_error: Option<String>,
    pub(crate) material_save_error: Option<String>,
    pub(crate) cancelled_commands: usize,
    pub(crate) unflushed_forward_events: usize,
    pub(crate) playback: super::playback::PlaybackShutdownReport,
    pub(crate) audio: super::audio::AudioShutdownReport,
    pub(crate) sync: super::sync::SyncShutdownReport,
    /// Отменённые прикладные preview/raster/offline операции.
    pub(crate) preview_requests_cancelled: usize,
    pub(crate) raster_plan_cancelled: bool,
    pub(crate) offline_export_state: super::offline::OfflineExportState,
    pub(crate) vinteo: super::vinteo::VinteoShutdownReport,
    pub(crate) scene: super::scene::SceneShutdownReport,
}

#[derive(Clone, Debug)]
pub(crate) struct ApplicationSnapshot {
    pub(crate) revision: u64,
    pub(crate) instance_id: u64,
    pub(crate) mode: AppMode,
    pub(crate) shutting_down: bool,
    pub(crate) shutdown: Option<ShutdownReport>,
    pub(crate) fleet: FleetSnapshot,
    pub(crate) recovery: RecoveryView,
    pub(crate) show: ShowSnapshot,
    pub(crate) audio: super::audio::AudioSnapshot,
    /// Application-owned preview target/selection/thumbnail plan.
    pub(crate) preview: super::preview::PreviewSnapshot,
    /// Application-owned Raster request/priority.
    pub(crate) raster: super::raster::RasterSnapshot,
    /// Application-owned offline export plan/progress.
    pub(crate) offline_export: super::offline::OfflineExportSnapshot,
    /// Application-owned Vinteo state (без секретов и worker handles).
    pub(crate) vinteo: super::vinteo::VinteoSnapshot,
    /// Application-owned scene projection (local screen/timer и remote targets).
    pub(crate) scene: super::scene::SceneSnapshot,
    /// Application-owned Fleet sync: desired set, progress и readiness.
    pub(crate) sync: super::sync::SyncSnapshot,
    pub(crate) materials: super::material_snapshot::MaterialSnapshot,
    pub(crate) event: super::material_snapshot::EventSnapshot,
    pub(crate) operations: Vec<OperationView>,
    pub(crate) metrics: RuntimeMetrics,
}

impl ApplicationSnapshot {
    pub(crate) fn initial(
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
    pub(crate) fn recovery_blocks_show(&self) -> bool {
        self.recovery.prompt.is_some() || self.recovery.load_error.is_some()
    }
}

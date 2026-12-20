//! Типизированные эффекты, которые Application Runtime не может исполнить
//! в своём потоке: COM, HWND, локальные движки, GPU/Raster preparation.
//!
//! Effect не считается исполненным после отправки. Legacy adapter выполняет
//! его на допустимом потоке и возвращает типизированный результат. Runtime
//! хранит pending-состояние, проверяет identity и игнорирует устаревший
//! результат. Перед исполнением управляющего эффекта adapter обязан проверить
//! generation, deadline и фактический локальный движок, а не только snapshot
//! активного показа.

use std::path::PathBuf;
use std::time::Instant;

use presentator_fleet::protocol::{MediaControl, VideoControl};
use presentator_core::material::MaterialKind;

pub type EffectId = u64;

/// Отменённые application-owned эффекты, которые adapter ещё может получить
/// из очереди. Adapter обязан проверить id до начала внешней операции.
pub type CancelledEffectSet =
    std::sync::Arc<std::sync::Mutex<std::collections::BTreeSet<EffectId>>>;

pub fn new_cancelled_effect_set() -> CancelledEffectSet {
    std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()))
}

pub fn mark_effect_cancelled(set: &CancelledEffectSet, id: EffectId) {
    let Ok(mut set) = set.lock() else { return };
    if set.len() >= 128 {
        if let Some(oldest) = set.iter().next().copied() {
            set.remove(&oldest);
        }
    }
    set.insert(id);
}

pub fn take_effect_cancelled(set: &CancelledEffectSet, id: EffectId) -> bool {
    set.lock().map(|mut set| set.remove(&id)).unwrap_or(false)
}

static NEXT_EFFECT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Единый allocator для ShowRuntime и PlaybackRuntime: completion нельзя
/// перепутать между двумя владельцами эффектов.
pub fn next_effect_id() -> EffectId {
    NEXT_EFFECT_ID
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        .max(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectStatus {
    Queued,
    Dispatched,
    Completed,
    /// Отдельное наблюдение видимого StageHost после local emergency Close.
    BackgroundVisible,
    Failed,
    Cancelled,
    Unconfirmed,
}

impl EffectStatus {
    pub fn label(self) -> &'static str {
        match self {
            EffectStatus::Queued => "queued",
            EffectStatus::Dispatched => "dispatched",
            EffectStatus::Completed => "completed",
            EffectStatus::BackgroundVisible => "background_visible",
            EffectStatus::Failed => "failed",
            EffectStatus::Cancelled => "cancelled",
            EffectStatus::Unconfirmed => "unconfirmed",
        }
    }
}

#[derive(Clone, Debug)]
pub enum PlatformEffect {
    /// Закрывает локальный ресурс именно этой группы. Не отбрасывается только
    /// потому, что уже существует новая активная группа.
    CloseLocalGroup {
        id: EffectId,
        generation: u64,
        group_id: u64,
        /// Пустая строка допустима только для Close без активного материала.
        material_sha256: String,
        engine: presentator_engine_api::EngineKind,
        expires_at: Instant,
    },
    /// Локальное управление видео относится к конкретному group/show/material.
    VideoControl {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_sha256: String,
        control: VideoControl,
        expires_at: Instant,
    },
    /// Повторная проверка Raster допустима только для того же материала/слайда.
    RasterRecheck {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_sha256: String,
        agent_id: String,
        slide: u32,
        expires_at: Instant,
    },
    SceneMaterialStarted {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_sha256: String,
        expires_at: Instant,
    },
    /// Application playback lifecycle выбрал движок и просит adapter открыть
    /// конкретную identity. Adapter не решает, нужен ли новый движок.
    LocalOpen {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_id: Option<u64>,
        material_sha256: String,
        size: u64,
        name: String,
        kind: MaterialKind,
        source: PathBuf,
        total_hint: Option<u32>,
        standalone: bool,
        target_slide: Option<u32>,
        target_click: Option<i32>,
        expires_at: Instant,
    },
    /// Application playback lifecycle выбрал освобождение конкретного
    /// поколения локального движка.
    LocalClose {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_sha256: String,
        kind: MaterialKind,
        reason: String,
        expires_at: Instant,
    },
    /// Семантическое действие локального Native PowerPoint или PDF.
    LocalStep {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_sha256: String,
        kind: MaterialKind,
        action: super::playback::PlaybackNavAction,
        trigger: Option<presentator_core::interactive::TriggerIdentity>,
        expires_at: Instant,
    },
    LocalMediaControl {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_sha256: String,
        kind: MaterialKind,
        media: presentator_core::interactive::MediaIdentity,
        control: MediaControl,
        expires_at: Instant,
    },
    /// Изменяет Fleet group identity существующего встроенного движка после
    /// появления удалённых участников. Поколение и исполнительный ресурс
    /// сохраняются, повторный Open не выполняется.
    LocalRebind {
        id: EffectId,
        generation: u64,
        from_group_id: u64,
        group_id: u64,
        material_sha256: String,
        standalone: bool,
        expires_at: Instant,
    },
    /// Транспортная команда самостоятельного локального видео.
    LocalVideoControl {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_sha256: String,
        control: VideoControl,
        expires_at: Instant,
    },
}

impl PlatformEffect {
    pub fn id(&self) -> EffectId {
        match self {
            Self::CloseLocalGroup { id, .. }
            | Self::VideoControl { id, .. }
            | Self::RasterRecheck { id, .. }
            | Self::SceneMaterialStarted { id, .. }
            | Self::LocalOpen { id, .. }
            | Self::LocalClose { id, .. }
            | Self::LocalStep { id, .. }
            | Self::LocalMediaControl { id, .. }
            | Self::LocalRebind { id, .. }
            | Self::LocalVideoControl { id, .. } => *id,
        }
    }

    pub fn generation(&self) -> u64 {
        match self {
            Self::CloseLocalGroup { generation, .. }
            | Self::VideoControl { generation, .. }
            | Self::RasterRecheck { generation, .. }
            | Self::SceneMaterialStarted { generation, .. }
            | Self::LocalOpen { generation, .. }
            | Self::LocalClose { generation, .. }
            | Self::LocalStep { generation, .. }
            | Self::LocalMediaControl { generation, .. }
            | Self::LocalRebind { generation, .. }
            | Self::LocalVideoControl { generation, .. } => *generation,
        }
    }

    pub fn expires_at(&self) -> Instant {
        match self {
            Self::CloseLocalGroup { expires_at, .. }
            | Self::VideoControl { expires_at, .. }
            | Self::RasterRecheck { expires_at, .. }
            | Self::SceneMaterialStarted { expires_at, .. }
            | Self::LocalOpen { expires_at, .. }
            | Self::LocalClose { expires_at, .. }
            | Self::LocalStep { expires_at, .. }
            | Self::LocalMediaControl { expires_at, .. }
            | Self::LocalRebind { expires_at, .. }
            | Self::LocalVideoControl { expires_at, .. } => *expires_at,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::CloseLocalGroup { .. } => "close_local_group",
            Self::VideoControl { .. } => "video_control",
            Self::RasterRecheck { .. } => "raster_recheck",
            Self::SceneMaterialStarted { .. } => "scene_material_started",
            Self::LocalOpen { .. } => "local_open",
            Self::LocalClose { .. } => "local_close",
            Self::LocalStep { .. } => "local_native_action",
            Self::LocalMediaControl { .. } => "local_media_control",
            Self::LocalRebind { .. } => "local_rebind",
            Self::LocalVideoControl { .. } => "local_video_control",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PlatformEffectResult {
    pub id: EffectId,
    pub generation: u64,
    pub status: EffectStatus,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct PendingEffectView {
    pub id: EffectId,
    pub kind: &'static str,
    pub generation: u64,
    pub status: &'static str,
}

#[derive(Clone, Debug)]
pub struct PendingEffect {
    pub generation: u64,
    pub kind: &'static str,
    pub deadline: Instant,
}

impl PendingEffect {
    pub fn view(&self, id: EffectId) -> PendingEffectView {
        PendingEffectView {
            id,
            kind: self.kind,
            generation: self.generation,
            status: EffectStatus::Queued.label(),
        }
    }
}

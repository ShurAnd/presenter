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

use crate::fleet::protocol::VideoControl;
use crate::material::MaterialKind;

pub(crate) type EffectId = u64;

/// Отменённые application-owned эффекты, которые adapter ещё может получить
/// из очереди. Adapter обязан проверить id до начала внешней операции.
pub(crate) type CancelledEffectSet =
    std::sync::Arc<std::sync::Mutex<std::collections::BTreeSet<EffectId>>>;

pub(crate) fn new_cancelled_effect_set() -> CancelledEffectSet {
    std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()))
}

pub(crate) fn mark_effect_cancelled(set: &CancelledEffectSet, id: EffectId) {
    let Ok(mut set) = set.lock() else { return };
    if set.len() >= 128 {
        if let Some(oldest) = set.iter().next().copied() {
            set.remove(&oldest);
        }
    }
    set.insert(id);
}

pub(crate) fn take_effect_cancelled(set: &CancelledEffectSet, id: EffectId) -> bool {
    set.lock().map(|mut set| set.remove(&id)).unwrap_or(false)
}

static NEXT_EFFECT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Единый allocator для ShowRuntime и PlaybackRuntime: completion нельзя
/// перепутать между двумя владельцами эффектов.
pub(crate) fn next_effect_id() -> EffectId {
    NEXT_EFFECT_ID
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        .max(1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EffectStatus {
    Queued,
    Dispatched,
    Completed,
    Failed,
    Cancelled,
    Unconfirmed,
}

impl EffectStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            EffectStatus::Queued => "queued",
            EffectStatus::Dispatched => "dispatched",
            EffectStatus::Completed => "completed",
            EffectStatus::Failed => "failed",
            EffectStatus::Cancelled => "cancelled",
            EffectStatus::Unconfirmed => "unconfirmed",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum PlatformEffect {
    /// Закрывает локальный ресурс именно этой группы. Не отбрасывается только
    /// потому, что уже существует новая активная группа.
    CloseLocalGroup {
        id: EffectId,
        generation: u64,
        group_id: u64,
        /// Пустая строка допустима только для Close без активного материала.
        material_sha256: String,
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
        seeds: Vec<(String, u64)>,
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
    /// Семантическое действие локального Native PowerPoint.
    LocalStep {
        id: EffectId,
        generation: u64,
        group_id: u64,
        material_sha256: String,
        kind: MaterialKind,
        action: super::playback::PlaybackNavAction,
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
    pub(crate) fn id(&self) -> EffectId {
        match self {
            Self::CloseLocalGroup { id, .. }
            | Self::VideoControl { id, .. }
            | Self::RasterRecheck { id, .. }
            | Self::SceneMaterialStarted { id, .. }
            | Self::LocalOpen { id, .. }
            | Self::LocalClose { id, .. }
            | Self::LocalStep { id, .. }
            | Self::LocalVideoControl { id, .. } => *id,
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        match self {
            Self::CloseLocalGroup { generation, .. }
            | Self::VideoControl { generation, .. }
            | Self::RasterRecheck { generation, .. }
            | Self::SceneMaterialStarted { generation, .. }
            | Self::LocalOpen { generation, .. }
            | Self::LocalClose { generation, .. }
            | Self::LocalStep { generation, .. }
            | Self::LocalVideoControl { generation, .. } => *generation,
        }
    }

    pub(crate) fn expires_at(&self) -> Instant {
        match self {
            Self::CloseLocalGroup { expires_at, .. }
            | Self::VideoControl { expires_at, .. }
            | Self::RasterRecheck { expires_at, .. }
            | Self::SceneMaterialStarted { expires_at, .. }
            | Self::LocalOpen { expires_at, .. }
            | Self::LocalClose { expires_at, .. }
            | Self::LocalStep { expires_at, .. }
            | Self::LocalVideoControl { expires_at, .. } => *expires_at,
        }
    }

    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::CloseLocalGroup { .. } => "close_local_group",
            Self::VideoControl { .. } => "video_control",
            Self::RasterRecheck { .. } => "raster_recheck",
            Self::SceneMaterialStarted { .. } => "scene_material_started",
            Self::LocalOpen { .. } => "local_open",
            Self::LocalClose { .. } => "local_close",
            Self::LocalStep { .. } => "local_native_action",
            Self::LocalVideoControl { .. } => "local_video_control",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PlatformEffectResult {
    pub(crate) id: EffectId,
    pub(crate) generation: u64,
    pub(crate) status: EffectStatus,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct PendingEffectView {
    pub(crate) id: EffectId,
    pub(crate) kind: &'static str,
    pub(crate) generation: u64,
    pub(crate) status: &'static str,
}

#[derive(Clone, Debug)]
pub(crate) struct PendingEffect {
    pub(crate) generation: u64,
    pub(crate) kind: &'static str,
    pub(crate) deadline: Instant,
}

impl PendingEffect {
    pub(crate) fn view(&self, id: EffectId) -> PendingEffectView {
        PendingEffectView {
            id,
            kind: self.kind,
            generation: self.generation,
            status: EffectStatus::Queued.label(),
        }
    }
}

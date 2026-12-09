//! Типизированные эффекты, которые Application Runtime не может исполнить
//! в своём потоке: COM, HWND, локальные движки, GPU/Raster preparation.
//!
//! Effect не считается исполненным после отправки. Legacy adapter выполняет
//! его на допустимом потоке и возвращает типизированный результат. Runtime
//! хранит pending-состояние и игнорирует завершение устаревшего поколения.

use crate::fleet::protocol::VideoControl;

pub(crate) type EffectId = u64;

#[derive(Clone, Debug)]
pub(crate) enum PlatformEffect {
    CloseLocalGroup {
        id: EffectId,
        generation: u64,
        group_id: u64,
    },
    VideoControl {
        id: EffectId,
        generation: u64,
        control: VideoControl,
    },
    RasterRecheck {
        id: EffectId,
        generation: u64,
        agent_id: String,
        slide: u32,
    },
    SceneMaterialStarted {
        id: EffectId,
        generation: u64,
        seeds: Vec<(String, u64)>,
    },
}

impl PlatformEffect {
    pub(crate) fn id(&self) -> EffectId {
        match self {
            Self::CloseLocalGroup { id, .. }
            | Self::VideoControl { id, .. }
            | Self::RasterRecheck { id, .. }
            | Self::SceneMaterialStarted { id, .. } => *id,
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        match self {
            Self::CloseLocalGroup { generation, .. }
            | Self::VideoControl { generation, .. }
            | Self::RasterRecheck { generation, .. }
            | Self::SceneMaterialStarted { generation, .. } => *generation,
        }
    }

    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::CloseLocalGroup { .. } => "close_local_group",
            Self::VideoControl { .. } => "video_control",
            Self::RasterRecheck { .. } => "raster_recheck",
            Self::SceneMaterialStarted { .. } => "scene_material_started",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PlatformEffectResult {
    pub(crate) id: EffectId,
    pub(crate) generation: u64,
    pub(crate) ok: bool,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct PendingEffectView {
    pub(crate) id: EffectId,
    pub(crate) kind: &'static str,
    pub(crate) generation: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct PendingEffect {
    pub(crate) generation: u64,
    pub(crate) kind: &'static str,
}

impl PendingEffect {
    pub(crate) fn view(&self, id: EffectId) -> PendingEffectView {
        PendingEffectView {
            id,
            kind: self.kind,
            generation: self.generation,
        }
    }
}

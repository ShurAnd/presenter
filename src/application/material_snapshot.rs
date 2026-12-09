//! Неизменяемые прикладные снимки материалов и мероприятия.
//!
//! Здесь нет egui, COM, HWND, текстур и изменяемых engine handles. GUI читает
//! эти структуры из `ApplicationSnapshot` и не является владельцем списка.

use std::path::PathBuf;
use std::sync::Arc;

use crate::fleet::protocol::FileMeta;
use crate::material::MaterialKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PreparationStatus {
    Preparing,
    Ready,
    Error(String),
    Cancelled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TransferStatus {
    #[default]
    Missing,
    Queued,
    Transferring,
    Ready,
    Failed,
}

#[derive(Clone, Debug)]
pub(crate) struct MaterialView {
    pub(crate) id: u64,
    pub(crate) revision: u64,
    pub(crate) name: String,
    pub(crate) kind: MaterialKind,
    pub(crate) src: PathBuf,
    pub(crate) pdf: Option<PathBuf>,
    pub(crate) pages: usize,
    pub(crate) status: PreparationStatus,
    pub(crate) slides: Option<PathBuf>,
    pub(crate) repeat: bool,
    pub(crate) linked: Vec<String>,
    pub(crate) sha256: Option<String>,
    pub(crate) size: Option<u64>,
    /// Поколение hash/identity, к которому относится `sha256`. Adapter
    /// обязан вернуть наблюдение с этим поколением, иначе старый результат
    /// после Retry/замены файла будет отвергнут.
    pub(crate) hash_generation: u64,
    pub(crate) native_ready: bool,
    pub(crate) raster_ready: bool,
    pub(crate) raster_slides: u32,
    pub(crate) transfer: TransferStatus,
    pub(crate) transfer_progress: u8,
    pub(crate) transfer_error: Option<String>,
}

impl MaterialView {
    pub(crate) fn file_meta(&self) -> Option<FileMeta> {
        let sha256 = self.sha256.clone()?;
        if sha256.len() != 64 {
            return None;
        }
        Some(FileMeta {
            sha256,
            size: self.size.unwrap_or(0),
            name: self.name.clone(),
        })
    }

    pub(crate) fn ready(&self) -> bool {
        self.status == PreparationStatus::Ready
    }

    /// Слайдовая семантика: только PowerPoint/PDF имеют счётчик слайдов.
    /// Image использует Single, Video/Audio — NotApplicable.
    pub(crate) fn slide_total(&self) -> Option<u32> {
        match self.kind {
            MaterialKind::PowerPoint | MaterialKind::Pdf => {
                u32::try_from(self.pages).ok().filter(|pages| *pages > 0)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct MaterialSnapshot {
    pub(crate) revision: u64,
    pub(crate) materials: Arc<Vec<MaterialView>>,
    pub(crate) active_material: Option<u64>,
}

impl MaterialSnapshot {
    pub(crate) fn get(&self, id: u64) -> Option<&MaterialView> {
        self.materials.iter().find(|material| material.id == id)
    }

    pub(crate) fn len(&self) -> usize {
        self.materials.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum EventState {
    #[default]
    Idle,
    Loading,
    Ready,
    Saving,
    Error(String),
}

#[derive(Clone, Debug)]
pub(crate) struct EventSnapshot {
    pub(crate) revision: u64,
    pub(crate) event_id: u64,
    pub(crate) name: String,
    pub(crate) path: Option<PathBuf>,
    pub(crate) dirty: bool,
    pub(crate) saved_revision: u64,
    pub(crate) state: EventState,
    pub(crate) active_material: Option<u64>,
}

impl Default for EventSnapshot {
    fn default() -> Self {
        Self {
            revision: 0,
            event_id: 0,
            name: String::new(),
            path: None,
            dirty: false,
            saved_revision: 0,
            state: EventState::Idle,
            active_material: None,
        }
    }
}

//! Неизменяемые прикладные снимки материалов и мероприятия.
//!
//! Здесь нет egui, COM, HWND, текстур и изменяемых engine handles. GUI читает
//! эти структуры из `ApplicationSnapshot` и не является владельцем списка.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use presentator_fleet::protocol::FileMeta;
use presentator_core::material::MaterialKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreparationStatus {
    Preparing,
    Ready,
    Error(String),
    Cancelled,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransferStatus {
    #[default]
    Missing,
    Queued,
    Transferring,
    Ready,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentReadiness {
    pub ready: bool,
    pub online: bool,
    pub known: bool,
    pub recheck: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MaterialView {
    pub id: u64,
    pub revision: u64,
    pub name: String,
    pub kind: MaterialKind,
    pub src: PathBuf,
    pub pdf: Option<PathBuf>,
    pub pages: usize,
    pub status: PreparationStatus,
    pub slides: Option<PathBuf>,
    pub repeat: bool,
    pub linked: Vec<String>,
    pub sha256: Option<String>,
    pub size: Option<u64>,
    /// Поколение hash/identity, к которому относится `sha256`. Adapter
    /// обязан вернуть наблюдение с этим поколением, иначе старый результат
    /// после Retry/замены файла будет отвергнут.
    pub hash_generation: u64,
    pub native_ready: bool,
    pub raster_ready: bool,
    pub raster_slides: u32,
    pub transfer: TransferStatus,
    pub transfer_progress: u8,
    pub transfer_error: Option<String>,
    /// Per-Agent готовность, вычисленная application-owned sync по поколению
    /// публикации. GUI не выводит её из отрисовки строки Agent.
    pub agents: BTreeMap<String, AgentReadiness>,
    pub readiness_generation: u64,
}

impl MaterialView {
    pub fn agent_ready(&self, agent_id: &str) -> bool {
        // Готовность действительна только вместе с проверенной identity и
        // совпадающим поколением публикации.
        self.readiness_generation == self.hash_generation
            && self.sha256.is_some()
            && self
                .agents
                .get(agent_id)
                .is_some_and(|agent| agent.ready)
    }

    pub fn agent_error(&self, agent_id: &str) -> Option<&str> {
        if self.readiness_generation != self.hash_generation {
            return None;
        }
        self.agents
            .get(agent_id)
            .and_then(|agent| agent.error.as_deref())
    }
    pub fn file_meta(&self) -> Option<FileMeta> {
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

    pub fn ready(&self) -> bool {
        self.status == PreparationStatus::Ready
    }

    /// Слайдовая семантика: только PowerPoint/PDF имеют счётчик слайдов.
    /// Image использует Single, Video/Audio — NotApplicable.
    pub fn slide_total(&self) -> Option<u32> {
        match self.kind {
            MaterialKind::PowerPoint | MaterialKind::Pdf => {
                u32::try_from(self.pages).ok().filter(|pages| *pages > 0)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MaterialSnapshot {
    pub revision: u64,
    pub materials: Arc<Vec<MaterialView>>,
    pub active_material: Option<u64>,
}

impl MaterialSnapshot {
    pub fn get(&self, id: u64) -> Option<&MaterialView> {
        self.materials.iter().find(|material| material.id == id)
    }

    pub fn len(&self) -> usize {
        self.materials.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EventState {
    #[default]
    Idle,
    Loading,
    Ready,
    Saving,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct EventSnapshot {
    pub revision: u64,
    pub event_id: u64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub saved_revision: u64,
    pub state: EventState,
    pub active_material: Option<u64>,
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

//! Авторитетный прикладной список материалов.
//!
//! Сервис хранит только нейтральные данные: идентичность, метаданные, состояние
//! подготовки и синхронизации. Платформенные движки получают запросы через
//! `MaterialEffect`, а результаты возвращаются командами с generation/identity.

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::fleet::protocol::FileMeta;
use crate::core::material::MaterialKind;

use super::material_snapshot::{
    AgentReadiness, MaterialSnapshot, MaterialView, PreparationStatus, TransferStatus,
};

pub(crate) type MaterialId = u64;

/// Совместимый формат `list_<port>.json` / `list.json`. Новые поля не
/// добавляются: сохранённые мероприятия должны читаться прежними версиями.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SavedMaterial {
    pub(crate) name: String,
    pub(crate) src: PathBuf,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) repeat: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct NewMaterial {
    pub(crate) path: PathBuf,
    pub(crate) name: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct MaterialRecord {
    pub(crate) id: MaterialId,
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
    pub(crate) native_ready: bool,
    pub(crate) raster_ready: bool,
    pub(crate) raster_slides: u32,
    pub(crate) transfer: TransferStatus,
    pub(crate) transfer_progress: u8,
    pub(crate) transfer_error: Option<String>,
    /// Per-Agent readiness от application-owned sync. Действительна только
    /// для `readiness_generation`.
    pub(crate) agents: BTreeMap<String, AgentReadiness>,
    pub(crate) readiness_generation: u64,
    pub(crate) prep_generation: u64,
    pub(crate) prep_queued: bool,
    /// Поколение, для которого terminal result уже применён/истёк.
    /// Повторная доставка того же результата не исполняется второй раз.
    pub(crate) prep_terminal_generation: u64,
    pub(crate) hash_generation: u64,
    pub(crate) hash_queued: bool,
}

impl MaterialRecord {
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

    pub(crate) fn slide_total(&self) -> Option<u32> {
        match self.kind {
            MaterialKind::PowerPoint | MaterialKind::Pdf => {
                u32::try_from(self.pages).ok().filter(|pages| *pages > 0)
            }
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct MaterialService {
    records: Vec<MaterialRecord>,
    next_id: u64,
    revision: u64,
    active_material: Option<MaterialId>,
}

impl MaterialService {
    pub(crate) fn new() -> Self {
        Self {
            records: Vec::new(),
            next_id: 1,
            revision: 0,
            active_material: None,
        }
    }

    fn touch(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }

    fn record_mut(&mut self, id: MaterialId) -> Option<&mut MaterialRecord> {
        self.records.iter_mut().find(|record| record.id == id)
    }

    pub(crate) fn get(&self, id: MaterialId) -> Option<&MaterialRecord> {
        self.records.iter().find(|record| record.id == id)
    }

    pub(crate) fn records(&self) -> &[MaterialRecord] {
        &self.records
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn active_material(&self) -> Option<MaterialId> {
        self.active_material
    }

    pub(crate) fn add(
        &mut self,
        material: NewMaterial,
        slides_root: &Path,
    ) -> Result<MaterialId, String> {
        let kind = MaterialKind::from_path(&material.path)
            .or_else(|| {
                material
                    .name
                    .as_deref()
                    .and_then(MaterialKind::from_name)
            })
            .ok_or_else(|| {
                format!(
                    "формат материала не поддерживается: {}",
                    material.path.display()
                )
            })?;
        if kind == MaterialKind::Audio {
            return Err("аудио не входит в список материалов показа".into());
        }
        let name = material.name.unwrap_or_else(|| {
            material
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let name = if name.trim().is_empty() {
            material
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Материал".into())
        } else {
            name
        };
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1).max(1);
        let slides = (kind == MaterialKind::PowerPoint)
            .then(|| slides_dir(slides_root, &material.path));
        let native_ready = material.path.is_file();
        self.records.push(MaterialRecord {
            id,
            revision: 1,
            name,
            kind,
            src: material.path,
            pdf: None,
            pages: 0,
            status: PreparationStatus::Preparing,
            slides,
            repeat: false,
            linked: Vec::new(),
            sha256: None,
            size: None,
            native_ready,
            raster_ready: false,
            raster_slides: 0,
            transfer: TransferStatus::Missing,
            transfer_progress: 0,
            transfer_error: None,
            agents: BTreeMap::new(),
            readiness_generation: 0,
            prep_generation: 1,
            prep_queued: true,
            prep_terminal_generation: 0,
            hash_generation: 1,
            hash_queued: true,
        });
        self.touch();
        Ok(id)
    }

    pub(crate) fn add_saved(
        &mut self,
        saved: SavedMaterial,
        slides_root: &Path,
    ) -> Result<MaterialId, String> {
        let id = self.add(
            NewMaterial {
                path: saved.src,
                name: Some(saved.name),
            },
            slides_root,
        )?;
        if let Some(record) = self.record_mut(id) {
            if saved.repeat {
                record.repeat = true;
                record.revision = record.revision.saturating_add(1);
                self.touch();
            }
        }
        Ok(id)
    }

    pub(crate) fn remove(&mut self, id: MaterialId) -> Option<MaterialRecord> {
        let position = self.records.iter().position(|record| record.id == id)?;
        let record = self.records.remove(position);
        if self.active_material == Some(id) {
            self.active_material = None;
        }
        self.touch();
        Some(record)
    }

    pub(crate) fn clear(&mut self) -> Vec<MaterialRecord> {
        self.active_material = None;
        self.touch();
        std::mem::take(&mut self.records)
    }

    pub(crate) fn rename(&mut self, id: MaterialId, name: String) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("имя материала не может быть пустым".into());
        }
        let Some(record) = self.record_mut(id) else {
            return Err("материал не найден".into());
        };
        if record.name == name {
            return Ok(());
        }
        record.name = name.to_string();
        record.revision = record.revision.saturating_add(1);
        self.touch();
        Ok(())
    }

    pub(crate) fn move_material(&mut self, id: MaterialId, up: bool) -> bool {
        let Some(position) = self.records.iter().position(|record| record.id == id) else {
            return false;
        };
        let target = if up {
            position.checked_sub(1)
        } else {
            (position + 1 < self.records.len()).then_some(position + 1)
        };
        let Some(target) = target else { return false };
        self.records.swap(position, target);
        self.touch();
        true
    }

    pub(crate) fn set_repeat(&mut self, id: MaterialId, repeat: bool) -> bool {
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        if record.repeat == repeat {
            return true;
        }
        record.repeat = repeat;
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn set_active(&mut self, active: Option<MaterialId>) -> bool {
        if self.active_material == active {
            return false;
        }
        if let Some(id) = active {
            if self.get(id).is_none() {
                return false;
            }
        }
        self.active_material = active;
        self.touch();
        true
    }

    pub(crate) fn queue_preparation(&mut self, id: MaterialId) -> Option<u64> {
        let record = self.record_mut(id)?;
        record.prep_generation = record.prep_generation.wrapping_add(1).max(1);
        record.prep_terminal_generation = 0;
        record.status = PreparationStatus::Preparing;
        record.prep_queued = true;
        // Повторная подготовка могла быть вызвана заменой файла по тому же
        // пути. Старый SHA-256 больше не считается подтверждённым.
        record.sha256 = None;
        record.size = None;
        record.hash_generation = record.hash_generation.wrapping_add(1).max(1);
        record.hash_queued = true;
        record.native_ready = false;
        record.revision = record.revision.saturating_add(1);
        let generation = record.prep_generation;
        self.touch();
        Some(generation)
    }

    pub(crate) fn retry_preparation(&mut self, id: MaterialId) -> Option<u64> {
        self.queue_preparation(id)
    }

    pub(crate) fn cancel_preparation(&mut self, id: MaterialId) -> bool {
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        record.prep_generation = record.prep_generation.wrapping_add(1).max(1);
        record.prep_terminal_generation = record.prep_generation;
        record.status = PreparationStatus::Cancelled;
        record.prep_queued = false;
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn next_queued_preparation(&mut self) -> Option<(MaterialId, u64)> {
        // Активный материал получает слот раньше фоновой очереди; при
        // отсутствии активного используется прежний FIFO.
        let index = self
            .active_material
            .and_then(|active| {
                self.records
                    .iter()
                    .position(|record| record.id == active && record.prep_queued)
            })
            .or_else(|| self.records.iter().position(|record| record.prep_queued))?;
        let record = self.records.get_mut(index)?;
        record.prep_queued = false;
        Some((record.id, record.prep_generation))
    }

    pub(crate) fn requeue_preparation(&mut self, id: MaterialId) {
        if let Some(record) = self.record_mut(id) {
            record.prep_queued = true;
        }
    }

    pub(crate) fn finish_preparation(
        &mut self,
        id: MaterialId,
        generation: u64,
        result: Result<(Option<PathBuf>, usize), String>,
        linked: Vec<String>,
    ) -> bool {
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        if record.prep_generation != generation
            || record.status == PreparationStatus::Cancelled
            || record.prep_terminal_generation == generation
        {
            return false;
        }
        record.prep_terminal_generation = generation;
        match result {
            Ok((pdf, pages)) => {
                record.pdf = pdf;
                record.pages = pages;
                record.status = PreparationStatus::Ready;
                record.native_ready = record.src.is_file();
            }
            Err(error) => {
                record.status = PreparationStatus::Error(error);
                record.native_ready = false;
            }
        }
        record.linked = linked;
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    /// Terminal result подготовки не пришёл за deadline. Это не успех и не
    /// отмена: материал получает явную ошибку, а slot освобождается для
    /// следующих материалов.
    pub(crate) fn preparation_timed_out(&mut self, id: MaterialId, generation: u64) -> bool {
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        if record.prep_generation != generation
            || record.status == PreparationStatus::Cancelled
            || record.status == PreparationStatus::Ready
            || record.prep_terminal_generation == generation
        {
            return false;
        }
        record.prep_terminal_generation = generation;
        record.status = PreparationStatus::Error(
            "результат подготовки не получен; повторите подготовку".into(),
        );
        record.prep_queued = false;
        record.native_ready = false;
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn update_pages(&mut self, id: MaterialId, pages: usize) -> bool {
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        if pages == 0 || record.pages == pages {
            return false;
        }
        record.pages = pages;
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn update_identity(
        &mut self,
        id: MaterialId,
        generation: u64,
        sha256: String,
        size: u64,
    ) -> bool {
        if sha256.len() != 64 {
            return false;
        }
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        if record.hash_generation != generation {
            return false;
        }
        if record
            .sha256
            .as_deref()
            .is_some_and(|current| current.eq_ignore_ascii_case(&sha256))
            && record.size == Some(size)
        {
            record.hash_queued = false;
            return false;
        }
        record.sha256 = Some(sha256.to_ascii_lowercase());
        record.size = Some(size);
        record.hash_queued = false;
        record.native_ready = record.ready();
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn observe_identity(
        &mut self,
        id: MaterialId,
        generation: u64,
        sha256: String,
        size: u64,
    ) -> bool {
        if sha256.len() != 64 {
            return false;
        }
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        // Наблюдение Fleet sync относится только к текущему поколению hash.
        // После Retry/замены файла старый observation не восстанавливает
        // SHA-256 предыдущей подготовки.
        if record.hash_generation != generation {
            return false;
        }
        if record
            .sha256
            .as_deref()
            .is_some_and(|current| current.eq_ignore_ascii_case(&sha256))
            && record.size == Some(size)
        {
            return false;
        }
        record.sha256 = Some(sha256.to_ascii_lowercase());
        record.size = Some(size);
        record.hash_queued = false;
        record.native_ready = record.ready();
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn hash_failed(&mut self, id: MaterialId, generation: u64) {
        let Some(record) = self.record_mut(id) else { return };
        if record.hash_generation == generation {
            record.hash_queued = false;
        }
    }

    pub(crate) fn take_queued_hashes(&mut self) -> Vec<(MaterialId, u64, PathBuf)> {
        let mut queued = Vec::new();
        for record in &mut self.records {
            if record.hash_queued && record.sha256.is_none() {
                record.hash_queued = false;
                queued.push((record.id, record.hash_generation, record.src.clone()));
            }
        }
        queued
    }

    pub(crate) fn requeue_hash(&mut self, id: MaterialId) {
        if let Some(record) = self.record_mut(id) {
            if record.sha256.is_none() {
                record.hash_queued = true;
            }
        }
    }

    pub(crate) fn update_raster(
        &mut self,
        id: MaterialId,
        sha256: &str,
        ready: bool,
        slides: u32,
    ) -> bool {
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        if record
            .sha256
            .as_deref()
            .is_some_and(|current| !current.eq_ignore_ascii_case(sha256))
        {
            return false;
        }
        if record.raster_ready == ready && record.raster_slides == slides {
            return false;
        }
        record.raster_ready = ready;
        record.raster_slides = slides;
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn update_agent_readiness(
        &mut self,
        id: MaterialId,
        generation: u64,
        agents: BTreeMap<String, AgentReadiness>,
    ) -> bool {
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        if record.hash_generation != generation {
            return false;
        }
        if record.readiness_generation == generation && record.agents == agents {
            return false;
        }
        record.readiness_generation = generation;
        record.agents = agents;
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn update_transfer(
        &mut self,
        id: MaterialId,
        sha256: &str,
        status: TransferStatus,
        progress: u8,
        error: Option<String>,
    ) -> bool {
        let Some(record) = self.record_mut(id) else {
            return false;
        };
        if record
            .sha256
            .as_deref()
            .is_some_and(|current| !current.eq_ignore_ascii_case(sha256))
        {
            return false;
        }
        let progress = progress.min(100);
        if record.transfer == status
            && record.transfer_progress == progress
            && record.transfer_error == error
        {
            return false;
        }
        record.transfer = status;
        record.transfer_progress = progress;
        record.transfer_error = error;
        record.revision = record.revision.saturating_add(1);
        self.touch();
        true
    }

    pub(crate) fn snapshot(&self) -> MaterialSnapshot {
        let materials = self
            .records
            .iter()
            .map(|record| MaterialView {
                id: record.id,
                revision: record.revision,
                name: record.name.clone(),
                kind: record.kind,
                src: record.src.clone(),
                pdf: record.pdf.clone(),
                pages: record.pages,
                status: record.status.clone(),
                slides: record.slides.clone(),
                repeat: record.repeat,
                linked: record.linked.clone(),
                sha256: record.sha256.clone(),
                size: record.size,
                hash_generation: record.hash_generation,
                native_ready: record.native_ready,
                raster_ready: record.raster_ready,
                raster_slides: record.raster_slides,
                transfer: record.transfer,
                transfer_progress: record.transfer_progress,
                transfer_error: record.transfer_error.clone(),
                agents: record.agents.clone(),
                readiness_generation: record.readiness_generation,
            })
            .collect::<Vec<_>>();
        MaterialSnapshot {
            revision: self.revision,
            materials: Arc::new(materials),
            active_material: self.active_material,
        }
    }

    pub(crate) fn saved_materials(&self) -> Vec<SavedMaterial> {
        self.records
            .iter()
            .map(|record| SavedMaterial {
                name: record.name.clone(),
                src: record.src.clone(),
                repeat: record.repeat,
            })
            .collect()
    }
}

/// Та же схема каталога, что использовал legacy `App::slides_dir`: путь
/// остаётся совместимым с уже подготовленными PNG/JPEG.
fn slides_dir(root: &Path, src: &Path) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    src.hash(&mut hasher);
    if let Ok(metadata) = std::fs::metadata(src) {
        metadata.len().hash(&mut hasher);
        metadata.modified().ok().hash(&mut hasher);
    }
    root.join(format!("{:016x}", hasher.finish()))
}

pub(crate) fn kind_label(kind: MaterialKind) -> &'static str {
    match kind {
        MaterialKind::PowerPoint => "PPTX",
        MaterialKind::Pdf => "PDF",
        MaterialKind::Image => "КАРТИНКА",
        MaterialKind::Video => "ВИДЕО",
        MaterialKind::Audio => "АУДИО",
    }
}

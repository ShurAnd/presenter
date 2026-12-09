//! Application-owned lifecycle материалов: список, подготовка, identity и
//! синхронизация. Платформенные workers исполняют effects на GUI-потоке и
//! возвращают типизированные результаты с generation.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{SyncSender, TrySendError};
use std::time::{Duration, Instant};

use crate::application::material_snapshot::{
    EventSnapshot, MaterialSnapshot, TransferStatus,
};

use super::event_session::EventService;
use super::materials::{MaterialId, MaterialRecord, MaterialService, NewMaterial};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MaterialSyncSource {
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    /// Поколение hash/identity на момент публикации набора. Результат sync
    /// старого поколения не должен получать поколение нового набора.
    pub(crate) generation: u64,
}

#[derive(Clone, Debug)]
pub(crate) enum MaterialEffect {
    PrepareMaterial {
        id: MaterialId,
        generation: u64,
        worker_token: u64,
        path: PathBuf,
    },
    HashMaterial {
        id: MaterialId,
        generation: u64,
        path: PathBuf,
    },
    SyncMaterials {
        revision: u64,
        materials: Vec<MaterialSyncSource>,
    },
}

pub(crate) enum MaterialCommand {
    AddMaterials {
        materials: Vec<NewMaterial>,
        slides_root: PathBuf,
    },
    RemoveMaterial {
        id: MaterialId,
    },
    RenameMaterial {
        id: MaterialId,
        name: String,
    },
    MoveMaterial {
        id: MaterialId,
        up: bool,
    },
    SetRepeat {
        id: MaterialId,
        repeat: bool,
    },
    PrepareMaterial {
        id: MaterialId,
    },
    RetryPreparation {
        id: MaterialId,
    },
    CancelPreparation {
        id: MaterialId,
    },
    PreparationFinished {
        id: MaterialId,
        generation: u64,
        result: Result<(Option<PathBuf>, usize), String>,
        linked: Vec<String>,
    },
    IdentityReady {
        id: MaterialId,
        generation: u64,
        sha256: String,
        size: u64,
    },
    /// SHA-256, независимо подтверждённый Fleet sync/SharedCache. Это
    /// наблюдение adapter'а, а не выбор материала GUI.
    IdentityObserved {
        id: MaterialId,
        generation: u64,
        sha256: String,
        size: u64,
    },
    IdentityFailed {
        id: MaterialId,
        generation: u64,
    },
    UpdatePages {
        id: MaterialId,
        pages: usize,
    },
    UpdateRasterReadiness {
        id: MaterialId,
        sha256: String,
        ready: bool,
        slides: u32,
    },
    UpdateTransferState {
        id: MaterialId,
        sha256: String,
        status: TransferStatus,
        progress: u8,
        error: Option<String>,
    },
    SetActiveMaterial {
        id: Option<MaterialId>,
    },
    /// Повторно опубликовать полный material+audio desired set после старта
    /// или перезапуска Fleet sync handle.
    RepublishSync,
    ClearMaterials,
}

pub(crate) enum EventCommand {
    Load {
        path: PathBuf,
        fallback: Option<PathBuf>,
        slides_root: PathBuf,
    },
    Save {
        path: Option<PathBuf>,
    },
    New {
        slides_root: PathBuf,
    },
    Close,
}

/// Верхняя граница одновременно запущенных preparation workers. Разные типы
/// не блокируют друг друга: очередь выбирает первый доступный материал, а
/// PDFium/Hayro/COM workers сохраняют собственные ограничения.
const MAX_ACTIVE_PREPARATIONS: usize = 4;
/// Ограниченное время жизни preparation slot. Если terminal result потерян
/// (переполнение канала, упавший worker, отменённый GUI frame), слот
/// освобождается и материал получает явный статус неизвестного результата.
const PREPARATION_DEADLINE: Duration = Duration::from_secs(120);

pub(crate) struct MaterialRuntime {
    service: MaterialService,
    event: EventService,
    effects: SyncSender<MaterialEffect>,
    next_worker_token: u64,
    last_sync: Vec<MaterialSyncSource>,
    audio_sources: Vec<MaterialSyncSource>,
    save_retry_at: Option<Instant>,
    dirty: bool,
    active_preparations: BTreeMap<MaterialId, (u64, Instant)>,
}

impl MaterialRuntime {
    pub(crate) fn new(effects: SyncSender<MaterialEffect>) -> Self {
        Self {
            service: MaterialService::new(),
            event: EventService::default(),
            effects,
            next_worker_token: 1,
            last_sync: Vec::new(),
            audio_sources: Vec::new(),
            save_retry_at: None,
            dirty: true,
            active_preparations: BTreeMap::new(),
        }
    }

    pub(crate) fn snapshot(&self) -> (MaterialSnapshot, EventSnapshot) {
        (
            self.service.snapshot(),
            self.event.snapshot(self.service.active_material()),
        )
    }

    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn get(&self, id: MaterialId) -> Option<&MaterialRecord> {
        self.service.get(id)
    }



    pub(crate) fn handle(
        &mut self,
        command: MaterialCommand,
        now: Instant,
    ) -> Result<(), String> {
        match command {
            MaterialCommand::AddMaterials {
                materials,
                slides_root,
            } => {
                let mut added = 0usize;
                let mut rejected = Vec::new();
                for material in materials {
                    match self.service.add(material, &slides_root) {
                        Ok(_) => added += 1,
                        Err(error) => rejected.push(error),
                    }
                }
                if added == 0 {
                    return Err(if rejected.is_empty() {
                        "материалы не добавлены".into()
                    } else {
                        rejected.join("; ")
                    });
                }
                self.event.mark_changed();
                self.dirty = true;
                self.emit_preparations();
                self.emit_hashes();
                if !rejected.is_empty() {
                    crate::jlog!(
                        "[Materials] add_partial added={added} rejected={:?}",
                        rejected
                    );
                }
            }
            MaterialCommand::RemoveMaterial { id } => {
                if self.service.remove(id).is_none() {
                    return Err("материал не найден".into());
                }
                self.active_preparations.remove(&id);
                self.event.mark_changed();
                self.dirty = true;
            }
            MaterialCommand::RenameMaterial { id, name } => {
                self.service.rename(id, name)?;
                self.event.mark_changed();
                self.dirty = true;
            }
            MaterialCommand::MoveMaterial { id, up } => {
                if !self.service.move_material(id, up) {
                    return Err("перемещение невозможно".into());
                }
                self.event.mark_changed();
                self.dirty = true;
            }
            MaterialCommand::SetRepeat { id, repeat } => {
                if !self.service.set_repeat(id, repeat) {
                    return Err("материал не найден".into());
                }
                self.event.mark_changed();
                self.dirty = true;
            }
            // Ниже dirty выставляется только при фактическом изменении, чтобы
            // частые observations transfer/raster не пересоздавали snapshot.
            MaterialCommand::PrepareMaterial { id } => {
                if self.service.queue_preparation(id).is_none() {
                    return Err("материал не найден".into());
                }
                self.dirty = true;
                self.emit_preparations();
                self.emit_hashes();
            }
            MaterialCommand::RetryPreparation { id } => {
                if self.service.retry_preparation(id).is_none() {
                    return Err("материал не найден".into());
                }
                self.dirty = true;
                self.emit_preparations();
                self.emit_hashes();
            }
            MaterialCommand::CancelPreparation { id } => {
                if !self.service.cancel_preparation(id) {
                    return Err("материал не найден".into());
                }
                self.active_preparations.remove(&id);
                self.dirty = true;
            }
            MaterialCommand::PreparationFinished {
                id,
                generation,
                result,
                linked,
            } => {
                let ok = self
                    .service
                    .finish_preparation(id, generation, result, linked);
                if self
                    .active_preparations
                    .get(&id)
                    .is_some_and(|(active, _)| *active == generation)
                {
                    self.active_preparations.remove(&id);
                }
                if !ok {
                    crate::jlog!(
                        "[Materials] stale_preparation_result id={id} generation={generation}"
                    );
                }
                self.dirty = true;
                self.emit_preparations();
            }
            MaterialCommand::IdentityReady {
                id,
                generation,
                sha256,
                size,
            } => {
                self.dirty |= self.service.update_identity(id, generation, sha256, size);
            }
            MaterialCommand::IdentityObserved {
                id,
                generation,
                sha256,
                size,
            } => {
                self.dirty |= self.service.observe_identity(id, generation, sha256, size);
            }
            MaterialCommand::IdentityFailed { id, generation } => {
                self.service.hash_failed(id, generation);
            }
            MaterialCommand::UpdatePages { id, pages } => {
                self.dirty |= self.service.update_pages(id, pages);
            }
            MaterialCommand::UpdateRasterReadiness {
                id,
                sha256,
                ready,
                slides,
            } => {
                self.dirty |= self.service.update_raster(id, &sha256, ready, slides);
            }
            MaterialCommand::UpdateTransferState {
                id,
                sha256,
                status,
                progress,
                error,
            } => {
                self.dirty |= self
                    .service
                    .update_transfer(id, &sha256, status, progress, error);
            }
            MaterialCommand::SetActiveMaterial { id } => {
                self.dirty |= self.service.set_active(id);
            }
            MaterialCommand::RepublishSync => {
                self.last_sync.clear();
                self.emit_sync();
            }
            MaterialCommand::ClearMaterials => {
                self.service.clear();
                self.active_preparations.clear();
                self.event.mark_changed();
                self.dirty = true;
            }
        }
        self.emit_sync();
        let _ = now;
        Ok(())
    }

    pub(crate) fn handle_event(
        &mut self,
        command: EventCommand,
        now: Instant,
    ) -> Result<(), String> {
        match command {
            EventCommand::Load {
                path,
                fallback,
                slides_root,
            } => {
                // Сначала читаем во временный Vec. При ошибке текущий список
                // остаётся рабочим и не уничтожается.
                let saved = self.event.open(path, fallback)?;
                self.service.clear();
                self.active_preparations.clear();
                let mut missing = 0usize;
                for material in saved {
                    if material.src.is_file() {
                        if let Err(error) =
                            self.service.add_saved(material, &slides_root)
                        {
                            crate::jlog!("[Materials] event_item_rejected: {error}");
                        }
                    } else {
                        missing += 1;
                    }
                }
                // Загрузка не делает мероприятие грязным: dirty появляется
                // только после изменения списка/порядка/имени.
                self.dirty = true;
                self.emit_preparations();
                self.emit_hashes();
                if missing > 0 {
                    crate::jlog!("[Materials] event_missing_files count={missing}");
                }
            }
            EventCommand::Save { path } => {
                let materials = self.service.saved_materials();
                self.event.save(&materials, self.service.revision(), path)?;
                self.save_retry_at = None;
                self.dirty = true;
            }
            EventCommand::New { slides_root } => {
                let _ = slides_root;
                self.service.clear();
                self.active_preparations.clear();
                self.event.new_event();
                self.dirty = true;
            }
            EventCommand::Close => {
                self.service.clear();
                self.active_preparations.clear();
                self.event.close();
                self.dirty = true;
            }
        }
        self.emit_sync();
        let _ = now;
        Ok(())
    }

    /// Периодическая прикладная работа: durable save и повторная публикация
    /// effects, если ограниченная очередь была занята. Не зависит от repaint.
    pub(crate) fn tick(&mut self, now: Instant) {
        self.expire_preparations(now);
        self.emit_preparations();
        self.emit_hashes();
        self.emit_sync();
        if self.event.dirty() && self.save_retry_at.is_none_or(|at| now >= at) {
            let materials = self.service.saved_materials();
            match self
                .event
                .save(&materials, self.service.revision(), None)
            {
                Ok(()) => {
                    self.save_retry_at = None;
                    self.dirty = true;
                }
                Err(error) => {
                    crate::jlog!("[Materials] autosave_failed: {error}");
                    self.save_retry_at = Some(now + Duration::from_secs(2));
                    self.dirty = true;
                }
            }
        }
    }

    pub(crate) fn shutdown(&mut self, now: Instant) -> Result<(), String> {
        self.active_preparations.clear();
        if self.event.dirty() {
            let materials = self.service.saved_materials();
            if let Err(error) = self.event.save(&materials, self.service.revision(), None) {
                crate::jlog!("[Materials] shutdown_save_failed: {error}");
                return Err(error);
            }
        }
        let _ = now;
        Ok(())
    }

    pub(crate) fn sync_sources(&self) -> Vec<MaterialSyncSource> {
        self.service
            .records()
            .iter()
            .map(|record| MaterialSyncSource {
                key: format!("i:{}", record.id),
                name: record.name.clone(),
                path: record.src.clone(),
                generation: record.hash_generation,
            })
            .collect()
    }

    fn expire_preparations(&mut self, now: Instant) {
        let expired: Vec<(MaterialId, u64)> = self
            .active_preparations
            .iter()
            .filter(|(_, (_, started))| {
                now.saturating_duration_since(*started) >= PREPARATION_DEADLINE
            })
            .map(|(id, (generation, _))| (*id, *generation))
            .collect();
        for (id, generation) in expired {
            self.active_preparations.remove(&id);
            if self.service.preparation_timed_out(id, generation) {
                crate::jlog!(
                    "[Materials] preparation_timeout id={id} generation={generation}; slot released"
                );
                self.dirty = true;
            }
        }
    }

    fn emit_preparations(&mut self) {
        while self.active_preparations.len() < MAX_ACTIVE_PREPARATIONS {
            let Some((id, generation)) = self.service.next_queued_preparation() else {
                break;
            };
            let Some(record) = self.service.get(id) else { continue };
            let worker_token = self.next_worker_token;
            self.next_worker_token = self.next_worker_token.wrapping_add(1).max(1);
            let effect = MaterialEffect::PrepareMaterial {
                id,
                generation,
                worker_token,
                path: record.src.clone(),
            };
            match self.effects.try_send(effect) {
                Ok(()) => {
                    self.active_preparations.insert(id, (generation, Instant::now()));
                }
                Err(TrySendError::Full(_)) => {
                    self.service.requeue_preparation(id);
                    crate::jlog!("[Materials] prepare_effect_queue_full id={id}");
                    break;
                }
                Err(TrySendError::Disconnected(_)) => {
                    self.service.requeue_preparation(id);
                    break;
                }
            }
        }
    }

    fn emit_hashes(&mut self) {
        for (id, generation, path) in self.service.take_queued_hashes() {
            let effect = MaterialEffect::HashMaterial {
                id,
                generation,
                path,
            };
            if let Err(TrySendError::Full(_)) = self.effects.try_send(effect) {
                self.service.requeue_hash(id);
                crate::jlog!("[Materials] hash_effect_queue_full id={id}");
            }
        }
    }

    /// Прикладной audio owner передаёт сюда только стабильные дескрипторы
    /// треков. Publication всегда содержит полный набор material+audio.
    pub(crate) fn set_audio_sources(&mut self, sources: Vec<MaterialSyncSource>) {
        if self.audio_sources == sources {
            return;
        }
        self.audio_sources = sources;
        self.emit_sync();
    }

    fn emit_sync(&mut self) {
        let mut materials = self.sync_sources();
        materials.extend(self.audio_sources.iter().cloned());
        if materials == self.last_sync {
            return;
        }
        let revision = self.service.revision();
        let effect = MaterialEffect::SyncMaterials {
            revision,
            materials: materials.clone(),
        };
        match self.effects.try_send(effect) {
            Ok(()) => {
                self.last_sync = materials;
            }
            Err(TrySendError::Full(_)) => {
                crate::jlog!("[Materials] sync_effect_queue_full");
            }
            Err(TrySendError::Disconnected(_)) => {
                crate::jlog!("[Materials] sync_effect_disconnected");
            }
        }
    }
}



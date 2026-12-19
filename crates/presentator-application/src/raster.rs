//! Application-owned Raster request/priority. Платформенная подготовка PNG и
//! публикация задач в sync worker остаются в `raster.rs`/GUI adapter.

use presentator_core::material::MaterialKind;
use presentator_fleet::sync::{RasterSource, Snapshot as SyncSnapshot};

use super::material_snapshot::MaterialSnapshot;
use super::preview::PreviewSnapshot;
use super::show::ShowSnapshot;

/// Порт существующего application-owned sync worker для платформенной
/// RasterPreparation. Выбор desired target остаётся в RasterService.
pub trait RasterSyncPort {
    fn raster_snapshot(&self) -> SyncSnapshot;
    fn set_raster_tasks(&self, sources: Vec<RasterSource>) -> Result<(), String>;
}

/// Существующий worker как порт для интеграционных сценариев. Production GUI
/// использует ApplicationHandle, а не собственный handle.
impl RasterSyncPort for presentator_fleet::sync::Handle {
    fn raster_snapshot(&self) -> SyncSnapshot {
        self.snapshot()
    }

    fn set_raster_tasks(&self, sources: Vec<RasterSource>) -> Result<(), String> {
        self.set_raster_tasks(sources)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RasterPriority {
    #[default]
    Idle,
    Active,
    Explicit,
}

#[derive(Clone, Debug, Default)]
pub struct RasterSnapshot {
    pub revision: u64,
    pub generation: u64,
    pub active_need: bool,
    pub item_id: Option<u64>,
    pub priority: RasterPriority,
    /// Адресные Agent, которым нужны Raster-слайды текущей группы.
    pub target_agents: Vec<String>,
    /// `true` — историческая фоновая подготовка для всех совместимых Agent
    /// (нет активной Raster-группы). `false` — использовать только
    /// `target_agents`, даже если список пуст.
    pub all_agents: bool,
    pub prepare_generation: u64,
    /// Материал явного запроса подготовки (кнопка/офлайн-экспорт).
    pub prepare_item: Option<u64>,
    /// Recovery target: материал и слайд, который нужно подготовить первым.
    pub recovery_target: Option<(u64, u32)>,
}

#[derive(Clone, Debug)]
pub enum RasterCommand {
    /// Явная подготовка всей презентации (кнопка оператора).
    PrepareItem(u64),
    Cancel,
}

pub struct RasterService {
    explicit: Option<(u64, u64)>,
    prepare_attempt: u64,
    generation: u64,
    snapshot: RasterSnapshot,
    dirty: bool,
}

impl Default for RasterService {
    fn default() -> Self {
        Self {
            explicit: None,
            prepare_attempt: 0,
            generation: 0,
            snapshot: RasterSnapshot::default(),
            dirty: true,
        }
    }
}

impl RasterService {
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn snapshot(&self) -> RasterSnapshot {
        self.snapshot.clone()
    }

    pub fn shutdown(&mut self) -> bool {
        let pending = self.explicit.is_some()
            || self.snapshot.prepare_item.is_some()
            || self.snapshot.recovery_target.is_some()
            || self.snapshot.active_need;
        self.explicit = None;
        self.snapshot = RasterSnapshot::default();
        self.dirty = true;
        pending
    }

    pub fn handle(&mut self, command: RasterCommand) {
        match command {
            RasterCommand::PrepareItem(id) => {
                self.prepare_attempt = self.prepare_attempt.wrapping_add(1).max(1);
                self.explicit = Some((id, self.prepare_attempt));
                self.dirty = true;
            }
            RasterCommand::Cancel => {
                self.explicit = None;
                self.prepare_attempt = self.prepare_attempt.wrapping_add(1).max(1);
                self.dirty = true;
            }
        }
    }

    pub fn update(
        &mut self,
        materials: &MaterialSnapshot,
        show: &ShowSnapshot,
        preview: &PreviewSnapshot,
    ) {
        let active = show.active();
        let active_need = active.is_some_and(|active| {
            !active.closing
                && active.kind == Some(MaterialKind::PowerPoint)
                && active
                    .participants
                    .values()
                    .any(|participant| {
                        participant.display_mode == presentator_core::material::DisplayMode::Raster
                    })
        });
        let active_item = active.and_then(|active| {
            if active.kind != Some(MaterialKind::PowerPoint) {
                return None;
            }
            materials
                .materials
                .iter()
                .find(|material| {
                    material.sha256.as_deref().is_some_and(|sha| {
                        sha.eq_ignore_ascii_case(&active.material.sha256)
                    })
                })
                .map(|material| material.id)
        });
        let explicit_item = self.explicit.and_then(|(id, attempt)| {
            (materials.get(id).is_some_and(|material| {
                material.kind == MaterialKind::PowerPoint
            }))
            .then_some((id, attempt))
        });
        let selected_item = preview
            .material_id
            .filter(|id| {
                materials.get(*id).is_some_and(|material| {
                    material.kind == MaterialKind::PowerPoint
                })
            });
        let (item_id, priority) = if active_need {
            (active_item.or(explicit_item.map(|(id, _)| id)), RasterPriority::Active)
        } else if let Some((id, _)) = explicit_item {
            (Some(id), RasterPriority::Explicit)
        } else if selected_item.is_some() {
            (selected_item, RasterPriority::Explicit)
        } else {
            (None, RasterPriority::Idle)
        };
        let recovery_target = active.and_then(|active| {
            let recovering = active.participants.values().any(|participant| {
                if participant.display_mode != presentator_core::material::DisplayMode::Raster {
                    return false;
                }
                if participant.recovery.is_some() {
                    return true;
                }
                !participant.locally_closed
                    && participant.display_transition.as_ref().is_some_and(|transition| {
                        transition.desired == presentator_core::material::DisplayMode::Raster
                            && transition.phase
                                != crate::show_coordinator::DisplayTransitionPhase::Failed
                    })
            });
            if !recovering {
                return None;
            }
            let slide = active.target_slide.index()?;
            let item = materials
                .materials
                .iter()
                .find(|material| {
                    material
                        .sha256
                        .as_deref()
                        .is_some_and(|sha| sha.eq_ignore_ascii_case(&active.material.sha256))
                })
                .map(|material| material.id)?;
            Some((item, slide))
        });
        let explicit_generation = explicit_item.map(|(_, attempt)| attempt).unwrap_or(0);
        let target_agents: Vec<String> = active
            .map(|active| {
                active
                    .participants
                    .values()
                    .filter(|participant| {
                        !participant.locally_closed
                            && participant.display_mode == presentator_core::material::DisplayMode::Raster
                    })
                    .map(|participant| participant.agent_id.clone())
                    .collect()
            })
            .unwrap_or_default();
        let all_agents = !active_need;
        let changed = self.snapshot.active_need != active_need
            || self.snapshot.item_id != item_id
            || self.snapshot.priority != priority
            || self.snapshot.prepare_generation != explicit_generation
            || self.snapshot.recovery_target != recovery_target
            || self.snapshot.all_agents != all_agents
            || self.snapshot.target_agents != target_agents;
        if changed {
            self.generation = self.generation.wrapping_add(1).max(1);
            self.dirty = true;
        }
        self.snapshot = RasterSnapshot {
            revision: self.snapshot.revision.saturating_add(1),
            generation: self.generation,
            active_need,
            item_id,
            priority,
            target_agents,
            all_agents,
            prepare_generation: explicit_generation,
            prepare_item: explicit_item.map(|(id, _)| id),
            recovery_target,
        };
    }
}

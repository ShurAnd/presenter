//! Прикладное состояние мероприятия: путь, dirty state и durable-запись.
//!
//! Формат остаётся прежним `list_<port>.json` (`SavedMaterial`). Сервис не
//! владеет материалами; он получает их снимок у `MaterialService` в момент
//! записи. Ошибка загрузки не заменяет текущее рабочее состояние.

use std::path::{Path, PathBuf};

use super::material_snapshot::{EventSnapshot, EventState};
use super::materials::SavedMaterial;

pub struct EventService {
    event_id: u64,
    next_event_id: u64,
    name: String,
    path: Option<PathBuf>,
    fallback: Option<PathBuf>,
    dirty: bool,
    saved_revision: u64,
    state: EventState,
    revision: u64,
}

impl Default for EventService {
    fn default() -> Self {
        Self {
            event_id: 0,
            next_event_id: 1,
            name: String::new(),
            path: None,
            fallback: None,
            dirty: false,
            saved_revision: 0,
            state: EventState::Idle,
            revision: 0,
        }
    }
}

impl EventService {
    pub fn snapshot(&self, active_material: Option<u64>) -> EventSnapshot {
        EventSnapshot {
            revision: self.revision,
            event_id: self.event_id,
            name: self.name.clone(),
            path: self.path.clone(),
            dirty: self.dirty,
            saved_revision: self.saved_revision,
            state: self.state.clone(),
            active_material,
        }
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn can_autosave(&self) -> bool {
        self.path.is_some()
    }

    pub fn mark_changed(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.dirty = true;
        if self.event_id == 0 {
            self.event_id = self.next_event_id;
            self.next_event_id = self.next_event_id.saturating_add(1).max(1);
        }
        if !matches!(self.state, EventState::Error(_)) {
            self.state = EventState::Ready;
        }
    }

    pub fn new_event(&mut self) {
        self.event_id = self.next_event_id;
        self.next_event_id = self.next_event_id.saturating_add(1).max(1);
        self.name = self
            .path
            .as_ref()
            .and_then(|path| path.file_stem())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Мероприятие".into());
        self.dirty = true;
        self.saved_revision = 0;
        self.state = EventState::Ready;
        self.revision = self.revision.saturating_add(1);
    }

    pub fn open(
        &mut self,
        path: PathBuf,
        fallback: Option<PathBuf>,
    ) -> Result<Vec<SavedMaterial>, String> {
        self.state = EventState::Loading;
        let source = [Some(path.clone()), fallback.clone()]
            .into_iter()
            .flatten()
            .find(|candidate| candidate.is_file());
        let Some(source) = source else {
            self.path = Some(path);
            self.fallback = fallback;
            self.event_id = self.next_event_id;
            self.next_event_id = self.next_event_id.saturating_add(1).max(1);
            self.name = self
                .path
                .as_ref()
                .map(|path| self.event_name(path))
                .unwrap_or_else(|| "Мероприятие".into());
            self.dirty = false;
            self.revision = self.revision.saturating_add(1);
            self.saved_revision = self.revision;
            self.state = EventState::Ready;
            return Ok(Vec::new());
        };
        let text = match std::fs::read_to_string(&source) {
            Ok(text) => text,
            Err(error) => {
                let error = format!("не удалось прочитать мероприятие: {error}");
                self.state = EventState::Error(error.clone());
                return Err(error);
            }
        };
        let saved: Vec<SavedMaterial> = match serde_json::from_str(&text) {
            Ok(saved) => saved,
            Err(error) => {
                let error = format!("мероприятие повреждено: {error}");
                self.state = EventState::Error(error.clone());
                return Err(error);
            }
        };
        self.path = Some(path);
        self.fallback = fallback;
        self.event_id = self.next_event_id;
        self.next_event_id = self.next_event_id.saturating_add(1).max(1);
        self.name = self.event_name(&source);
        self.dirty = false;
        self.revision = self.revision.saturating_add(1);
        self.saved_revision = self.revision;
        self.state = EventState::Ready;
        presentator_diagnostics::jlog!(
            "[Materials] event_opened path={} materials={}",
            source.display(),
            saved.len()
        );
        Ok(saved)
    }

    fn event_name(&self, source: &Path) -> String {
        source
            .file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Мероприятие".into())
    }

    pub fn close(&mut self) {
        self.path = None;
        self.fallback = None;
        self.dirty = false;
        self.state = EventState::Idle;
        self.name.clear();
        self.event_id = 0;
        self.revision = self.revision.saturating_add(1);
    }

    /// Сохранить материалы. `revision` — ревизия MaterialService, к которой
    /// относится снимок. Если запись не подтверждена, dirty остаётся true.
    pub fn save(
        &mut self,
        materials: &[SavedMaterial],
        revision: u64,
        path: Option<PathBuf>,
    ) -> Result<(), String> {
        let target = path.or_else(|| self.path.clone()).ok_or_else(|| {
            "не задан путь мероприятия; сохранение невозможно".to_string()
        })?;
        self.state = EventState::Saving;
        let text = serde_json::to_string_pretty(materials)
            .map_err(|error| format!("не удалось сериализовать мероприятие: {error}"))?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!("не удалось создать папку мероприятия: {error}")
            })?;
        }
        let tmp = target.with_extension("json.tmp");
        if let Err(error) = std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, &target)) {
            let _ = std::fs::remove_file(&tmp);
            self.state = EventState::Error(format!("не удалось сохранить мероприятие: {error}"));
            return Err(format!("не удалось сохранить мероприятие: {error}"));
        }
        self.path = Some(target.clone());
        self.saved_revision = revision;
        // Runtime сериализует команды: material revision не может измениться
        // посреди write. Более новая правка после записи снова выставит dirty.
        self.dirty = false;
        self.state = EventState::Ready;
        self.revision = self.revision.saturating_add(1);
        self.name = self.event_name(&target);
        presentator_diagnostics::jlog!(
            "[Materials] event_saved path={} materials={}",
            target.display(),
            materials.len()
        );
        Ok(())
    }
}




#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_event_path_keeps_dirty_without_autosave_attempt() {
        let mut service = EventService::default();
        service.new_event();
        assert!(service.dirty());
        assert!(!service.can_autosave());
        assert!(service.save(&[], 1, None).is_err());
        assert!(service.dirty());
    }
}

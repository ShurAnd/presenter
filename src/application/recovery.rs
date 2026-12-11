//! Прикладной владелец восстановления активного мероприятия.
//!
//! `ActiveShowStore`, ожидание решения оператора и сроки сохранения теперь
//! принадлежат runtime, а не `eframe::App`. GUI формирует наблюдение о показе
//! и выполняет доменное восстановление ShowCoordinator, но не планирует
//! запись, не хранит writer lock и не решает, когда сохранять.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::fleet::recovery::{self, ActiveShowStore, LoadOutcome, SavedActiveShow};
use presentator_storage::ports::FileLockProvider;

use super::commands::RecoveryObservation;
use super::snapshot::RecoveryView;

/// Как часто адаптер может присылать содержательный снимок показа.
pub(crate) const OBSERVATION_INTERVAL: Duration = Duration::from_millis(250);
/// Как часто проверяется необходимость закрыть восстановленное мероприятие.
const FINISH_POLL: Duration = Duration::from_secs(1);

pub(crate) struct RecoveryService {
    store: ActiveShowStore,
    #[cfg(test)]
    locks: Arc<dyn FileLockProvider>,
    prompt: Option<Arc<SavedActiveShow>>,
    enabled: bool,
    load_error: Option<String>,
    finish_pending: bool,
    source_error: Option<String>,
    chairman_hint: Option<String>,
    material_source: Option<String>,
    material_item_id: Option<u64>,
    last_observation: Option<RecoveryObservation>,
    last_request_at: Option<Instant>,
    last_observation_sent_at: Option<Instant>,
    last_finish_poll: Option<Instant>,
    last_saved_revision: Option<u64>,
    last_store_error: Option<String>,
    dirty: bool,
}

impl RecoveryService {
    pub(crate) fn open(path: PathBuf, locks: Arc<dyn FileLockProvider>) -> Self {
        let mut service = Self {
            store: ActiveShowStore::open(path, locks.clone()),
            #[cfg(test)]
            locks,
            prompt: None,
            enabled: false,
            load_error: None,
            finish_pending: false,
            source_error: None,
            chairman_hint: None,
            material_source: None,
            material_item_id: None,
            last_observation: None,
            last_request_at: None,
            last_observation_sent_at: None,
            last_finish_poll: None,
            last_saved_revision: None,
            last_store_error: None,
            dirty: true,
        };
        service.reload();
        service
    }

    /// Runtime без доступа к файлу (например, Agent). Сохранение отключено,
    /// но интерфейсные состояния остаются определёнными.
    pub(crate) fn disabled(reason: &str, _locks: Arc<dyn FileLockProvider>) -> Self {
        Self {
            store: ActiveShowStore::disabled(reason),
            #[cfg(test)]
            locks: _locks,
            prompt: None,
            enabled: false,
            load_error: None,
            finish_pending: false,
            source_error: None,
            chairman_hint: None,
            material_source: None,
            material_item_id: None,
            last_observation: None,
            last_request_at: None,
            last_observation_sent_at: None,
            last_finish_poll: None,
            last_saved_revision: None,
            last_store_error: None,
            dirty: true,
        }
    }

    fn reload(&mut self) {
        self.prompt = None;
        self.load_error = None;
        self.source_error = None;
        self.chairman_hint = None;
        self.material_source = None;
        self.material_item_id = None;
        self.last_observation = None;
        self.dirty = true;
        if self.store.write_disabled() {
            self.load_error = self
                .store
                .last_error()
                .map(|error| format!("состояние недоступно: {error}"))
                .or_else(|| Some("состояние используется другим Controller".into()));
            self.enabled = false;
            return;
        }
        match recovery::load(self.store.path()) {
            LoadOutcome::Missing => {
                self.enabled = true;
            }
            LoadOutcome::Loaded(saved) => {
                self.material_source = saved.material.source.clone();
                self.material_item_id = saved.material.item_id;
                self.prompt = Some(Arc::new(*saved));
                self.enabled = false;
            }
            LoadOutcome::Completed => {
                let _ = self.store.clear_completed();
                self.enabled = true;
            }
            LoadOutcome::Unsupported(version) => {
                self.load_error = Some(format!(
                    "Файл состояния создан другой версией (формат {version}); восстановление не выполнено"
                ));
                self.enabled = false;
            }
            LoadOutcome::Invalid(error) => {
                self.load_error = Some(format!(
                    "Не удалось прочитать состояние мероприятия: {error}"
                ));
                self.enabled = false;
            }
        }
    }

    pub(crate) fn observe(&mut self, observation: RecoveryObservation) {
        self.last_observation = Some(observation);
    }

    /// Повторное чтение по явной команде. В отличие от старта, уже известное
    /// наблюдение сохраняется: reload не должен терять текущий показ.
    pub(crate) fn reload_for_command(&mut self) {
        let observation = self.last_observation.take();
        self.reload();
        self.last_observation = observation;
    }

    #[cfg(test)]
    pub(crate) fn replace_store_for_tests(&mut self, path: std::path::PathBuf) {
        self.store = ActiveShowStore::open(path, self.locks.clone());
        self.reload();
    }

    #[cfg(test)]
    pub(crate) fn set_prompt_for_tests(&mut self, saved: Arc<SavedActiveShow>) {
        self.prompt = Some(saved);
        self.enabled = false;
        self.dirty = true;
    }

    #[cfg(test)]
    pub(crate) fn set_enabled_for_tests(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.dirty = true;
    }

    /// Один срок runtime: забрать результаты записи и, не чаще 250 мс,
    /// запросить сохранение последнего наблюдения.
    pub(crate) fn tick(&mut self, now: Instant) {
        self.store.tick(now);
        if let Some(saved_at) = self.store.last_saved_at() {
            if self.last_saved_revision != Some(saved_at) {
                self.last_saved_revision = Some(saved_at);
                self.dirty = true;
            }
        }
        let store_error = self.store.last_error().map(str::to_string);
        if self.last_store_error != store_error {
            self.last_store_error = store_error;
            self.dirty = true;
        }
        if !self.enabled || self.prompt.is_some() || self.load_error.is_some() {
            return;
        }
        let Some(observation) = self.last_observation.as_ref() else { return };
        if self.last_request_at.is_some_and(|at| now.duration_since(at) < OBSERVATION_INTERVAL) {
            return;
        }
        self.last_request_at = Some(now);
        if let Some(saved) = &observation.saved {
            if self.store.request(saved).is_ok() {
                self.dirty = true;
            }
        } else if !observation.active && !observation.retired && self.store.tracking() {
            if self.store.clear_completed().is_ok() {
                self.dirty = true;
            }
        }
    }

    /// Нужно ли попросить адаптер сформировать наблюдение.
    pub(crate) fn observation_due(&self, now: Instant) -> bool {
        let show_active = self
            .last_observation
            .as_ref()
            .is_none_or(|observation| observation.active || observation.retired);
        self.enabled
            && show_active
            && self.prompt.is_none()
            && self.load_error.is_none()
            && self
                .last_observation_sent_at
                .is_none_or(|at| now.duration_since(at) >= OBSERVATION_INTERVAL)
    }

    pub(crate) fn mark_observation_requested(&mut self, now: Instant) {
        self.last_observation_sent_at = Some(now);
        self.dirty = true;
    }

    /// Пора повторить Close восстановленного мероприятия.
    pub(crate) fn finish_due(&mut self, now: Instant) -> bool {
        if !self.finish_pending
            || self.prompt.is_some()
            || self.load_error.is_some()
            || !self.last_observation.as_ref().is_some_and(|observation| observation.controller_active)
        {
            return false;
        }
        if self.last_finish_poll.is_some_and(|at| now.duration_since(at) < FINISH_POLL) {
            return false;
        }
        self.last_finish_poll = Some(now);
        true
    }

    pub(crate) fn save_critical(
        &mut self,
        saved: Option<&SavedActiveShow>,
        active: bool,
    ) -> Result<(), String> {
        if self.prompt.is_some() {
            return Err("решение о восстановлении ещё не принято".into());
        }
        if !self.enabled {
            return if self.load_error.is_some() {
                Err("сохранение состояния восстановления недоступно".into())
            } else {
                Ok(())
            };
        }
        let result = match saved {
            Some(saved) => self.store.request_critical(saved),
            None if !active && self.store.tracking() => self.store.clear_completed(),
            None => Err("нет активного мероприятия для сохранения".into()),
        };
        // Критическая запись — новое последнее известное состояние. Иначе
        // следующий 250-мс tick мог бы затереть Closing прежним Active.
        self.remember_saved(saved, active);
        self.dirty = true;
        result
    }

    fn remember_saved(&mut self, saved: Option<&SavedActiveShow>, active: bool) {
        let saved = saved.map(|state| Arc::new(state.clone()));
        match &mut self.last_observation {
            Some(observation) => {
                observation.saved = saved;
                observation.active = active;
            }
            None => {
                self.last_observation = Some(RecoveryObservation {
                    saved,
                    active,
                    retired: false,
                    controller_active: false,
                });
            }
        }
    }

    pub(crate) fn flush(&mut self, saved: Option<&SavedActiveShow>, active: bool) -> Result<(), String> {
        if !self.enabled || self.prompt.is_some() {
            return Ok(());
        }
        let result = match saved {
            Some(saved) => self.store.flush(Some(saved)),
            None if !active && self.store.tracking() => self.store.clear_completed(),
            None => self.store.flush(None),
        };
        self.remember_saved(saved, active);
        self.dirty = true;
        result
    }

    pub(crate) fn take_prompt(&mut self) -> (Option<Arc<SavedActiveShow>>, bool) {
        let prompt = self.prompt.take();
        self.dirty = true;
        (prompt, self.finish_pending)
    }

    pub(crate) fn discard(&mut self) -> Result<(), String> {
        if self.store.write_disabled() {
            return Err(
                "Состояние занято другим экземпляром Controller; очистка не выполнена".into()
            );
        }
        let result = self.store.clear_completed();
        self.prompt = None;
        self.load_error = None;
        self.enabled = true;
        self.finish_pending = false;
        self.source_error = None;
        self.chairman_hint = None;
        self.material_source = None;
        self.material_item_id = None;
        self.last_observation = None;
        self.dirty = true;
        result
    }

    pub(crate) fn cancel_pending(&mut self) {
        self.store.cancel_pending();
        self.dirty = true;
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.dirty = true;
        }
    }

    pub(crate) fn set_finish_pending(&mut self, pending: bool) {
        if self.finish_pending != pending {
            self.finish_pending = pending;
            self.dirty = true;
        }
    }

    pub(crate) fn set_material_hint(&mut self, source: Option<String>, item_id: Option<u64>) {
        if self.material_source != source || self.material_item_id != item_id {
            self.material_source = source;
            self.material_item_id = item_id;
            self.dirty = true;
        }
    }

    pub(crate) fn set_chairman_hint(&mut self, chairman: Option<String>) {
        if self.chairman_hint != chairman {
            self.chairman_hint = chairman;
            self.dirty = true;
        }
    }

    pub(crate) fn set_source_error(&mut self, error: Option<String>) {
        if self.source_error != error {
            self.source_error = error;
            self.dirty = true;
        }
    }

    /// Перенести последнее наблюдение в store при остановке runtime.
    /// Ошибка возвращается вызывающему и попадает в `ShutdownReport`, а не
    /// игнорируется.
    pub(crate) fn shutdown_flush(&mut self) -> Result<(), String> {
        if !self.enabled || self.prompt.is_some() {
            return Ok(());
        }
        let saved = self.last_observation.as_ref().and_then(|observation| observation.saved.clone());
        let active = self.last_observation.as_ref().is_some_and(|observation| observation.active);
        match saved {
            Some(saved) => self.store.flush(Some(&saved)),
            None if !active && self.store.tracking() => self.store.clear_completed(),
            None => self.store.flush(None),
        }
    }

    pub(crate) fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub(crate) fn view(&self) -> RecoveryView {
        RecoveryView {
            enabled: self.enabled,
            prompt: self.prompt.clone(),
            load_error: self.load_error.clone(),
            finish_pending: self.finish_pending,
            source_error: self.source_error.clone(),
            chairman_hint: self.chairman_hint.clone(),
            material_source: self.material_source.clone(),
            material_item_id: self.material_item_id,
            write_disabled: self.store.write_disabled(),
            store_error: self.store.last_error().map(str::to_string),
            last_saved_at: self.store.last_saved_at(),
            tracking: self.store.tracking(),
        }
    }
}

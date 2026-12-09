//! Прикладной владелец ShowCoordinator без egui и без второго координатора.
//!
//! Пакет №5.3.2 выполняет ShowService на том же потоке, что и legacy GUI.
//! Сетевые, raster и платформенные effects пока исполняет существующий
//! `dispatch_navigation_plan`; это следующая граница, а не текущая.
//!
//! Чтение состояния идёт через `Deref<Target = ShowCoordinator>` (read-only).
//! Мутации, ещё не переведённые на методы ShowService, явно помечены
//! `transitional_mut()` и количественно учитываются в отчёте.

use std::collections::{BTreeMap, HashSet};
use std::ops::Deref;
use std::time::Instant;

use crate::fleet::protocol::{ChairmanAuthorityState, FileMeta, NativeAction};
use crate::material::{DisplayMode, MaterialKind, NavigationAvailability, ShowPosition};
use crate::show_coordinator::{
    ControlSource, NavigationPlan, Participant, ShowCoordinator, SlideCommand, StartPlan,
};

/// Компактный immutable снимок show state для GUI/probe. Не содержит
/// mutable coordinator и не клонирует всю внутреннюю структуру.
#[derive(Clone, Debug)]
pub(crate) struct ShowParticipantSnapshot {
    pub(crate) agent_id: String,
    pub(crate) session_id: u64,
    pub(crate) show_id: u64,
    pub(crate) desired_mode: DisplayMode,
    pub(crate) confirmed_mode: Option<DisplayMode>,
    pub(crate) online: bool,
    pub(crate) phase: crate::fleet::protocol::PresentationPhase,
    pub(crate) slide: Option<u32>,
    pub(crate) click: Option<i32>,
    pub(crate) locally_closed: bool,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct ShowSnapshot {
    pub(crate) group_id: Option<u64>,
    pub(crate) material: Option<FileMeta>,
    pub(crate) kind: Option<MaterialKind>,
    pub(crate) target: Option<ShowPosition>,
    pub(crate) target_click: Option<i32>,
    pub(crate) total_slides: Option<u32>,
    pub(crate) closing: bool,
    pub(crate) restoring: bool,
    pub(crate) participants: Vec<ShowParticipantSnapshot>,
    pub(crate) selected_targets: Vec<String>,
    pub(crate) control_source: ControlSource,
    pub(crate) chairman_appointment: Option<String>,
    pub(crate) navigation: NavigationAvailability,
}

pub(crate) struct ShowService {
    coordinator: ShowCoordinator,
}

impl Default for ShowService {
    fn default() -> Self {
        Self { coordinator: ShowCoordinator::default() }
    }
}

impl Clone for ShowService {
    fn clone(&self) -> Self {
        Self { coordinator: self.coordinator.clone() }
    }
}

impl Deref for ShowService {
    type Target = ShowCoordinator;

    /// Read-only view. `DerefMut` намеренно отсутствует.
    fn deref(&self) -> &Self::Target {
        &self.coordinator
    }
}

impl ShowService {
    /// Переходный mutable-доступ для ещё не перенесённых production-маршрутов.
    /// Каждый вызов учитывается; после переноса Start/Close/Restore/Chairman/
    /// Video/Media/status/recovery будет удалён.
    pub(crate) fn transitional_mut(&mut self) -> &mut ShowCoordinator {
        &mut self.coordinator
    }

    pub(crate) fn next(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.coordinator.next(now, next_operation)
    }

    pub(crate) fn prev(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.coordinator.prev(now, next_operation)
    }

    pub(crate) fn go_to(
        &mut self,
        number: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.coordinator.go_to(number, now, next_operation)
    }

    pub(crate) fn native_action(
        &mut self,
        action: NativeAction,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.coordinator.native_action(action, now, next_operation)
    }

    pub(crate) fn synchronize(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.coordinator.synchronize(now, next_operation)
    }

    /// Компактный read-only снимок. Создаётся по запросу GUI/probe, не на
    /// каждом кадре и не с mutable-состоянием координатора.
    pub(crate) fn snapshot(&self) -> ShowSnapshot {
        let active = self.coordinator.active();
        let participants = active
            .map(|active| {
                active
                    .participants
                    .values()
                    .map(|participant| participant_snapshot(participant))
                    .collect()
            })
            .unwrap_or_default();
        ShowSnapshot {
            group_id: active.map(|active| active.group_id),
            material: active.map(|active| active.material.clone()),
            kind: active.and_then(|active| active.kind),
            target: active.map(|active| active.target_slide),
            target_click: active.and_then(|active| active.target_click),
            total_slides: active.and_then(|active| active.total_slides),
            closing: active.is_some_and(|active| active.closing),
            restoring: self.coordinator.restore_running(),
            participants,
            selected_targets: self.coordinator.selected_targets().iter().cloned().collect(),
            control_source: self.coordinator.control_source(),
            chairman_appointment: self.coordinator.chairman_appointment().map(str::to_string),
            navigation: self.coordinator.navigation_availability(),
        }
    }

    /// Стартовый план для диагностики/будущего переноса StartShow.
    pub(crate) fn start_with_modes(
        &mut self,
        group_id: u64,
        material: FileMeta,
        seeds: Vec<crate::show_coordinator::ParticipantSeed>,
        modes: &BTreeMap<String, DisplayMode>,
    ) -> StartPlan {
        self.coordinator.start_with_modes(group_id, material, seeds, modes)
    }

    pub(crate) fn selected_targets(&self) -> &HashSet<String> {
        self.coordinator.selected_targets()
    }

    pub(crate) fn authorize_session(&mut self, agent_id: &str, session_id: u64) {
        self.coordinator.authorize_session(agent_id, session_id);
    }

    pub(crate) fn update_remote_capabilities(
        &mut self,
        agent_id: &str,
        slide_sync: bool,
        chairman_control: bool,
        raster_show: bool,
        chairman_ack: bool,
    ) {
        self.coordinator.update_remote_capabilities(
            agent_id,
            slide_sync,
            chairman_control,
            raster_show,
            chairman_ack,
        );
    }

    pub(crate) fn update_video_chairman_capability(&mut self, agent_id: &str, supported: bool) {
        self.coordinator.update_video_chairman_capability(agent_id, supported);
    }

    pub(crate) fn update_video_seek_capability(&mut self, agent_id: &str, supported: bool) {
        self.coordinator.update_video_seek_capability(agent_id, supported);
    }

    pub(crate) fn update_slide_animation_capability(&mut self, agent_id: &str, supported: bool) {
        self.coordinator.update_slide_animation_capability(agent_id, supported);
    }

    pub(crate) fn update_native_action_capability(&mut self, agent_id: &str, supported: bool) {
        self.coordinator.update_native_action_capability(agent_id, supported);
    }

    pub(crate) fn update_absolute_click_capability(&mut self, agent_id: &str, supported: bool) {
        self.coordinator.update_absolute_click_capability(agent_id, supported);
    }

    pub(crate) fn update_embedded_media_capability(&mut self, agent_id: &str, supported: bool) {
        self.coordinator.update_embedded_media_capability(agent_id, supported);
    }

    pub(crate) fn revoke_sessions(&mut self) {
        self.coordinator.revoke_sessions();
    }

    pub(crate) fn on_offline(&mut self, agent_id: &str, session_id: u64) {
        self.coordinator.on_offline(agent_id, session_id);
    }

    pub(crate) fn remove_agent(&mut self, agent_id: &str) {
        self.coordinator.remove_agent(agent_id);
    }

    pub(crate) fn set_target_selected(&mut self, agent_id: &str, selected: bool) {
        self.coordinator.set_target_selected(agent_id, selected);
    }

    pub(crate) fn select_all(
        &mut self,
        agent_ids: impl IntoIterator<Item = String>,
        selected: bool,
    ) {
        self.coordinator.select_all(agent_ids, selected);
    }

    pub(crate) fn set_next_display_mode(&mut self, agent_id: &str, mode: DisplayMode) {
        self.coordinator.set_next_display_mode(agent_id, mode);
    }

    pub(crate) fn expire(&mut self, now: Instant) {
        self.coordinator.expire(now);
    }

    pub(crate) fn expire_transitions(&mut self, now: Instant) {
        self.coordinator.expire_transitions(now);
    }

    pub(crate) fn restore_tick(&mut self, now: Instant) {
        self.coordinator.restore_tick(now);
    }

    pub(crate) fn validate_chairman(&mut self) -> Option<String> {
        self.coordinator.validate_chairman()
    }

    pub(crate) fn chairman_prepare_tick(
        &mut self,
        now: Instant,
    ) -> Result<Option<ChairmanAuthorityState>, String> {
        self.coordinator.chairman_prepare_tick(now)
    }

    pub(crate) fn sync_transition_targets(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> NavigationPlan {
        self.coordinator.sync_transition_targets(now, next_operation)
    }

    pub(crate) fn retired_close_requests(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Vec<SlideCommand> {
        self.coordinator.retired_close_requests(now, next_operation)
    }
}

fn participant_snapshot(participant: &Participant) -> ShowParticipantSnapshot {
    ShowParticipantSnapshot {
        agent_id: participant.agent_id.clone(),
        session_id: participant.session_id,
        show_id: participant.show_id,
        desired_mode: participant.display_mode,
        confirmed_mode: participant.actual_display_mode,
        online: participant.online,
        phase: participant.phase,
        slide: participant.current_position.and_then(|position| position.index()),
        click: participant.current_click,
        locally_closed: participant.locally_closed,
        error: participant.error.clone().or_else(|| participant.last_status_error.clone()),
    }
}

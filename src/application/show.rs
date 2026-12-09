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

use crate::fleet::protocol::{
    ChairmanAuthorityState, FileMeta, MediaControl, NativeAction, VideoControl,
};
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
    /// Монотонная версия состояния ShowService на момент снимка. Растёт при
    /// каждом переходном/прикладном изменении; используется для обнаружения
    /// устаревшего снимка, но не заменяет authoritative-проверки координатора.
    pub(crate) revision: u64,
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
    revision: u64,
}

impl Default for ShowService {
    fn default() -> Self {
        Self {
            coordinator: ShowCoordinator::default(),
            revision: 0,
        }
    }
}

impl Clone for ShowService {
    fn clone(&self) -> Self {
        Self {
            coordinator: self.coordinator.clone(),
            revision: self.revision,
        }
    }
}

/// Прикладная граница подготовки изменения координатора до durable recovery.
/// Снимок — временное рабочее состояние: фиксация выполняется только после
/// успешной записи recovery, а откат допустим лишь до отправки внешних команд.
pub(crate) struct ShowTransaction {
    previous: ShowCoordinator,
    base_revision: u64,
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
        self.mutate()
    }

    fn mutate(&mut self) -> &mut ShowCoordinator {
        self.revision = self.revision.wrapping_add(1);
        &mut self.coordinator
    }

    /// Открыть транзакцию подготовки прикладного изменения. Возвращённый
    /// снимок не является вторым authoritative-координатором: он живёт только
    /// до commit/rollback на потоке GUI.
    pub(crate) fn begin_transaction(&self) -> ShowTransaction {
        ShowTransaction {
            previous: self.coordinator.clone(),
            base_revision: self.revision,
        }
    }

    pub(crate) fn commit(&mut self, transaction: ShowTransaction) {
        // Рабочее состояние уже применено. Ревизия меняется, чтобы снимки,
        // сделанные во время подготовки, не считались актуальными.
        let _ = transaction;
        self.revision = self.revision.wrapping_add(1);
    }

    pub(crate) fn rollback(&mut self, transaction: ShowTransaction) {
        self.coordinator = transaction.previous;
        self.revision = transaction.base_revision.wrapping_add(1);
    }

    pub(crate) fn next(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().next(now, next_operation)
    }

    pub(crate) fn prev(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().prev(now, next_operation)
    }

    pub(crate) fn go_to(
        &mut self,
        number: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().go_to(number, now, next_operation)
    }

    pub(crate) fn native_action(
        &mut self,
        action: NativeAction,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().native_action(action, now, next_operation)
    }

    pub(crate) fn synchronize(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().synchronize(now, next_operation)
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
            revision: self.revision,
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
        self.mutate().start_with_modes(group_id, material, seeds, modes)
    }

    pub(crate) fn close_active(&mut self) -> StartPlan {
        self.mutate().close_active()
    }

    pub(crate) fn force_finish_active(&mut self) -> StartPlan {
        self.mutate().force_finish_active()
    }

    pub(crate) fn request_display_mode(
        &mut self,
        agent_id: &str,
        mode: DisplayMode,
        now: Instant,
    ) -> Result<(), String> {
        self.mutate().request_display_mode(agent_id, mode, now)
    }

    pub(crate) fn video_control(
        &mut self,
        agent_id: Option<&str>,
        control: VideoControl,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        match agent_id {
            Some(agent_id) => self
                .mutate()
                .video_control_agent(agent_id, control, next_operation),
            None => self.mutate().video_control_all(control, next_operation),
        }
    }

    pub(crate) fn media_control(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate()
            .media_control(slide, shape_id, control, next_operation)
    }

    pub(crate) fn begin_chairman_transfer(
        &mut self,
        agent_id: &str,
        now: Instant,
    ) -> Result<bool, String> {
        self.mutate().begin_chairman_transfer(agent_id, now)
    }

    pub(crate) fn cancel_chairman_transfer(&mut self) -> Result<(), String> {
        self.mutate().cancel_chairman_transfer()
    }

    pub(crate) fn capture_control(&mut self) -> Result<(), String> {
        self.mutate().capture_control()
    }

    pub(crate) fn restore(
        &mut self,
        agent_id: Option<&str>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        match agent_id {
            Some(agent_id) => self.mutate().restore_agent_at(agent_id, now, next_operation),
            None => self.mutate().restore_all(now, next_operation),
        }
    }

    pub(crate) fn observe_local_native_position(
        &mut self,
        slide: u32,
        click: Option<i32>,
        click_count: Option<i32>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate()
            .observe_local_native_position(slide, click, click_count, now, next_operation)
    }

    pub(crate) fn local_operator_click(
        &mut self,
        number: u32,
        click: i32,
        click_count: Option<i32>,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate()
            .local_operator_click(number, click, click_count, now, next_operation)
    }

    pub(crate) fn set_animation_expectations(
        &mut self,
        expectations: BTreeMap<u32, u32>,
    ) {
        self.mutate().set_animation_expectations(expectations);
    }

    pub(crate) fn selected_targets(&self) -> &HashSet<String> {
        self.coordinator.selected_targets()
    }

    pub(crate) fn authorize_session(&mut self, agent_id: &str, session_id: u64) {
        self.mutate().authorize_session(agent_id, session_id);
    }

    pub(crate) fn on_status_reconciled(
        &mut self,
        agent_id: &str,
        status: &crate::fleet::protocol::PresentationStatus,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> NavigationPlan {
        self.mutate()
            .on_status_reconciled(agent_id, status, now, next_operation)
    }

    pub(crate) fn update_remote_capabilities(
        &mut self,
        agent_id: &str,
        slide_sync: bool,
        chairman_control: bool,
        raster_show: bool,
        chairman_ack: bool,
    ) {
        self.mutate().update_remote_capabilities(
            agent_id,
            slide_sync,
            chairman_control,
            raster_show,
            chairman_ack,
        );
    }

    pub(crate) fn update_video_chairman_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_video_chairman_capability(agent_id, supported);
    }

    pub(crate) fn update_video_seek_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_video_seek_capability(agent_id, supported);
    }

    pub(crate) fn update_slide_animation_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_slide_animation_capability(agent_id, supported);
    }

    pub(crate) fn update_native_action_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_native_action_capability(agent_id, supported);
    }

    pub(crate) fn update_absolute_click_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_absolute_click_capability(agent_id, supported);
    }

    pub(crate) fn update_embedded_media_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_embedded_media_capability(agent_id, supported);
    }

    pub(crate) fn revoke_sessions(&mut self) {
        self.mutate().revoke_sessions();
    }

    pub(crate) fn on_offline(&mut self, agent_id: &str, session_id: u64) {
        self.mutate().on_offline(agent_id, session_id);
    }

    pub(crate) fn remove_agent(&mut self, agent_id: &str) {
        self.mutate().remove_agent(agent_id);
    }

    pub(crate) fn set_target_selected(&mut self, agent_id: &str, selected: bool) {
        self.mutate().set_target_selected(agent_id, selected);
    }

    pub(crate) fn select_all(
        &mut self,
        agent_ids: impl IntoIterator<Item = String>,
        selected: bool,
    ) {
        self.mutate().select_all(agent_ids, selected);
    }

    pub(crate) fn set_next_display_mode(&mut self, agent_id: &str, mode: DisplayMode) {
        self.mutate().set_next_display_mode(agent_id, mode);
    }

    pub(crate) fn expire(&mut self, now: Instant) {
        self.mutate().expire(now);
    }

    pub(crate) fn expire_transitions(&mut self, now: Instant) {
        self.mutate().expire_transitions(now);
    }

    pub(crate) fn restore_tick(&mut self, now: Instant) {
        self.mutate().restore_tick(now);
    }

    pub(crate) fn validate_chairman(&mut self) -> Option<String> {
        self.mutate().validate_chairman()
    }

    pub(crate) fn chairman_prepare_tick(
        &mut self,
        now: Instant,
    ) -> Result<Option<ChairmanAuthorityState>, String> {
        self.mutate().chairman_prepare_tick(now)
    }

    pub(crate) fn sync_transition_targets(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> NavigationPlan {
        self.mutate().sync_transition_targets(now, next_operation)
    }

    pub(crate) fn retired_close_requests(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Vec<SlideCommand> {
        self.mutate().retired_close_requests(now, next_operation)
    }

    pub(crate) fn video_command_failed_at(
        &mut self,
        agent_id: &str,
        operation_id: u64,
        error: String,
    ) {
        self.mutate()
            .video_command_failed_at(agent_id, operation_id, error);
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

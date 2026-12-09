//! Прикладной владелец ShowCoordinator без egui и без второго координатора.
//!
//! Пакет №5.3.2 выполняет ShowService на том же потоке, что и legacy GUI.
//! Сетевые, raster и платформенные effects пока исполняет существующий
//! `dispatch_navigation_plan`; это следующая граница, а не текущая.
//!
//! Чтение состояния идёт через `Deref<Target = ShowCoordinator>` (read-only).
//! Мутации, ещё не переведённые на методы ShowService, явно помечены
//! `transitional_mut()` и количественно учитываются в отчёте.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Deref;
use std::time::{Duration, Instant};

use crate::fleet::protocol::{
    ChairmanAuthorityState, FileMeta, MediaControl, NativeAction, ShowReturnState, VideoControl,
};
use crate::fleet::{AgentRegistry, FleetEvent};
use crate::material::{DisplayMode, MaterialKind, NavigationAvailability, ShowPosition};
use crate::show_coordinator::{
    CloseSummary, ControlSource, DisplayTransitionPhase, NavigationPlan, OpenCommand, Participant,
    RecoveryPhase, RestoreResult, RetiredShow, ShowCoordinator, SlideCommand, StartPlan,
    VideoSeekView,
};

/// Immutable снимок show state для GUI/probe. Содержит только данные,
/// необходимые существующему интерфейсу: participant/retired views и
/// предвычисленные read-only ответы. Mutable coordinator и рабочие очереди
/// внутрь не попадают.
#[derive(Clone, Debug)]
pub(crate) struct ShowSnapshot {
    /// Монотонная версия состояния ShowService на момент снимка. Растёт при
    /// каждом переходном/прикладном изменении; используется для обнаружения
    /// устаревшего снимка, но не заменяет authoritative-проверки координатора.
    pub(crate) revision: u64,
    pub(crate) group_id: Option<u64>,
    pub(crate) intent_seq: u64,
    pub(crate) material: Option<FileMeta>,
    pub(crate) kind: Option<MaterialKind>,
    pub(crate) target_slide: ShowPosition,
    pub(crate) target_click: Option<i32>,
    pub(crate) target_click_count: Option<i32>,
    pub(crate) total_slides: Option<u32>,
    pub(crate) closing: bool,
    pub(crate) restoring: bool,
    pub(crate) participants: BTreeMap<String, Participant>,
    pub(crate) retired: Vec<RetiredShow>,
    pub(crate) selected_targets: HashSet<String>,
    pub(crate) next_display_modes: BTreeMap<String, DisplayMode>,
    pub(crate) control_source: ControlSource,
    pub(crate) chairman_appointment: Option<String>,
    pub(crate) chairman_transfer: Option<crate::show_coordinator::ChairmanTransfer>,
    pub(crate) navigation: NavigationAvailability,
    pub(crate) close_summary: Option<CloseSummary>,
    pub(crate) restore_results: BTreeMap<String, RestoreResult>,
    pub(crate) return_states: BTreeMap<String, Option<ShowReturnState>>,
    pub(crate) chairman_states: BTreeMap<String, Option<ChairmanAuthorityState>>,
    pub(crate) recovery_requests: Vec<OpenCommand>,
    pub(crate) sync_summary: Option<(usize, usize)>,
    pub(crate) sync_correction_count: usize,
    pub(crate) display_animation_step: (Option<i32>, Option<i32>),
    pub(crate) video_seek_view: Option<VideoSeekView>,
    pub(crate) compact_group_status: Option<String>,
    snapshot_at: Instant,
    started_elapsed_at_snapshot: Option<Duration>,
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
}

/// Результат применения прикладного Fleet-события к показу. Планы должен
/// исполнить caller через единый сетевой dispatcher; сам ShowService не
/// обращается к транспорту или платформе.
#[derive(Clone, Debug, Default)]
pub(crate) struct ShowEventOutcome {
    pub(crate) plans: Vec<NavigationPlan>,
    pub(crate) notice: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) changed: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct RestoreParticipant {
    pub(crate) agent_id: String,
    pub(crate) show_id: u64,
    pub(crate) locally_closed: bool,
    pub(crate) muted: Option<bool>,
}

#[derive(Clone, Debug)]
pub(crate) struct RestoreRetiredShow {
    pub(crate) agent_id: String,
    pub(crate) show_id: u64,
    pub(crate) material: FileMeta,
}

impl ShowEventOutcome {
    fn plan(&mut self, plan: NavigationPlan) {
        if plan.commands.is_empty()
            && plan.native_actions.is_empty()
            && plan.media.is_empty()
            && plan.open.is_empty()
            && plan.transition_open.is_empty()
            && plan.close.is_empty()
            && plan.video.is_empty()
        {
            if self.notice.is_none() {
                self.notice = plan.notice;
            }
            return;
        }
        self.plans.push(plan);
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
        // Ревизия опубликованного состояния не уменьшается: откат — это новое
        // изменение, а не возврат к старой версии snapshot. Иначе GUI мог бы
        // принять устаревший snapshot за более новый.
        self.revision = self.revision.wrapping_add(1);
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
        let snapshot_at = Instant::now();
        let active = self.coordinator.active();
        let participants = active
            .map(|active| active.participants.clone())
            .unwrap_or_default();
        let retired: Vec<RetiredShow> = self.coordinator.retired().cloned().collect();
        let selected_targets = self.coordinator.selected_targets().clone();
        let known: HashSet<String> = participants
            .keys()
            .cloned()
            .chain(selected_targets.iter().cloned())
            .chain(retired.iter().map(|retired| retired.participant.agent_id.clone()))
            .collect();
        let next_display_modes = known
            .iter()
            .map(|agent_id| {
                (
                    agent_id.clone(),
                    self.coordinator.next_display_mode(agent_id),
                )
            })
            .collect();
        let restore_results = known
            .iter()
            .filter_map(|agent_id| {
                self.coordinator
                    .restore_result(agent_id)
                    .map(|result| (agent_id.clone(), result))
            })
            .collect();
        let return_states = known
            .iter()
            .map(|agent_id| (agent_id.clone(), self.coordinator.return_state(agent_id)))
            .collect();
        let chairman_states = known
            .iter()
            .map(|agent_id| {
                (
                    agent_id.clone(),
                    self.coordinator.chairman_state_for_agent(agent_id),
                )
            })
            .collect();
        ShowSnapshot {
            revision: self.revision,
            group_id: active.map(|active| active.group_id),
            intent_seq: active.map_or(0, |active| active.intent_seq),
            material: active.map(|active| active.material.clone()),
            kind: active.and_then(|active| active.kind),
            target_slide: active
                .map(|active| active.target_slide)
                .unwrap_or(ShowPosition::NotApplicable),
            target_click: active.and_then(|active| active.target_click),
            target_click_count: active.and_then(|active| active.target_click_count),
            total_slides: active.and_then(|active| active.total_slides),
            closing: active.is_some_and(|active| active.closing),
            restoring: self.coordinator.restore_running(),
            participants,
            retired,
            selected_targets,
            next_display_modes,
            control_source: self.coordinator.control_source(),
            chairman_appointment: self.coordinator.chairman_appointment().map(str::to_string),
            chairman_transfer: self.coordinator.chairman_transfer().cloned(),
            navigation: self.coordinator.navigation_availability(),
            close_summary: self.coordinator.close_summary(),
            restore_results,
            return_states,
            chairman_states,
            recovery_requests: self.coordinator.recovery_requests(),
            sync_summary: self.coordinator.sync_summary(),
            sync_correction_count: self.coordinator.sync_correction_count(),
            display_animation_step: self.coordinator.display_animation_step(),
            video_seek_view: self.coordinator.video_seek_view(),
            compact_group_status: self.coordinator.compact_group_status(),
            snapshot_at,
            started_elapsed_at_snapshot: self.coordinator.started_elapsed(snapshot_at),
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

    /// Восстановить сохранённых участников и их video mute за один
    /// прикладной проход. Не отправляет Open/GoTo: статусы придут после
    /// авторизации Agent.
    pub(crate) fn restore_saved_participants(
        &mut self,
        participants: &[RestoreParticipant],
    ) {
        for participant in participants {
            self.mutate().restore_participant(
                &participant.agent_id,
                participant.show_id,
                participant.locally_closed,
            );
            if participant.muted.is_some() {
                self.mutate().restore_video_desired_mute(
                    &participant.agent_id,
                    participant.muted,
                );
            }
        }
    }

    pub(crate) fn restore_retired_shows(
        &mut self,
        retired: &[RestoreRetiredShow],
    ) {
        for retired in retired {
            self.mutate().restore_retired_show(
                &retired.agent_id,
                retired.show_id,
                retired.material.clone(),
            );
        }
    }

    pub(crate) fn restore_active_state(
        &mut self,
        position: ShowPosition,
        total_slides: Option<u32>,
        started_at: Option<Instant>,
        elapsed: Option<std::time::Duration>,
        closing: bool,
        click: Option<i32>,
        click_count: Option<i32>,
    ) {
        self.mutate().restore_active_state_elapsed_click(
            position,
            total_slides,
            started_at,
            elapsed,
            closing,
            click,
            click_count,
        );
    }

    pub(crate) fn recovery_asset_request(
        &mut self,
        agent_id: &str,
    ) -> Option<crate::show_coordinator::OpenCommand> {
        self.mutate().recovery_asset_request(agent_id)
    }

    pub(crate) fn recovery_open_failed(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
        error: String,
    ) {
        self.mutate().on_recovery_open_error(
            agent_id,
            session_id,
            show_id,
            operation_id,
            error,
        );
    }

    pub(crate) fn recovery_note_error(&mut self, agent_id: &str, error: String) {
        self.mutate().recovery_note_error(agent_id, error);
    }

    pub(crate) fn recovery_open_plan(
        &mut self,
        request: &crate::show_coordinator::OpenCommand,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> NavigationPlan {
        self.mutate().recover_open(request, now, next_operation)
    }

    pub(crate) fn on_open_error(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        error: String,
    ) {
        self.mutate()
            .on_open_error(agent_id, session_id, show_id, error);
    }

    pub(crate) fn on_retired_close_failed(
        &mut self,
        command: &SlideCommand,
        now: Instant,
    ) {
        self.mutate().on_retired_close_failed(command, now);
    }

    pub(crate) fn transition_open_plan(
        &mut self,
        agent_id: &str,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<Option<NavigationPlan>, String> {
        match self
            .mutate()
            .begin_transition_open(agent_id, now, next_operation)?
        {
            Some(command) => {
                let mut plan = NavigationPlan::default();
                plan.transition_open.push(command);
                Ok(Some(plan))
            }
            None => Ok(None),
        }
    }

    pub(crate) fn transition_close_command(
        &mut self,
        agent_id: &str,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<Option<SlideCommand>, String> {
        self.mutate()
            .begin_transition_close(agent_id, now, next_operation)
    }

    pub(crate) fn transition_failed(&mut self, agent_id: &str, error: String) {
        self.mutate().fail_transition(agent_id, error);
    }

    pub(crate) fn transition_close_failed(&mut self, agent_id: &str, error: String) {
        self.mutate().transition_close_failed(agent_id, error);
    }

    /// Обработать timeout открытия/recovery. Возвращает true, если состояние
    /// показа действительно изменилось.
    pub(crate) fn recovery_open_timeout(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
        error: String,
    ) -> bool {
        let matched = self.recovery_open_matches(agent_id, session_id, show_id, operation_id);
        let transition_open = self.active().is_some_and(|active| {
            active.participants.get(agent_id).is_some_and(|participant| {
                participant.display_transition.as_ref().is_some_and(|transition| {
                    transition.phase == DisplayTransitionPhase::OpeningNew
                        && transition.open_operation == operation_id
                })
            })
        });
        if matched {
            self.mutate().on_recovery_open_error(
                agent_id,
                session_id,
                show_id,
                operation_id,
                error.clone(),
            );
        }
        if transition_open {
            self.mutate().fail_transition(agent_id, error);
        }
        matched || transition_open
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

    /// Применить относящееся к показу Fleet-событие. Метод не отправляет
    /// команды: он лишь меняет authoritative состояние и возвращает планы,
    /// которые caller исполняет через общий dispatcher. Проверки сессии
    /// выполняются здесь по актуальному registry, а не по GUI-копии.
    pub(crate) fn handle_fleet_event(
        &mut self,
        event: &FleetEvent,
        registry: &AgentRegistry,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> ShowEventOutcome {
        let mut outcome = ShowEventOutcome::default();
        match event {
            FleetEvent::ServerError { .. } | FleetEvent::ServerStopped => {
                self.mutate().revoke_sessions();
                outcome.changed = true;
            }
            FleetEvent::AgentUpsert(record) => {
                self.mutate()
                    .authorize_session(&record.agent_id, record.session_id);
                self.mutate().update_remote_capabilities(
                    &record.agent_id,
                    record.capabilities.slide_sync,
                    record.capabilities.supports_chairman_control(),
                    record.capabilities.supports_raster_show(),
                    record.capabilities.supports_chairman_ack(),
                );
                self.mutate().update_video_chairman_capability(
                    &record.agent_id,
                    record.capabilities.supports_video_chairman(),
                );
                self.mutate().update_video_seek_capability(
                    &record.agent_id,
                    record.capabilities.supports_video_seek(),
                );
                self.mutate().update_slide_animation_capability(
                    &record.agent_id,
                    record.capabilities.supports_slide_animations(),
                );
                self.mutate().update_native_action_capability(
                    &record.agent_id,
                    record.capabilities.supports_native_action(),
                );
                self.mutate().update_absolute_click_capability(
                    &record.agent_id,
                    record.capabilities.absolute_click,
                );
                self.mutate().update_embedded_media_capability(
                    &record.agent_id,
                    record.capabilities.supports_embedded_media(),
                );
                outcome.changed = true;
            }
            FleetEvent::AgentActivity { agent_id, session_id, .. } => {
                self.mutate().authorize_session(agent_id, *session_id);
                outcome.changed = true;
            }
            FleetEvent::AgentOffline { agent_id, session_id, .. } => {
                self.mutate().on_offline(agent_id, *session_id);
                outcome.changed = true;
            }
            FleetEvent::AgentRemoved { agent_id } => {
                self.mutate().remove_agent(agent_id);
                outcome.changed = true;
            }
            FleetEvent::PresentationRejected {
                agent_id,
                session_id,
                operation_id,
                show_id,
                error,
            } => {
                if !session_matches(registry, agent_id, *session_id) {
                    return outcome;
                }
                let (recovery_open, transition_open, transition_close) = self
                    .active()
                    .and_then(|active| active.participants.get(agent_id))
                    .map(|participant| {
                        let recovery_open = participant.recovery.as_ref().is_some_and(|recovery| {
                            recovery.phase == RecoveryPhase::Opening
                                && recovery
                                    .operation_id
                                    .is_none_or(|current| current == *operation_id)
                        });
                        let transition_open = participant
                            .display_transition
                            .as_ref()
                            .is_some_and(|transition| {
                                transition.phase == DisplayTransitionPhase::OpeningNew
                                    && transition.open_operation == *operation_id
                            });
                        let transition_close = participant
                            .display_transition
                            .as_ref()
                            .is_some_and(|transition| {
                                transition.phase == DisplayTransitionPhase::ClosingOld
                                    && transition.close_operation == *operation_id
                            });
                        (recovery_open, transition_open, transition_close)
                    })
                    .unwrap_or((false, false, false));
                if recovery_open {
                    self.mutate().on_recovery_open_error(
                        agent_id,
                        *session_id,
                        *show_id,
                        *operation_id,
                        error.clone(),
                    );
                }
                if transition_open {
                    self.mutate().fail_transition(agent_id, error.clone());
                }
                if transition_close {
                    self.mutate().transition_close_failed(agent_id, error.clone());
                }
                self.mutate()
                    .video_command_rejected(agent_id, *operation_id, error.clone());
                self.mutate()
                    .on_reject(agent_id, *session_id, *operation_id, error.clone());
                outcome.changed = true;
                outcome.error = Some(error.clone());
            }
            FleetEvent::ShowReturnRequest {
                agent_id,
                session_id,
                show_id,
                intent_seq,
            } => {
                if !session_matches(registry, agent_id, *session_id) {
                    return outcome;
                }
                match self.mutate().request_return(
                    agent_id,
                    *session_id,
                    *show_id,
                    *intent_seq,
                ) {
                    Ok(plan) => {
                        outcome.plan(plan);
                        outcome.notice = Some(format!("Возврат в активный показ запрошен: {agent_id}"));
                        outcome.changed = true;
                    }
                    Err(error) => {
                        outcome.error = Some(format!("Возврат отклонён: {error}"));
                    }
                }
            }
            FleetEvent::ChairmanNavigation {
                agent_id,
                session_id,
                event,
            } => {
                if !session_matches(registry, agent_id, *session_id) {
                    return outcome;
                }
                match self.mutate().on_chairman_navigation(
                    agent_id,
                    *session_id,
                    event,
                    now,
                    next_operation,
                ) {
                    Ok(plan) => {
                        outcome.plan(plan);
                        outcome.notice = Some(format!("Председатель: слайд {}", event.slide));
                        outcome.changed = true;
                    }
                    Err(error) => {
                        outcome.error = Some(format!("Навигация председателя отклонена: {error}"));
                    }
                }
            }
            FleetEvent::ChairmanVideoCommand {
                agent_id,
                session_id,
                command,
            } => {
                if !session_matches(registry, agent_id, *session_id) {
                    return outcome;
                }
                match self.mutate().on_chairman_video_command(
                    agent_id,
                    *session_id,
                    command,
                    next_operation,
                ) {
                    Ok(plan) => {
                        let sent = plan.video.len();
                        outcome.plan(plan);
                        outcome.notice = Some(format!(
                            "Председатель видео: {:?}; команд отправлено: {sent}",
                            command.control
                        ));
                        outcome.changed = true;
                    }
                    Err(error) => {
                        outcome.error =
                            Some(format!("Команда председателя видео отклонена: {error}"));
                    }
                }
            }
            FleetEvent::ChairmanMediaCommand {
                agent_id,
                session_id,
                command,
            } => {
                if !session_matches(registry, agent_id, *session_id) {
                    return outcome;
                }
                match self.mutate().on_chairman_media_command(
                    agent_id,
                    *session_id,
                    command,
                    next_operation,
                ) {
                    Ok(plan) => {
                        let sent = plan.media.len();
                        outcome.plan(plan);
                        outcome.notice = Some(format!(
                            "Председатель: медиа {:?}; команд отправлено: {sent}",
                            command.control
                        ));
                        outcome.changed = true;
                    }
                    Err(error) => {
                        outcome.error =
                            Some(format!("Команда медиа председателя отклонена: {error}"));
                    }
                }
            }
            FleetEvent::ChairmanAuthorityDelivery {
                agent_id,
                session_id,
                state,
                result,
            } => {
                if !session_matches(registry, agent_id, *session_id) {
                    return outcome;
                }
                self.mutate().on_chairman_authority_delivered(
                    agent_id,
                    *session_id,
                    state,
                    result,
                    now,
                );
                outcome.changed = true;
                if let Err(error) = result {
                    outcome.error = Some(format!("Доставка полномочий: {error}"));
                }
            }
            FleetEvent::ChairmanAuthorityAck {
                agent_id,
                session_id,
                ack,
            } => {
                if !session_matches(registry, agent_id, *session_id) {
                    return outcome;
                }
                match self.mutate().on_chairman_ack_reconciled(
                    agent_id,
                    *session_id,
                    ack,
                    now,
                    next_operation,
                ) {
                    Ok((confirmed, plan)) => {
                        if confirmed {
                            outcome.notice = Some("Председатель подтвердил управление показом".into());
                        }
                        outcome.plan(plan);
                        outcome.changed = true;
                    }
                    Err(error) => {
                        outcome.error = Some(format!("Подтверждение председателя: {error}"));
                    }
                }
            }
            FleetEvent::PresentationState { agent_id, status } => {
                if !session_matches(registry, agent_id, status.session_id) {
                    return outcome;
                }
                let plan = self.mutate().on_status_reconciled(
                    agent_id,
                    status,
                    now,
                    next_operation,
                );
                outcome.plan(plan);
                outcome.changed = true;
            }
            FleetEvent::ServerStarted { .. }
            | FleetEvent::AgentRejected { .. }
            | FleetEvent::SceneStatus { .. }
            | FleetEvent::ControlResult { .. }
            | FleetEvent::CommandResult { .. } => {}
        }
        outcome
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

    pub(crate) fn chairman_authority_delivery_failed(
        &mut self,
        agent_id: &str,
        session_id: u64,
        state: &Option<ChairmanAuthorityState>,
        error: String,
        now: Instant,
    ) {
        self.mutate().on_chairman_authority_delivered(
            agent_id,
            session_id,
            state,
            &Err(error),
            now,
        );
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

fn session_matches(registry: &AgentRegistry, agent_id: &str, session_id: u64) -> bool {
    registry
        .get(agent_id)
        .is_some_and(|record| record.session_id == session_id)
}

impl ShowSnapshot {
    /// Активное мероприятие в терминах существующего GUI. Снимок сам является
    /// immutable view; повторный mutable coordinator не создаётся.
    pub(crate) fn active(&self) -> Option<&Self> {
        self.group_id.map(|_| self)
    }

    pub(crate) fn retired(&self) -> impl Iterator<Item = &RetiredShow> {
        self.retired.iter()
    }

    pub(crate) fn selected_targets(&self) -> &HashSet<String> {
        &self.selected_targets
    }

    pub(crate) fn control_source(&self) -> ControlSource {
        self.control_source.clone()
    }

    pub(crate) fn chairman_appointment(&self) -> Option<&str> {
        self.chairman_appointment.as_deref()
    }

    pub(crate) fn navigation_availability(&self) -> NavigationAvailability {
        self.navigation
    }

    pub(crate) fn close_summary(&self) -> Option<CloseSummary> {
        self.close_summary
    }

    pub(crate) fn started_elapsed(&self, now: Instant) -> Option<Duration> {
        self.started_elapsed_at_snapshot.map(|elapsed| {
            elapsed.saturating_add(now.saturating_duration_since(self.snapshot_at))
        })
    }

    pub(crate) fn next_display_mode(&self, agent_id: &str) -> DisplayMode {
        self.next_display_modes
            .get(agent_id)
            .copied()
            .unwrap_or(DisplayMode::Native)
    }

    pub(crate) fn sync_summary(&self) -> Option<(usize, usize)> {
        self.sync_summary
    }

    pub(crate) fn sync_correction_count(&self) -> usize {
        self.sync_correction_count
    }

    pub(crate) fn display_animation_step(&self) -> (Option<i32>, Option<i32>) {
        self.display_animation_step
    }

    pub(crate) fn video_seek_view(&self) -> Option<VideoSeekView> {
        self.video_seek_view.clone()
    }

    pub(crate) fn compact_group_status(&self) -> Option<String> {
        self.compact_group_status.clone()
    }

    pub(crate) fn recovery_requests(&self) -> &[OpenCommand] {
        &self.recovery_requests
    }

    pub(crate) fn return_state(&self, agent_id: &str) -> Option<ShowReturnState> {
        self.return_states.get(agent_id).cloned().flatten()
    }

    pub(crate) fn chairman_state_for_agent(
        &self,
        agent_id: &str,
    ) -> Option<ChairmanAuthorityState> {
        self.chairman_states.get(agent_id).cloned().flatten()
    }

    pub(crate) fn restore_result(&self, agent_id: &str) -> Option<RestoreResult> {
        self.restore_results.get(agent_id).cloned()
    }

    pub(crate) fn video_status(
        &self,
        agent_id: &str,
    ) -> Option<crate::fleet::protocol::VideoStatus> {
        self.participants
            .get(agent_id)
            .and_then(|participant| participant.video.status.clone())
    }

    pub(crate) fn chairman_transfer(
        &self,
    ) -> Option<&crate::show_coordinator::ChairmanTransfer> {
        self.chairman_transfer.as_ref()
    }

    pub(crate) fn recovery_action_current(&self, command: &OpenCommand) -> bool {
        self.active().is_some_and(|active| {
            !self.closing
                && self.intent_seq == command.intent_seq
                && self
                    .material
                    .as_ref()
                    .is_some_and(|material| material.sha256 == command.file.sha256)
                && self.participants.get(&command.agent_id).is_some_and(|participant| {
                    participant.online
                        && participant.session_id == command.session_id
                        && participant.show_id == command.show_id
                        && if active.kind == Some(MaterialKind::Video) {
                            participant.video_recovery.as_ref().is_some_and(|recovery| {
                                recovery.phase
                                    == crate::show_coordinator::VideoRecoveryPhase::Opening
                                    && recovery.operation_id == Some(command.operation_id)
                            })
                        } else {
                            participant.recovery.as_ref().is_some_and(|recovery| {
                                recovery.phase == RecoveryPhase::Opening
                                    && recovery.operation_id == Some(command.operation_id)
                            })
                        }
                })
        })
    }

    pub(crate) fn recovery_open_matches(
        &self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> bool {
        self.participants.get(agent_id).is_some_and(|participant| {
            participant.session_id == session_id
                && participant.show_id == show_id
                && if self.kind == Some(MaterialKind::Video) {
                    participant.video_recovery.as_ref().is_some_and(|recovery| {
                        recovery.phase == crate::show_coordinator::VideoRecoveryPhase::Opening
                            && recovery.operation_id == Some(operation_id)
                    })
                } else {
                    participant.recovery.as_ref().is_some_and(|recovery| {
                        recovery.phase == RecoveryPhase::Opening
                            && recovery.operation_id == Some(operation_id)
                    })
                }
        })
    }
}

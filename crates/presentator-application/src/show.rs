//! Прикладной владелец ShowCoordinator без egui и без второго координатора.
//!
//! С пакета №5.3.4 ShowService принадлежит Application Runtime и выполняется в
//! его потоке. Legacy GUI получает immutable `ShowSnapshot` через
//! `ApplicationSnapshot` и отправляет только типизированные `ShowCommand`.
//! Сетевые планы исполняет `application::show_runtime`, платформенные effects
//! возвращаются в GUI отдельным контрактом.

use std::collections::{BTreeMap, HashSet};
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use presentator_fleet::protocol::{
    ChairmanAuthorityState, FileMeta, MediaControl, NativeAction, VideoControl,
};
use presentator_fleet::{AgentRegistry, FleetEvent};
use presentator_core::material::{DisplayMode, MaterialKind, NavigationAvailability, ShowPosition};
use crate::show_coordinator::{
    ChairmanNavigationDisposition, ChairmanNavigationOutcome, CloseSummary, ControlSource,
    DisplayTransitionPhase, NavigationPlan, OpenCommand, Participant, RecoveryPhase, RestoreResult,
    RetiredShow, ShowCoordinator, SlideCommand, SlideSyncState, StartPlan, VideoSeekView,
};

static NEXT_PRESENTATION_ID: AtomicU64 = AtomicU64::new(1);

/// Единый process-wide генератор OperationId/ShowId для Controller. Runtime и
/// legacy-адаптер используют один счётчик, поэтому идентификаторы не
/// пересекаются между GUI-намерениями и прикладным исполнением.
pub fn next_presentation_id() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_micros() as u64)
        .unwrap_or(1);
    let mut prev = NEXT_PRESENTATION_ID.load(Ordering::SeqCst);
    loop {
        let next = now.max(prev.saturating_add(1)).max(1);
        match NEXT_PRESENTATION_ID.compare_exchange(
            prev,
            next,
            Ordering::SeqCst,
            Ordering::SeqCst,
        ) {
            Ok(_) => return next,
            Err(actual) => prev = actual,
        }
    }
}

/// Не выдавать новые идентификаторы ниже сохранённых, даже если часы
/// компьютера откатились назад.
pub fn reserve_presentation_id_above(id: u64) {
    let mut prev = NEXT_PRESENTATION_ID.load(Ordering::SeqCst);
    while prev < id {
        match NEXT_PRESENTATION_ID.compare_exchange(
            prev,
            id,
            Ordering::SeqCst,
            Ordering::SeqCst,
        ) {
            Ok(_) => break,
            Err(actual) => prev = actual,
        }
    }
}

/// Immutable снимок show state для GUI/probe. Содержит только данные,
/// необходимые существующему интерфейсу: participant/retired views и
/// предвычисленные read-only ответы. Mutable coordinator и рабочие очереди
/// внутрь не попадают.
#[derive(Clone, Debug)]
pub struct ShowSnapshot {
    /// Монотонная версия опубликованного show view. Runtime увеличивает её на
    /// каждый snapshot, включая platform effect changes; используется для
    /// обнаружения устаревшего снимка, но не заменяет authoritative-проверки
    /// координатора.
    pub revision: u64,
    pub group_id: u64,
    pub intent_seq: u64,
    pub material: FileMeta,
    pub kind: Option<MaterialKind>,
    pub target_slide: ShowPosition,
    pub target_click: Option<i32>,
    pub target_click_count: Option<i32>,
    pub restore_click: Option<i32>,
    pub total_slides: Option<u32>,
    pub closing: bool,
    pub restoring: bool,
    pub participants: BTreeMap<String, Participant>,
    pub retired: Vec<RetiredShow>,
    pub selected_targets: HashSet<String>,
    /// Группа запущена основным StartAuto; новые подключённые Agent с
    /// show_enabled автоматически присоединяются через recovery.
    pub auto_plan: bool,
    pub next_display_modes: BTreeMap<String, DisplayMode>,
    pub scoped_display_modes: BTreeMap<String, DisplayMode>,
    pub forced_display_mode: Option<DisplayMode>,
    pub control_source: ControlSource,
    pub chairman_appointment: Option<String>,
    pub chairman_transfer: Option<crate::show_coordinator::ChairmanTransfer>,
    pub navigation: NavigationAvailability,
    pub close_summary: Option<CloseSummary>,
    pub restore_results: BTreeMap<String, RestoreResult>,
    pub recovery_requests: Vec<OpenCommand>,
    pub sync_summary: Option<(usize, usize)>,
    pub sync_correction_count: usize,
    pub display_animation_step: (Option<i32>, Option<i32>),
    pub video_seek_view: Option<VideoSeekView>,
    /// Application-owned playback authority/desired/observed view. Platform
    /// adapters report observations; they do not own these decisions.
    pub playback: super::playback::PlaybackSnapshot,
    /// Application-owned lifecycle of the local platform engine.
    pub playback_lifecycle: super::playback::PlaybackLifecycleSnapshot,
    pub compact_group_status: Option<String>,
    pub platform_error: Option<String>,
    pub last_effect_status: Option<String>,
    pub pending_confirmations: usize,
    pub dispatch_failures: usize,
    pub pending_effects: Vec<super::effects::PendingEffectView>,
    pub emergency: Vec<super::show_runtime::EmergencyResetView>,
    pub timer_offset: Duration,
    pub started_at: Option<Instant>,
    #[cfg(any(test, debug_assertions))]
    test_show: std::sync::Arc<std::sync::Mutex<ShowCoordinator>>,
    snapshot_at: Instant,
    started_elapsed_at_snapshot: Option<Duration>,
}

impl Default for ShowSnapshot {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            revision: 0,
            group_id: 0,
            intent_seq: 0,
            material: FileMeta {
                sha256: String::new(),
                size: 0,
                name: String::new(),
            },
            kind: None,
            target_slide: ShowPosition::NotApplicable,
            target_click: None,
            target_click_count: None,
            restore_click: None,
            total_slides: None,
            closing: false,
            restoring: false,
            participants: BTreeMap::new(),
            retired: Vec::new(),
            selected_targets: HashSet::new(),
            auto_plan: false,
            next_display_modes: BTreeMap::new(),
            scoped_display_modes: BTreeMap::new(),
            forced_display_mode: None,
            control_source: ControlSource::Operator,
            chairman_appointment: None,
            chairman_transfer: None,
            navigation: NavigationAvailability::default(),
            close_summary: None,
            restore_results: BTreeMap::new(),

            recovery_requests: Vec::new(),
            sync_summary: None,
            sync_correction_count: 0,
            display_animation_step: (None, None),
            video_seek_view: None,
            playback: super::playback::PlaybackSnapshot::default(),
            playback_lifecycle: super::playback::PlaybackLifecycleSnapshot::default(),
            compact_group_status: None,
            platform_error: None,
            last_effect_status: None,
            pending_confirmations: 0,
            dispatch_failures: 0,
            pending_effects: Vec::new(),
            emergency: Vec::new(),
            timer_offset: Duration::ZERO,
            started_at: None,
            #[cfg(any(test, debug_assertions))]
            test_show: std::sync::Arc::new(std::sync::Mutex::new(ShowCoordinator::default())),
            snapshot_at: now,
            started_elapsed_at_snapshot: None,
        }
    }
}

pub struct ShowService {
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
pub struct ShowTransaction {
    previous: ShowCoordinator,
}

/// Результат применения прикладного Fleet-события к показу. Планы должен
/// исполнить caller через единый сетевой dispatcher; сам ShowService не
/// обращается к транспорту или платформе.
#[derive(Clone, Debug, Default)]
pub struct ShowEventOutcome {
    pub plans: Vec<NavigationPlan>,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub local_video: Option<VideoControl>,
    pub changed: bool,
    pub chairman_navigation: Option<ChairmanNavigationOutcome>,
}

#[derive(Clone, Debug)]
pub struct RestoreParticipant {
    pub agent_id: String,
    pub show_id: u64,
    pub locally_closed: bool,
    pub muted: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct RestoreRetiredShow {
    pub agent_id: String,
    pub show_id: u64,
    pub material: FileMeta,
}

impl ShowEventOutcome {
    fn plan(&mut self, plan: NavigationPlan) {
        if plan.commands.is_empty()
            && plan.native_actions.is_empty()
            && plan.media.is_empty()
            && plan.media_pending == 0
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
    fn mutate(&mut self) -> &mut ShowCoordinator {
        self.revision = self.revision.wrapping_add(1);
        &mut self.coordinator
    }

    /// Открыть транзакцию подготовки прикладного изменения. Возвращённый
    /// снимок не является вторым authoritative-координатором: он живёт только
    /// до commit/rollback на потоке GUI.
    pub fn begin_transaction(&self) -> ShowTransaction {
        ShowTransaction {
            previous: self.coordinator.clone(),
        }
    }

    pub fn commit(&mut self, transaction: ShowTransaction) {
        // Рабочее состояние уже применено. Ревизия меняется, чтобы снимки,
        // сделанные во время подготовки, не считались актуальными.
        let _ = transaction;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn rollback(&mut self, transaction: ShowTransaction) {
        self.coordinator = transaction.previous;
        // Ревизия опубликованного состояния не уменьшается: откат — это новое
        // изменение, а не возврат к старой версии snapshot. Иначе GUI мог бы
        // принять устаревший snapshot за более новый.
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn next(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().next(now, next_operation)
    }

    pub fn prev(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().prev(now, next_operation)
    }

    pub fn go_to(
        &mut self,
        number: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().go_to(number, now, next_operation)
    }

    pub fn begin_local_navigation(
        &mut self,
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        engine_generation: u64,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        self.mutate().begin_local_navigation(
            effect_id,
            action,
            engine_generation,
            now,
            next_operation,
        )
    }

    pub fn begin_operator_hyperlink(
        &mut self,
        effect_id: u64,
        interaction_id: String,
        region: presentator_core::interactive::InteractiveRegionId,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
        target_slide: u32,
        last_viewed: bool,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        self.mutate().begin_operator_hyperlink(
            effect_id,
            interaction_id,
            region,
            engine_generation,
            group_id,
            show_id,
            authority_epoch,
            source_slide,
            target_slide,
            last_viewed,
            now,
            next_operation,
        )
    }

    pub fn begin_operator_trigger(
        &mut self,
        effect_id: u64,
        interaction_id: String,
        trigger: presentator_core::interactive::TriggerIdentity,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        self.mutate().begin_operator_trigger(
            effect_id,
            interaction_id,
            trigger,
            engine_generation,
            group_id,
            show_id,
            authority_epoch,
            source_slide,
            now,
            next_operation,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_operator_media(
        &mut self,
        effect_id: u64,
        interaction_id: String,
        media: presentator_core::interactive::MediaIdentity,
        control: MediaControl,
        engine_generation: u64,
        group_id: u64,
        show_id: u64,
        authority_epoch: u64,
        source_slide: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        self.mutate().begin_operator_media(
            effect_id,
            interaction_id,
            media,
            control,
            engine_generation,
            group_id,
            show_id,
            authority_epoch,
            source_slide,
            now,
            next_operation,
        )
    }

    pub fn begin_chairman_navigation(
        &mut self,
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        engine_generation: u64,
        outcome: &ChairmanNavigationOutcome,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<u64, String> {
        self.mutate().begin_chairman_navigation(
            effect_id,
            action,
            engine_generation,
            outcome,
            now,
            next_operation,
        )
    }

    pub fn cancel_local_navigation(
        &mut self,
        effect_id: u64,
        outcome: crate::playback::NavigationOutcome,
    ) {
        self.mutate().cancel_local_navigation(effect_id, outcome);
    }

    pub fn begin_explicit_chairman_navigation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        intent: &presentator_fleet::protocol::InteractiveIntent,
        effect_id: u64,
        engine_generation: u64,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> crate::show_coordinator::InteractiveIntentDecision {
        self.mutate().begin_explicit_chairman_navigation(
            agent_id,
            session_id,
            intent,
            effect_id,
            engine_generation,
            now,
            next_operation,
        )
    }

    pub fn fail_explicit_chairman_navigation(
        &mut self,
        intent_id: u64,
        outcome: presentator_fleet::protocol::InteractiveIntentOutcome,
        reason: String,
    ) {
        self.mutate()
            .fail_explicit_chairman_navigation(intent_id, outcome, reason);
    }

    pub fn complete_local_navigation(
        &mut self,
        outcome: crate::playback::LocalNavigationOutcome,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate()
            .complete_local_navigation(outcome, now, next_operation)
    }

    pub fn drain_local_navigation(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().drain_local_navigation(now, next_operation)
    }

    pub fn drain_deferred_chairman_navigation(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate()
            .drain_deferred_chairman_navigation(now, next_operation)
    }

    pub fn native_action(
        &mut self,
        action: NativeAction,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().native_action(action, now, next_operation)
    }

    pub fn native_action_dispatch_result(
        &mut self,
        agent_id: &str,
        operation_id: u64,
        result: Result<(), String>,
        now: Instant,
    ) {
        self.mutate()
            .native_action_dispatch_result(agent_id, operation_id, result, now);
    }

    pub fn pump_native_actions(&mut self, now: Instant) -> NavigationPlan {
        if self.coordinator.active().is_none() && self.coordinator.retired().next().is_none() {
            return NavigationPlan::default();
        }
        self.mutate().pump_native_actions(None, now)
    }

    pub fn pump_pending_media(&mut self, now: Instant) -> NavigationPlan {
        self.mutate().pump_pending_media(now)
    }

    pub fn synchronize(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate().synchronize(now, next_operation)
    }

    /// Компактный read-only снимок. Создаётся по запросу GUI/probe, не на
    /// каждом кадре и не с mutable-состоянием координатора.
    pub fn snapshot(&self) -> ShowSnapshot {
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
        let mut next_display_modes = self.coordinator.configured_display_modes();
        for agent_id in &known {
            next_display_modes.entry(agent_id.clone()).or_insert(DisplayMode::Native);
        }
        let restore_results = known
            .iter()
            .filter_map(|agent_id| {
                self.coordinator
                    .restore_result(agent_id)
                    .map(|result| (agent_id.clone(), result))
            })
            .collect();
        ShowSnapshot {
            revision: self.revision,
            group_id: active.map_or(0, |active| active.group_id),
            intent_seq: active.map_or(0, |active| active.intent_seq),
            material: active
                .map(|active| active.material.clone())
                .unwrap_or(FileMeta {
                    sha256: String::new(),
                    size: 0,
                    name: String::new(),
                }),
            kind: active.and_then(|active| active.kind),
            target_slide: active
                .map(|active| active.target_slide)
                .unwrap_or(ShowPosition::NotApplicable),
            target_click: active.and_then(|active| active.target_click),
            target_click_count: active.and_then(|active| active.target_click_count),
            restore_click: active.and_then(|active| active.restore_click),
            total_slides: active.and_then(|active| active.total_slides),
            closing: active.is_some_and(|active| active.closing),
            restoring: self.coordinator.restore_running(),
            participants,
            retired,
            selected_targets,
            auto_plan: false,
            next_display_modes,
            scoped_display_modes: active
                .map(|active| active.assigned_display_modes.clone())
                .unwrap_or_default(),
            forced_display_mode: self.coordinator.forced_display_mode(),
            control_source: self.coordinator.control_source(),
            chairman_appointment: self.coordinator.chairman_appointment().map(str::to_string),
            chairman_transfer: self.coordinator.chairman_transfer().cloned(),
            navigation: self.coordinator.navigation_availability(),
            close_summary: self.coordinator.close_summary(),
            restore_results,
            recovery_requests: self.coordinator.recovery_requests(),
            sync_summary: self.coordinator.sync_summary(),
            sync_correction_count: self.coordinator.sync_correction_count(),
            display_animation_step: self.coordinator.display_animation_step(),
            video_seek_view: self.coordinator.video_seek_view(),
            playback: self.coordinator.playback_snapshot(self.revision),
            playback_lifecycle: super::playback::PlaybackLifecycleSnapshot::default(),
            compact_group_status: self.coordinator.compact_group_status(),
            platform_error: None,
            last_effect_status: None,
            pending_confirmations: 0,
            dispatch_failures: 0,
            pending_effects: Vec::new(),
            emergency: Vec::new(),
            timer_offset: self.coordinator.timer_offset(),
            started_at: self.coordinator.started_at(),
            #[cfg(any(test, debug_assertions))]
            test_show: std::sync::Arc::new(std::sync::Mutex::new(ShowCoordinator::default())),
            snapshot_at,
            started_elapsed_at_snapshot: self.coordinator.started_elapsed(snapshot_at),
        }
    }

    /// Стартовый план для диагностики/будущего переноса StartShow.
    pub fn start_with_modes(
        &mut self,
        group_id: u64,
        material: FileMeta,
        seeds: Vec<crate::show_coordinator::ParticipantSeed>,
        modes: &BTreeMap<String, DisplayMode>,
    ) -> StartPlan {
        self.mutate().start_with_modes(group_id, material, seeds, modes)
    }

    pub fn close_active(&mut self) -> StartPlan {
        self.mutate().close_active()
    }

    /// Точечное исключение участника (scoped Close/retired).
    pub fn exclude_participant(&mut self, agent_id: &str, _now: Instant) -> StartPlan {
        self.mutate().exclude_participant(agent_id)
    }

    /// Возврат участника после явного включения политики.
    pub fn include_participant(
        &mut self,
        seed: crate::show_coordinator::ParticipantSeed,
        display_mode: DisplayMode,
        now: Instant,
    ) -> Result<(), String> {
        self.mutate()
            .include_participant(seed, display_mode, now)
    }

    pub fn force_finish_active(&mut self) -> StartPlan {
        self.mutate().force_finish_active()
    }

    pub fn request_display_mode(
        &mut self,
        agent_id: &str,
        mode: DisplayMode,
        now: Instant,
    ) -> Result<(), String> {
        self.mutate().request_display_mode(agent_id, mode, now)
    }

    pub fn video_control(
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

    pub fn media_control(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate()
            .media_control(slide, shape_id, control, next_operation)
    }

    pub fn media_control_scoped(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        agent_id: Option<&str>,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.mutate()
            .media_control_scoped(slide, shape_id, control, agent_id, next_operation)
    }

    pub fn begin_chairman_transfer(
        &mut self,
        agent_id: &str,
        now: Instant,
    ) -> Result<bool, String> {
        self.mutate().begin_chairman_transfer(agent_id, now)
    }

    pub fn cancel_chairman_transfer(&mut self) -> Result<(), String> {
        self.mutate().cancel_chairman_transfer()
    }

    pub fn capture_control(&mut self) -> Result<(), String> {
        self.mutate().capture_control()
    }

    pub fn restore(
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
    pub fn restore_saved_participants(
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

    pub fn restore_retired_shows(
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

    pub fn restore_active_state(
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

    pub fn recovery_note_error(&mut self, agent_id: &str, error: String) {
        self.mutate().recovery_note_error(agent_id, error);
    }

    pub fn recovery_open_plan(
        &mut self,
        request: &crate::show_coordinator::OpenCommand,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> NavigationPlan {
        self.mutate().recover_open(request, now, next_operation)
    }

    pub fn on_open_error(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        error: String,
    ) {
        self.mutate()
            .on_open_error(agent_id, session_id, show_id, error);
    }

    pub fn on_retired_close_failed(
        &mut self,
        command: &SlideCommand,
        now: Instant,
    ) {
        self.mutate().on_retired_close_failed(command, now);
    }

    pub fn on_close_timeout(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        error: String,
    ) {
        self.mutate()
            .on_close_timeout(agent_id, session_id, show_id, error);
    }

    pub fn transition_open_plan(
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

    pub fn transition_close_command(
        &mut self,
        agent_id: &str,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<Option<SlideCommand>, String> {
        self.mutate()
            .begin_transition_close(agent_id, now, next_operation)
    }

    pub fn transition_failed(&mut self, agent_id: &str, error: String) {
        self.mutate().fail_transition(agent_id, error);
    }

    pub fn transition_close_failed(&mut self, agent_id: &str, error: String) {
        self.mutate().transition_close_failed(agent_id, error);
    }

    /// Обработать timeout открытия/recovery. Возвращает true, если состояние
    /// показа действительно изменилось.
    pub fn recovery_open_timeout(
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

    pub fn observe_local_native_position(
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

    pub fn observe_local_engine(
        &mut self,
        observation: crate::playback::LocalEngineObservation,
        now: Instant,
    ) {
        self.mutate().observe_local_engine(observation, now);
    }

    pub fn local_operator_click(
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

    pub fn set_animation_expectations(
        &mut self,
        expectations: BTreeMap<u32, u32>,
    ) {
        self.mutate().set_animation_expectations(expectations);
    }

    pub fn clear_local_observation(&mut self) {
        self.mutate().clear_local_observation();
    }

    pub fn authorize_session(&mut self, agent_id: &str, session_id: u64) {
        self.mutate().authorize_session(agent_id, session_id);
    }

    pub(crate) fn track_presentation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
        kind: crate::agent_session::PendingPresentationKind,
        result_deadline: Instant,
    ) -> Result<(), String> {
        self.mutate().track_presentation(
            agent_id,
            session_id,
            show_id,
            operation_id,
            kind,
            result_deadline,
        )
    }

    pub(crate) fn cancel_presentation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> bool {
        self.mutate()
            .cancel_presentation(agent_id, session_id, show_id, operation_id)
    }

    pub(crate) fn complete_presentation(
        &mut self,
        agent_id: &str,
        status: &presentator_fleet::protocol::PresentationStatus,
    ) -> bool {
        self.mutate().complete_presentation(status, agent_id)
    }

    pub(crate) fn reject_presentation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        operation_id: u64,
    ) -> bool {
        self.mutate()
            .reject_presentation(agent_id, session_id, show_id, operation_id)
    }

    pub(crate) fn expire_pending_presentations(
        &mut self,
        now: Instant,
    ) -> Vec<crate::agent_session::ExpiredPresentation> {
        if self.coordinator.pending_presentation_count() == 0 {
            return Vec::new();
        }
        self.mutate().expire_pending_presentations(now)
    }

    pub(crate) fn clear_pending_presentations(&mut self) {
        self.mutate().clear_pending_presentations();
    }

    pub(crate) fn open_dispatch_failed(&mut self, command: &OpenCommand, error: String) {
        self.mutate().open_dispatch_failed(command, error);
    }

    pub(crate) fn pending_presentation_count(&self) -> usize {
        self.coordinator.pending_presentation_count()
    }

    pub fn on_status_reconciled(
        &mut self,
        agent_id: &str,
        status: &presentator_fleet::protocol::PresentationStatus,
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
    pub fn handle_fleet_event(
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
                self.mutate().apply_agent_capabilities(record);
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
                self.mutate().native_action_dispatch_result(
                    agent_id,
                    *operation_id,
                    Err(error.clone()),
                    now,
                );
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
                    Ok(mut plan) => {
                        let navigation = plan.chairman_navigation.take().unwrap_or_else(|| {
                            ChairmanNavigationOutcome::new(
                                agent_id,
                                *session_id,
                                event,
                                ChairmanNavigationDisposition::Rejected,
                                None,
                            )
                        });
                        outcome.changed = !matches!(
                            navigation.disposition,
                            ChairmanNavigationDisposition::Duplicate
                                | ChairmanNavigationDisposition::Stale
                        );
                        if matches!(
                            navigation.disposition,
                            ChairmanNavigationDisposition::Accepted
                                | ChairmanNavigationDisposition::RequiresReconciliation
                        ) {
                            outcome.notice = Some(format!("Председатель: слайд {}", event.slide));
                        }
                        outcome.chairman_navigation = Some(navigation);
                        outcome.plan(plan);
                    }
                    Err(error) => {
                        outcome.chairman_navigation = Some(ChairmanNavigationOutcome::new(
                            agent_id,
                            *session_id,
                            event,
                            ChairmanNavigationDisposition::Rejected,
                            None,
                        ));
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
                        outcome.local_video = Some(match command.control {
                            presentator_fleet::protocol::ChairmanVideoControl::Start => {
                                VideoControl::Start
                            }
                            presentator_fleet::protocol::ChairmanVideoControl::Pause => {
                                VideoControl::Pause
                            }
                            presentator_fleet::protocol::ChairmanVideoControl::Resume => {
                                VideoControl::Resume
                            }
                            presentator_fleet::protocol::ChairmanVideoControl::Stop => {
                                VideoControl::Stop
                            }
                            presentator_fleet::protocol::ChairmanVideoControl::Restart => {
                                VideoControl::Restart
                            }
                        });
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
                input_mode,
            } => {
                if !session_matches(registry, agent_id, *session_id) {
                    return outcome;
                }
                match self.mutate().on_chairman_ack_reconciled_with_mode(
                    agent_id,
                    *session_id,
                    ack,
                    *input_mode,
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
                        presentator_diagnostics::jlog!(
                            "[ShowCoordinator] CHAIRMAN_ACK_REJECTED agent={agent_id} session={session_id} reason={error}"
                        );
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
            | FleetEvent::InteractiveIntent { .. }
            | FleetEvent::ControlResult { .. }
            | FleetEvent::CommandResult { .. } => {}
        }
        outcome
    }

    pub fn apply_agent_capabilities(&mut self, record: &presentator_fleet::registry::AgentRecord) {
        self.mutate().apply_agent_capabilities(record);
    }

    pub fn update_remote_capabilities(
        &mut self,
        agent_id: &str,
        slide_sync: bool,
        chairman_control: bool,
        chairman_ack: bool,
    ) {
        self.mutate().update_remote_capabilities(
            agent_id,
            slide_sync,
            chairman_control,
            chairman_ack,
        );
    }

    pub fn update_video_chairman_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_video_chairman_capability(agent_id, supported);
    }

    pub fn update_video_seek_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_video_seek_capability(agent_id, supported);
    }

    pub fn update_slide_animation_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_slide_animation_capability(agent_id, supported);
    }

    pub fn update_native_action_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_native_action_capability(agent_id, supported);
    }

    pub fn update_interactive_capabilities(
        &mut self,
        agent_id: &str,
        capabilities: &presentator_fleet::protocol::AgentCapabilities,
    ) {
        self.mutate()
            .update_interactive_capabilities(agent_id, capabilities);
    }

    pub fn update_absolute_click_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_absolute_click_capability(agent_id, supported);
    }

    pub fn update_embedded_media_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_embedded_media_capability(agent_id, supported);
    }

    pub fn update_embedded_media_mute_capability(&mut self, agent_id: &str, supported: bool) {
        self.mutate().update_embedded_media_mute_capability(agent_id, supported);
    }

    pub fn pending_chairman_revocation(&self) -> Option<(String, u64)> {
        self.coordinator.pending_chairman_revocation()
    }

    pub fn finish_chairman_revocation(&mut self, agent_id: &str, session_id: u64) {
        self.mutate().finish_chairman_revocation(agent_id, session_id);
    }

    pub fn on_offline(&mut self, agent_id: &str, session_id: u64) {
        self.mutate().on_offline(agent_id, session_id);
    }

    pub fn set_target_selected(&mut self, agent_id: &str, selected: bool) {
        self.mutate().set_target_selected(agent_id, selected);
    }

    pub fn select_all(
        &mut self,
        agent_ids: impl IntoIterator<Item = String>,
        selected: bool,
    ) {
        self.mutate().select_all(agent_ids, selected);
    }

    pub fn set_next_display_mode(&mut self, agent_id: &str, mode: DisplayMode) {
        self.mutate().set_next_display_mode(agent_id, mode);
    }

    pub fn set_forced_display_mode(&mut self, mode: Option<DisplayMode>) {
        self.mutate().set_forced_display_mode(mode);
    }

    pub fn next_display_mode_for(&self, agent_id: &str, preference: DisplayMode) -> DisplayMode {
        self.coordinator.next_display_mode_for(agent_id, preference)
    }

    pub fn expire(&mut self, now: Instant) {
        if self.coordinator.active().is_none() && self.coordinator.retired().next().is_none() {
            return;
        }
        self.mutate().expire(now);
    }

    pub fn expire_transitions(&mut self, now: Instant) {
        if self.coordinator.active().is_none() {
            return;
        }
        self.mutate().expire_transitions(now);
    }

    pub fn restore_tick(&mut self, now: Instant) {
        if self.coordinator.active().is_none() {
            return;
        }
        self.mutate().restore_tick(now);
    }

    pub fn validate_chairman(&mut self) -> Option<String> {
        if self.coordinator.active().is_none() {
            return None;
        }
        self.mutate().validate_chairman()
    }

    pub fn chairman_authority_delivery_failed(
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

    pub fn chairman_prepare_tick(
        &mut self,
        now: Instant,
    ) -> Result<Option<ChairmanAuthorityState>, String> {
        if self.coordinator.active().is_none() {
            return Ok(None);
        }
        self.mutate().chairman_prepare_tick(now)
    }

    pub fn sync_transition_targets(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> NavigationPlan {
        if self.coordinator.active().is_none() {
            return NavigationPlan::default();
        }
        self.mutate().sync_transition_targets(now, next_operation)
    }

    pub fn retired_close_requests(
        &mut self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Vec<SlideCommand> {
        self.mutate().retired_close_requests(now, next_operation)
    }

    pub fn video_command_failed_at(
        &mut self,
        agent_id: &str,
        operation_id: u64,
        error: String,
    ) {
        self.mutate()
            .video_command_failed_at(agent_id, operation_id, error);
    }
}

#[cfg(any(test, debug_assertions))]
impl ShowSnapshot {
    pub fn from_coordinator(coordinator: &ShowCoordinator) -> Self {
        ShowService {
            coordinator: coordinator.clone(),
            revision: 0,
        }
        .snapshot()
    }

    pub fn transitional_mut(&self) -> std::sync::MutexGuard<'_, ShowCoordinator> {
        self.test_show.lock().unwrap()
    }

    pub fn start(
        &self,
        group_id: u64,
        material: FileMeta,
        seeds: Vec<crate::show_coordinator::ParticipantSeed>,
    ) -> StartPlan {
        self.test_show.lock().unwrap().start(group_id, material, seeds)
    }

    pub fn next(
        &self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.test_show.lock().unwrap().next(now, next_operation)
    }

    pub fn prev(
        &self,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.test_show.lock().unwrap().prev(now, next_operation)
    }

    pub fn go_to(
        &self,
        number: u32,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.test_show
            .lock().unwrap()
            .go_to(number, now, next_operation)
    }

    pub fn on_status(
        &self,
        agent_id: &str,
        status: &presentator_fleet::protocol::PresentationStatus,
        now: Instant,
    ) -> NavigationPlan {
        self.test_show.lock().unwrap().on_status(agent_id, status, now)
    }

    pub fn on_status_reconciled(
        &self,
        agent_id: &str,
        status: &presentator_fleet::protocol::PresentationStatus,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> NavigationPlan {
        self.test_show
            .lock().unwrap()
            .on_status_reconciled(agent_id, status, now, next_operation)
    }

    pub fn on_open_error(
        &self,
        agent_id: &str,
        session_id: u64,
        show_id: u64,
        error: String,
    ) {
        self.test_show
            .lock().unwrap()
            .on_open_error(agent_id, session_id, show_id, error);
    }

    pub fn on_offline(&self, agent_id: &str, session_id: u64) {
        self.test_show
            .lock().unwrap()
            .on_offline(agent_id, session_id);
    }

    pub fn authorize_session(&self, agent_id: &str, session_id: u64) {
        self.test_show
            .lock().unwrap()
            .authorize_session(agent_id, session_id);
    }

    pub fn revoke_sessions(&self) {
        self.test_show.lock().unwrap().revoke_sessions();
    }

    pub fn close_active(&self) -> StartPlan {
        self.test_show.lock().unwrap().close_active()
    }

    pub fn set_target_selected(&self, agent_id: &str, selected: bool) {
        self.test_show
            .lock().unwrap()
            .set_target_selected(agent_id, selected);
    }

    pub fn select_all(
        &self,
        agent_ids: impl IntoIterator<Item = String>,
        selected: bool,
    ) {
        self.test_show
            .lock().unwrap()
            .select_all(agent_ids, selected);
    }

    pub fn set_next_display_mode(&self, agent_id: &str, mode: DisplayMode) {
        self.test_show
            .lock().unwrap()
            .set_next_display_mode(agent_id, mode);
    }

    pub fn update_slide_animation_capability(
        &self,
        agent_id: &str,
        supported: bool,
    ) {
        self.test_show
            .lock().unwrap()
            .update_slide_animation_capability(agent_id, supported);
    }

    pub fn update_native_action_capability(
        &self,
        agent_id: &str,
        supported: bool,
    ) {
        self.test_show
            .lock().unwrap()
            .update_native_action_capability(agent_id, supported);
    }

    pub fn update_video_seek_capability(&self, agent_id: &str, supported: bool) {
        self.test_show
            .lock().unwrap()
            .update_video_seek_capability(agent_id, supported);
    }

    pub fn video_set_muted_all(
        &self,
        muted: bool,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.test_show
            .lock().unwrap()
            .video_set_muted_all(muted, next_operation)
    }

    pub fn video_set_muted_agent(
        &self,
        agent_id: &str,
        muted: bool,
        next_operation: &mut dyn FnMut() -> u64,
    ) -> Result<NavigationPlan, String> {
        self.test_show
            .lock().unwrap()
            .video_set_muted_agent(agent_id, muted, next_operation)
    }

    pub fn video_status(
        &self,
        agent_id: &str,
    ) -> Option<presentator_fleet::protocol::VideoStatus> {
        self.test_show
            .lock()
            .unwrap()
            .video_status(agent_id)
            .cloned()
    }

    pub fn video_seek_state(&self) -> Option<crate::show_coordinator::VideoSeekState> {
        self.test_show.lock().unwrap().video_seek_state().cloned()
    }

    pub fn recovery_action_current(&self, command: &OpenCommand) -> bool {
        self.test_show
            .lock().unwrap()
            .recovery_action_current(command)
    }

    pub fn return_state(
        &self,
        agent_id: &str,
    ) -> Option<presentator_fleet::protocol::ShowReturnState> {
        self.test_show.lock().unwrap().return_state(agent_id)
    }

    pub fn chairman_state_for_agent(
        &self,
        agent_id: &str,
    ) -> Option<ChairmanAuthorityState> {
        self.test_show
            .lock().unwrap()
            .chairman_state_for_agent(agent_id)
    }

    pub fn set_animation_expectations(
        &self,
        expectations: BTreeMap<u32, u32>,
    ) {
        self.test_show
            .lock().unwrap()
            .set_animation_expectations(expectations);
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
    pub fn active(&self) -> Option<&Self> {
        (self.group_id != 0).then_some(self)
    }

    pub fn retired(&self) -> impl Iterator<Item = &RetiredShow> {
        self.retired.iter()
    }

    pub fn selected_targets(&self) -> &HashSet<String> {
        &self.selected_targets
    }

    pub fn control_source(&self) -> ControlSource {
        self.control_source.clone()
    }

    pub fn chairman_appointment(&self) -> Option<&str> {
        self.chairman_appointment.as_deref()
    }

    pub fn navigation_availability(&self) -> NavigationAvailability {
        self.navigation
    }

    pub fn close_summary(&self) -> Option<CloseSummary> {
        self.close_summary
    }

    pub fn timer_offset(&self) -> Duration {
        self.timer_offset
    }

    pub fn started_at(&self) -> Option<Instant> {
        self.started_at
    }

    pub fn restore_running(&self) -> bool {
        self.restoring
    }

    pub fn started_elapsed(&self, now: Instant) -> Option<Duration> {
        self.started_elapsed_at_snapshot.map(|elapsed| {
            elapsed.saturating_add(now.saturating_duration_since(self.snapshot_at))
        })
    }

    pub fn next_display_mode(&self, agent_id: &str) -> DisplayMode {
        self.next_display_modes
            .get(agent_id)
            .copied()
            .unwrap_or(DisplayMode::Native)
    }

    pub fn scoped_display_mode(&self, agent_id: &str, preference: DisplayMode) -> DisplayMode {
        self.scoped_display_modes
            .get(agent_id)
            .copied()
            .unwrap_or_else(|| self.next_display_mode_for(agent_id, preference))
    }

    pub fn next_display_mode_for(&self, agent_id: &str, preference: DisplayMode) -> DisplayMode {
        self.forced_display_mode
            .or_else(|| self.next_display_modes.get(agent_id).copied())
            .unwrap_or(preference)
    }

    pub fn sync_summary(&self) -> Option<(usize, usize)> {
        self.sync_summary
    }

    pub fn sync_correction_count(&self) -> usize {
        self.sync_correction_count
    }

    pub fn display_animation_step(&self) -> (Option<i32>, Option<i32>) {
        self.display_animation_step
    }

    pub fn video_seek_view(&self) -> Option<VideoSeekView> {
        self.video_seek_view.clone()
    }

    pub fn compact_group_status(&self) -> Option<String> {
        self.compact_group_status.clone()
    }

    pub fn recovery_requests(&self) -> &[OpenCommand] {
        &self.recovery_requests
    }

    pub fn restore_result(&self, agent_id: &str) -> Option<RestoreResult> {
        self.restore_results.get(agent_id).cloned()
    }

    pub fn participant_sync_state(&self, agent_id: &str) -> Option<SlideSyncState> {
        let participant = self.participants.get(agent_id)?;
        if participant.phase == presentator_fleet::protocol::PresentationPhase::Shown {
            let material_ok = participant.actual_material.as_ref().is_some_and(|file| {
                file.sha256.eq_ignore_ascii_case(&self.material.sha256)
                    && file.size == self.material.size
            });
            if participant.actual_show_id != Some(participant.show_id) || !material_ok {
                return Some(SlideSyncState::OutOfSync);
            }
        }
        let state = participant.state(self.target_slide);
        if state == SlideSyncState::Synchronized
            && self.target_click.is_some()
            && participant.animation_sync
            && participant.display_mode == DisplayMode::Native
        {
            if let Some(slide) = self.target_slide.index() {
                let position_matches = participant.current_position
                    == Some(ShowPosition::Indexed(slide))
                    && match self.target_click {
                        None => true,
                        Some(-2) => {
                            participant.current_click.is_some()
                                && participant.current_click == participant.current_click_count
                        }
                        Some(click) => participant.current_click == Some(click),
                    };
                if !position_matches {
                    return Some(SlideSyncState::OutOfSync);
                }
            }
        }
        Some(state)
    }

    pub fn chairman_transfer(
        &self,
    ) -> Option<&crate::show_coordinator::ChairmanTransfer> {
        self.chairman_transfer.as_ref()
    }

}


#[cfg(test)]
mod idle_revision_tests {
    use super::*;

    #[test]
    fn empty_show_ticks_do_not_change_revision() {
        let mut service = ShowService::default();
        let revision = service.snapshot().revision;
        let now = Instant::now();
        let mut next = || 1;
        service.expire(now);
        service.pump_native_actions(now);
        service.expire_transitions(now);
        service.restore_tick(now);
        service.validate_chairman();
        service.chairman_prepare_tick(now).unwrap();
        service.sync_transition_targets(now, &mut next);
        assert_eq!(service.snapshot().revision, revision);
    }
}

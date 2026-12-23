//! Application-owned show execution: единственный ShowService, сетевой
//! dispatcher и платформенные эффекты. Runtime вызывает этот модуль только со
//! своего потока; GUI получает immutable ShowSnapshot и типизированные effects.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use presentator_fleet::protocol::{
    FileMeta, MediaControl, NativeAction, PresentationPhase, PresentationStatus, ShowReturnState,
    VideoControl,
};
use presentator_recovery::{
    now_unix_ms, SavedActiveShow, SavedMaterial, SavedParticipant, SavedPhase, SavedRetired,
    STATE_VERSION,
};
use presentator_fleet::{AgentRegistry, ControllerHandle};
use presentator_core::material::{DisplayMode, MaterialKind, ShowPosition};
use crate::show_coordinator::{
    ChairmanNavigationOutcome, NavigationPlan, OpenCommand, ParticipantSeed, SlideCommand, StartPlan,
};

use super::commands::{ShowDispatch, ShowRecoveryHint};

use super::effects::{EffectId, EffectStatus, PendingEffect, PlatformEffect, PlatformEffectResult};
use super::show::{
    next_presentation_id, reserve_presentation_id_above, ShowService, ShowSnapshot,
};
use super::show_dispatch::{
    execute_actions, DispatchParticipant, DispatchView, FleetCommandSink, RasterDispatchPort,
};

const PRESENTATION_OPEN_TIMEOUT: Duration = Duration::from_secs(120);
const PRESENTATION_CLOSE_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_PENDING_EFFECTS: usize = 64;
const EFFECT_CONFIRM_DEADLINE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
struct PendingPresentation {
    session_id: u64,
    show_id: u64,
    kind: PendingKind,
    result_deadline: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingKind {
    Open,
    Close,
}

const FORCE_RESET_CONFIRM_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_EMERGENCY_RESETS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmergencyResetTargetView {
    pub agent_id: String,
    pub session_id: u64,
    pub show_id: u64,
    pub operation_id: u64,
    pub state: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmergencyResetView {
    pub id: u64,
    pub group_id: u64,
    pub agent_id: Option<String>,
    pub state: String,
    pub targets: Vec<EmergencyResetTargetView>,
}

#[derive(Clone, Debug)]
struct EmergencyTarget {
    agent_id: String,
    session_id: u64,
    show_id: u64,
    operation_id: u64,
    state: String,
    error: Option<String>,
}

#[derive(Clone, Debug)]
struct EmergencyReset {
    id: u64,
    group_id: u64,
    agent_id: Option<String>,
    started: Instant,
    deadline: Instant,
    state: String,
    targets: BTreeMap<(String, u64), EmergencyTarget>,
    local: Option<EmergencyLocalReset>,
}

#[derive(Clone, Debug)]
struct EmergencyLocalReset {
    effect_id: EffectId,
    generation: u64,
    state: String,
    error: Option<String>,
}

#[derive(Clone, Copy, Debug)]
struct ResetExcluded {
    session_id: u64,
    display_mode: DisplayMode,
}

pub struct ShowRuntime {
    service: ShowService,
    effects: SyncSender<PlatformEffect>,
    handle: Option<Arc<ControllerHandle>>,
    generation: u64,
    pending_effects: BTreeMap<EffectId, PendingEffect>,
    pending_presentations: BTreeMap<(String, u64), PendingPresentation>,
    ppt_closing: bool,
    last_effect_error: Option<String>,
    last_effect_status: Option<String>,
    last_dispatch_sent: usize,
    last_dispatch_failed: usize,
    last_media_dispatch_sent: usize,
    last_media_dispatch_failed: usize,
    return_sent: HashMap<String, (u64, Option<ShowReturnState>)>,
    last_chairman_send: Option<(String, u64, Instant)>,
    recovery_hint: Option<ShowRecoveryHint>,
    /// Текущая группа запущена основным StartAuto. Только для такой группы
    /// новые подключённые Agent автоматически присоединяются к показу.
    auto_plan: bool,
    emergency: BTreeMap<u64, EmergencyReset>,
    reset_excluded: BTreeMap<String, ResetExcluded>,
    view_revision: Cell<u64>,
    service_revision: u64,
    dirty: bool,
}

impl ShowRuntime {
    pub fn new(
            effects: SyncSender<PlatformEffect>,
    ) -> Self {
        Self {
            service: ShowService::default(),
            effects,
            handle: None,
            generation: 0,
            pending_effects: BTreeMap::new(),
            pending_presentations: BTreeMap::new(),
            ppt_closing: false,
            last_effect_error: None,
            last_effect_status: None,
            last_dispatch_sent: 0,
            last_dispatch_failed: 0,
            last_media_dispatch_sent: 0,
            last_media_dispatch_failed: 0,
            return_sent: HashMap::new(),
            last_chairman_send: None,
            recovery_hint: None,
            auto_plan: false,
            emergency: BTreeMap::new(),
            reset_excluded: BTreeMap::new(),
            view_revision: Cell::new(0),
            service_revision: 0,
            dirty: true,
        }
    }

    pub fn auto_plan(&self) -> bool {
        self.auto_plan
    }

    pub fn set_auto_plan(&mut self, auto_plan: bool) {
        if self.auto_plan != auto_plan {
            self.auto_plan = auto_plan;
            self.dirty = true;
        }
    }

    pub fn is_emergency_excluded(&self, agent_id: &str) -> bool {
        self.reset_excluded.contains_key(agent_id)
    }

    /// Точечное исключение участника через существующий scoped Close/retired
    /// lifecycle. Остальные участники и группа не меняются.
    pub fn exclude_participant(
        &mut self,
        agent_id: &str,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<(), String> {
        let start_plan = self.service.exclude_participant(agent_id, now);
        let mut plan = NavigationPlan::default();
        plan.close = start_plan.close;
        let mut next = || next_presentation_id();
        self.dispatch_plan(plan, registry, now, &mut next);
        self.dirty = true;
        Ok(())
    }

    /// Явное возвращение участника в активную группу. Существующий recovery
    /// pump отправит Open только после проверки материала/readiness.
    pub fn include_participant(
        &mut self,
        seed: ParticipantSeed,
        mode: DisplayMode,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<(), String> {
        self.service.include_participant(seed.clone(), mode, now)?;
        self.reset_excluded.remove(&seed.agent_id);
        let mut next = || next_presentation_id();
        let plan = self
            .service
            .restore(Some(&seed.agent_id), now, &mut next)
            .unwrap_or_default();
        self.dispatch_plan(plan, registry, now, &mut next);
        self.dirty = true;
        Ok(())
    }

    /// Единый recovery pump для сети: только актуальный материал/readiness,
    /// без преждевременного Open и без второго канала передачи.
    pub fn pump_recovery(
        &mut self,
        now: Instant,
        registry: &AgentRegistry,
        materials: &super::material_snapshot::MaterialSnapshot,
        sync: &super::sync::SyncSnapshot,
    ) {
        let requests = self.service.snapshot().recovery_requests().to_vec();
        for request in requests {
            let material = materials.materials.iter().find(|material| {
                material
                    .sha256
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(&request.file.sha256))
                    && material.size == Some(request.file.size)
            });
            let ready = material.is_some_and(|material| material.agent_ready(&request.agent_id));
            if !ready {
                // Не отправляем Open до готовности ресурсов; Agent остаётся в
                // WaitingMaterial и будет подключён следующим tick.
                continue;
            }
            if request.display_mode == DisplayMode::Raster {
                let Some(material) = material else { continue };
                let slide = request.slide.unwrap_or(1);
                let state = sync.raster_slide(
                    &format!("i:{}", material.id),
                    &request.file.sha256,
                    presentator_fleet::raster::RASTER_PROFILE_1920X1080,
                    presentator_fleet::raster::RASTER_EXPORT_VERSION,
                    &request.agent_id,
                    slide,
                );
                match state {
                    Some(presentator_fleet::sync::RasterSlideTransferState::Ready) => {}
                    Some(presentator_fleet::sync::RasterSlideTransferState::Failed(error)) => {
                        self.service.recovery_note_error(
                            &request.agent_id,
                            format!("PNG слайда {slide} не готов: {error}"),
                        );
                        continue;
                    }
                    _ => continue,
                }
            }
            let mut next = || next_presentation_id();
            let plan = self.service.recovery_open_plan(&request, now, &mut next);
            self.dispatch_plan(plan, registry, now, &mut next);
        }
    }

    pub fn snapshot(&self) -> ShowSnapshot {
        let revision = self.view_revision.get().wrapping_add(1).max(1);
        self.view_revision.set(revision);
        let mut snapshot = self.service.snapshot();
        snapshot.revision = revision;
        snapshot.auto_plan = self.auto_plan;
        snapshot.platform_error = self.last_effect_error.clone();
        snapshot.last_effect_status = self.last_effect_status.clone();
        snapshot.pending_confirmations = self.pending_presentations.len()
            + self
                .emergency
                .values()
                .map(|reset| {
                    reset
                        .targets
                        .values()
                        .filter(|target| target.state == "running")
                        .count()
                })
                .sum::<usize>();
        snapshot.emergency = self.emergency.values().map(emergency_view).collect();
        snapshot.dispatch_failures = self.last_dispatch_failed;
        snapshot.pending_effects = self
            .pending_effects
            .iter()
            .map(|(id, pending)| pending.view(*id))
            .collect();
        snapshot
    }

    pub fn build_recovery_snapshot(
        &self,
        hint: Option<&ShowRecoveryHint>,
        force_closing: bool,
        chairman_hint: Option<String>,
    ) -> Option<SavedActiveShow> {
        recovery_snapshot(&self.service.snapshot(), hint, force_closing, chairman_hint)
    }

    pub fn take_dirty(&mut self) -> bool {
        let revision = self.service.snapshot().revision;
        let changed = self.service_revision != revision;
        self.service_revision = revision;
        std::mem::take(&mut self.dirty) || changed
    }

    pub fn set_handle(
        &mut self,
        handle: Option<Arc<ControllerHandle>>,
        generation: u64,
    ) {
        if self.generation != generation {
            for (_, pending) in std::mem::take(&mut self.pending_effects) {
                self.last_effect_status =
                    Some(format!("{}: cancelled (generation changed)", pending.kind));
            }
        }
        self.handle = handle;
        self.generation = generation;
        self.pending_presentations.clear();
        self.return_sent.clear();
        if self.last_effect_status.is_some() {
            self.dirty = true;
        }
        self.dirty = true;
    }

    pub fn set_ppt_closing(&mut self, closing: bool) {
        if self.ppt_closing != closing {
            self.ppt_closing = closing;
            if closing {
                self.service.clear_local_observation();
            }
            self.dirty = true;
        }
    }

    pub fn start(
        &mut self,
        group_id: u64,
        material: FileMeta,
        seeds: Vec<ParticipantSeed>,
        modes: &BTreeMap<String, DisplayMode>,
        recovery: &mut super::recovery::RecoveryService,
        hint: Option<&ShowRecoveryHint>,
        registry: &AgentRegistry,
        now: Instant,
    ) -> Result<(StartPlan, ShowDispatch), String> {
        self.reset_excluded.clear();
        let transaction = self.service.begin_transaction();
        let previous_hint = self.recovery_hint.clone();
        self.recovery_hint = hint.cloned();
        let plan = self.service.start_with_modes(group_id, material.clone(), seeds.clone(), modes);
        // Сессия авторизуется для всех seeds, но capabilities применяются
        // только от актуальной Online-записи registry с тем же session_id.
        for seed in &seeds {
            self.service
                .authorize_session(&seed.agent_id, seed.session_id);
        }
        for seed in &seeds {
            if seed.agent_id == crate::show_coordinator::LOCAL_TARGET {
                continue;
            }
            let Some(record) = registry.get(&seed.agent_id) else {
                presentator_diagnostics::jlog!(
                    "[ShowRuntime] SHOW_CAPABILITIES_SKIPPED group={} agent={} session={} reason=no_registry_record",
                    group_id,
                    seed.agent_id,
                    seed.session_id
                );
                continue;
            };
            if record.state != presentator_fleet::registry::AgentConnectionState::Online {
                presentator_diagnostics::jlog!(
                    "[ShowRuntime] SHOW_CAPABILITIES_SKIPPED group={} agent={} session={} reason=agent_offline",
                    group_id,
                    seed.agent_id,
                    seed.session_id
                );
                continue;
            }
            if record.session_id != seed.session_id {
                presentator_diagnostics::jlog!(
                    "[ShowRuntime] SHOW_CAPABILITIES_SKIPPED group={} agent={} session={} registry_session={} reason=stale_session",
                    group_id,
                    seed.agent_id,
                    seed.session_id,
                    record.session_id
                );
                continue;
            }
            self.apply_agent_capabilities(record);
        }
        let capability_snapshot = self.service.snapshot();
        for seed in &seeds {
            let Some(participant) = capability_snapshot.participants.get(&seed.agent_id) else {
                continue;
            };
            presentator_diagnostics::jlog!(
                "[ShowRuntime] SHOW_PARTICIPANT_CAPABILITIES group={} agent={} session={} slide_sync={} animation_sync={} native_action={} absolute_click={} video_seek={} embedded_media={} chairman_video={}",
                group_id,
                participant.agent_id,
                participant.session_id,
                participant.slide_sync,
                participant.animation_sync,
                participant.native_action,
                participant.absolute_click,
                participant.video_seek,
                participant.embedded_media,
                participant.chairman_video
            );
        }
        let saved = recovery_snapshot(&self.service.snapshot(), hint, false, None);
        if let Err(error) = recovery.save_critical(saved.as_ref(), false) {
            self.service.rollback(transaction);
            self.recovery_hint = previous_hint;
            return Err(error);
        }
        self.service.commit(transaction);
        let mut next = || next_presentation_id();
        let mut dispatch = ShowDispatch::default();
        let mut close_plan = NavigationPlan::default();
        close_plan.close = plan.close.clone();
        self.dispatch_plan(close_plan, registry, now, &mut next);
        dispatch.close_sent = self.last_dispatch_sent;
        dispatch.close_failed = self.last_dispatch_failed;
        for seed in &seeds {
            if seed.agent_id == crate::show_coordinator::LOCAL_TARGET {
                continue;
            }
            let Some(record) = registry.get(&seed.agent_id) else {
                dispatch.open_failed += 1;
                continue;
            };
            if record.state != presentator_fleet::registry::AgentConnectionState::Online
                || record.session_id != seed.session_id
            {
                self.service.on_offline(&seed.agent_id, seed.session_id);
                dispatch.open_failed += 1;
                continue;
            }
            let mode = self
                .service
                .snapshot()
                .participants
                .get(&seed.agent_id)
                .map_or(DisplayMode::Native, |participant| participant.display_mode);
            let kind = MaterialKind::from_name(&material.name);
            let total_slides = match kind {
                Some(MaterialKind::PowerPoint | MaterialKind::Pdf) => self
                    .recovery_hint
                    .as_ref()
                    .and_then(|hint| hint.total_slides)
                    .or_else(|| self.service.snapshot().total_slides),
                _ => None,
            };
            let command = OpenCommand {
                agent_id: seed.agent_id.clone(),
                session_id: seed.session_id,
                show_id: seed.show_id,
                operation_id: next_presentation_id(),
                intent_seq: self.service.snapshot().intent_seq,
                file: material.clone(),
                display_mode: mode,
                slide: (mode == DisplayMode::Raster).then_some(1),
                total_slides,
            };
            presentator_diagnostics::jlog!(
                "[ShowRuntime] OPEN_COMMAND agent={} show={} slide={:?} total_slides={:?}",
                command.agent_id,
                command.show_id,
                command.slide,
                command.total_slides
            );
            let mut plan = NavigationPlan::default();
            plan.open.push(command);
            self.dispatch_plan(plan, registry, now, &mut next);
            dispatch.open_sent += self.last_dispatch_sent;
            dispatch.open_failed += self.last_dispatch_failed;
        }
        dispatch.sent = dispatch.open_sent + dispatch.close_sent;
        dispatch.failed = dispatch.open_failed + dispatch.close_failed;
        let effect_id = self.allocate_effect();
        self.push_effect(
            PlatformEffect::SceneMaterialStarted {
                id: effect_id,
                generation: self.generation,
                group_id,
                material_sha256: material.sha256.clone(),
                expires_at: now + EFFECT_CONFIRM_DEADLINE,
            },
            now,
        );
        self.dirty = true;
        Ok((plan, dispatch))
    }

    pub fn close(
        &mut self,
        saved: Option<Arc<presentator_recovery::SavedActiveShow>>,
        recovery: &mut super::recovery::RecoveryService,
        registry: &AgentRegistry,
        now: Instant,
    ) -> Result<(StartPlan, ShowDispatch), String> {
        // Close после отменённого Pending Start — идемпотентный no-op: шоу
        // ещё не стало активным, поэтому durable-запись не требуется.
        if self.service.active().is_none() && self.service.retired().next().is_none() {
            return Ok((StartPlan::default(), ShowDispatch::default()));
        }
        let (group_id, material_sha256) = self
            .service
            .active()
            .map(|active| (active.group_id, active.material.sha256.clone()))
            .unwrap_or_default();
        let saved = saved.or_else(|| {
            self.build_recovery_snapshot(self.recovery_hint.as_ref(), true, None)
                .map(Arc::new)
        });
        let engine = self.service.snapshot().playback.engine;
        let transaction = self.service.begin_transaction();
        let plan = self.service.close_active();
        if let Err(error) = recovery.save_critical(saved.as_deref(), true) {
            self.service.rollback(transaction);
            return Err(error);
        }
        self.service.commit(transaction);
        let effect_id = self.allocate_effect();
        self.push_effect(
            PlatformEffect::CloseLocalGroup {
                id: effect_id,
                generation: self.generation,
                group_id,
                material_sha256: material_sha256.clone(),
                engine,
                expires_at: now + EFFECT_CONFIRM_DEADLINE,
            },
            now,
        );
        let mut next = || next_presentation_id();
        let mut close_plan = NavigationPlan::default();
        close_plan.close = plan.close.clone();
        self.dispatch_plan(close_plan, registry, now, &mut next);
        self.dirty = true;
        Ok((
            plan,
            ShowDispatch {
                sent: self.last_dispatch_sent,
                failed: self.last_dispatch_failed,
                open_sent: 0,
                open_failed: 0,
                close_sent: self.last_dispatch_sent,
                close_failed: self.last_dispatch_failed,
            },
        ))
    }

    pub fn force_finish(
        &mut self,
        saved: Option<Arc<presentator_recovery::SavedActiveShow>>,
        recovery: &mut super::recovery::RecoveryService,
        registry: &AgentRegistry,
        now: Instant,
    ) -> Result<(StartPlan, ShowDispatch), String> {
        let (group_id, material_sha256) = self
            .service
            .active()
            .map(|active| (active.group_id, active.material.sha256.clone()))
            .unwrap_or_default();
        let saved = saved.or_else(|| {
            self.build_recovery_snapshot(self.recovery_hint.as_ref(), true, None)
                .map(Arc::new)
        });
        let recovery_active = {
            let snapshot = self.service.snapshot();
            snapshot.active().is_some_and(|active| !active.participants.is_empty())
                || !snapshot.retired.is_empty()
        };
        let engine = self.service.snapshot().playback.engine;
        let transaction = self.service.begin_transaction();
        let plan = self.service.force_finish_active();
        if let Err(error) = recovery.save_critical(saved.as_deref(), recovery_active) {
            self.service.rollback(transaction);
            return Err(error);
        }
        self.service.commit(transaction);
        let effect_id = self.allocate_effect();
        self.push_effect(
            PlatformEffect::CloseLocalGroup {
                id: effect_id,
                generation: self.generation,
                group_id,
                material_sha256: material_sha256.clone(),
                engine,
                expires_at: now + EFFECT_CONFIRM_DEADLINE,
            },
            now,
        );
        let mut next = || next_presentation_id();
        let mut close_plan = NavigationPlan::default();
        close_plan.close = plan.close.clone();
        self.dispatch_plan(close_plan, registry, now, &mut next);
        self.dirty = true;
        Ok((
            plan,
            ShowDispatch {
                sent: self.last_dispatch_sent,
                failed: self.last_dispatch_failed,
                open_sent: 0,
                open_failed: 0,
                close_sent: self.last_dispatch_sent,
                close_failed: self.last_dispatch_failed,
            },
        ))
    }

    pub fn force_reset_show(
        &mut self,
        registry: &AgentRegistry,
        now: Instant,
    ) -> ShowDispatch {
        let snapshot = self.service.snapshot();
        let group_id = snapshot.group_id;
        let material_sha256 = snapshot.material.sha256.clone();
        let engine = snapshot.playback.engine;
        let mut targets = BTreeMap::new();
        for participant in snapshot.participants.values() {
            targets.insert(
                (participant.agent_id.clone(), participant.show_id),
                (participant.session_id, participant.display_mode),
            );
        }
        for retired in &snapshot.retired {
            targets.insert(
                (retired.participant.agent_id.clone(), retired.participant.show_id),
                (retired.participant.session_id, retired.participant.display_mode),
            );
        }
        presentator_diagnostics::jlog!(
            "[ShowRuntime] FORCE_SHOW_RESET_REQUESTED group={group_id} targets={}",
            targets.len()
        );
        // Dispatched commands завершаются ACK/offline/deadline, а не исчезают из учёта.
        let cancelled = self.pending_effects.len();
        // Pending effects сохраняют identity и существующий confirmation deadline.
        self.return_sent.clear();
        self.last_chairman_send = None;
        self.reset_excluded.clear();
        let _ = self.service.force_finish_active();
        self.set_auto_plan(false);
        presentator_diagnostics::jlog!(
            "[ShowRuntime] RESET_PENDING_OPERATIONS_RETAINED group={group_id} effects={cancelled}"
        );
        let local = (group_id != 0).then(|| {
            let effect_id = self.allocate_effect();
            self.push_effect(
                PlatformEffect::CloseLocalGroup {
                    id: effect_id,
                    generation: self.generation,
                    group_id,
                    material_sha256,
                    engine,
                    expires_at: now + EFFECT_CONFIRM_DEADLINE,
                },
                now,
            );
            (effect_id, self.generation)
        });
        self.begin_emergency(group_id, None, targets, local, registry, now)
    }

    pub fn force_reset_agent(
        &mut self,
        agent_id: &str,
        registry: &AgentRegistry,
        now: Instant,
    ) -> Result<ShowDispatch, String> {
        let snapshot = self.service.snapshot();
        let group_id = snapshot.group_id;
        let mut targets = BTreeMap::new();
        if let Some(participant) = snapshot.participants.get(agent_id) {
            targets.insert(
                (participant.agent_id.clone(), participant.show_id),
                (participant.session_id, participant.display_mode),
            );
        }
        for retired in snapshot
            .retired
            .iter()
            .filter(|retired| retired.participant.agent_id == agent_id)
        {
            targets.insert(
                (agent_id.to_string(), retired.participant.show_id),
                (retired.participant.session_id, retired.participant.display_mode),
            );
        }
        if targets.is_empty() {
            return Err("Agent не участвует в активном или завершаемом показе".into());
        }
        presentator_diagnostics::jlog!(
            "[ShowRuntime] FORCE_AGENT_RESET_REQUESTED group={group_id} agent={agent_id} targets={}",
            targets.len()
        );
        // Pending Agent operations сохраняются до фактического terminal result.
        let _ = self.service.exclude_participant(agent_id, now);
        let _ = self.service.validate_chairman();
        for ((_, show_id), (session_id, display_mode)) in &targets {
            self.reset_excluded.insert(
                agent_id.to_string(),
                ResetExcluded {
                    session_id: *session_id,
                    display_mode: *display_mode,
                },
            );
            presentator_diagnostics::jlog!(
                "[ShowRuntime] PLAYER_LIFECYCLE_INVALIDATED group={group_id} agent={agent_id} show={show_id}"
            );
        }
        Ok(self.begin_emergency(group_id, Some(agent_id.to_string()), targets, None, registry, now))
    }

    fn begin_emergency(
        &mut self,
        group_id: u64,
        agent_id: Option<String>,
        targets: BTreeMap<(String, u64), (u64, DisplayMode)>,
        local: Option<(EffectId, u64)>,
        registry: &AgentRegistry,
        now: Instant,
    ) -> ShowDispatch {
        if self.emergency.len() >= MAX_EMERGENCY_RESETS {
            self.expire_emergency(now);
            let terminal = self
                .emergency
                .iter()
                .find(|(_, reset)| reset.state != "running")
                .map(|(id, _)| *id);
            if let Some(terminal) = terminal {
                self.emergency.remove(&terminal);
            }
            if self.emergency.len() >= MAX_EMERGENCY_RESETS {
                let failed = targets.len() + usize::from(local.is_some());
                self.last_effect_error = Some(
                    "журнал аварийных сбросов заполнен активными операциями; новый Reset отклонён".into(),
                );
                self.last_dispatch_failed = failed;
                self.dirty = true;
                return ShowDispatch {
                    close_failed: failed,
                    ..ShowDispatch::default()
                };
            }
        }
        let id = next_presentation_id();
        let local = local.map(|(effect_id, generation)| {
            let pending = self.pending_effects.contains_key(&effect_id);
            EmergencyLocalReset {
                effect_id,
                generation,
                state: if pending { "running" } else { "failed" }.into(),
                error: (!pending).then(|| "локальный Close не принят EffectHost".into()),
            }
        });
        let mut emergency = EmergencyReset {
            id,
            group_id,
            agent_id: agent_id.clone(),
            started: now,
            deadline: now + FORCE_RESET_CONFIRM_TIMEOUT,
            state: "running".into(),
            targets: BTreeMap::new(),
            local,
        };
        let mut dispatch = ShowDispatch::default();
        for ((target_agent, show_id), (session_id, _)) in targets {
            let operation_id = next_presentation_id();
            let online = registry.get(&target_agent).is_some_and(|record| {
                record.state == presentator_fleet::registry::AgentConnectionState::Online
                    && record.session_id == session_id
            });
            let result = if online {
                self.handle.as_ref().map_or_else(
                    || Err("Fleet-сервер не запущен".to_string()),
                    |handle| {
                        handle.force_reset_presentation(
                            target_agent.clone(),
                            session_id,
                            operation_id,
                            show_id,
                        )
                    },
                )
            } else {
                Err("Agent недоступен".into())
            };
            let (state, error) = match result {
                Ok(()) => {
                    dispatch.sent += 1;
                    dispatch.close_sent += 1;
                    ("running".to_string(), None)
                }
                Err(error) => {
                    dispatch.failed += 1;
                    dispatch.close_failed += 1;
                    (
                        if online { "failed" } else { "unavailable" }.to_string(),
                        Some(error),
                    )
                }
            };
            emergency.targets.insert(
                (target_agent.clone(), operation_id),
                EmergencyTarget {
                    agent_id: target_agent,
                    session_id,
                    show_id,
                    operation_id,
                    state,
                    error,
                },
            );
        }
        refresh_emergency(&mut emergency);
        if emergency.targets.is_empty() && emergency.local.is_none() {
            presentator_diagnostics::jlog!(
                "[ShowRuntime] FORCE_SHOW_RESET_NO_RESOURCES reset={id} group={group_id}"
            );
        } else {
            presentator_diagnostics::jlog!(
                "[ShowRuntime] FORCE_SHOW_RESET_STARTED reset={id} group={group_id} agent={agent_id:?} sent={} failed={}",
                dispatch.sent,
                dispatch.failed
            );
        }
        self.emergency.insert(id, emergency);
        self.last_dispatch_sent = dispatch.sent;
        self.last_dispatch_failed = dispatch.failed;
        self.dirty = true;
        dispatch
    }

    fn expire_emergency(&mut self, now: Instant) {
        for reset in self.emergency.values_mut() {
            if now >= reset.deadline {
                for target in reset.targets.values_mut() {
                    if target.state == "running" {
                        target.state = "unconfirmed".into();
                        target.error = Some("Agent не подтвердил возврат к фону за 5 с".into());
                    }
                }
                if let Some(local) = reset.local.as_mut().filter(|local| local.state == "running") {
                    local.state = "unconfirmed".into();
                    local.error = Some("локальный release/видимость фона не подтверждены за 5 с".into());
                }
            }
            refresh_emergency(reset);
        }
    }

    fn observe_emergency(
        &mut self,
        event: &presentator_fleet::FleetEvent,
        _now: Instant,
    ) {
        match event {
            presentator_fleet::FleetEvent::PresentationState { agent_id, status } => {
                if !status.confirmed {
                    return;
                }
                let terminal = match status.phase {
                    PresentationPhase::Idle => Some("confirmed"),
                    PresentationPhase::Failed => Some("failed"),
                    _ => None,
                };
                let Some(terminal) = terminal else { return };
                for reset in self.emergency.values_mut() {
                    let mut changed = false;
                    for target in reset.targets.values_mut() {
                        if target.agent_id == *agent_id
                            && target.operation_id == status.operation_id
                            && target.show_id == status.show_id
                            && target.session_id == status.session_id
                            && target.state == "running"
                        {
                            target.state = terminal.into();
                            target.error = status.error.clone();
                            changed = true;
                        }
                    }
                    if changed {
                        refresh_emergency(reset);
                    }
                }
            }
            presentator_fleet::FleetEvent::PresentationRejected {
                agent_id,
                session_id,
                operation_id,
                show_id,
                error,
            } => {
                for reset in self.emergency.values_mut() {
                    let mut changed = false;
                    for target in reset.targets.values_mut() {
                        if target.agent_id == *agent_id
                            && target.session_id == *session_id
                            && target.operation_id == *operation_id
                            && target.show_id == *show_id
                            && target.state == "running"
                        {
                            target.state = "failed".into();
                            target.error = Some(error.clone());
                            changed = true;
                        }
                    }
                    if changed {
                        refresh_emergency(reset);
                    }
                }
            }
            presentator_fleet::FleetEvent::AgentOffline { agent_id, session_id, error } => {
                for reset in self.emergency.values_mut() {
                    let mut changed = false;
                    for target in reset.targets.values_mut() {
                        if target.agent_id == *agent_id
                            && target.session_id == *session_id
                            && target.state == "running"
                        {
                            target.state = "unavailable".into();
                            target.error = Some(error.clone());
                            changed = true;
                        }
                    }
                    if changed {
                        refresh_emergency(reset);
                    }
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    pub fn next(
        &mut self,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        let mut next = || next_presentation_id();
        let plan = self.service.next(now, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        Ok(plan)
    }

    pub fn prev(
        &mut self,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        let mut next = || next_presentation_id();
        let plan = self.service.prev(now, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        Ok(plan)
    }

    pub fn go_to(
        &mut self,
        number: u32,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        let mut next = || next_presentation_id();
        let plan = self.service.go_to(number, now, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        Ok(plan)
    }

    pub fn begin_local_navigation(
        &mut self,
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        engine_generation: u64,
        now: Instant,
    ) -> Result<u64, String> {
        let mut next = || next_presentation_id();
        let operation = self.service.begin_local_navigation(
            effect_id,
            action,
            engine_generation,
            now,
            &mut next,
        )?;
        self.dirty = true;
        Ok(operation)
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
    ) -> Result<u64, String> {
        let mut next = || next_presentation_id();
        let operation = self.service.begin_operator_hyperlink(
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
            &mut next,
        )?;
        self.dirty = true;
        Ok(operation)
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
    ) -> Result<u64, String> {
        let mut next = || next_presentation_id();
        let operation = self.service.begin_operator_trigger(
            effect_id,
            interaction_id,
            trigger,
            engine_generation,
            group_id,
            show_id,
            authority_epoch,
            source_slide,
            now,
            &mut next,
        )?;
        self.dirty = true;
        Ok(operation)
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
    ) -> Result<u64, String> {
        let mut next = || next_presentation_id();
        let operation = self.service.begin_operator_media(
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
            &mut next,
        )?;
        self.dirty = true;
        Ok(operation)
    }

    pub fn begin_chairman_navigation(
        &mut self,
        effect_id: u64,
        action: crate::playback::PlaybackNavAction,
        engine_generation: u64,
        outcome: &ChairmanNavigationOutcome,
        now: Instant,
    ) -> Result<u64, String> {
        let mut next = || next_presentation_id();
        let operation = self.service.begin_chairman_navigation(
            effect_id,
            action,
            engine_generation,
            outcome,
            now,
            &mut next,
        )?;
        self.dirty = true;
        Ok(operation)
    }

    pub fn cancel_local_navigation(
        &mut self,
        effect_id: u64,
        outcome: crate::playback::NavigationOutcome,
    ) {
        self.service.cancel_local_navigation(effect_id, outcome);
        self.dirty = true;
    }

    pub fn begin_explicit_chairman_navigation(
        &mut self,
        agent_id: &str,
        session_id: u64,
        intent: &presentator_fleet::protocol::InteractiveIntent,
        effect_id: u64,
        engine_generation: u64,
        now: Instant,
    ) -> crate::show_coordinator::InteractiveIntentDecision {
        let mut next = || next_presentation_id();
        let decision = self.service.begin_explicit_chairman_navigation(
            agent_id,
            session_id,
            intent,
            effect_id,
            engine_generation,
            now,
            &mut next,
        );
        self.dirty = true;
        decision
    }

    pub fn fail_explicit_chairman_navigation(
        &mut self,
        intent_id: u64,
        outcome: presentator_fleet::protocol::InteractiveIntentOutcome,
        reason: String,
    ) {
        self.service
            .fail_explicit_chairman_navigation(intent_id, outcome, reason);
        self.dirty = true;
    }

    pub fn send_interactive_intent_ack(
        &self,
        agent_id: &str,
        session_id: u64,
        ack: &presentator_fleet::protocol::InteractiveIntentAck,
    ) {
        if let Some(handle) = self.handle.as_ref() {
            if let Err(error) = handle.send_interactive_intent_ack(
                agent_id.to_string(),
                session_id,
                ack.clone(),
            ) {
                presentator_diagnostics::jlog!(
                    "[ShowRuntime] INTERACTIVE_ACK_FAILED agent={agent_id} session={session_id} intent={} reason={error}",
                    ack.intent_id
                );
            }
        }
    }

    pub fn complete_local_navigation(
        &mut self,
        outcome: crate::playback::LocalNavigationOutcome,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        let started = Instant::now();
        let mut next = || next_presentation_id();
        let plan = self
            .service
            .complete_local_navigation(outcome, now, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        let last = self.service.snapshot().playback.last_navigation;
        presentator_diagnostics::jlog!(
            "[ShowRuntime] OOXML_NAV_DISPATCH intent={} effect={} native={} slides={} media={} media_pending={} media_sent={} media_failed={} dispatch_us={}",
            last.as_ref().map_or(0, |last| last.operation_id),
            last.as_ref().map_or(0, |last| last.effect_id),
            plan.native_actions.len(),
            plan.commands.len(),
            plan.media.len(),
            plan.media_pending,
            self.last_media_dispatch_sent,
            self.last_media_dispatch_failed,
            started.elapsed().as_micros()
        );
        self.drain_local_navigation(now, registry);
        Ok(plan)
    }

    fn drain_local_navigation(&mut self, now: Instant, registry: &AgentRegistry) {
        let mut next = || next_presentation_id();
        while self.service.local_navigation_ready() {
            match self.service.drain_local_navigation(now, &mut next) {
                Ok(plan) if plan.commands.is_empty()
                    && plan.native_actions.is_empty()
                    && plan.open.is_empty()
                    && plan.close.is_empty()
                    && plan.video.is_empty()
                    && plan.media.is_empty()
                    && plan.media_pending == 0
                    && plan.notice.is_none() => {}
                Ok(plan) => self.dispatch_plan(plan, registry, now, &mut next),
                Err(error) => {
                    self.last_effect_error = Some(error);
                    self.dirty = true;
                    break;
                }
            }
        }
    }

    pub fn native_action(
        &mut self,
        action: NativeAction,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        let started = Instant::now();
        let mut next = || next_presentation_id();
        let plan = self.service.native_action(action.clone(), now, &mut next)?;
        let applied_at = Instant::now();
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        let finished_at = Instant::now();
        // Monotonic локальные интервалы: границу приёма команды, применение
        // ShowCoordinator и фактическую отправку. Timestamp Agent сравнивается
        // отдельно и не требует синхронизации часов двух компьютеров.
        presentator_diagnostics::jlog!(
            "[ShowRuntime] NATIVE_ACTION_DISPATCH action={action:?} apply_us={} dispatch_us={} sent={} failed={} pending={}",
            applied_at.duration_since(started).as_micros(),
            finished_at.duration_since(applied_at).as_micros(),
            self.last_dispatch_sent,
            self.last_dispatch_failed,
            plan.native_actions.len()
        );
        Ok(plan)
    }

    pub fn synchronize(
        &mut self,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        let mut next = || next_presentation_id();
        let plan = self.service.synchronize(now, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        Ok(plan)
    }

    pub fn restore(
        &mut self,
        agent_id: Option<&str>,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        if let Some(agent_id) = agent_id {
            let missing = self
                .service
                .snapshot()
                .active()
                .is_some_and(|active| !active.participants.contains_key(agent_id));
            if missing {
                if let Some(excluded) = self.reset_excluded.get(agent_id).copied() {
                    let record = registry
                        .get(agent_id)
                        .filter(|record| {
                            record.state == presentator_fleet::registry::AgentConnectionState::Online
                                && record.session_id == excluded.session_id
                        })
                        .cloned()
                        .ok_or("Agent не подключён или изменил Fleet session")?;
                    let seed = ParticipantSeed {
                        agent_id: agent_id.to_string(),
                        session_id: record.session_id,
                        show_id: next_presentation_id(),
                        slide_sync: record.capabilities.slide_sync,
                        chairman_control: record
                            .capabilities
                            .supports_chairman_control_for(excluded.display_mode),
                        raster_show: record.capabilities.supports_raster_show(),
                        chairman_ack: record
                            .capabilities
                            .supports_chairman_ack_for(excluded.display_mode),
                    };
                    self.include_participant(seed, excluded.display_mode, now, registry)?;
                    self.apply_agent_capabilities(&record);
                    self.reset_excluded.remove(agent_id);
                    presentator_diagnostics::jlog!(
                        "[ShowRuntime] EMERGENCY_AGENT_RESTORED agent={agent_id} reason=explicit_restore"
                    );
                }
            }
        }
        let mut next = || next_presentation_id();
        let plan = self.service.restore(agent_id, now, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        Ok(plan)
    }

    pub fn set_chairman(
        &mut self,
        agent_id: &str,
        now: Instant,
    ) -> Result<bool, String> {
        self.service.begin_chairman_transfer(agent_id, now)
    }

    pub fn cancel_chairman(&mut self) -> Result<(), String> {
        self.service.cancel_chairman_transfer()
    }

    pub fn capture_control(&mut self) -> Result<(), String> {
        self.service.capture_control()
    }

    pub fn video_control(
        &mut self,
        agent_id: Option<&str>,
        control: VideoControl,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        let mut next = || next_presentation_id();
        let plan = self.service.video_control(agent_id, control, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        if agent_id.is_none() {
            if let Some(active) = self.service.snapshot().active() {
                let effect_id = self.allocate_effect();
                let engine_generation = self.service.snapshot().playback.engine_generation.0;
                self.push_effect(
                    PlatformEffect::VideoControl {
                        id: effect_id,
                        generation: engine_generation,
                        group_id: active.group_id,
                        // Локальный video effect принадлежит группе/материалу,
                        // а не отдельному Agent show_id.
                        material_sha256: active.material.sha256.clone(),
                        control,
                        expires_at: now + EFFECT_CONFIRM_DEADLINE,
                    },
                    now,
                );
            }
        }
        Ok(plan)
    }

    pub fn media_control(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        self.media_control_scoped(slide, shape_id, control, None, now, registry)
    }

    pub fn media_control_scoped(
        &mut self,
        slide: u32,
        shape_id: i32,
        control: MediaControl,
        agent_id: Option<&str>,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        let mut next = || next_presentation_id();
        let plan = self.service.media_control_scoped(slide, shape_id, control, agent_id, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        Ok(plan)
    }

    pub fn set_target_selected(&mut self, agent_id: &str, selected: bool) {
        self.service.set_target_selected(agent_id, selected);
        self.dirty = true;
    }

    pub fn select_all(&mut self, agent_ids: Vec<String>, selected: bool) {
        self.service.select_all(agent_ids, selected);
        self.dirty = true;
    }

    pub fn set_next_display_mode(&mut self, agent_id: &str, mode: DisplayMode) {
        self.service.set_next_display_mode(agent_id, mode);
        self.dirty = true;
    }

    pub fn set_forced_display_mode(&mut self, mode: Option<DisplayMode>) {
        ShowService::set_forced_display_mode(&mut self.service, mode);
        self.dirty = true;
    }

    pub fn scoped_display_mode_for(&self, agent_id: &str, preference: DisplayMode) -> DisplayMode {
        self.service
            .scoped_display_mode(agent_id)
            .unwrap_or_else(|| self.next_display_mode_for(agent_id, preference))
    }

    pub fn next_display_mode_for(&self, agent_id: &str, preference: DisplayMode) -> DisplayMode {
        self.service.next_display_mode_for(agent_id, preference)
    }

    pub fn recovery_note_error(&mut self, agent_id: &str, error: String) {
        self.service.recovery_note_error(agent_id, error);
        self.dirty = true;
    }

    pub fn recovery_open(
        &mut self,
        request: OpenCommand,
        now: Instant,
        registry: &AgentRegistry,
    ) {
        let mut next = || next_presentation_id();
        let plan = self
            .service
            .recovery_open_plan(&request, now, &mut next);
        self.dispatch_plan(plan, registry, now, &mut next);
        self.dirty = true;
    }

    pub fn transition_open(
        &mut self,
        agent_id: &str,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<(), String> {
        let mut next = || next_presentation_id();
        match self.service.transition_open_plan(agent_id, now, &mut next)? {
            Some(plan) => self.dispatch_plan(plan, registry, now, &mut next),
            None => {}
        }
        Ok(())
    }

    pub fn transition_close(
        &mut self,
        agent_id: &str,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<(), String> {
        let mut next = || next_presentation_id();
        match self.service.transition_close_command(agent_id, now, &mut next) {
            Ok(Some(command)) => {
                let mut plan = NavigationPlan::default();
                plan.close.push(command);
                self.dispatch_plan(plan, registry, now, &mut next);
            }
            Ok(None) => {}
            Err(error) => {
                self.service.transition_close_failed(agent_id, error.clone());
                return Err(error);
            }
        }
        Ok(())
    }

    pub fn transition_failed(&mut self, agent_id: &str, error: String) {
        self.service.transition_failed(agent_id, error);
        self.dirty = true;
    }

    pub fn restore_saved(
        &mut self,
        saved: &presentator_recovery::SavedActiveShow,
        finish: bool,
        registry: &AgentRegistry,
    ) {
        let max_id = saved
            .group_id
            .max(saved.participants.iter().map(|p| p.show_id).max().unwrap_or(0))
            .max(saved.retired.iter().map(|r| r.show_id).max().unwrap_or(0));
        reserve_presentation_id_above(max_id);
        let participants: Vec<_> = saved
            .participants
            .iter()
            .filter(|participant| participant.agent_id != crate::show_coordinator::LOCAL_TARGET)
            .collect();
        let retired: Vec<_> = saved
            .retired
            .iter()
            .filter(|retired| retired.agent_id != crate::show_coordinator::LOCAL_TARGET)
            .collect();
        let mut seeds = Vec::with_capacity(participants.len());
        let mut modes = BTreeMap::new();
        for participant in &participants {
            let capabilities = registry
                .get(&participant.agent_id)
                .map(|record| record.capabilities.clone());
            seeds.push(ParticipantSeed {
                agent_id: participant.agent_id.clone(),
                session_id: 0,
                show_id: participant.show_id,
                slide_sync: capabilities
                    .as_ref()
                    .is_none_or(|capabilities| capabilities.slide_sync),
                chairman_control: capabilities
                    .as_ref()
                    .is_some_and(|capabilities| capabilities.supports_chairman_control_for(participant.display_mode)),
                raster_show: participant.display_mode == DisplayMode::Raster,
                chairman_ack: capabilities
                    .as_ref()
                    .is_some_and(|capabilities| capabilities.supports_chairman_ack_for(participant.display_mode)),
            });
            modes.insert(participant.agent_id.clone(), participant.display_mode);
        }
        self.recovery_hint = Some(ShowRecoveryHint {
            source: saved.material.source.clone(),
            item_id: saved.material.item_id,
            total_slides: saved.total,
        });
        self.service.start_with_modes(
            saved.group_id,
            saved.material.file_meta(),
            seeds,
            &modes,
        );
        let restore_participants: Vec<_> = participants
            .iter()
            .map(|participant| super::show::RestoreParticipant {
                agent_id: participant.agent_id.clone(),
                show_id: participant.show_id,
                locally_closed: participant.locally_closed,
                muted: (saved.material.kind == MaterialKind::Video)
                    .then_some(participant.muted)
                    .flatten(),
            })
            .collect();
        self.service
            .restore_saved_participants(&restore_participants);
        let restore_retired: Vec<_> = retired
            .iter()
            .map(|retired| super::show::RestoreRetiredShow {
                agent_id: retired.agent_id.clone(),
                show_id: retired.show_id,
                material: retired.material.file_meta(),
            })
            .collect();
        self.service.restore_retired_shows(&restore_retired);
        let elapsed = saved.started_at_unix_ms.map(|started| {
            Duration::from_millis(
                now_unix_ms()
                    .saturating_sub(started)
                    .min(u64::MAX),
            )
        });
        self.service.restore_active_state(
            saved.show_position(),
            saved.total,
            elapsed.map(|_| Instant::now()),
            elapsed,
            finish || saved.is_closing(),
            saved.click_index,
            saved.click_count,
        );
        self.authorize_registry(registry);
        self.dirty = true;
    }

    pub fn restore_cleanup(
        &mut self,
        saved: &presentator_recovery::SavedActiveShow,
        registry: &AgentRegistry,
    ) {
        let max_id = saved
            .group_id
            .max(saved.retired.iter().map(|retired| retired.show_id).max().unwrap_or(0));
        reserve_presentation_id_above(max_id);
        let restore_retired: Vec<_> = saved
            .retired
            .iter()
            .filter(|retired| retired.agent_id != crate::show_coordinator::LOCAL_TARGET)
            .map(|retired| super::show::RestoreRetiredShow {
                agent_id: retired.agent_id.clone(),
                show_id: retired.show_id,
                material: retired.material.file_meta(),
            })
            .collect();
        self.service.restore_retired_shows(&restore_retired);
        self.authorize_registry(registry);
        self.dirty = true;
    }

    fn authorize_registry(&mut self, registry: &AgentRegistry) {
        for record in registry.agents() {
            if record.state != presentator_fleet::registry::AgentConnectionState::Online {
                continue;
            }
            self.apply_agent_capabilities(record);
        }
    }

    /// Единственная точка применения всех объявленных Agent capabilities.
    /// Вызывается после создания участников и при восстановлении; session_id
    /// уже должен быть проверен вызывающим кодом.
    fn apply_agent_capabilities(&mut self, record: &presentator_fleet::registry::AgentRecord) {
        self.service.apply_agent_capabilities(record);
        self.dirty = true;
    }

    pub fn request_display_mode(
        &mut self,
        agent_id: &str,
        mode: DisplayMode,
        now: Instant,
    ) -> Result<(), String> {
        self.service.request_display_mode(agent_id, mode, now)
    }

    fn local_observation_current(
        &self,
        group_id: u64,
        material_sha256: &str,
        engine_generation: u64,
        authority_epoch: u64,
    ) -> Result<(), String> {
        let snapshot = self.service.snapshot();
        let active = snapshot
            .active()
            .ok_or("нет активной группы показа")?;
        if active.group_id != group_id {
            return Err("локальное наблюдение относится к прежней группе".into());
        }
        if !active
            .material
            .sha256
            .eq_ignore_ascii_case(material_sha256)
        {
            return Err("локальное наблюдение относится к прежнему материалу".into());
        }
        if snapshot.playback.authority_epoch != authority_epoch {
            return Err("локальное наблюдение относится к прежнему authority".into());
        }
        let expected_generation = snapshot.playback.engine_generation.0;
        if expected_generation != 0 && expected_generation != engine_generation {
            return Err("локальное наблюдение относится к прежнему engine generation".into());
        }
        Ok(())
    }

    pub fn local_observation(
        &mut self,
        group_id: u64,
        material_sha256: &str,
        engine_generation: u64,
        authority_epoch: u64,
        slide: u32,
        click: Option<i32>,
        count: Option<i32>,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        self.local_observation_current(
            group_id,
            material_sha256,
            engine_generation,
            authority_epoch,
        )?;
        let mut next = || next_presentation_id();
        let plan = self
            .service
            .observe_local_native_position(slide, click, count, now, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        Ok(plan)
    }

    pub fn local_click(
        &mut self,
        group_id: u64,
        material_sha256: &str,
        engine_generation: u64,
        authority_epoch: u64,
        number: u32,
        click: i32,
        count: Option<i32>,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Result<NavigationPlan, String> {
        self.local_observation_current(
            group_id,
            material_sha256,
            engine_generation,
            authority_epoch,
        )?;
        let mut next = || next_presentation_id();
        let plan = self
            .service
            .local_operator_click(number, click, count, now, &mut next)?;
        self.dispatch_plan(plan.clone(), registry, now, &mut next);
        Ok(plan)
    }

    pub fn local_engine(
        &mut self,
        observation: crate::playback::LocalEngineObservation,
        now: Instant,
    ) {
        self.service.observe_local_engine(observation, now);
        self.dirty = true;
    }

    pub fn set_animation_expectations(
        &mut self,
        expectations: BTreeMap<u32, u32>,
    ) {
        self.service.set_animation_expectations(expectations);
        self.dirty = true;
    }

    pub fn handle_fleet_event(
        &mut self,
        event: &presentator_fleet::FleetEvent,
        registry: &AgentRegistry,
        now: Instant,
    ) -> Option<ChairmanNavigationOutcome> {
        self.observe_emergency(event, now);
        let mut next = || next_presentation_id();
        let outcome = self.service.handle_fleet_event(event, registry, now, &mut next);
        let changed = outcome.changed;
        let local_video = outcome.local_video;
        let chairman_navigation = outcome.chairman_navigation.clone();
        for plan in outcome.plans {
            self.dispatch_plan(plan, registry, now, &mut next);
        }
        if let Some(control) = local_video {
            if let Some(active) = self.service.snapshot().active() {
                let effect_id = self.allocate_effect();
                let engine_generation = self.service.snapshot().playback.engine_generation.0;
                self.push_effect(
                    PlatformEffect::VideoControl {
                        id: effect_id,
                        generation: engine_generation,
                        group_id: active.group_id,
                        material_sha256: active.material.sha256.clone(),
                        control,
                        expires_at: now + EFFECT_CONFIRM_DEADLINE,
                    },
                    now,
                );
            }
        }
        if let presentator_fleet::FleetEvent::PresentationState { agent_id, status } = event {
            let key = (agent_id.clone(), status.operation_id);
            if let Some(pending) = self.pending_presentations.get_mut(&key) {
                if pending.session_id == status.session_id && pending.show_id == status.show_id {
                    if presentation_completed(status, pending.kind) {
                        self.pending_presentations.remove(&key);
                    }
                }
            }
        }
        if let presentator_fleet::FleetEvent::PresentationRejected {
            agent_id,
            operation_id,
            ..
        } = event
        {
            self.pending_presentations
                .remove(&(agent_id.clone(), *operation_id));
        }
        if let presentator_fleet::FleetEvent::ChairmanAuthorityDelivery { result, .. } = event {
            if result.is_ok() {
                self.dirty = true;
            }
        }
        if changed {
            self.dirty = true;
        }
        chairman_navigation
    }

    pub fn tick(
        &mut self,
        now: Instant,
        registry: &AgentRegistry,
    ) -> Option<ChairmanNavigationOutcome> {
        self.service.expire(now);
        self.expire_emergency(now);
        self.drain_local_navigation(now, registry);
        if self.service.active().is_none() && self.service.retired().next().is_none() {
            self.expire_pending(registry, now);
            self.expire_effects(now);
            return None;
        }
        let mut next = || next_presentation_id();
        let native_plan = self.service.pump_native_actions(now);
        if !native_plan.native_actions.is_empty() || !native_plan.commands.is_empty() {
            self.dispatch_plan(native_plan, registry, now, &mut next);
        }
        let media_plan = self.service.pump_pending_media(now);
        if !media_plan.media.is_empty() {
            self.dispatch_plan(media_plan, registry, now, &mut next);
        }
        self.service.expire_transitions(now);
        self.service.restore_tick(now);
        let _ = self.service.validate_chairman();
        let chairman_navigation = match self
            .service
            .drain_deferred_chairman_navigation(now, &mut next)
        {
            Ok(plan) => {
                let outcome = plan.chairman_navigation.clone();
                self.dispatch_plan(plan, registry, now, &mut next);
                outcome
            }
            Err(error) => {
                self.last_effect_error = Some(format!("отложенная навигация председателя: {error}"));
                None
            }
        };
        if let Some((agent_id, session_id)) = self.service.pending_chairman_revocation() {
            if registry.get(&agent_id).is_some_and(|record| {
                record.state == presentator_fleet::registry::AgentConnectionState::Online
                    && record.session_id == session_id
            }) {
                if let Some(sink) = self.handle.as_deref().map(|handle| handle as &dyn FleetCommandSink) {
                    match sink.chairman_authority(&agent_id, session_id, None) {
                        Ok(()) => {
                            self.service.finish_chairman_revocation(&agent_id, session_id);
                            presentator_diagnostics::jlog!(
                                "[ShowRuntime] CHAIRMAN_REVOCATION_DISPATCH agent={agent_id} session={session_id}"
                            );
                        }
                        Err(error) => {
                            self.last_effect_error = Some(format!("отзыв председателя: {error}"));
                        }
                    }
                }
            }
        }
        if self.service.chairman_transfer().is_none() {
            self.last_chairman_send = None;
        }
        match self.service.chairman_prepare_tick(now) {
            Ok(Some(state)) => {
                if let Some(transfer) = self.service.chairman_transfer() {
                    let agent_id = transfer.candidate.clone();
                    let retry_due = self.last_chairman_send.as_ref().is_none_or(
                        |(sent_agent, sent_session, sent_at)| {
                            sent_agent != &agent_id
                                || *sent_session != transfer.session_id
                                || now.saturating_duration_since(*sent_at) >= Duration::from_secs(2)
                        },
                    );
                    if transfer.delivered || !retry_due {
                        // Ожидаем ack; повтор не чаще одного раза в 2 секунды.
                    } else if let Some(record) = registry.get(&agent_id) {
                        if record.state == presentator_fleet::registry::AgentConnectionState::Online
                            && record.session_id == transfer.session_id
                        {
                            let sink = self
                                .handle
                                .as_deref()
                                .map(|handle| handle as &dyn FleetCommandSink);
                            if let Some(sink) = sink {
                                match sink.chairman_authority(
                                    &agent_id,
                                    record.session_id,
                                    Some(&state),
                                ) {
                                    Ok(()) => {
                                        self.last_chairman_send = Some((
                                            agent_id.clone(),
                                            record.session_id,
                                            now,
                                        ));
                                    }
                                    Err(error) => {
                                        self.service.chairman_authority_delivery_failed(
                                            &agent_id,
                                            record.session_id,
                                            &Some(state),
                                            error,
                                            now,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(error) => {
                self.last_effect_error = Some(format!("подготовка председателя: {error}"));
            }
        }
        let mut next = || next_presentation_id();
        let plan = self.service.sync_transition_targets(now, &mut next);
        self.dispatch_plan(plan, registry, now, &mut next);
        let close = self.service.retired_close_requests(now, &mut next);
        if !close.is_empty() {
            let mut plan = NavigationPlan::default();
            plan.close = close;
            self.dispatch_plan(plan, registry, now, &mut next);
        }
        self.send_return_states(registry, now);
        self.expire_pending(registry, now);
        self.expire_effects(now);
        chairman_navigation
    }

    fn expire_effects(&mut self, now: Instant) {
        let expired: Vec<EffectId> = self
            .pending_effects
            .iter()
            .filter(|(_, pending)| now >= pending.deadline)
            .map(|(id, _)| *id)
            .collect();
        let had_expired = !expired.is_empty();
        for id in expired {
            if let Some(pending) = self.pending_effects.remove(&id) {
                self.last_effect_status = Some(format!(
                    "{}: {} (deadline)",
                    pending.kind,
                    EffectStatus::Unconfirmed.label()
                ));
                self.last_effect_error =
                    Some("платформенный эффект не подтверждён до deadline".into());
            }
        }
        if had_expired {
            self.dirty = true;
        }
    }

    pub fn shutdown_effects(&mut self) {
        for (_, pending) in std::mem::take(&mut self.pending_effects) {
            self.last_effect_status =
                Some(format!("{}: cancelled (shutdown)", pending.kind));
        }
        self.dirty = true;
    }

    fn observe_emergency_effect(&mut self, result: &PlatformEffectResult) {
        for reset in self.emergency.values_mut() {
            let Some(local) = reset.local.as_mut().filter(|local| {
                local.effect_id == result.id
                    && local.generation == result.generation
                    && (local.state == "running"
                        || (result.status == EffectStatus::BackgroundVisible
                            && local.state == "unconfirmed"))
            }) else {
                continue;
            };
            match result.status {
                EffectStatus::Queued | EffectStatus::Dispatched => {}
                EffectStatus::Completed => {
                    local.state = "unconfirmed".into();
                    local.error = Some(
                        "локальный player освобождён; видимость фона отдельно не подтверждена".into(),
                    );
                }
                EffectStatus::BackgroundVisible => {
                    presentator_diagnostics::jlog!(
                        "[ShowRuntime] LOCAL_RESET_BACKGROUND_VISIBLE reset={} effect={} generation={}",
                        reset.id,
                        result.id,
                        result.generation,
                    );
                    local.state = "confirmed".into();
                    local.error = None;
                }
                EffectStatus::Failed => {
                    local.state = "failed".into();
                    local.error = Some(
                        result.error.clone().unwrap_or_else(|| "локальный Close завершился ошибкой".into()),
                    );
                }
                EffectStatus::Cancelled | EffectStatus::Unconfirmed => {
                    local.state = "unconfirmed".into();
                    local.error = Some(
                        result.error.clone().unwrap_or_else(|| "локальный Close не подтверждён".into()),
                    );
                }
            }
            refresh_emergency(reset);
        }
    }

    pub fn complete_effect(
        &mut self,
        result: PlatformEffectResult,
    ) {
        self.observe_emergency_effect(&result);
        if result.status == EffectStatus::BackgroundVisible {
            self.dirty = true;
            return;
        }
        let Some(pending) = self.pending_effects.remove(&result.id) else {
            // Повторный completion не должен повторно менять состояние.
            return;
        };
        let expected_generation = if pending.kind == "video_control" {
            self.service.snapshot().playback.engine_generation.0
        } else {
            self.generation
        };
        if pending.generation != result.generation || result.generation != expected_generation {
            // Поздний результат старого Controller/engine не применяется к новому.
            self.last_effect_status = Some(format!(
                "{}: cancelled (stale generation)",
                pending.kind
            ));
            self.dirty = true;
            return;
        }
        let keep_pending = result.status == EffectStatus::Dispatched
            && pending.deadline > Instant::now();
        self.last_effect_status = Some(format!(
            "{}: {}",
            pending.kind,
            result.status.label()
        ));
        match result.status {
            EffectStatus::Completed | EffectStatus::Dispatched | EffectStatus::BackgroundVisible => {
                self.last_effect_error = None;
            }
            EffectStatus::Failed => {
                self.last_effect_error = result
                    .error
                    .or_else(|| Some("платформенный эффект завершился ошибкой".into()));
            }
            EffectStatus::Cancelled => {
                self.last_effect_error = None;
            }
            EffectStatus::Unconfirmed | EffectStatus::Queued => {
                self.last_effect_error = Some(
                    result
                        .error
                        .unwrap_or_else(|| "результат платформенного эффекта не подтверждён".into()),
                );
            }
        }
        if keep_pending {
            // Dispatch не доказывает завершение локального движка. Ждём
            // отдельный completion до deadline, иначе эффект станет unconfirmed.
            self.pending_effects.insert(result.id, pending);
        }
        self.dirty = true;
    }

    fn send_return_states(&mut self, registry: &AgentRegistry, _now: Instant) {
        let sink = self
            .handle
            .as_deref()
            .map(|handle| handle as &dyn FleetCommandSink);
        let Some(sink) = sink else {
            self.return_sent.clear();
            return;
        };
        for record in registry.agents() {
            if record.state != presentator_fleet::registry::AgentConnectionState::Online
                || !record.capabilities.show_return
            {
                self.return_sent.remove(&record.agent_id);
                continue;
            }
            let state = self.service.return_state(&record.agent_id);
            if self.return_sent.get(&record.agent_id)
                == Some(&(record.session_id, state.clone()))
            {
                continue;
            }
            if sink
                .show_return(
                    &record.agent_id,
                    record.session_id,
                    state.as_ref(),
                )
                .is_ok()
            {
                self.return_sent
                    .insert(record.agent_id.clone(), (record.session_id, state));
            }
        }
    }

    fn expire_pending(&mut self, registry: &AgentRegistry, now: Instant) {
        let mut expired = Vec::new();
        for ((agent_id, operation_id), pending) in &self.pending_presentations {
            if now < pending.result_deadline {
                continue;
            }
            expired.push((
                agent_id.clone(),
                *operation_id,
                pending.session_id,
                pending.show_id,
                pending.kind,
            ));
        }
        for (agent_id, operation_id, session_id, show_id, kind) in expired {
            self.pending_presentations
                .remove(&(agent_id.clone(), operation_id));
            let error = "истёк срок подтверждения Agent".to_string();
            match kind {
                PendingKind::Open => {
                    let recovery = self.service.recovery_open_timeout(
                        &agent_id,
                        session_id,
                        show_id,
                        operation_id,
                        error.clone(),
                    );
                    if !recovery {
                        if let Some(record) = registry.get(&agent_id) {
                            if record.session_id == session_id {
                                self.service.on_open_error(
                                    &agent_id,
                                    session_id,
                                    show_id,
                                    error,
                                );
                            }
                        }
                    }
                }
                PendingKind::Close => {
                    self.service.on_close_timeout(
                        &agent_id,
                        session_id,
                        show_id,
                        error.clone(),
                    );
                    let command = SlideCommand {
                        agent_id: agent_id.clone(),
                        session_id,
                        show_id,
                        operation_id,
                        position: presentator_core::material::ShowPosition::NotApplicable,
                        click_index: None,
                        absolute_click: false,
                    };
                    self.service.on_retired_close_failed(&command, now);
                }
            }
        }
    }

    fn dispatch_plan(
        &mut self,
        plan: NavigationPlan,
        registry: &AgentRegistry,
        now: Instant,
        next_operation: &mut dyn FnMut() -> u64,
    ) {
        let snapshot = self.service.snapshot();
        let view = DispatchView {
            ppt_closing: self.ppt_closing,
            powerpoint: snapshot.kind == Some(MaterialKind::PowerPoint),
            participants: snapshot
                .participants
                .values()
                .map(|participant| DispatchParticipant {
                    agent_id: participant.agent_id.clone(),
                    display_mode: participant.display_mode,
                    animation_sync: participant.animation_sync,
                })
                .collect(),
            sessions: registry
                .agents()
                .iter()
                .map(|record| (record.agent_id.clone(), record.session_id))
                .collect(),
        };
        let sink = self
            .handle
            .as_deref()
            .map(|handle| handle as &dyn FleetCommandSink);
        let mut raster = RuntimeRasterPort {
            effects: &mut self.effects,
            generation: self.generation,
            group_id: snapshot.group_id,
            material_sha256: snapshot.material.sha256.clone(),
            pending: &mut self.pending_effects,
            error: &mut self.last_effect_error,
        };
        let result = execute_actions(
            &plan.close,
            &plan.open,
            &plan.transition_open,
            &plan.media,
            &plan.native_actions,
            &plan.video,
            &plan.commands,
            &view,
            sink,
            &mut raster,
        );
        self.last_media_dispatch_failed = result
            .failures
            .iter()
            .filter(|failure| failure.kind == "media")
            .count();
        self.last_media_dispatch_sent = plan
            .media
            .len()
            .saturating_sub(self.last_media_dispatch_failed);
        for command in &plan.native_actions {
            let dispatch = if view.ppt_closing {
                Err("показ закрывается до отправки NativeAction".to_string())
            } else if let Some(failure) = result.failures.iter().find(|failure| {
                failure.kind == "native"
                    && failure.agent_id == command.agent_id
                    && failure.operation_id == command.operation_id
            }) {
                Err(failure.error.clone())
            } else {
                Ok(())
            };
            self.service.native_action_dispatch_result(
                &command.agent_id,
                command.operation_id,
                dispatch,
                now,
            );
        }
        if !plan.close.is_empty() {
            for command in &plan.close {
                if result.failures.iter().any(|failure| {
                    failure.kind == "close"
                        && failure.agent_id == command.agent_id
                        && failure.operation_id == command.operation_id
                }) {
                    self.service.on_retired_close_failed(command, now);
                    self.service.on_close_timeout(
                        &command.agent_id,
                        command.session_id,
                        command.show_id,
                        "не удалось отправить Close; результат не подтверждён".into(),
                    );
                } else {
                    self.pending_presentations.insert(
                        (command.agent_id.clone(), command.operation_id),
                        PendingPresentation {
                            session_id: command.session_id,
                            show_id: command.show_id,
                            kind: PendingKind::Close,
                            result_deadline: now + PRESENTATION_CLOSE_TIMEOUT,
                        },
                    );
                }
            }
        }
        for command in plan.open.iter().chain(plan.transition_open.iter()) {
            if result.failures.iter().any(|failure| {
                (failure.kind == "open" || failure.kind == "transition")
                    && failure.agent_id == command.agent_id
                    && failure.operation_id == command.operation_id
            }) {
                continue;
            }
            self.pending_presentations.insert(
                (command.agent_id.clone(), command.operation_id),
                PendingPresentation {
                    session_id: command.session_id,
                    show_id: command.show_id,
                    kind: PendingKind::Open,
                    result_deadline: now
                        + PRESENTATION_OPEN_TIMEOUT
                        + if command.display_mode == DisplayMode::Raster {
                            Duration::from_secs(90)
                        } else {
                            Duration::ZERO
                        },
                },
            );
        }
        for failure in &result.failures {
            presentator_diagnostics::jlog!(
                "[ShowRuntime] DISPATCH_FAILED kind={} agent={} operation={} show={} error={}",
                failure.kind,
                failure.agent_id,
                failure.operation_id,
                failure.show_id,
                failure.error
            );
            if failure.video_failure {
                self.service.video_command_failed_at(
                    &failure.agent_id,
                    failure.operation_id,
                    failure.error.clone(),
                );
            }
        }
        if let Some(notice) = plan.notice {
            self.last_effect_error = Some(notice);
        }
        self.last_dispatch_sent = result.sent;
        self.last_dispatch_failed = result.failed();
        if result.failed() > 0 {
            self.last_effect_error = Some(format!(
                "не удалось отправить команд {} получателям",
                result.failed()
            ));
        }
        self.dirty = true;
        let _ = next_operation;
    }

    fn allocate_effect(&mut self) -> EffectId {
        crate::effects::next_effect_id()
    }

    fn push_effect(&mut self, effect: PlatformEffect, _now: Instant) {
        if self.pending_effects.len() >= MAX_PENDING_EFFECTS {
            self.last_effect_error = Some("очередь платформенных эффектов заполнена".into());
            self.last_effect_status = Some(format!(
                "{}: {}",
                effect.kind(),
                EffectStatus::Failed.label()
            ));
            return;
        }
        let id = effect.id();
        let generation = effect.generation();
        let kind = effect.kind();
        let pending = PendingEffect {
            generation,
            kind,
            deadline: effect.expires_at(),
        };
        match self.effects.try_send(effect) {
            Ok(()) => {
                self.pending_effects.insert(id, pending);
            }
            Err(TrySendError::Full(_)) => {
                self.last_effect_error = Some("очередь платформенных эффектов заполнена".into());
                self.last_effect_status = Some(format!(
                    "{}: {}",
                    kind,
                    EffectStatus::Failed.label()
                ));
            }
            Err(TrySendError::Disconnected(_)) => {
                self.last_effect_error = Some("GUI не принимает платформенные эффекты".into());
                self.last_effect_status = Some(format!(
                    "{}: {}",
                    kind,
                    EffectStatus::Failed.label()
                ));
            }
        }
    }
}

struct RuntimeRasterPort<'a> {
    effects: &'a mut SyncSender<PlatformEffect>,
    generation: u64,
    group_id: u64,
    material_sha256: String,
    pending: &'a mut BTreeMap<EffectId, PendingEffect>,
    error: &'a mut Option<String>,
}

impl RasterDispatchPort for RuntimeRasterPort<'_> {
    fn recheck_active_raster(&mut self, agent_id: &str, slide: u32) {
        let id = crate::effects::next_effect_id();
        let expires_at = Instant::now() + EFFECT_CONFIRM_DEADLINE;
        let effect = PlatformEffect::RasterRecheck {
            id,
            generation: self.generation,
            group_id: self.group_id,
            material_sha256: self.material_sha256.clone(),
            agent_id: agent_id.into(),
            slide,
            expires_at,
        };
        if self.pending.len() >= MAX_PENDING_EFFECTS {
            *self.error = Some("очередь платформенных эффектов заполнена".into());
            return;
        }
        let pending = PendingEffect {
            generation: self.generation,
            kind: effect.kind(),
            deadline: expires_at,
        };
        match self.effects.try_send(effect) {
            Ok(()) => {
                self.pending.insert(id, pending);
            }
            Err(TrySendError::Full(_)) => {
                *self.error = Some("очередь платформенных эффектов заполнена".into());
            }
            Err(TrySendError::Disconnected(_)) => {
                *self.error = Some("GUI не принимает платформенные эффекты".into());
            }
        }
    }
}

fn recovery_snapshot(
    snapshot: &ShowSnapshot,
    hint: Option<&ShowRecoveryHint>,
    force_closing: bool,
    chairman_hint: Option<String>,
) -> Option<SavedActiveShow> {
    if snapshot.group_id == 0 || snapshot.material.name.is_empty() {
        return None;
    }
    let material = &snapshot.material;
    let kind = snapshot
        .kind
        .or_else(|| MaterialKind::from_name(&material.name))?;
    if !matches!(
        kind,
        MaterialKind::PowerPoint | MaterialKind::Pdf | MaterialKind::Image | MaterialKind::Video
    ) {
        return None;
    }
    let mut position = match snapshot.target_slide {
        ShowPosition::Indexed(slide) => Some(slide.max(1)),
        ShowPosition::Single | ShowPosition::NotApplicable => None,
    };
    let (single, total, click_index, click_count) = match kind {
        // Video не имеет слайдовой позиции даже если старая телеметрия или
        // damage в предыдущем snapshot содержали total/click.
        MaterialKind::Video => {
            position = None;
            (false, None, None, None)
        }
        MaterialKind::Image => (true, Some(1), None, None),
        MaterialKind::PowerPoint | MaterialKind::Pdf => (
            false,
            hint.and_then(|hint| hint.total_slides)
                .or(snapshot.total_slides),
            snapshot.target_click.or(snapshot.restore_click),
            snapshot.target_click_count,
        ),
        MaterialKind::Audio => return None,
    };
    let saved_started = snapshot.started_elapsed(Instant::now()).map(|elapsed| {
        now_unix_ms().saturating_sub(elapsed.as_millis().min(u128::from(u64::MAX)) as u64)
    });
    let saved_material = SavedMaterial {
        sha256: material.sha256.clone(),
        size: material.size,
        name: material.name.clone(),
        kind,
        source: hint.and_then(|hint| hint.source.clone()),
        item_id: hint.and_then(|hint| hint.item_id),
    };
    let participants: Vec<SavedParticipant> = snapshot
        .participants
        .values()
        .map(|participant| SavedParticipant {
            agent_id: participant.agent_id.clone(),
            show_id: participant.show_id,
            display_mode: participant.display_mode,
            locally_closed: participant.locally_closed,
            muted: (kind == MaterialKind::Video).then_some(participant.video.desired_muted),
        })
        .collect();
    let retired: Vec<SavedRetired> = snapshot
        .retired
        .iter()
        .filter_map(|retired| {
            let kind = MaterialKind::from_name(&retired.material.name)?;
            Some(SavedRetired {
                agent_id: retired.participant.agent_id.clone(),
                show_id: retired.participant.show_id,
                material: SavedMaterial {
                    sha256: retired.material.sha256.clone(),
                    size: retired.material.size,
                    name: retired.material.name.clone(),
                    kind,
                    source: None,
                    item_id: None,
                },
            })
        })
        .collect();
    if participants.is_empty() && retired.is_empty() {
        return None;
    }
    Some(SavedActiveShow {
        version: STATE_VERSION,
        phase: if force_closing || snapshot.closing {
            SavedPhase::Closing
        } else {
            SavedPhase::Active
        },
        group_id: snapshot.group_id,
        material: saved_material,
        position,
        single,
        total,
        click_index,
        click_count,
        participants,
        retired,
        started_at_unix_ms: saved_started,
        saved_at_unix_ms: now_unix_ms(),
        chairman_appointment: snapshot
            .chairman_appointment
            .clone()
            .or(chairman_hint),
    })
}

fn emergency_state(reset: &EmergencyReset) -> String {
    if reset.targets.is_empty() && reset.local.is_none() {
        return "no_resources".into();
    }
    let local = reset.local.as_ref().map(|local| local.state.as_str());
    if reset.targets.values().any(|target| target.state == "running") || local == Some("running") {
        return "running".into();
    }
    let all = |state: &str| {
        reset.targets.values().all(|target| target.state == state)
            && local.is_none_or(|local| local == state)
    };
    if all("confirmed") {
        return "confirmed".into();
    }
    if reset.targets.values().any(|target| target.state == "confirmed") || local == Some("confirmed") {
        return "partial".into();
    }
    if all("unavailable") {
        return "unavailable".into();
    }
    if all("failed") {
        return "failed".into();
    }
    if all("unconfirmed") {
        return "unconfirmed".into();
    }
    "partial".into()
}

fn refresh_emergency(reset: &mut EmergencyReset) {
    let next = emergency_state(reset);
    if reset.state == next {
        return;
    }
    reset.state = next.clone();
    let event = match next.as_str() {
        "confirmed" => "FORCE_SHOW_RESET_COMPLETED",
        "no_resources" => "FORCE_SHOW_RESET_NO_RESOURCES",
        "unconfirmed" | "unavailable" => "FORCE_SHOW_RESET_UNCONFIRMED",
        _ => "FORCE_SHOW_RESET_PARTIAL",
    };
    presentator_diagnostics::jlog!(
        "[ShowRuntime] {event} reset={} group={} agent={:?} state={next} elapsed_ms={} local={:?}",
        reset.id,
        reset.group_id,
        reset.agent_id,
        reset.started.elapsed().as_millis(),
        reset.local.as_ref().map(|local| (&local.state, &local.error))
    );
}

fn emergency_view(reset: &EmergencyReset) -> EmergencyResetView {
    EmergencyResetView {
        id: reset.id,
        group_id: reset.group_id,
        agent_id: reset.agent_id.clone(),
        state: reset.state.clone(),
        targets: reset
            .targets
            .values()
            .map(|target| EmergencyResetTargetView {
                agent_id: target.agent_id.clone(),
                session_id: target.session_id,
                show_id: target.show_id,
                operation_id: target.operation_id,
                state: target.state.clone(),
                error: target.error.clone(),
            })
            .collect(),
    }
}

fn presentation_completed(status: &PresentationStatus, kind: PendingKind) -> bool {
    match kind {
        PendingKind::Open => matches!(
            status.phase,
            PresentationPhase::Shown | PresentationPhase::Failed | PresentationPhase::Idle
        ),
        PendingKind::Close => matches!(
            status.phase,
            PresentationPhase::Idle | PresentationPhase::Failed
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reset(target_state: Option<&str>, local_state: Option<&str>) -> EmergencyReset {
        let now = Instant::now();
        let targets = target_state.map(|state| {
            let target = EmergencyTarget {
                agent_id: "a".into(),
                session_id: 3,
                show_id: 10,
                operation_id: 100,
                state: state.into(),
                error: None,
            };
            BTreeMap::from([(("a".into(), 100), target)])
        }).unwrap_or_default();
        EmergencyReset {
            id: 1,
            group_id: 5,
            agent_id: None,
            started: now,
            deadline: now + FORCE_RESET_CONFIRM_TIMEOUT,
            state: "running".into(),
            targets,
            local: local_state.map(|state| EmergencyLocalReset {
                effect_id: 500,
                generation: 7,
                state: state.into(),
                error: None,
            }),
        }
    }

    #[test]
    fn next_pptx_preference_is_not_replaced_by_ui_projection_default() {
        let (effects, _rx) = std::sync::mpsc::sync_channel(1);
        let mut runtime = ShowRuntime::new(effects);
        runtime.service.start_with_modes(
            1,
            FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() },
            vec![ParticipantSeed {
                agent_id: "a".into(),
                session_id: 1,
                show_id: 10,
                slide_sync: true,
                chairman_control: true,
                raster_show: true,
                chairman_ack: true,
            }],
            &BTreeMap::from([("a".into(), DisplayMode::Pse)]),
        );
        runtime.service.force_finish_active();
        assert_eq!(
            runtime.snapshot().next_display_mode_for("a", DisplayMode::Pse),
            DisplayMode::Native,
            "legacy snapshot сохраняет UI-значение по умолчанию"
        );
        assert_eq!(
            runtime.next_display_mode_for("a", DisplayMode::Pse),
            DisplayMode::Pse,
            "авторитетный next preference сохраняет выбор Agent"
        );
        runtime.service.start_with_modes(
            2,
            FileMeta { sha256: "e".repeat(64), size: 2, name: "clip.mp4".into() },
            vec![ParticipantSeed {
                agent_id: "a".into(),
                session_id: 1,
                show_id: 20,
                slide_sync: true,
                chairman_control: true,
                raster_show: true,
                chairman_ack: true,
            }],
            &BTreeMap::new(),
        );
        runtime.service.start_with_modes(
            3,
            FileMeta { sha256: "a".repeat(64), size: 1, name: "deck.pptx".into() },
            vec![ParticipantSeed {
                agent_id: "b".into(),
                session_id: 1,
                show_id: 30,
                slide_sync: true,
                chairman_control: true,
                raster_show: true,
                chairman_ack: true,
            }],
            &BTreeMap::from([("b".into(), DisplayMode::Raster)]),
        );
        assert_eq!(
            runtime.snapshot().scoped_display_mode("a", DisplayMode::Pse),
            DisplayMode::Native,
            "legacy UI projection сохраняет прежний default"
        );
        assert_eq!(
            runtime.scoped_display_mode_for("a", DisplayMode::Pse),
            DisplayMode::Pse,
            "auto rejoin после Video использует авторитетное preference Agent"
        );
    }

    #[test]
    fn empty_reset_has_no_resources_instead_of_false_confirmation() {
        assert_eq!(emergency_state(&reset(None, None)), "no_resources");
        assert_eq!(emergency_state(&reset(None, Some("running"))), "running");
        assert_eq!(emergency_state(&reset(None, Some("unconfirmed"))), "unconfirmed");
        assert_eq!(emergency_state(&reset(None, Some("failed"))), "failed");
    }

    #[test]
    fn late_reset_ack_cannot_replace_terminal_result() {
        let (effects, _rx) = std::sync::mpsc::sync_channel(1);
        let mut runtime = ShowRuntime::new(effects);
        runtime.emergency.insert(1, reset(Some("failed"), None));
        let mut status = PresentationStatus::idle();
        status.session_id = 3;
        status.operation_id = 100;
        status.show_id = 10;
        status.phase = PresentationPhase::Idle;
        status.confirmed = true;
        runtime.observe_emergency(
            &presentator_fleet::FleetEvent::PresentationState {
                agent_id: "a".into(),
                status: status.clone(),
            },
            Instant::now(),
        );
        assert_eq!(runtime.emergency[&1].targets[&("a".into(), 100)].state, "failed");

        runtime.emergency.insert(1, reset(Some("running"), None));
        runtime.observe_emergency(
            &presentator_fleet::FleetEvent::PresentationState {
                agent_id: "a".into(),
                status: status.clone(),
            },
            Instant::now(),
        );
        assert_eq!(runtime.emergency[&1].state, "confirmed");
        status.phase = PresentationPhase::Failed;
        status.error = Some("late failure".into());
        runtime.observe_emergency(
            &presentator_fleet::FleetEvent::PresentationState {
                agent_id: "a".into(),
                status,
            },
            Instant::now(),
        );
        assert_eq!(runtime.emergency[&1].state, "confirmed");
    }

    #[test]
    fn active_emergency_journal_rejects_new_reset_without_eviction() {
        let (effects, _rx) = std::sync::mpsc::sync_channel(1);
        let mut runtime = ShowRuntime::new(effects);
        for id in 1..=MAX_EMERGENCY_RESETS as u64 {
            let mut reset = reset(Some("running"), None);
            reset.id = id;
            runtime.emergency.insert(id, reset);
        }
        let dispatch = runtime.begin_emergency(
            5,
            None,
            BTreeMap::from([(("a".into(), 10), (3, DisplayMode::Native))]),
            None,
            &AgentRegistry::default(),
            Instant::now(),
        );
        assert_eq!(dispatch.close_failed, 1);
        assert_eq!(runtime.emergency.len(), MAX_EMERGENCY_RESETS);
    }

    #[test]
    fn reset_retains_dispatched_operations_until_terminal_or_deadline() {
        let (effects, _rx) = std::sync::mpsc::sync_channel(1);
        let mut runtime = ShowRuntime::new(effects);
        runtime.pending_presentations.insert(
            ("a".into(), 100),
            PendingPresentation {
                session_id: 3,
                show_id: 10,
                kind: PendingKind::Open,
                result_deadline: Instant::now() + Duration::from_secs(1),
            },
        );
        runtime.pending_effects.insert(500, PendingEffect {
            generation: 7,
            kind: "open".into(),
            deadline: Instant::now() + Duration::from_secs(1),
        });
        runtime.force_reset_show(&AgentRegistry::default(), Instant::now());
        assert!(runtime.pending_presentations.contains_key(&("a".into(), 100)));
        assert!(runtime.pending_effects.contains_key(&500));
    }

    #[test]
    fn local_effect_completion_does_not_invent_background_visibility() {
        let (effects, _rx) = std::sync::mpsc::sync_channel(1);
        let mut runtime = ShowRuntime::new(effects);
        runtime.emergency.insert(1, reset(None, Some("running")));
        runtime.complete_effect(PlatformEffectResult {
            id: 500,
            generation: 7,
            status: EffectStatus::Completed,
            error: None,
        });
        let reset = &runtime.emergency[&1];
        assert_eq!(reset.state, "unconfirmed");
        assert_eq!(reset.local.as_ref().unwrap().state, "unconfirmed");
        runtime.complete_effect(PlatformEffectResult {
            id: 500,
            generation: 7,
            status: EffectStatus::BackgroundVisible,
            error: None,
        });
        let reset = &runtime.emergency[&1];
        assert_eq!(reset.state, "confirmed");
        assert_eq!(reset.local.as_ref().unwrap().state, "confirmed");
    }
}

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

use presentator_api::{
    ApiError, ApiErrorCode, ApiResult, OoxmlCapabilities, OoxmlInteractionResult,
    OoxmlInteractionStatus, OoxmlOperationOutcome, OoxmlPlayerAction, OoxmlPlayerAttachRequest,
    OoxmlPlayerInteractionRequest, OoxmlPlayerMediaRequest, OoxmlPlayerObservation,
    OoxmlPlayerOperation, OoxmlPlayerPhase, OoxmlPlayerRequest, OoxmlPlayerSession,
    OoxmlPlayerTriggerRequest, OoxmlProbeRegionsRequest, OoxmlResourceRequest,
};
use presentator_application::commands::{AppCommand, ShowCommand};
use presentator_application::effects::{EffectStatus, PlatformEffect, PlatformEffectResult};
use presentator_application::playback::{
    EngineGeneration, LocalEngineObservation, LocalNavigationOutcome, PlaybackNavAction,
    PlaybackPhase, PlaybackPosition,
};
use presentator_application::runtime::ApplicationHandle;
use presentator_core::interactive::{
    EmbeddedMedia, ExternalLinkKind, HyperlinkTarget, HyperlinkTrigger, InteractiveRegion,
    InteractiveRegionId, InteractiveTrigger, MediaIdentity, SlideIdentity, TriggerIdentity,
};
use presentator_core::material::MaterialKind;
use presentator_engine_api::EngineKind;

const MAX_OPERATIONS: usize = 32;
const MAX_OUTBOUND: usize = 256;
// 32 cancellation results, one Closed observation and one Close terminal result.
const CLOSE_OUTBOUND_RESERVE: usize = MAX_OPERATIONS + 2;
const MAX_NORMAL_OUTBOUND: usize = MAX_OUTBOUND - CLOSE_OUTBOUND_RESERVE;
const MAX_INTERACTION_HISTORY: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutboundPriority {
    Normal,
    Critical,
}

#[derive(Default)]
struct OutboundQueue {
    normal: VecDeque<AppCommand>,
    critical: VecDeque<AppCommand>,
}

impl OutboundQueue {
    fn len(&self) -> usize {
        self.normal.len() + self.critical.len()
    }

    fn can_push(&self, count: usize, priority: OutboundPriority) -> bool {
        self.len() + count <= MAX_OUTBOUND
            && (priority == OutboundPriority::Critical
                || self.normal.len() + count <= MAX_NORMAL_OUTBOUND)
    }

    fn extend(
        &mut self,
        commands: Vec<AppCommand>,
        priority: OutboundPriority,
    ) -> Result<(), String> {
        if !self.can_push(commands.len(), priority) {
            return Err("OOXML outbound queue заполнена".into());
        }
        match priority {
            OutboundPriority::Normal => self.normal.extend(commands),
            OutboundPriority::Critical => self.critical.extend(commands),
        }
        Ok(())
    }

    fn pop_front(&mut self) -> Option<(AppCommand, OutboundPriority)> {
        self.critical
            .pop_front()
            .map(|command| (command, OutboundPriority::Critical))
            .or_else(|| {
                self.normal
                    .pop_front()
                    .map(|command| (command, OutboundPriority::Normal))
            })
    }

    fn push_front(&mut self, command: AppCommand, priority: OutboundPriority) {
        match priority {
            OutboundPriority::Normal => self.normal.push_front(command),
            OutboundPriority::Critical => self.critical.push_front(command),
        }
    }

    fn discard_stale_normal_observations(&mut self, generation: u64) {
        self.normal.retain(|command| match command {
            AppCommand::Show(ShowCommand::LocalEngine(observation)) => {
                observation.generation.0 != generation
            }
            AppCommand::Show(ShowCommand::LocalNavigationOutcome(outcome)) => {
                outcome.engine_generation != generation
            }
            _ => true,
        });
    }
}

#[derive(Clone, Debug)]
struct Lease {
    material_id: u64,
    material_sha256: String,
    generation: u64,
    group_id: u64,
    // Привязка frontend к исходной группе; актуального участника проверяет Coordinator.
    show_id: u64,
    standalone: bool,
    slides: Vec<SlideIdentity>,
    interactive_regions: Vec<InteractiveRegion>,
    interactive_triggers: Vec<InteractiveTrigger>,
    embedded_media: Vec<EmbeddedMedia>,
}

#[derive(Clone, Debug)]
struct InteractionRecord {
    activation_id: String,
    region: InteractiveRegionId,
}

#[derive(Clone, Debug)]
struct TriggerInteractionRecord {
    activation_id: String,
    trigger: TriggerIdentity,
}

#[derive(Clone, Debug)]
struct MediaInteractionRecord {
    activation_id: String,
    media: MediaIdentity,
    control: presentator_fleet::protocol::MediaControl,
}

#[derive(Clone, Debug)]
struct Player {
    lease: Lease,
    current_slide: u32,
    last_viewed_slide: Option<u32>,
    interactions: VecDeque<InteractionRecord>,
    trigger_interactions: VecDeque<TriggerInteractionRecord>,
    media_interactions: VecDeque<MediaInteractionRecord>,
}

#[derive(Clone, Debug)]
struct PendingOperation {
    operation: OoxmlPlayerOperation,
    claimed_by: Option<String>,
}

#[derive(Clone, Debug)]
struct CloseTerminal {
    status: EffectStatus,
    error: Option<String>,
    observation: Option<LocalEngineObservation>,
}

#[derive(Clone, Debug)]
struct CloseIntent {
    generation: u64,
    cancelled: VecDeque<u64>,
    waiters: VecDeque<u64>,
    physical_effect_id: Option<u64>,
    terminal: Option<CloseTerminal>,
}

#[derive(Clone, Debug, Default)]
pub struct OoxmlMediaProbe {
    pub playing: bool,
    pub position_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub muted: Option<bool>,
}

#[derive(Default)]
struct State {
    leases: BTreeMap<u64, Lease>,
    retired: BTreeMap<u64, Lease>,
    /// Viewer подтверждённо уничтожен frontend cleanup, но application Close
    /// ещё не доставлен. Reattach снимает эту отметку до новых operations.
    detached: BTreeSet<u64>,
    /// Cleanup завершился ошибкой: attachment можно снять, но resource release
    /// остаётся неподтверждённым и не превращается в Closed.
    cleanup_unconfirmed: BTreeMap<u64, String>,
    players: BTreeMap<String, Player>,
    operations: VecDeque<PendingOperation>,
    outbound: OutboundQueue,
    pending_close: Option<CloseIntent>,
    last_observation: Option<OoxmlPlayerObservation>,
    probe_media: Vec<(MediaIdentity, OoxmlMediaProbe)>,
    pending_open: Option<PlatformEffect>,
    next_player: u64,
    stopped: bool,
}

pub struct OoxmlHost {
    handle: Arc<ApplicationHandle>,
    state: Mutex<State>,
    preparation: super::super::pse_preparation::PreparationWorker,
}

impl OoxmlHost {
    pub fn new(handle: Arc<ApplicationHandle>) -> Arc<Self> {
        Arc::new(Self {
            handle,
            state: Mutex::new(State::default()),
            preparation: super::super::pse_preparation::PreparationWorker::new(),
        })
    }

    pub fn owns(&self, effect: &PlatformEffect) -> bool {
        match effect {
            PlatformEffect::LocalOpen { kind, source, .. } => {
                *kind == MaterialKind::PowerPoint && ooxml_extension(source)
            }
            PlatformEffect::LocalClose {
                generation,
                kind,
                ..
            }
            | PlatformEffect::LocalStep {
                generation,
                kind,
                ..
            }
            | PlatformEffect::LocalMediaControl {
                generation,
                kind,
                ..
            } => {
                *kind == MaterialKind::PowerPoint && {
                    let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
                    state.leases.contains_key(generation)
                        || state.retired.contains_key(generation)
                        || state.pending_open.as_ref().is_some_and(|effect| effect.generation() == *generation)
                }
            }
            PlatformEffect::LocalRebind { generation, .. } => {
                let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
                state.leases.contains_key(generation)
                    || state.retired.contains_key(generation)
                    || state.pending_open.as_ref().is_some_and(|effect| effect.generation() == *generation)
            }
            _ => false,
        }
    }

    pub fn apply(&self, effect: &PlatformEffect) -> Option<Result<(), String>> {
        if !self.owns(effect) {
            return None;
        }
        if let PlatformEffect::LocalOpen {
            id,
            generation,
            group_id,
            material_sha256,
            source,
            ..
        } = effect
        {
            {
                let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
                if state.stopped {
                    return Some(Err("OOXML host остановлен".into()));
                }
                if !state.leases.is_empty() {
                    return Some(Err("прежний OOXML resource ещё не освобождён".into()));
                }
                if state.pending_open.as_ref().is_some_and(|pending| {
                    pending.generation() != *generation || pending.id() != *id
                }) {
                    return Some(Err("прежняя OOXML preparation ещё не отменена".into()));
                }
                state.pending_open = Some(effect.clone());
            }
            return match self.preparation.poll(*id, *group_id, *generation, material_sha256, source) {
                Ok(super::super::pse_preparation::PreparationStatus::Pending) => Some(Ok(())),
                Ok(super::super::pse_preparation::PreparationStatus::Ready(analysis)) => {
                    self.apply_prepared(effect, Some(analysis))
                }
                Ok(super::super::pse_preparation::PreparationStatus::Failed(error)) | Err(error) => {
                    let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
                    if state.pending_open.as_ref().is_some_and(|pending| pending.id() == *id) {
                        state.pending_open = None;
                    }
                    Some(Err(error))
                }
            };
        }
        self.apply_prepared(effect, None)
    }

    fn apply_prepared(
        &self,
        effect: &PlatformEffect,
        metadata: Option<super::super::pse_preparation::SharedInteractiveAnalysis>,
    ) -> Option<Result<(), String>> {
        let application = self.handle.snapshot();
        let authority_epoch = application.show.playback.authority_epoch;
        let show_id = application
            .show
            .active()
            .and_then(|active| active.participants.values().next())
            .map_or(0, |participant| participant.show_id);
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.stopped {
            return Some(Err("OOXML host остановлен".into()));
        }
        if let PlatformEffect::LocalClose {
            id,
            generation,
            group_id,
            material_sha256,
            ..
        } = effect
        {
            if let Some(open) = state
                .pending_open
                .as_ref()
                .filter(|pending| pending.generation() == *generation)
                .cloned()
            {
                if !state.outbound.can_push(2, OutboundPriority::Critical) {
                    return Some(Err("OOXML Close terminal queue заполнена".into()));
                }
                state.pending_open = None;
                self.preparation.cancel(open.id(), *group_id, *generation, material_sha256);
                state
                    .outbound
                    .extend(
                        vec![
                            result_command(
                                open.id(),
                                *generation,
                                EffectStatus::Cancelled,
                                Some("OOXML preparation отменена закрытием".into()),
                            ),
                            result_command(*id, *generation, EffectStatus::Completed, None),
                        ],
                        OutboundPriority::Critical,
                    )
                    .expect("close capacity checked");
                drop(state);
                self.flush();
                return Some(Ok(()));
            }
            let result = apply_close(&mut state, *id, *generation);
            for pending in &mut state.operations {
                if pending.operation.action == OoxmlPlayerAction::Close
                    && pending.operation.engine_generation.to_u64() == *generation
                {
                    pending.operation.authority_epoch = authority_epoch.into();
                }
            }
            drop(state);
            self.flush();
            return Some(result);
        }
        if let PlatformEffect::LocalOpen { id, .. } = effect {
            if !state.pending_open.as_ref().is_some_and(|pending| pending.id() == *id) {
                return Some(Err("OOXML Open preparation устарела или отменена".into()));
            }
            state.pending_open = None;
        }
        if !state.outbound.can_push(3, OutboundPriority::Normal) {
            return Some(Err("OOXML outbound queue заполнена".into()));
        }
        if state.operations.len() >= MAX_OPERATIONS {
            return Some(Err(format!("OOXML navigation queue заполнена ({MAX_OPERATIONS})")));
        }
        let mut operation = match effect {
            PlatformEffect::LocalOpen {
                id,
                generation,
                group_id,
                material_id,
                material_sha256,
                target_slide,
                target_click,
                standalone,
                ..
            } => {
                if !state.leases.is_empty() {
                    return Some(Err("прежний OOXML resource ещё не освобождён".into()));
                }
                let Some(material_id) = *material_id else {
                    return Some(Err("OOXML Open без MaterialId".into()));
                };
                let (slides, interactive_regions, interactive_triggers, embedded_media) =
                    metadata.as_deref().cloned().unwrap_or_default();
                let lease = Lease {
                    material_id,
                    material_sha256: material_sha256.to_ascii_lowercase(),
                    generation: *generation,
                    group_id: *group_id,
                    show_id,
                    standalone: *standalone,
                    slides,
                    interactive_regions,
                    interactive_triggers,
                    embedded_media,
                };
                state.cleanup_unconfirmed.remove(generation);
                state.leases.insert(*generation, lease);
                OoxmlPlayerOperation {
                    effect_id: (*id).into(),
                    authority_epoch: authority_epoch.into(),
                    action: OoxmlPlayerAction::Open,
                    engine_generation: (*generation).into(),
                    group_id: (*group_id).into(),
                    show_id: show_id.into(),
                    from_group_id: None,
                    material_id: Some(material_id.into()),
                    material_sha256: material_sha256.to_ascii_lowercase(),
                    target_slide: *target_slide,
                    target_click: *target_click,
                    suppress_auto_media: false,
                    trigger: None,
                    media: None,
                    media_control: None,
                    standalone: Some(*standalone),
                }
            }
            PlatformEffect::LocalStep {
                id,
                generation,
                action,
                trigger,
                ..
            } => {
                let Some(lease) = state.leases.get(generation).cloned() else {
                    return Some(Err("OOXML step относится к неизвестному resource".into()));
                };
                let suppress_auto_media = matches!(action, PlaybackNavAction::GoToLastViewed(_));
                let (action, target_slide) = match action {
                    PlaybackNavAction::Next => (OoxmlPlayerAction::Next, None),
                    PlaybackNavAction::Previous => (OoxmlPlayerAction::Previous, None),
                    PlaybackNavAction::GoTo(slide) | PlaybackNavAction::GoToLastViewed(slide) => {
                        (OoxmlPlayerAction::GoToSlide, Some(*slide))
                    }
                    PlaybackNavAction::ActivateTrigger => (OoxmlPlayerAction::ActivateTrigger, None),
                    PlaybackNavAction::MediaControl(_) => {
                        return Some(Err("OOXML media action требует LocalMediaControl".into()));
                    }
                };
                if action == OoxmlPlayerAction::ActivateTrigger {
                    let Some(identity) = trigger.as_ref().filter(|identity| identity.is_valid()) else {
                        return Some(Err("OOXML trigger operation без identity".into()));
                    };
                    if !lease.interactive_triggers.iter().any(|trigger| trigger.id == *identity) {
                        return Some(Err("OOXML trigger не зарегистрирован в material metadata".into()));
                    }
                }
                let mut operation =
                    operation_from_lease(id, action, &lease, target_slide, None, authority_epoch);
                operation.trigger = trigger.clone();
                operation.suppress_auto_media = suppress_auto_media;
                operation
            }
            PlatformEffect::LocalMediaControl {
                id,
                generation,
                media,
                control,
                ..
            } => {
                let Some(lease) = state.leases.get(generation).cloned() else {
                    return Some(Err("OOXML media action относится к неизвестному resource".into()));
                };
                if !media.is_valid()
                    || !lease.embedded_media.iter().any(|candidate| candidate.id == *media)
                {
                    return Some(Err("OOXML media object не зарегистрирован в material metadata".into()));
                }
                let mut operation = operation_from_lease(
                    id,
                    OoxmlPlayerAction::MediaControl,
                    &lease,
                    None,
                    None,
                    authority_epoch,
                );
                operation.media = Some(media.clone());
                operation.media_control = Some(match control {
                    presentator_fleet::protocol::MediaControl::Play => presentator_api::commands::MediaControlDto::Play,
                    presentator_fleet::protocol::MediaControl::Pause => presentator_api::commands::MediaControlDto::Pause,
                    presentator_fleet::protocol::MediaControl::Resume => presentator_api::commands::MediaControlDto::Resume,
                    presentator_fleet::protocol::MediaControl::Stop => presentator_api::commands::MediaControlDto::Stop,
                    presentator_fleet::protocol::MediaControl::Restart => presentator_api::commands::MediaControlDto::Restart,
                    presentator_fleet::protocol::MediaControl::Mute => presentator_api::commands::MediaControlDto::Mute,
                    presentator_fleet::protocol::MediaControl::Unmute => presentator_api::commands::MediaControlDto::Unmute,
                });
                operation
            }
            PlatformEffect::LocalRebind {
                id,
                generation,
                from_group_id,
                group_id,
                standalone,
                ..
            } => {
                let Some(lease) = state.leases.get(generation).cloned() else {
                    return Some(Err("OOXML Rebind относится к неизвестному resource".into()));
                };
                if lease.group_id != *from_group_id {
                    return Some(Err("OOXML Rebind имеет прежнюю group identity".into()));
                }
                let mut operation = operation_from_lease(
                    id,
                    OoxmlPlayerAction::Rebind,
                    &lease,
                    None,
                    None,
                    authority_epoch,
                );
                operation.from_group_id = Some((*from_group_id).into());
                operation.group_id = (*group_id).into();
                operation.standalone = Some(*standalone);
                operation
            }
            _ => return None,
        };
        operation.show_id = show_id.into();
        if matches!(operation.action, OoxmlPlayerAction::Open | OoxmlPlayerAction::Close | OoxmlPlayerAction::Rebind) {
            presentator_diagnostics::jlog!(
                "[TauriOoxml] LIFECYCLE_EFFECT action={:?} effect={} generation={} group={} leases={} players={} operations={}",
                operation.action,
                operation.effect_id,
                operation.engine_generation,
                operation.group_id,
                state.leases.len(),
                state.players.len(),
                state.operations.len()
            );
        }
        state.operations.push_back(PendingOperation {
            operation,
            claimed_by: None,
        });
        drop(state);
        self.flush();
        Some(Ok(()))
    }

    pub fn attach(&self, request: OoxmlPlayerAttachRequest) -> ApiResult<OoxmlPlayerSession> {
        validate_version(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        validate_sha(&request.material_sha256)?;
        let snapshot = self.handle.snapshot();
        let playback = &snapshot.show.playback_lifecycle;
        if playback.material_id != Some(request.material_id.to_u64())
            || playback.generation.0 != request.engine_generation.to_u64()
            || !playback
                .material_sha256
                .eq_ignore_ascii_case(&request.material_sha256)
        {
            return Err(ApiError::stale("OOXML attach относится к прежнему playback resource"));
        }
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let lease = state
            .leases
            .get(&request.engine_generation.to_u64())
            .cloned()
            .ok_or_else(|| ApiError::stale("OOXML resource уже освобождён"))?;
        if lease.material_id != request.material_id.to_u64()
            || lease.group_id != request.group_id.to_u64()
            || !lease
                .material_sha256
                .eq_ignore_ascii_case(&request.material_sha256)
        {
            return Err(ApiError::stale("OOXML attach identity не совпадает с lease"));
        }
        state.next_player = state.next_player.saturating_add(1).max(1);
        let player_instance = format!(
            "ooxml-{}-{}",
            self.handle.instance_id(),
            state.next_player
        );
        let operations = handoff_operations(&mut state, Some(&player_instance))?;
        state.detached.remove(&request.engine_generation.to_u64());
        state.players.clear();
        let position = snapshot
            .show
            .playback
            .operator_observed
            .unwrap_or(playback.position);
        state.players.insert(
            player_instance.clone(),
            Player {
                lease: lease.clone(),
                current_slide: position.slide.unwrap_or(1),
                last_viewed_slide: None,
                interactions: VecDeque::new(),
                trigger_interactions: VecDeque::new(),
                media_interactions: VecDeque::new(),
            },
        );
        let show_id = snapshot
            .show
            .active()
            .and_then(|active| active.participants.values().next())
            .map_or(lease.show_id, |participant| participant.show_id);
        let probe_hyperlinks = std::env::var_os("PRESENTATOR_PROBE_HYPERLINK").is_some()
            || std::env::var_os("PRESENTATOR_PROBE_TRIGGER").is_some()
            || std::env::var_os("PRESENTATOR_PROBE_MEDIA").is_some()
            || std::env::var_os("PRESENTATOR_PROBE_INTEGRATED").is_some();
        presentator_diagnostics::jlog!(
            "[TauriOoxml] PROBE_SESSION player={} probe={} regions={} triggers={} media={}",
            player_instance,
            probe_hyperlinks,
            lease.interactive_regions.len(),
            lease.interactive_triggers.len(),
            lease.embedded_media.len()
        );
        drop(state);
        self.flush();
        Ok(OoxmlPlayerSession {
            player_instance,
            authority_epoch: snapshot.show.playback.authority_epoch.into(),
            show_id: show_id.into(),
            restore_slide: position.slide,
            restore_click: position.click,
            operations,
            capabilities: OoxmlCapabilities::default(),
            interactive_regions: lease.interactive_regions,
            interactive_triggers: lease.interactive_triggers,
            embedded_media: lease.embedded_media,
            probe_hyperlinks,
        })
    }

    pub fn pending(&self, request: OoxmlPlayerRequest) -> ApiResult<Vec<OoxmlPlayerOperation>> {
        validate_version(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        validate_player_in_state(&state, &request.player_instance)?;
        Ok(claim_operations(&mut state, &request.player_instance))
    }

    pub fn detach(
        &self,
        request: OoxmlPlayerRequest,
        cleanup: Option<presentator_api::OoxmlPlayerCleanup>,
    ) -> ApiResult<()> {
        validate_version(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        let current_authority = self.handle.snapshot().show.playback.authority_epoch;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        validate_player_in_state(&state, &request.player_instance)?;
        detach_player(&mut state, &request, current_authority, cleanup)?;
        drop(state);
        self.flush();
        Ok(())
    }

    pub fn validate_resource(&self, request: &OoxmlResourceRequest) -> ApiResult<()> {
        validate_version(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        request.resource.validate()?;
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let player = state.players.get(&request.player_instance).ok_or_else(|| {
            ApiError::new(ApiErrorCode::AccessDenied, "OOXML player access отозван")
        })?;
        if player.lease.material_id != request.resource.material_id.to_u64()
            || player.lease.group_id != request.resource.group_id.to_u64()
            || player.lease.generation != request.resource.engine_generation.to_u64()
            || !player
                .lease
                .material_sha256
                .eq_ignore_ascii_case(&request.resource.material_sha256)
        {
            return Err(ApiError::stale("OOXML resource access относится к другому player"));
        }
        Ok(())
    }

    pub fn observe(&self, observation: OoxmlPlayerObservation) -> ApiResult<()> {
        validate_version(
            observation.api_version,
            observation.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        validate_sha(&observation.material_sha256)?;
        if observation.error.as_ref().is_some_and(|error| error.len() > 2048) {
            return Err(ApiError::invalid("OOXML error превышает 2048 байт"));
        }
        validate_position(&observation)?;
        let current_authority = self.handle.snapshot().show.playback.authority_epoch;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if let Err(error) = accept_observation(&mut state, observation.clone(), current_authority) {
            let operation_authority = observation.effect_id.as_ref().and_then(|effect_id| {
                state.operations.iter()
                    .find(|pending| pending.operation.effect_id == *effect_id)
                    .map(|pending| pending.operation.authority_epoch.to_u64())
            });
            presentator_diagnostics::jlog!(
                "[TauriOoxml] OBSERVATION_REJECTED player={} effect={:?} generation={} phase={:?} authority={} current_authority={} operation_authority={:?} error={}",
                observation.player_instance,
                observation.effect_id,
                observation.engine_generation,
                observation.phase,
                observation.authority_epoch,
                current_authority,
                operation_authority,
                error.message
            );
            return Err(error);
        }
        drop(state);
        self.flush();
        Ok(())
    }

    pub fn activate(
        &self,
        request: OoxmlPlayerInteractionRequest,
    ) -> ApiResult<OoxmlInteractionResult> {
        let started = std::time::Instant::now();
        validate_version(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        validate_sha(&request.region.presentation_sha256)?;
        if request.activation_id.is_empty()
            || request.activation_id.len() > 80
            || !request
                .activation_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
        {
            return Err(ApiError::invalid("некорректная hyperlink activation identity"));
        }
        if !request.region.is_valid() {
            return Err(ApiError::invalid("некорректная interactive region identity"));
        }
        let snapshot = self.handle.snapshot();
        let show_id = snapshot
            .show
            .active()
            .and_then(|active| active.participants.values().next())
            .map_or(0, |participant| participant.show_id);
        let playback = &snapshot.show.playback_lifecycle;
        if request.engine_generation.to_u64() != playback.generation.0
            || request.group_id.to_u64() != playback.group_id
            || request.authority_epoch.to_u64() != snapshot.show.playback.authority_epoch
            || playback.engine != EngineKind::OoxmlPowerPoint
            || playback.phase != PlaybackPhase::Active
        {
            return Err(ApiError::stale("hyperlink activation относится к прежнему показу"));
        }
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.stopped {
            return Err(ApiError::stopped());
        }
        let player = state.players.get_mut(&request.player_instance).ok_or_else(|| {
            ApiError::new(ApiErrorCode::AccessDenied, "OOXML player access отозван")
        })?;
        if player.lease.generation != request.engine_generation.to_u64()
            || player.lease.group_id != request.group_id.to_u64()
            || player.lease.show_id != request.show_id.to_u64()
            || !player
                .lease
                .material_sha256
                .eq_ignore_ascii_case(&request.region.presentation_sha256)
        {
            return Err(ApiError::stale("hyperlink activation не совпадает с player identity"));
        }
        if let Some(record) = player
            .interactions
            .iter()
            .find(|record| record.activation_id == request.activation_id)
        {
            if record.region != request.region {
                return Err(ApiError::invalid("activation identity уже использована для другого region"));
            }
            return Ok(OoxmlInteractionResult {
                status: OoxmlInteractionStatus::Duplicate,
                external_kind: None,
                target: None,
            });
        }
        let mut matches = player
            .lease
            .interactive_regions
            .iter()
            .filter(|region| region.id == request.region);
        let region = matches
            .next()
            .ok_or_else(|| ApiError::invalid("interactive region не зарегистрирован для материала"))?;
        if matches.next().is_some() {
            return Err(ApiError::invalid("interactive region identity неоднозначна"));
        }
        if region.id.action.trigger != HyperlinkTrigger::Click
            || player.current_slide != region.id.slide_number
            || !player.lease.slides.iter().any(|slide| {
                slide.id == region.id.slide_id && slide.number == region.id.slide_number
            })
        {
            return Err(ApiError::stale("interactive region находится не на текущем слайде"));
        }
        let external = match &region.target {
            HyperlinkTarget::External {
                target,
                classification,
            } => Some((target.clone(), *classification)),
            _ => None,
        };
        let target_slide = resolve_hyperlink_slide(player, &region.target);
        if target_slide.is_some_and(|target| {
            target == 0 || target as usize > player.lease.slides.len()
        }) {
            return Err(ApiError::invalid("hyperlink target вне текущей презентации"));
        }
        let result = if let Some((target, classification)) = external {
            if !request.confirmed {
                OoxmlInteractionResult {
                    status: OoxmlInteractionStatus::ConfirmationRequired,
                    external_kind: Some(classification),
                    target: Some(target),
                }
            } else if classification == ExternalLinkKind::Http {
                open_http_link(&target)?;
                OoxmlInteractionResult {
                    status: OoxmlInteractionStatus::Accepted,
                    external_kind: Some(classification),
                    target: None,
                }
            } else {
                OoxmlInteractionResult {
                    status: OoxmlInteractionStatus::Blocked,
                    external_kind: Some(classification),
                    target: Some(target),
                }
            }
        } else if let Some(target_slide) = target_slide {
            let command = AppCommand::Show(ShowCommand::ActivateHyperlink {
                interaction_id: request.activation_id.clone(),
                region: request.region.clone(),
                engine_generation: request.engine_generation.to_u64(),
                group_id: request.group_id.to_u64(),
                show_id,
                authority_epoch: request.authority_epoch.to_u64(),
                source_slide: player.current_slide,
                target_slide,
                last_viewed: region.target == HyperlinkTarget::LastViewedSlide,
            });
            self.handle.try_submit(command).map_err(|error| {
                if error.code == "runtime_busy" {
                    ApiError::busy(error.message)
                } else {
                    ApiError::invalid(error.message)
                }
            })?;
            OoxmlInteractionResult {
                status: OoxmlInteractionStatus::Accepted,
                external_kind: None,
                target: None,
            }
        } else {
            OoxmlInteractionResult {
                status: if region.target == HyperlinkTarget::Unsupported {
                    OoxmlInteractionStatus::Blocked
                } else {
                    OoxmlInteractionStatus::Held
                },
                external_kind: None,
                target: None,
            }
        };
        if result.status != OoxmlInteractionStatus::ConfirmationRequired {
            player.interactions.push_back(InteractionRecord {
                activation_id: request.activation_id,
                region: request.region,
            });
            while player.interactions.len() > MAX_INTERACTION_HISTORY {
                player.interactions.pop_front();
            }
        }
        presentator_diagnostics::jlog!(
            "[TauriOoxml] HYPERLINK_ACTIVATION show={show_id} slide={} shape={} outcome={:?} elapsed_us={}",
            region.id.slide_number,
            region.id.shape_id,
            result.status,
            started.elapsed().as_micros()
        );
        Ok(result)
    }

    pub fn activate_trigger(
        &self,
        request: OoxmlPlayerTriggerRequest,
    ) -> ApiResult<OoxmlInteractionResult> {
        let started = std::time::Instant::now();
        validate_version(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        validate_sha(&request.trigger.presentation_sha256)?;
        if request.activation_id.is_empty()
            || request.activation_id.len() > 80
            || !request
                .activation_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
            || !request.trigger.is_valid()
        {
            return Err(ApiError::invalid("некорректная trigger activation identity"));
        }
        let snapshot = self.handle.snapshot();
        let show_id = snapshot
            .show
            .active()
            .and_then(|active| active.participants.values().next())
            .map_or(0, |participant| participant.show_id);
        let playback = &snapshot.show.playback_lifecycle;
        if request.engine_generation.to_u64() != playback.generation.0
            || request.group_id.to_u64() != playback.group_id
            || request.authority_epoch.to_u64() != snapshot.show.playback.authority_epoch
            || playback.engine != EngineKind::OoxmlPowerPoint
            || playback.phase != PlaybackPhase::Active
        {
            return Err(ApiError::stale("trigger activation относится к прежнему показу"));
        }
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.stopped {
            return Err(ApiError::stopped());
        }
        let player = state.players.get_mut(&request.player_instance).ok_or_else(|| {
            ApiError::new(ApiErrorCode::AccessDenied, "OOXML player access отозван")
        })?;
        if player.lease.generation != request.engine_generation.to_u64()
            || player.lease.group_id != request.group_id.to_u64()
            || player.lease.show_id != request.show_id.to_u64()
            || !player
                .lease
                .material_sha256
                .eq_ignore_ascii_case(&request.trigger.presentation_sha256)
        {
            return Err(ApiError::stale("trigger activation не совпадает с player identity"));
        }
        if let Some(record) = player
            .trigger_interactions
            .iter()
            .find(|record| record.activation_id == request.activation_id)
        {
            if record.trigger != request.trigger {
                return Err(ApiError::invalid("activation identity уже использована для другого trigger"));
            }
            return Ok(OoxmlInteractionResult {
                status: OoxmlInteractionStatus::Duplicate,
                external_kind: None,
                target: None,
            });
        }
        let mut matches = player
            .lease
            .interactive_triggers
            .iter()
            .filter(|trigger| trigger.id == request.trigger);
        let trigger = matches
            .next()
            .ok_or_else(|| ApiError::invalid("trigger не зарегистрирован для материала"))?;
        if matches.next().is_some() {
            return Err(ApiError::invalid("trigger identity неоднозначна"));
        }
        if player.current_slide != trigger.id.slide_number
            || !player.lease.slides.iter().any(|slide| {
                slide.id == trigger.id.slide_id && slide.number == trigger.id.slide_number
            })
        {
            return Err(ApiError::stale("trigger находится не на текущем слайде"));
        }
        self.handle
            .try_submit(AppCommand::Show(ShowCommand::ActivateTrigger {
                interaction_id: request.activation_id.clone(),
                trigger: request.trigger.clone(),
                engine_generation: request.engine_generation.to_u64(),
                group_id: request.group_id.to_u64(),
                show_id,
                authority_epoch: request.authority_epoch.to_u64(),
                source_slide: player.current_slide,
            }))
            .map_err(|error| {
                if error.code == "runtime_busy" {
                    ApiError::busy(error.message)
                } else {
                    ApiError::invalid(error.message)
                }
            })?;
        player.trigger_interactions.push_back(TriggerInteractionRecord {
            activation_id: request.activation_id,
            trigger: request.trigger.clone(),
        });
        while player.trigger_interactions.len() > MAX_INTERACTION_HISTORY {
            player.trigger_interactions.pop_front();
        }
        presentator_diagnostics::jlog!(
            "[TauriOoxml] TRIGGER_ACTIVATION show={show_id} slide={} shape={} sequence={} group={} elapsed_us={}",
            request.trigger.slide_number,
            request.trigger.shape_id,
            request.trigger.sequence_id,
            request.trigger.group_index,
            started.elapsed().as_micros()
        );
        Ok(OoxmlInteractionResult {
            status: OoxmlInteractionStatus::Accepted,
            external_kind: None,
            target: None,
        })
    }

    pub fn activate_media(
        &self,
        request: OoxmlPlayerMediaRequest,
    ) -> ApiResult<OoxmlInteractionResult> {
        let started = std::time::Instant::now();
        validate_version(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        validate_sha(&request.media.presentation_sha256)?;
        if request.activation_id.is_empty()
            || request.activation_id.len() > 80
            || !request
                .activation_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
            || !request.media.is_valid()
        {
            return Err(ApiError::invalid("некорректная media activation identity"));
        }
        let snapshot = self.handle.snapshot();
        let show_id = snapshot
            .show
            .active()
            .and_then(|active| active.participants.values().next())
            .map_or(0, |participant| participant.show_id);
        let playback = &snapshot.show.playback_lifecycle;
        if request.engine_generation.to_u64() != playback.generation.0
            || request.group_id.to_u64() != playback.group_id
            || request.authority_epoch.to_u64() != snapshot.show.playback.authority_epoch
            || playback.engine != EngineKind::OoxmlPowerPoint
            || playback.phase != PlaybackPhase::Active
        {
            return Err(ApiError::stale("media activation относится к прежнему показу"));
        }
        let control = presentator_fleet::protocol::MediaControl::from(request.control);
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.stopped {
            return Err(ApiError::stopped());
        }
        let player = state.players.get_mut(&request.player_instance).ok_or_else(|| {
            ApiError::new(ApiErrorCode::AccessDenied, "OOXML player access отозван")
        })?;
        if player.lease.generation != request.engine_generation.to_u64()
            || player.lease.group_id != request.group_id.to_u64()
            || player.lease.show_id != request.show_id.to_u64()
            || !player
                .lease
                .material_sha256
                .eq_ignore_ascii_case(&request.media.presentation_sha256)
        {
            return Err(ApiError::stale("media activation не совпадает с player identity"));
        }
        if let Some(record) = player
            .media_interactions
            .iter()
            .find(|record| record.activation_id == request.activation_id)
        {
            if record.media != request.media || record.control != control {
                return Err(ApiError::invalid("activation identity уже использована для другого media action"));
            }
            return Ok(OoxmlInteractionResult {
                status: OoxmlInteractionStatus::Duplicate,
                external_kind: None,
                target: None,
            });
        }
        let mut matches = player
            .lease
            .embedded_media
            .iter()
            .filter(|media| media.id == request.media);
        let media = matches
            .next()
            .ok_or_else(|| ApiError::invalid("media object не зарегистрирован для материала"))?;
        if matches.next().is_some() {
            return Err(ApiError::invalid("media identity неоднозначна"));
        }
        if player.current_slide != media.id.slide_number
            || !player.lease.slides.iter().any(|slide| {
                slide.id == media.id.slide_id && slide.number == media.id.slide_number
            })
        {
            return Err(ApiError::stale("media object находится не на текущем слайде"));
        }
        self.handle
            .try_submit(AppCommand::Show(ShowCommand::ActivateMedia {
                interaction_id: request.activation_id.clone(),
                media: request.media.clone(),
                control,
                engine_generation: request.engine_generation.to_u64(),
                group_id: request.group_id.to_u64(),
                show_id,
                authority_epoch: request.authority_epoch.to_u64(),
                source_slide: player.current_slide,
            }))
            .map_err(|error| {
                if error.code == "runtime_busy" {
                    ApiError::busy(error.message)
                } else {
                    ApiError::invalid(error.message)
                }
            })?;
        player.media_interactions.push_back(MediaInteractionRecord {
            activation_id: request.activation_id,
            media: request.media.clone(),
            control,
        });
        while player.media_interactions.len() > MAX_INTERACTION_HISTORY {
            player.media_interactions.pop_front();
        }
        presentator_diagnostics::jlog!(
            "[TauriOoxml] MEDIA_ACTIVATION show={show_id} slide={} shape={} relationship={} control={control:?} elapsed_us={}",
            request.media.slide_number,
            request.media.shape_id,
            request.media.relationship_id,
            started.elapsed().as_micros()
        );
        Ok(OoxmlInteractionResult {
            status: OoxmlInteractionStatus::Accepted,
            external_kind: None,
            target: None,
        })
    }

    fn poll_pending_open(&self) {
        let pending = self
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pending_open
            .clone();
        let Some(effect) = pending else { return };
        if effect.expires_at() <= std::time::Instant::now() {
            let PlatformEffect::LocalOpen {
                id,
                generation,
                group_id,
                material_sha256,
                ..
            } = &effect
            else {
                return;
            };
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            if !state.outbound.can_push(1, OutboundPriority::Critical) {
                return;
            }
            state.pending_open = None;
            self.preparation.cancel(*id, *group_id, *generation, material_sha256);
            state
                .outbound
                .extend(
                    vec![result_command(
                        *id,
                        *generation,
                        EffectStatus::Cancelled,
                        Some("OOXML preparation истекла до открытия".into()),
                    )],
                    OutboundPriority::Critical,
                )
                .expect("expired open capacity checked");
            return;
        }
        let _ = self.apply(&effect);
    }

    pub fn flush(&self) {
        self.poll_pending_open();
        flush_outbound(&self.state, |command| {
            match self.handle.try_submit_retain(command) {
                Ok(_) => Ok(()),
                Err((error, command)) => {
                    if error.code != "runtime_busy" {
                        presentator_diagnostics::jlog!(
                            "[TauriOoxml] observation delivery deferred code={} message={}",
                            error.code,
                            error.message
                        );
                    }
                    Err(command)
                }
            }
        });
    }

    pub fn stop(&self) -> bool {
        let pending = {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            state.stopped = true;
            state.players.clear();
            state.pending_open.take()
        };
        if let Some(PlatformEffect::LocalOpen {
            id,
            generation,
            group_id,
            material_sha256,
            ..
        }) = pending
        {
            self.preparation.cancel(id, group_id, generation, &material_sha256);
        }
        let worker_stopped = self.preparation.shutdown(std::time::Duration::from_millis(50));
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        worker_stopped
            && state.leases.is_empty()
            && state.operations.is_empty()
            && state.pending_close.is_none()
    }

    pub fn diagnostics(&self) -> (usize, usize, usize) {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        (
            state.leases.len(),
            state.players.len(),
            state.operations.len() + usize::from(state.pending_open.is_some()),
        )
    }

    pub fn interaction_identity(&self) -> Option<(String, InteractiveRegionId)> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.players.iter().next().and_then(|(instance, player)| {
            player.lease.interactive_regions.first().map(|region| {
                (instance.clone(), region.id.clone())
            })
        })
    }

    pub fn trigger_identity(&self) -> Option<(String, TriggerIdentity)> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.players.iter().next().and_then(|(instance, player)| {
            player.lease.interactive_triggers.first().map(|trigger| {
                (instance.clone(), trigger.id.clone())
            })
        })
    }

    pub fn media_identity(&self, slide_number: u32) -> Option<(String, MediaIdentity)> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        state.players.iter().next().and_then(|(instance, player)| {
            player
                .lease
                .embedded_media
                .iter()
                .find(|media| media.id.slide_number == slide_number)
                .map(|media| (instance.clone(), media.id.clone()))
        })
    }

    pub fn last_observation(&self) -> Option<OoxmlPlayerObservation> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .last_observation
            .clone()
    }

    pub(crate) fn record_probe_regions(&self, request: &OoxmlProbeRegionsRequest) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        for region in &request.regions {
            let Some(identity) = region.media.as_ref() else { continue };
            let known = state.players.values().any(|player| {
                player.lease.material_sha256.eq_ignore_ascii_case(&identity.presentation_sha256)
                    && player.lease.embedded_media.iter().any(|media| media.id == *identity)
            });
            if !known {
                continue;
            }
            let Some(observation) = parse_media_probe(&region.target) else { continue };
            if let Some(existing) = state.probe_media.iter_mut().find(|(media, _)| media == identity) {
                existing.1 = observation;
            } else {
                state.probe_media.push((identity.clone(), observation));
            }
        }
    }

    pub fn last_media_probe(&self, identity: &MediaIdentity) -> Option<OoxmlMediaProbe> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .probe_media
            .iter()
            .find(|(media, _)| media == identity)
            .map(|(_, observation)| observation.clone())
    }

    pub(crate) fn validate_player_request(&self, request: &OoxmlPlayerRequest) -> ApiResult<()> {
        validate_version(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            self.handle.instance_id(),
        )?;
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        validate_player_in_state(&state, &request.player_instance)
    }
}

fn parse_media_probe(target: &str) -> Option<OoxmlMediaProbe> {
    let mut observation = OoxmlMediaProbe::default();
    let mut playing = None;
    for part in target.split(':') {
        if let Some(value) = part.strip_prefix("playing=") {
            playing = Some(value == "true");
        } else if let Some(value) = part.strip_prefix("position_ms=") {
            observation.position_ms = value.parse().ok();
        } else if let Some(value) = part.strip_prefix("duration_ms=") {
            observation.duration_ms = value.parse().ok();
        } else if let Some(value) = part.strip_prefix("muted=") {
            observation.muted = Some(value == "true");
        }
    }
    observation.playing = playing?;
    Some(observation)
}

fn validate_player_in_state(state: &State, player_instance: &str) -> ApiResult<()> {
    if !state.players.contains_key(player_instance) {
        return Err(ApiError::stale("OOXML player instance не зарегистрирован"));
    }
    Ok(())
}

fn apply_close(state: &mut State, id: u64, generation: u64) -> Result<(), String> {
    if let Some(intent) = state.pending_close.as_mut() {
        if intent.generation != generation {
            return Err("прежний OOXML Close ещё ожидает доставки terminal results".into());
        }
        if intent.waiters.contains(&id) {
            return Ok(());
        }
        if intent.waiters.len() >= MAX_OPERATIONS {
            return Err(format!("OOXML Close waiters заполнены ({MAX_OPERATIONS})"));
        }
        intent.waiters.push_back(id);
        promote_close_intent(state);
        return Ok(());
    }
    let active = state.leases.contains_key(&generation);
    if !active && !state.retired.contains_key(&generation) {
        return Err("OOXML Close относится к неизвестному resource".into());
    }
    let lease = state.leases.get(&generation).cloned();
    let open_never_claimed = state.players.is_empty()
        && state.operations.iter().any(|pending| {
            pending.operation.engine_generation.to_u64() == generation
                && pending.operation.action == OoxmlPlayerAction::Open
                && pending.claimed_by.is_none()
        });
    let cancelled: VecDeque<u64> = state
        .operations
        .iter()
        .filter(|pending| {
            pending.operation.engine_generation.to_u64() == generation
                && pending.operation.action != OoxmlPlayerAction::Close
        })
        .map(|pending| pending.operation.effect_id.to_u64())
        .collect();
    state.outbound.discard_stale_normal_observations(generation);
    state.operations.retain(|pending| {
        pending.operation.engine_generation.to_u64() != generation
    });
    if let Some(error) = state.cleanup_unconfirmed.get(&generation).cloned() {
        state.pending_close = Some(CloseIntent {
            generation,
            cancelled,
            waiters: VecDeque::from([id]),
            physical_effect_id: None,
            terminal: Some(CloseTerminal {
                status: EffectStatus::Failed,
                error: Some(format!("OOXML resource release не подтверждён: {error}")),
                observation: None,
            }),
        });
        promote_close_intent(state);
        return Ok(());
    }
    let viewer_closed = open_never_claimed
        || (state.detached.remove(&generation)
            && lease.as_ref().is_some_and(|lease| {
                !state.players.values().any(|player| {
                    player.lease.generation == lease.generation
                })
            }));
    let physical_effect_id = if viewer_closed {
        // Отметка detached выставляется только по явному cleanup Released.
        // Close после такого detach не требует повторного frontend player.
        retire_lease(state, generation);
        None
    } else {
        lease.map(|lease| {
            state.operations.push_back(PendingOperation {
                operation: operation_from_lease(&id, OoxmlPlayerAction::Close, &lease, None, None, 0),
                claimed_by: None,
            });
            id
        })
    };
    state.pending_close = Some(CloseIntent {
        generation,
        cancelled,
        waiters: VecDeque::from([id]),
        physical_effect_id,
        terminal: None,
    });
    promote_close_intent(state);
    Ok(())
}

fn promote_close_intent(state: &mut State) {
    loop {
        if !state.outbound.can_push(1, OutboundPriority::Critical) {
            return;
        }
        let Some(intent) = state.pending_close.as_mut() else {
            return;
        };
        let command = if let Some(id) = intent.cancelled.pop_front() {
            result_command(
                id,
                intent.generation,
                EffectStatus::Cancelled,
                Some("операция отменена закрытием OOXML player".into()),
            )
        } else if let Some(terminal) = intent.terminal.as_mut() {
            if let Some(observation) = terminal.observation.take() {
                AppCommand::Show(ShowCommand::LocalEngine(observation))
            } else if let Some(id) = intent.waiters.pop_front() {
                result_command(
                    id,
                    intent.generation,
                    terminal.status,
                    terminal.error.clone(),
                )
            } else {
                state.pending_close = None;
                return;
            }
        } else if intent.physical_effect_id.is_none() {
            if let Some(id) = intent.waiters.pop_front() {
                result_command(id, intent.generation, EffectStatus::Completed, None)
            } else {
                state.pending_close = None;
                return;
            }
        } else {
            return;
        };
        state
            .outbound
            .extend(vec![command], OutboundPriority::Critical)
            .expect("close capacity checked");
    }
}

fn detach_player(
    state: &mut State,
    request: &OoxmlPlayerRequest,
    current_authority: u64,
    cleanup: Option<presentator_api::OoxmlPlayerCleanup>,
) -> ApiResult<()> {
    let player_instance = request.player_instance.as_str();
    let generation = state.players.get(player_instance).map(|player| player.lease.generation);
    let close = generation.and_then(|generation| {
        let pending_close = state.pending_close.as_ref().filter(|intent| {
            intent.generation == generation && intent.terminal.is_none()
        })?;
        let effect_id = pending_close.physical_effect_id?;
        state.operations.iter().position(|pending| {
            pending.operation.action == OoxmlPlayerAction::Close
                && pending.operation.effect_id.to_u64() == effect_id
        })
    });
    if let Some(index) = close.filter(|_| cleanup.is_some()) {
        let operation = state.operations[index].operation.clone();
        let material_id = operation
            .material_id
            .ok_or_else(|| ApiError::invalid("OOXML Close без MaterialId"))?;
        let previous_claim = state.operations[index].claimed_by.clone();
        state.operations[index].claimed_by = Some(player_instance.to_string());
        let (phase, outcome, error) = match &cleanup {
            Some(presentator_api::OoxmlPlayerCleanup::Released) => (
                OoxmlPlayerPhase::Closed,
                OoxmlOperationOutcome::Completed,
                None,
            ),
            Some(presentator_api::OoxmlPlayerCleanup::Failed { error }) => (
                OoxmlPlayerPhase::Failed,
                OoxmlOperationOutcome::Failed,
                Some(bounded_cleanup_error(error)),
            ),
            None => unreachable!("close filtered by cleanup evidence"),
        };
        let observation = OoxmlPlayerObservation {
            api_version: request.api_version,
            runtime_instance_id: request.runtime_instance_id.clone(),
            player_instance: player_instance.to_string(),
            material_id,
            material_sha256: operation.material_sha256.clone(),
            engine_generation: operation.engine_generation.clone(),
            group_id: operation.group_id,
            authority_epoch: operation.authority_epoch,
            effect_id: Some(operation.effect_id.clone()),
            operation_outcome: Some(outcome),
            phase,
            observed_slide: None,
            total_slides: None,
            observed_step: None,
            step_count: None,
            animation_running: None,
            navigation: None,
            trigger: None,
            media: None,
            error,
        };
        if let Err(error) = accept_observation(state, observation, current_authority) {
            if let Some(pending) = state.operations.get_mut(index) {
                pending.claimed_by = previous_claim;
            }
            return Err(error);
        }
        presentator_diagnostics::jlog!(
            "[TauriOoxml] LIFECYCLE_DETACH_CLOSE player={} effect={} generation={} outcome={:?}",
            player_instance,
            operation.effect_id,
            operation.engine_generation,
            outcome
        );
    }
    if let Some(generation) = generation.filter(|generation| state.leases.contains_key(generation)) {
        match &cleanup {
            Some(presentator_api::OoxmlPlayerCleanup::Released) => {
                state.cleanup_unconfirmed.remove(&generation);
                state.detached.insert(generation);
                while state.detached.len() > 128 {
                    if let Some(oldest) = state.detached.iter().next().copied() {
                        state.detached.remove(&oldest);
                    }
                }
            }
            Some(presentator_api::OoxmlPlayerCleanup::Failed { error }) => {
                state.detached.remove(&generation);
                state
                    .cleanup_unconfirmed
                    .insert(generation, bounded_cleanup_error(error));
                while state.cleanup_unconfirmed.len() > 128 {
                    if let Some(oldest) = state.cleanup_unconfirmed.keys().next().copied() {
                        state.cleanup_unconfirmed.remove(&oldest);
                    }
                }
            }
            None => {
                state.detached.remove(&generation);
            }
        }
    }
    handoff_operations(state, None)?;
    state.players.remove(player_instance);
    Ok(())
}

fn bounded_cleanup_error(error: &str) -> String {
    let mut bounded = error.to_string();
    if bounded.len() > 2048 {
        let mut boundary = 2048;
        while !bounded.is_char_boundary(boundary) {
            boundary -= 1;
        }
        bounded.truncate(boundary);
    }
    bounded
}

fn accept_observation(
    state: &mut State,
    observation: OoxmlPlayerObservation,
    current_authority: u64,
) -> ApiResult<()> {
    let player = state
        .players
        .get(&observation.player_instance)
        .cloned()
        .ok_or_else(|| ApiError::stale("OOXML player instance уже заменён"))?;
    if player.lease.material_id != observation.material_id.to_u64()
        || player.lease.generation != observation.engine_generation.to_u64()
        || player.lease.group_id != observation.group_id.to_u64()
        || !player
            .lease
            .material_sha256
            .eq_ignore_ascii_case(&observation.material_sha256)
    {
        return Err(ApiError::stale(
            "OOXML observation identity не совпадает с player",
        ));
    }
    let operation = match observation.effect_id {
        Some(ref id) => {
            let outcome = observation
                .operation_outcome
                .ok_or_else(|| ApiError::invalid("OOXML operation observation без результата"))?;
            let index = state
                .operations
                .iter()
                .position(|pending| pending.operation.effect_id.to_u64() == id.to_u64())
                .ok_or_else(|| ApiError::stale("OOXML operation уже завершена или отменена"))?;
            let pending = &state.operations[index];
            if pending.claimed_by.as_deref() != Some(observation.player_instance.as_str()) {
                return Err(ApiError::new(
                    ApiErrorCode::AccessDenied,
                    "OOXML operation принадлежит другому player",
                ));
            }
            let operation = pending.operation.clone();
            let expected_group = if operation.action == OoxmlPlayerAction::Rebind {
                operation
                    .from_group_id
                    .as_ref()
                    .unwrap_or(&operation.group_id)
            } else {
                &operation.group_id
            };
            if operation.engine_generation != observation.engine_generation
                || expected_group != &observation.group_id
                || operation.material_id.as_ref() != Some(&observation.material_id)
                || !operation
                    .material_sha256
                    .eq_ignore_ascii_case(&observation.material_sha256)
            {
                return Err(ApiError::stale("OOXML operation identity не совпадает"));
            }
            if observation.phase == OoxmlPlayerPhase::Closed
                && (operation.action != OoxmlPlayerAction::Close
                    || outcome != OoxmlOperationOutcome::Completed)
            {
                return Err(ApiError::invalid(
                    "OOXML Closed требует Close Completed с совпадающим EffectId",
                ));
            }
            validate_operation_completion(&operation, outcome, &observation)?;
            Some((operation, outcome, index))
        }
        None => {
            if observation.operation_outcome.is_some() {
                return Err(ApiError::invalid("OOXML outcome без EffectId"));
            }
            if observation.phase == OoxmlPlayerPhase::Closed {
                return Err(ApiError::invalid(
                    "OOXML Closed без EffectId не подтверждает освобождение player",
                ));
            }
            None
        }
    };

    // Close освобождает уже выданный resource и не меняет позицию. Revoke после
    // его dispatch не должен мешать подтверждению; все остальные observations
    // по-прежнему требуют актуальной authority.
    if observation.authority_epoch.to_u64() != current_authority
        && !operation.as_ref().is_some_and(|(operation, _, _)| {
            operation.action == OoxmlPlayerAction::Close
                && operation.authority_epoch == observation.authority_epoch
        })
    {
        return Err(ApiError::stale(
            "OOXML observation относится к прежней authority epoch",
        ));
    }

    if observation.phase == OoxmlPlayerPhase::Closed || observation.error.is_some() {
        presentator_diagnostics::jlog!(
            "[TauriOoxml] LIFECYCLE_OBSERVATION phase={:?} player={} effect={:?} generation={} group={} outcome={:?} error={:?} leases={} players={} operations={} outbound={}",
            observation.phase,
            observation.player_instance,
            observation.effect_id,
            observation.engine_generation,
            observation.group_id,
            observation.operation_outcome,
            observation.error,
            state.leases.len(),
            state.players.len(),
            state.operations.len(),
            state.outbound.len()
        );
    }
    let phase = match observation.phase {
        OoxmlPlayerPhase::Loading => PlaybackPhase::Opening,
        OoxmlPlayerPhase::Ready | OoxmlPlayerPhase::Playing => PlaybackPhase::Active,
        OoxmlPlayerPhase::Closing => PlaybackPhase::Closing,
        OoxmlPlayerPhase::Closed => PlaybackPhase::Idle,
        OoxmlPlayerPhase::Failed => PlaybackPhase::Failed,
    };
    if let Some((operation, outcome, index)) = operation.as_ref() {
        if operation.action == OoxmlPlayerAction::Close {
            let generation = operation.engine_generation.to_u64();
            let expected = state.pending_close.as_ref().is_some_and(|intent| {
                intent.generation == generation
                    && intent.physical_effect_id == Some(operation.effect_id.to_u64())
                    && intent.terminal.is_none()
            });
            if !expected {
                return Err(ApiError::stale("OOXML Close intent уже заменён или завершён"));
            }
            let status = match outcome {
                OoxmlOperationOutcome::Completed => EffectStatus::Completed,
                OoxmlOperationOutcome::Cancelled => EffectStatus::Cancelled,
                OoxmlOperationOutcome::Failed | OoxmlOperationOutcome::Busy => EffectStatus::Failed,
            };
            let error = observation.error.clone().or_else(|| {
                (*outcome == OoxmlOperationOutcome::Busy).then(|| "OOXML player busy".into())
            });
            state.operations.remove(*index);
            state.outbound.discard_stale_normal_observations(generation);
            if *outcome == OoxmlOperationOutcome::Completed {
                retire_lease(state, generation);
                state
                    .players
                    .retain(|_, player| player.lease.generation != generation);
            }
            if let Some(intent) = state.pending_close.as_mut() {
                intent.terminal = Some(CloseTerminal {
                    status,
                    error,
                    observation: Some(LocalEngineObservation {
                        group_id: observation.group_id.to_u64(),
                        material_sha256: observation.material_sha256.to_ascii_lowercase(),
                        generation: EngineGeneration(generation),
                        kind: EngineKind::OoxmlPowerPoint,
                        phase,
                        position: None,
                        video: None,
                        authority_epoch: observation.authority_epoch.to_u64(),
                    }),
                });
            }
            state.last_observation = Some(observation);
            promote_close_intent(state);
            return Ok(());
        }
    }
    let position = (phase == PlaybackPhase::Active).then(|| PlaybackPosition {
        slide: observation.observed_slide,
        click: observation.observed_step,
        click_count: observation.step_count,
    });
    let priority = if operation
        .as_ref()
        .is_some_and(|(operation, _, _)| operation.action == OoxmlPlayerAction::Close)
    {
        OutboundPriority::Critical
    } else {
        OutboundPriority::Normal
    };
    let mut commands = vec![AppCommand::Show(ShowCommand::LocalEngine(
        LocalEngineObservation {
            group_id: observation.group_id.to_u64(),
            material_sha256: observation.material_sha256.to_ascii_lowercase(),
            generation: EngineGeneration(observation.engine_generation.to_u64()),
            kind: EngineKind::OoxmlPowerPoint,
            phase,
            position,
            video: None,
            authority_epoch: observation.authority_epoch.to_u64(),
        },
    ))];
    if let Some((operation, _, _)) = &operation {
        let action = match operation.action {
            OoxmlPlayerAction::Next => Some(PlaybackNavAction::Next),
            OoxmlPlayerAction::Previous => Some(PlaybackNavAction::Previous),
            OoxmlPlayerAction::GoToSlide => {
                let slide = operation.target_slide.unwrap_or(0);
                Some(if operation.suppress_auto_media {
                    PlaybackNavAction::GoToLastViewed(slide)
                } else {
                    PlaybackNavAction::GoTo(slide)
                })
            },
            OoxmlPlayerAction::ActivateTrigger => Some(PlaybackNavAction::ActivateTrigger),
            OoxmlPlayerAction::MediaControl => operation.media_control.map(|control| {
                PlaybackNavAction::MediaControl(presentator_fleet::protocol::MediaControl::from(control))
            }),
            _ => None,
        };
        if let (Some(action), Some(navigation)) = (action, observation.navigation) {
            commands.push(AppCommand::Show(ShowCommand::LocalNavigationOutcome(
                LocalNavigationOutcome {
                    effect_id: operation.effect_id.to_u64(),
                    engine_generation: operation.engine_generation.to_u64(),
                    group_id: observation.group_id.to_u64(),
                    material_sha256: observation.material_sha256.to_ascii_lowercase(),
                    authority_epoch: observation.authority_epoch.to_u64(),
                    action,
                    observation: navigation,
                },
            )));
        }
    }
    if let Some((operation, outcome, _)) = &operation {
        let status = match outcome {
            OoxmlOperationOutcome::Completed => EffectStatus::Completed,
            OoxmlOperationOutcome::Cancelled => EffectStatus::Cancelled,
            OoxmlOperationOutcome::Failed | OoxmlOperationOutcome::Busy => EffectStatus::Failed,
        };
        let error = observation.error.clone().or_else(|| {
            (*outcome == OoxmlOperationOutcome::Busy).then(|| "OOXML player busy".into())
        });
        commands.push(result_command(
            operation.effect_id.to_u64(),
            operation.engine_generation.to_u64(),
            status,
            error,
        ));
    }
    state
        .outbound
        .extend(commands, priority)
        .map_err(|_| ApiError::busy("OOXML observation queue заполнена"))?;
    if let Some((_, _, index)) = &operation {
        state.operations.remove(*index);
    }
    if let Some((operation, outcome, _)) = operation {
        let generation = operation.engine_generation.to_u64();
        if outcome == OoxmlOperationOutcome::Completed {
            match operation.action {
                OoxmlPlayerAction::Close => {
                    retire_lease(state, generation);
                    state
                        .players
                        .retain(|_, player| player.lease.generation != generation);
                }
                OoxmlPlayerAction::Rebind => {
                    if let Some(lease) = state.leases.get_mut(&generation) {
                        lease.group_id = operation.group_id.to_u64();
                        lease.standalone = operation.standalone.unwrap_or(false);
                    }
                    if let Some(player) = state.players.get_mut(&observation.player_instance) {
                        player.lease.group_id = operation.group_id.to_u64();
                        player.lease.standalone = operation.standalone.unwrap_or(false);
                    }
                }
                _ => {}
            }
        }
    }
    if phase == PlaybackPhase::Active {
        if let Some(slide) = observation.observed_slide.filter(|slide| *slide > 0) {
            if let Some(player) = state.players.get_mut(&observation.player_instance) {
                if player.current_slide != slide {
                    player.last_viewed_slide = Some(player.current_slide);
                    player.current_slide = slide;
                }
            }
        }
    }
    state.last_observation = Some(observation);
    Ok(())
}

fn resolve_hyperlink_slide(player: &Player, target: &HyperlinkTarget) -> Option<u32> {
    match target {
        HyperlinkTarget::Slide { slide_number, .. } => Some(*slide_number),
        HyperlinkTarget::FirstSlide => player
            .lease
            .slides
            .iter()
            .find(|slide| !slide.hidden)
            .map(|slide| slide.number),
        HyperlinkTarget::LastSlide => player
            .lease
            .slides
            .iter()
            .rev()
            .find(|slide| !slide.hidden)
            .map(|slide| slide.number),
        HyperlinkTarget::NextSlide => player
            .lease
            .slides
            .iter()
            .find(|slide| !slide.hidden && slide.number > player.current_slide)
            .map(|slide| slide.number),
        HyperlinkTarget::PreviousSlide => player
            .lease
            .slides
            .iter()
            .rev()
            .find(|slide| slide.number < player.current_slide)
            .map(|slide| slide.number),
        HyperlinkTarget::LastViewedSlide => player.last_viewed_slide,
        HyperlinkTarget::External { .. } | HyperlinkTarget::Unsupported => None,
    }
}

pub(crate) fn analyze_interactive_metadata(
    source: &std::path::Path,
    material_sha256: &str,
) -> Result<(Vec<SlideIdentity>, Vec<InteractiveRegion>, Vec<InteractiveTrigger>, Vec<EmbeddedMedia>), String> {
    let started = std::time::Instant::now();
    match presentator_pptx::analyze_pptx(source) {
        Ok(mut analysis) => {
            for region in &mut analysis.interactive_regions {
                region.id.bind_material(material_sha256);
            }
            for trigger in &mut analysis.interactive_triggers {
                trigger.id.bind_material(material_sha256);
            }
            for media in &mut analysis.embedded_media {
                media.id.bind_material(material_sha256);
            }
            presentator_diagnostics::jlog!(
                "[TauriOoxml] INTERACTIVE_ANALYSIS slides={} regions={} triggers={} media={} elapsed_us={}",
                analysis.slides.len(),
                analysis.interactive_regions.len(),
                analysis.interactive_triggers.len(),
                analysis.embedded_media.len(),
                started.elapsed().as_micros()
            );
            Ok((
                analysis.slides,
                analysis.interactive_regions,
                analysis.interactive_triggers,
                analysis.embedded_media,
            ))
        }
        Err(error) => {
            presentator_diagnostics::jlog!(
                "[TauriOoxml] HYPERLINK_ANALYSIS_UNAVAILABLE elapsed_us={} error={error}",
                started.elapsed().as_micros()
            );
            Err(format!("PSE interactive analysis: {error}"))
        }
    }
}

fn flush_outbound(
    state: &Mutex<State>,
    mut submit: impl FnMut(AppCommand) -> Result<(), AppCommand>,
) {
    for _ in 0..MAX_OUTBOUND {
        let mut state = state.lock().unwrap_or_else(|error| error.into_inner());
        promote_close_intent(&mut state);
        let Some((command, priority)) = state.outbound.pop_front() else {
            break;
        };
        // Submission is nonblocking; keeping the lock reserves the slot needed
        // to requeue this command if Runtime is busy.
        if let Err(command) = submit(command) {
            state.outbound.push_front(command, priority);
            break;
        }
    }
}

fn retire_lease(state: &mut State, generation: u64) {
    if let Some(lease) = state.leases.remove(&generation) {
        state.cleanup_unconfirmed.remove(&generation);
        state.detached.remove(&generation);
        state.retired.insert(generation, lease);
        while state.retired.len() > 128 {
            if let Some(oldest) = state.retired.keys().next().copied() {
                state.retired.remove(&oldest);
            }
        }
    }
}

fn operation_from_lease(
    id: &u64,
    action: OoxmlPlayerAction,
    lease: &Lease,
    target_slide: Option<u32>,
    target_click: Option<i32>,
    authority_epoch: u64,
) -> OoxmlPlayerOperation {
    OoxmlPlayerOperation {
        effect_id: (*id).into(),
        authority_epoch: authority_epoch.into(),
        action,
        engine_generation: lease.generation.into(),
        group_id: lease.group_id.into(),
        show_id: 0.into(),
        from_group_id: None,
        material_id: Some(lease.material_id.into()),
        material_sha256: lease.material_sha256.clone(),
        target_slide,
        target_click,
        suppress_auto_media: false,
        trigger: None,
        media: None,
        media_control: None,
        standalone: Some(lease.standalone),
    }
}

fn claim_operations(state: &mut State, player_instance: &str) -> Vec<OoxmlPlayerOperation> {
    let mut result = Vec::new();
    for pending in &mut state.operations {
        if pending.claimed_by.is_none() {
            if pending.operation.action.replay_on_player_change() {
                presentator_diagnostics::jlog!(
                    "[TauriOoxml] LIFECYCLE_CLAIM player={player_instance} action={:?} effect={} generation={}",
                    pending.operation.action,
                    pending.operation.effect_id,
                    pending.operation.engine_generation
                );
            }
            pending.claimed_by = Some(player_instance.to_string());
            result.push(pending.operation.clone());
        }
    }
    result
}

fn handoff_operations(state: &mut State, new_player: Option<&str>) -> ApiResult<Vec<OoxmlPlayerOperation>> {
    let failures: Vec<AppCommand> = state
        .operations
        .iter()
        .filter(|pending| {
            pending.claimed_by.is_some() && !pending.operation.action.replay_on_player_change()
        })
        .map(|pending| {
            result_command(
                pending.operation.effect_id.to_u64(),
                pending.operation.engine_generation.to_u64(),
                EffectStatus::Unconfirmed,
                Some("результат прежнего player не подтверждён; одноразовая операция не повторяется".into()),
            )
        })
        .collect();
    state
        .outbound
        .extend(failures, OutboundPriority::Critical)
        .map_err(|_| ApiError::busy("OOXML terminal queue заполнена"))?;
    let mut index = 0;
    while index < state.operations.len() {
        let claimed = state.operations[index].claimed_by.is_some();
        if claimed && !state.operations[index].operation.action.replay_on_player_change() {
            state.operations.remove(index);
        } else {
            if claimed {
                state.operations[index].claimed_by = None;
            }
            index += 1;
        }
    }
    Ok(new_player.map_or_else(Vec::new, |player| claim_operations(state, player)))
}

fn result_command(
    id: u64,
    generation: u64,
    status: EffectStatus,
    error: Option<String>,
) -> AppCommand {
    AppCommand::Show(ShowCommand::EffectResult(PlatformEffectResult {
        id,
        generation,
        status,
        error,
    }))
}

fn validate_operation_completion(
    operation: &OoxmlPlayerOperation,
    outcome: OoxmlOperationOutcome,
    observation: &OoxmlPlayerObservation,
) -> ApiResult<()> {
    if outcome != OoxmlOperationOutcome::Completed {
        return Ok(());
    }
    match operation.action {
        OoxmlPlayerAction::Open
            if !matches!(
                observation.phase,
                OoxmlPlayerPhase::Ready | OoxmlPlayerPhase::Playing
            ) || observation.observed_slide.is_none() =>
        {
            Err(ApiError::invalid(
                "OOXML Open Completed требует фактически отображённый слайд",
            ))
        }
        OoxmlPlayerAction::Close if observation.phase != OoxmlPlayerPhase::Closed => {
            Err(ApiError::invalid(
                "OOXML Close Completed требует подтверждённое освобождение player",
            ))
        }
        OoxmlPlayerAction::Next
        | OoxmlPlayerAction::Previous
        | OoxmlPlayerAction::GoToSlide
            if !matches!(
                observation.phase,
                OoxmlPlayerPhase::Ready | OoxmlPlayerPhase::Playing
            ) || observation.observed_slide.is_none()
                || observation.navigation.is_none() =>
        {
            Err(ApiError::invalid(
                "OOXML navigation Completed требует фактическую позицию и semantic outcome",
            ))
        }
        OoxmlPlayerAction::Next
        | OoxmlPlayerAction::Previous
        | OoxmlPlayerAction::GoToSlide => {
            let navigation = observation.navigation.as_ref().expect("checked above");
            if navigation.after.slide != observation.observed_slide
                || navigation.after.step != observation.observed_step
                || navigation.after.step_count != observation.step_count
                || navigation.after.animation_running != observation.animation_running
            {
                return Err(ApiError::invalid(
                    "OOXML semantic after-state не совпадает с фактическим observation",
                ));
            }
            Ok(())
        }
        OoxmlPlayerAction::ActivateTrigger => {
            let Some(navigation) = observation.navigation else {
                return Err(ApiError::invalid("trigger Completed требует semantic outcome"));
            };
            if observation.trigger != operation.trigger
                || observation.observed_slide != operation.trigger.as_ref().map(|trigger| trigger.slide_number)
                || !matches!(
                    navigation.outcome,
                    presentator_engine_api::NavigationOutcome::TriggerStarted
                        | presentator_engine_api::NavigationOutcome::Held
                        | presentator_engine_api::NavigationOutcome::Unsupported
                )
            {
                return Err(ApiError::invalid("trigger outcome не совпадает с operation identity"));
            }
            Ok(())
        }
        OoxmlPlayerAction::MediaControl => {
            let Some(media) = observation.media.as_ref() else {
                return Err(ApiError::invalid("media Completed требует фактическое media observation"));
            };
            let Some(navigation) = observation.navigation else {
                return Err(ApiError::invalid("media Completed требует semantic outcome"));
            };
            if Some(&media.media) != operation.media.as_ref()
                || Some(media.control) != operation.media_control
                || observation.observed_slide != operation.media.as_ref().map(|media| media.slide_number)
                || navigation.outcome != presentator_engine_api::NavigationOutcome::MediaActionApplied
            {
                return Err(ApiError::invalid("media outcome не совпадает с operation identity"));
            }
            match operation.media_control {
                Some(presentator_api::commands::MediaControlDto::Play)
                | Some(presentator_api::commands::MediaControlDto::Resume)
                | Some(presentator_api::commands::MediaControlDto::Restart)
                    if !media.playing =>
                {
                    return Err(ApiError::invalid("media Play Completed не подтверждает playing state"));
                }
                Some(presentator_api::commands::MediaControlDto::Pause)
                | Some(presentator_api::commands::MediaControlDto::Stop)
                    if media.playing =>
                {
                    return Err(ApiError::invalid("media Pause/Stop Completed не подтверждает stopped state"));
                }
                _ => {}
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_position(observation: &OoxmlPlayerObservation) -> ApiResult<()> {
    let closing = matches!(
        observation.phase,
        OoxmlPlayerPhase::Closing | OoxmlPlayerPhase::Closed
    );
    if !closing
        && (observation.observed_slide == Some(0)
        || observation.total_slides == Some(0)
        || observation.observed_step.is_some_and(|step| step < 0)
        || observation.step_count.is_some_and(|count| count < 0)
        || match (observation.observed_slide, observation.total_slides) {
            (Some(slide), Some(total)) => slide > total,
            _ => false,
        }
        || match (observation.observed_step, observation.step_count) {
            (Some(step), Some(count)) => step > count,
            _ => false,
        })
    {
        return Err(ApiError::invalid("некорректная OOXML позиция"));
    }
    if let Some(navigation) = observation.navigation {
        for position in [navigation.before, navigation.after] {
            if position.slide == Some(0)
                || position.step.is_some_and(|step| step < 0)
                || position.step_count.is_some_and(|count| count < 0)
                || match (position.slide, observation.total_slides) {
                    (Some(slide), Some(total)) => slide > total,
                    _ => false,
                }
                || match (position.step, position.step_count) {
                    (Some(step), Some(count)) => step > count,
                    _ => false,
                }
            {
                return Err(ApiError::invalid("некорректная OOXML semantic позиция"));
            }
        }
    }
    Ok(())
}

fn validate_sha(sha: &str) -> ApiResult<()> {
    if sha.len() != 64 || !sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ApiError::invalid("некорректный SHA-256 OOXML материала"));
    }
    Ok(())
}

fn validate_version(api_version: u32, actual: u64, expected: u64) -> ApiResult<()> {
    if api_version != presentator_api::APPLICATION_API_VERSION {
        return Err(ApiError::new(
            ApiErrorCode::InvalidVersion,
            "OOXML player API version",
        ));
    }
    if actual != expected {
        return Err(ApiError::stale("OOXML player относится к прежнему Runtime"));
    }
    Ok(())
}

#[cfg(windows)]
fn open_http_link(target: &str) -> ApiResult<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: isize,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_command: i32,
        ) -> isize;
    }

    if !valid_http_target(target) {
        return Err(ApiError::unsupported("разрешены только явные HTTP/HTTPS ссылки"));
    }
    let target = std::ffi::OsStr::new(target)
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let open = std::ffi::OsStr::new("open")
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        ShellExecuteW(0, open.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), 1)
    };
    if result <= 32 {
        return Err(ApiError::new(
            ApiErrorCode::InternalError,
            format!("Windows не открыл HTTP/HTTPS ссылку (ShellExecuteW={result})"),
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
fn open_http_link(_target: &str) -> ApiResult<()> {
    Err(ApiError::unsupported("HTTP/HTTPS route доступен только на Windows"))
}

fn valid_http_target(target: &str) -> bool {
    if target.is_empty()
        || target.len() > 2048
        || target.chars().any(|character| character.is_control() || character.is_whitespace())
    {
        return false;
    }
    let Some((scheme, remainder)) = target.split_once("://") else {
        return false;
    };
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https") {
        return false;
    }
    let authority = remainder
        .split(|character| matches!(character, '/' | '?' | '#'))
        .next()
        .unwrap_or_default();
    !authority.is_empty() && !authority.contains('\\')
}

fn ooxml_extension(path: &std::path::Path) -> bool {
    path.extension()
        .map(|extension| {
            matches!(
                extension.to_string_lossy().to_ascii_lowercase().as_str(),
                "pptx" | "ppsx"
            )
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GENERATION: u64 = 7;
    const PLAYER: &str = "player-1";
    const CLOSE_ID: u64 = 100;

    fn lease() -> Lease {
        Lease {
            material_id: 13,
            material_sha256: "a".repeat(64),
            generation: GENERATION,
            group_id: 11,
            show_id: 0,
            standalone: true,
            slides: vec![
                SlideIdentity { id: 256, number: 1, hidden: false },
                SlideIdentity { id: 257, number: 2, hidden: false },
            ],
            interactive_regions: Vec::new(),
            interactive_triggers: Vec::new(),
            embedded_media: Vec::new(),
        }
    }

    fn state_with_player() -> State {
        let lease = lease();
        let mut state = State::default();
        state.leases.insert(GENERATION, lease.clone());
        state.players.insert(PLAYER.into(), Player {
            lease,
            current_slide: 1,
            last_viewed_slide: None,
            interactions: VecDeque::new(),
            trigger_interactions: VecDeque::new(),
            media_interactions: VecDeque::new(),
        });
        state
    }

    fn add_navigation(state: &mut State, count: usize) {
        for index in 0..count {
            let action = match index % 3 {
                0 => OoxmlPlayerAction::Next,
                1 => OoxmlPlayerAction::Previous,
                _ => OoxmlPlayerAction::GoToSlide,
            };
            state.operations.push_back(PendingOperation {
                operation: operation_from_lease(&(index as u64 + 1), action, &lease(), None, None, 3),
                claimed_by: None,
            });
        }
    }

    fn observation(
        effect_id: Option<u64>,
        phase: OoxmlPlayerPhase,
        outcome: Option<OoxmlOperationOutcome>,
    ) -> OoxmlPlayerObservation {
        OoxmlPlayerObservation {
            api_version: presentator_api::APPLICATION_API_VERSION,
            runtime_instance_id: 1.into(),
            player_instance: PLAYER.into(),
            material_id: 13.into(),
            material_sha256: "a".repeat(64),
            engine_generation: GENERATION.into(),
            group_id: 11.into(),
            authority_epoch: 3.into(),
            effect_id: effect_id.map(Into::into),
            operation_outcome: outcome,
            phase,
            observed_slide: Some(1),
            total_slides: Some(2),
            observed_step: Some(0),
            step_count: Some(1),
            animation_running: Some(false),
            navigation: None,
            trigger: None,
            media: None,
            error: None,
        }
    }

    fn close_observation() -> OoxmlPlayerObservation {
        observation(
            Some(CLOSE_ID),
            OoxmlPlayerPhase::Closed,
            Some(OoxmlOperationOutcome::Completed),
        )
    }

    fn claim_close(state: &mut State) {
        let operations = claim_operations(state, PLAYER);
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].action, OoxmlPlayerAction::Close);
        assert_eq!(operations[0].effect_id.to_u64(), CLOSE_ID);
    }

    fn results(state: &State) -> Vec<(u64, u64, EffectStatus)> {
        state
            .outbound
            .critical
            .iter()
            .chain(state.outbound.normal.iter())
            .filter_map(|command| match command {
                AppCommand::Show(ShowCommand::EffectResult(result)) => {
                    Some((result.id, result.generation, result.status))
                }
                _ => None,
            })
            .collect()
    }

    fn command_id(command: &AppCommand) -> u64 {
        match command {
            AppCommand::Show(ShowCommand::EffectResult(result)) => result.id,
            _ => 0,
        }
    }

    fn fill_normal(state: &mut State, count: usize) {
        let commands = (0..count)
            .map(|index| {
                result_command(
                    10_000 + index as u64,
                    GENERATION,
                    EffectStatus::Completed,
                    None,
                )
            })
            .collect();
        state
            .outbound
            .extend(commands, OutboundPriority::Normal)
            .unwrap();
    }

    fn player_request() -> OoxmlPlayerRequest {
        OoxmlPlayerRequest {
            api_version: presentator_api::APPLICATION_API_VERSION,
            runtime_instance_id: 1.into(),
            player_instance: PLAYER.into(),
        }
    }

    #[test]
    fn handoff_replays_open_but_not_claimed_one_shot() {
        let mut state = state_with_player();
        state.operations.push_back(PendingOperation {
            operation: operation_from_lease(&90, OoxmlPlayerAction::Open, &lease(), None, None, 3),
            claimed_by: None,
        });
        assert_eq!(claim_operations(&mut state, PLAYER).len(), 1);
        add_navigation(&mut state, 1);
        assert_eq!(claim_operations(&mut state, PLAYER).len(), 1);
        let operations = handoff_operations(&mut state, Some("player-2")).unwrap();
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].action, OoxmlPlayerAction::Open);
        assert_eq!(results(&state), vec![(1, GENERATION, EffectStatus::Unconfirmed)]);
        assert!(state.operations.iter().all(|pending| pending.operation.action != OoxmlPlayerAction::Next));
    }

    #[test]
    fn stale_detach_cannot_remove_replacement_player() {
        let mut state = state_with_player();
        let replacement = lease();
        state.players.clear();
        state.players.insert("player-2".into(), Player {
            lease: replacement,
            current_slide: 1,
            last_viewed_slide: None,
            interactions: VecDeque::new(),
            trigger_interactions: VecDeque::new(),
            media_interactions: VecDeque::new(),
        });
        assert!(validate_player_in_state(&state, PLAYER).is_err());
        assert!(state.players.contains_key("player-2"));
    }

    #[test]
    fn detach_after_viewer_close_completes_unclaimed_pending_close() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        state.operations[0].operation.authority_epoch = 9.into();

        detach_player(
            &mut state,
            &player_request(),
            12,
            Some(presentator_api::OoxmlPlayerCleanup::Released),
        )
        .unwrap();

        assert!(state.leases.is_empty());
        assert!(state.players.is_empty());
        assert!(state.operations.is_empty());
        assert!(state.pending_close.is_none());
        assert_eq!(results(&state), vec![(CLOSE_ID, GENERATION, EffectStatus::Completed)]);
        assert!(state.outbound.critical.iter().any(|command| matches!(
            command,
            AppCommand::Show(ShowCommand::LocalEngine(observation))
                if observation.phase == PlaybackPhase::Idle
                    && observation.generation == EngineGeneration(GENERATION)
        )));
    }

    #[test]
    fn ordinary_detach_preserves_lease_for_reattach() {
        let mut state = state_with_player();

        detach_player(&mut state, &player_request(), 3, None).unwrap();

        assert!(state.players.is_empty());
        assert_eq!(state.leases.len(), 1);
        assert!(state.pending_close.is_none());
        assert!(results(&state).is_empty());
    }

    #[test]
    fn close_after_viewer_detach_completes_without_requiring_a_player() {
        let mut state = state_with_player();
        detach_player(
            &mut state,
            &player_request(),
            3,
            Some(presentator_api::OoxmlPlayerCleanup::Released),
        )
        .unwrap();
        assert!(state.detached.contains(&GENERATION));

        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();

        assert!(state.leases.is_empty());
        assert!(state.players.is_empty());
        assert!(state.operations.is_empty());
        assert!(state.pending_close.is_none());
        assert_eq!(results(&state), vec![(CLOSE_ID, GENERATION, EffectStatus::Completed)]);
        assert!(state.retired.contains_key(&GENERATION));
    }

    #[test]
    fn failed_cleanup_fails_close_without_releasing_lease() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        state.operations[0].operation.authority_epoch = 9.into();

        detach_player(
            &mut state,
            &player_request(),
            12,
            Some(presentator_api::OoxmlPlayerCleanup::Failed {
                error: "viewer.destroy failed".into(),
            }),
        )
        .unwrap();

        assert_eq!(state.leases.len(), 1);
        assert!(!state.retired.contains_key(&GENERATION));
        assert!(state.cleanup_unconfirmed.contains_key(&GENERATION));
        assert_eq!(results(&state), vec![(CLOSE_ID, GENERATION, EffectStatus::Failed)]);
        assert!(state.outbound.critical.iter().any(|command| matches!(
            command,
            AppCommand::Show(ShowCommand::LocalEngine(observation))
                if observation.phase == PlaybackPhase::Failed
                    && observation.generation == EngineGeneration(GENERATION)
        )));
    }

    #[test]
    fn close_after_failed_cleanup_does_not_synthesize_resource_release() {
        let mut state = state_with_player();
        detach_player(
            &mut state,
            &player_request(),
            3,
            Some(presentator_api::OoxmlPlayerCleanup::Failed {
                error: "media cleanup failed".into(),
            }),
        )
        .unwrap();

        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();

        assert_eq!(state.leases.len(), 1);
        assert!(!state.retired.contains_key(&GENERATION));
        assert_eq!(results(&state), vec![(CLOSE_ID, GENERATION, EffectStatus::Failed)]);
    }

    #[test]
    fn detach_without_cleanup_evidence_does_not_complete_close() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();

        detach_player(&mut state, &player_request(), 3, None).unwrap();

        assert_eq!(state.leases.len(), 1);
        assert!(state.pending_close.is_some());
        assert_eq!(state.operations.len(), 1);
        assert!(results(&state).is_empty());
    }

    #[test]
    fn close_cancels_unclaimed_open_without_frontend_attach() {
        let mut state = State::default();
        state.leases.insert(GENERATION, lease());
        state.operations.push_back(PendingOperation {
            operation: operation_from_lease(&90, OoxmlPlayerAction::Open, &lease(), None, None, 3),
            claimed_by: None,
        });

        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();

        assert!(state.leases.is_empty());
        assert!(state.operations.is_empty());
        assert!(state.pending_close.is_none());
        assert!(state.retired.contains_key(&GENERATION));
        assert_eq!(
            results(&state),
            vec![
                (90, GENERATION, EffectStatus::Cancelled),
                (CLOSE_ID, GENERATION, EffectStatus::Completed),
            ]
        );
    }

    #[test]
    fn close_accepts_full_navigation_queue() {
        let mut state = state_with_player();
        add_navigation(&mut state, MAX_OPERATIONS);
        assert_eq!(state.operations.len(), MAX_OPERATIONS);
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        assert_eq!(state.operations.len(), 1);
        assert!(state.operations.len() <= MAX_OPERATIONS);
        claim_close(&mut state);
    }

    #[test]
    fn close_cancels_pending_navigation_and_executes_only_close() {
        let mut state = state_with_player();
        add_navigation(&mut state, MAX_OPERATIONS);
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        assert_eq!(state.outbound.critical.len(), MAX_OPERATIONS);
        let operations = claim_operations(&mut state, PLAYER);
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].action, OoxmlPlayerAction::Close);
        assert_eq!(state.operations.len(), 1);
    }

    #[test]
    fn every_cancelled_operation_has_exactly_one_terminal_result() {
        let mut state = state_with_player();
        add_navigation(&mut state, MAX_OPERATIONS);
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        claim_close(&mut state);
        let cancelled: Vec<u64> = results(&state)
            .into_iter()
            .filter(|(_, generation, status)| {
                *generation == GENERATION && *status == EffectStatus::Cancelled
            })
            .map(|(id, _, _)| id)
            .collect();
        assert_eq!(cancelled, (1..=MAX_OPERATIONS as u64).collect::<Vec<_>>());
        let late = observation(
            Some(1),
            OoxmlPlayerPhase::Playing,
            Some(OoxmlOperationOutcome::Completed),
        );
        assert!(accept_observation(&mut state, late, 3).is_err());
        assert_eq!(results(&state).len(), MAX_OPERATIONS);
    }

    #[test]
    fn close_uses_reserved_capacity_with_normal_backlog() {
        let mut state = state_with_player();
        fill_normal(&mut state, MAX_NORMAL_OUTBOUND);
        add_navigation(&mut state, MAX_OPERATIONS);
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        assert_eq!(state.outbound.len(), MAX_OUTBOUND - 2);
        claim_close(&mut state);
        accept_observation(&mut state, close_observation(), 3).unwrap();
        assert_eq!(state.outbound.len(), MAX_OUTBOUND);
        assert!(state.leases.is_empty());
        assert_eq!(state.retired.len(), 1);
    }

    #[test]
    fn full_outbound_preserves_strict_limit_and_critical_results() {
        let mut state = state_with_player();
        fill_normal(&mut state, MAX_NORMAL_OUTBOUND);
        let critical = (0..CLOSE_OUTBOUND_RESERVE)
            .map(|index| {
                result_command(
                    20_000 + index as u64,
                    GENERATION,
                    EffectStatus::Cancelled,
                    None,
                )
            })
            .collect();
        state
            .outbound
            .extend(critical, OutboundPriority::Critical)
            .unwrap();
        assert_eq!(state.outbound.len(), MAX_OUTBOUND);
        assert!(state
            .outbound
            .extend(
                vec![result_command(
                    30_000,
                    GENERATION,
                    EffectStatus::Failed,
                    None
                )],
                OutboundPriority::Normal,
            )
            .is_err());
        assert!(state
            .outbound
            .extend(
                vec![result_command(
                    30_001,
                    GENERATION,
                    EffectStatus::Failed,
                    None
                )],
                OutboundPriority::Critical,
            )
            .is_err());
        assert_eq!(state.outbound.len(), MAX_OUTBOUND);
        let (command, priority) = state.outbound.pop_front().unwrap();
        assert_eq!(command_id(&command), 20_000);
        state.outbound.push_front(command, priority);
        assert_eq!(state.outbound.len(), MAX_OUTBOUND);
        assert_eq!(state.outbound.critical.len(), CLOSE_OUTBOUND_RESERVE);
    }

    #[test]
    fn close_with_full_normal_and_critical_backlog_preserves_all_terminal_results() {
        let mut state = state_with_player();
        fill_normal(&mut state, MAX_NORMAL_OUTBOUND);
        let critical = (0..CLOSE_OUTBOUND_RESERVE)
            .map(|index| {
                result_command(
                    20_000 + index as u64,
                    GENERATION,
                    EffectStatus::Cancelled,
                    None,
                )
            })
            .collect();
        state
            .outbound
            .extend(critical, OutboundPriority::Critical)
            .unwrap();
        add_navigation(&mut state, MAX_OPERATIONS);
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        assert_eq!(state.outbound.len(), MAX_OUTBOUND);
        assert_eq!(state.operations.len(), 1);
        claim_close(&mut state);
        accept_observation(&mut state, close_observation(), 3).unwrap();
        assert!(state.retired.contains_key(&GENERATION));
        assert!(state.pending_close.is_some());
        let mut delivered = Vec::new();
        for _ in 0..MAX_OUTBOUND {
            let Some((command, _)) = state.outbound.pop_front() else {
                break;
            };
            delivered.push(command_id(&command));
            promote_close_intent(&mut state);
        }
        promote_close_intent(&mut state);
        assert!(state.pending_close.is_none());
        assert_eq!(delivered.len(), MAX_OUTBOUND);
        for id in 1..=MAX_OPERATIONS as u64 {
            assert!(delivered.contains(&id), "cancellation {id} потерян");
        }
        assert!(delivered.contains(&CLOSE_ID));
        while let Some((command, _)) = state.outbound.pop_front() {
            delivered.push(command_id(&command));
        }
        assert_eq!(delivered.len(), MAX_OUTBOUND + MAX_OPERATIONS + 2);
        assert!(state.outbound.normal.is_empty() && state.outbound.critical.is_empty());
    }

    #[test]
    fn repeated_close_shares_one_physical_operation_and_completes_each_intent() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        apply_close(&mut state, CLOSE_ID + 1, GENERATION).unwrap();
        apply_close(&mut state, CLOSE_ID + 1, GENERATION).unwrap();
        let operations = claim_operations(&mut state, PLAYER);
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].effect_id.to_u64(), CLOSE_ID);
        accept_observation(&mut state, close_observation(), 3).unwrap();
        assert_eq!(
            results(&state),
            vec![
                (CLOSE_ID, GENERATION, EffectStatus::Completed),
                (CLOSE_ID + 1, GENERATION, EffectStatus::Completed),
            ]
        );
        assert!(state.pending_close.is_none());
        assert_eq!(state.retired.len(), 1);
    }

    #[test]
    fn close_terminal_uses_claimed_epoch_during_revocation() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        state.operations[0].operation.authority_epoch = 3.into();
        claim_close(&mut state);
        accept_observation(&mut state, close_observation(), 4).unwrap();
        assert!(state.leases.is_empty() && state.players.is_empty());
        assert!(state.pending_close.is_none());

        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        state.operations[0].operation.authority_epoch = 3.into();
        claim_close(&mut state);
        let mut wrong_epoch = close_observation();
        wrong_epoch.authority_epoch = 2.into();
        assert!(accept_observation(&mut state, wrong_epoch, 4).is_err());
        assert_eq!(state.leases.len(), 1);
        assert_eq!(state.players.len(), 1);
    }

    #[test]
    fn close_discards_stale_state_observations_but_keeps_terminal_results() {
        let mut state = state_with_player();
        let playing = AppCommand::Show(ShowCommand::LocalEngine(LocalEngineObservation {
            group_id: 11,
            material_sha256: "a".repeat(64),
            generation: EngineGeneration(GENERATION),
            kind: EngineKind::OoxmlPowerPoint,
            phase: PlaybackPhase::Active,
            position: Some(PlaybackPosition {
                slide: Some(1),
                click: Some(1),
                click_count: Some(1),
            }),
            video: None,
            authority_epoch: 3,
        }));
        state
            .outbound
            .extend(vec![playing], OutboundPriority::Normal)
            .unwrap();
        state
            .outbound
            .extend(
                vec![result_command(
                    55,
                    GENERATION,
                    EffectStatus::Completed,
                    None,
                )],
                OutboundPriority::Normal,
            )
            .unwrap();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        claim_close(&mut state);
        accept_observation(&mut state, close_observation(), 3).unwrap();
        assert!(state.outbound.normal.iter().all(|command| !matches!(
            command,
            AppCommand::Show(ShowCommand::LocalEngine(observation))
                if observation.generation.0 == GENERATION
        )));
        assert!(state.outbound.normal.iter().any(|command| matches!(
            command,
            AppCommand::Show(ShowCommand::EffectResult(result)) if result.id == 55
        )));
        assert!(results(&state).contains(&(CLOSE_ID, GENERATION, EffectStatus::Completed)));
    }

    #[test]
    fn semantic_after_state_must_match_actual_observation() {
        let mut state = state_with_player();
        add_navigation(&mut state, 1);
        claim_operations(&mut state, PLAYER);
        let position = presentator_engine_api::NavigationPosition {
            slide: Some(1),
            step: Some(0),
            step_count: Some(1),
            animation_running: Some(false),
        };
        let mut valid = observation(
            Some(1),
            OoxmlPlayerPhase::Ready,
            Some(OoxmlOperationOutcome::Completed),
        );
        valid.navigation = Some(presentator_engine_api::NavigationObservation {
            outcome: presentator_engine_api::NavigationOutcome::Held,
            before: position,
            after: position,
            execution_ms: Some(1),
        });
        accept_observation(&mut state, valid.clone(), 3).unwrap();
        assert!(state.outbound.normal.iter().any(|command| matches!(
            command,
            AppCommand::Show(ShowCommand::LocalNavigationOutcome(outcome))
                if outcome.effect_id == 1
        )));
        let mut invalid = valid;
        invalid.effect_id = Some(2.into());
        add_navigation(&mut state, 1);
        state.operations.back_mut().unwrap().operation.effect_id = 2.into();
        claim_operations(&mut state, PLAYER);
        invalid.navigation.as_mut().unwrap().after.slide = Some(2);
        assert!(accept_observation(&mut state, invalid, 3).is_err());
        assert_eq!(state.operations.len(), 1);
    }

    #[test]
    fn closed_zero_position_is_lifecycle_reset_not_invalid_show_position() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        claim_close(&mut state);
        let mut observation = observation(
            Some(CLOSE_ID),
            OoxmlPlayerPhase::Closed,
            Some(OoxmlOperationOutcome::Completed),
        );
        observation.observed_slide = Some(0);
        observation.total_slides = Some(0);
        accept_observation(&mut state, observation, 3).unwrap();
        assert_eq!(state.leases.len(), 0);
        assert_eq!(state.players.len(), 0);
    }

    #[test]
    fn closed_without_effect_id_does_not_release_resources() {
        let mut state = state_with_player();
        let observation = observation(None, OoxmlPlayerPhase::Closed, None);
        assert!(accept_observation(&mut state, observation, 3).is_err());
        assert_eq!(state.leases.len(), 1);
        assert_eq!(state.players.len(), 1);
        assert!(state.retired.is_empty());
        assert_eq!(state.outbound.len(), 0);
    }

    #[test]
    fn closed_with_wrong_effect_id_does_not_release_resources() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        claim_close(&mut state);
        let observation = observation(
            Some(CLOSE_ID + 1),
            OoxmlPlayerPhase::Closed,
            Some(OoxmlOperationOutcome::Completed),
        );
        assert!(accept_observation(&mut state, observation, 3).is_err());
        assert_eq!(state.leases.len(), 1);
        assert_eq!(state.players.len(), 1);
        assert_eq!(state.operations.len(), 1);
    }

    #[test]
    fn closed_from_another_player_does_not_release_resources() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        claim_close(&mut state);
        let mut observation = close_observation();
        observation.player_instance = "player-2".into();
        assert!(accept_observation(&mut state, observation, 3).is_err());
        assert_eq!(state.leases.len(), 1);
        assert_eq!(state.players.len(), 1);
        assert_eq!(state.operations.len(), 1);
    }

    #[test]
    fn closed_with_stale_authority_does_not_release_resources() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        claim_close(&mut state);
        assert!(accept_observation(&mut state, close_observation(), 4).is_err());
        assert_eq!(state.leases.len(), 1);
        assert_eq!(state.players.len(), 1);
        assert_eq!(state.operations.len(), 1);
    }

    #[test]
    fn confirmed_close_completed_releases_resources_once() {
        let mut state = state_with_player();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        claim_close(&mut state);
        accept_observation(&mut state, close_observation(), 3).unwrap();
        assert!(state.leases.is_empty());
        assert!(state.players.is_empty());
        let retired = state.retired.get(&GENERATION).unwrap();
        assert_eq!(retired.generation, GENERATION);
        assert_eq!(retired.material_id, 13);
        assert_eq!(retired.group_id, 11);
        assert_eq!(retired.material_sha256, "a".repeat(64));
        assert!(state.operations.is_empty());
        assert_eq!(
            results(&state),
            vec![(CLOSE_ID, GENERATION, EffectStatus::Completed)]
        );
        assert!(accept_observation(&mut state, close_observation(), 3).is_err());
        assert_eq!(results(&state).len(), 1);
    }

    #[test]
    fn repeated_close_for_retired_generation_is_idempotent() {
        let mut state = state_with_player();
        retire_lease(&mut state, GENERATION);
        state.players.clear();
        apply_close(&mut state, CLOSE_ID, GENERATION).unwrap();
        assert_eq!(
            results(&state),
            vec![(CLOSE_ID, GENERATION, EffectStatus::Completed)]
        );
        assert!(state.leases.is_empty());
        assert!(state.players.is_empty());
        assert!(state.operations.is_empty());
    }

    #[test]
    fn runtime_busy_retains_results_for_later_delivery() {
        let mut state = state_with_player();
        state
            .outbound
            .extend(
                vec![
                    result_command(1, GENERATION, EffectStatus::Completed, None),
                    result_command(2, GENERATION, EffectStatus::Completed, None),
                ],
                OutboundPriority::Normal,
            )
            .unwrap();
        state
            .outbound
            .extend(
                vec![
                    result_command(3, GENERATION, EffectStatus::Cancelled, None),
                    result_command(4, GENERATION, EffectStatus::Completed, None),
                ],
                OutboundPriority::Critical,
            )
            .unwrap();
        let state = Mutex::new(state);
        let mut delivered = Vec::new();
        flush_outbound(&state, |command| {
            let id = command_id(&command);
            if id == 4 {
                Err(command)
            } else {
                delivered.push(id);
                Ok(())
            }
        });
        assert_eq!(delivered, vec![3]);
        assert_eq!(state.lock().unwrap().outbound.len(), 3);
        flush_outbound(&state, |command| {
            delivered.push(command_id(&command));
            Ok(())
        });
        assert_eq!(delivered, vec![3, 4, 1, 2]);
        assert_eq!(state.lock().unwrap().outbound.len(), 0);
    }

    #[test]
    fn last_viewed_hyperlink_uses_actual_distinct_observation_history() {
        let mut state = state_with_player();
        for slide in [1, 2, 2, 1] {
            let mut current = observation(None, OoxmlPlayerPhase::Ready, None);
            current.observed_slide = Some(slide);
            accept_observation(&mut state, current, 3).unwrap();
        }
        let player = state.players.get(PLAYER).unwrap();
        assert_eq!(player.current_slide, 1);
        assert_eq!(player.last_viewed_slide, Some(2));
        assert_eq!(
            resolve_hyperlink_slide(player, &HyperlinkTarget::LastViewedSlide),
            Some(2)
        );
    }

    #[test]
    fn relative_action_targets_follow_native_deck_order_and_specific_links_may_target_hidden() {
        let mut state = state_with_player();
        let player = state.players.get_mut(PLAYER).unwrap();
        player.lease.slides = vec![
            SlideIdentity { id: 256, number: 1, hidden: false },
            SlideIdentity { id: 257, number: 2, hidden: true },
            SlideIdentity { id: 258, number: 3, hidden: false },
            SlideIdentity { id: 259, number: 4, hidden: true },
        ];
        assert_eq!(resolve_hyperlink_slide(player, &HyperlinkTarget::FirstSlide), Some(1));
        assert_eq!(resolve_hyperlink_slide(player, &HyperlinkTarget::NextSlide), Some(3));
        assert_eq!(resolve_hyperlink_slide(player, &HyperlinkTarget::LastSlide), Some(3));
        player.current_slide = 3;
        assert_eq!(resolve_hyperlink_slide(player, &HyperlinkTarget::PreviousSlide), Some(2));
        assert_eq!(
            resolve_hyperlink_slide(
                player,
                &HyperlinkTarget::Slide { slide_id: 257, slide_number: 2 },
            ),
            Some(2)
        );
    }

    #[test]
    fn external_route_accepts_only_explicit_http_urls() {
        assert!(valid_http_target("https://example.com/path?q=1"));
        assert!(valid_http_target("http://localhost:8080/path"));
        for target in [
            "file:///D:/deck.pptx",
            "javascript:alert(1)",
            "\\\\server\\share\\deck.pptx",
            "https://",
            "https://example.com/a b",
            "ftp://example.com/file",
        ] {
            assert!(!valid_http_target(target), "{target}");
        }
        assert!(!valid_http_target(&format!("https://example.com/{}", "a".repeat(2048))));
    }

    #[test]
    fn trigger_completion_requires_matching_operation_and_semantic_identity() {
        let trigger = TriggerIdentity {
            presentation_sha256: "a".repeat(64),
            slide_id: 256,
            slide_number: 1,
            shape_id: 7,
            sequence_id: 20,
            group_index: 0,
        };
        let mut operation = operation_from_lease(
            &1,
            OoxmlPlayerAction::ActivateTrigger,
            &lease(),
            None,
            None,
            3,
        );
        operation.trigger = Some(trigger.clone());
        let position = presentator_engine_api::NavigationPosition {
            slide: Some(1),
            step: Some(0),
            step_count: Some(0),
            animation_running: Some(false),
        };
        let mut observation = observation(Some(1), OoxmlPlayerPhase::Ready, Some(OoxmlOperationOutcome::Completed));
        observation.trigger = Some(trigger);
        observation.navigation = Some(presentator_engine_api::NavigationObservation {
            outcome: presentator_engine_api::NavigationOutcome::TriggerStarted,
            before: position,
            after: position,
            execution_ms: Some(1),
        });
        validate_operation_completion(&operation, OoxmlOperationOutcome::Completed, &observation).unwrap();
        observation.trigger.as_mut().unwrap().group_index = 1;
        assert!(validate_operation_completion(&operation, OoxmlOperationOutcome::Completed, &observation).is_err());
        observation.trigger.as_mut().unwrap().group_index = 0;
        observation.navigation.as_mut().unwrap().outcome = presentator_engine_api::NavigationOutcome::AnimationStarted;
        assert!(validate_operation_completion(&operation, OoxmlOperationOutcome::Completed, &observation).is_err());
    }

    #[test]
    fn media_completion_requires_identity_semantics_and_actual_playing_state() {
        let identity = MediaIdentity {
            presentation_sha256: "a".repeat(64),
            slide_id: 256,
            slide_number: 1,
            shape_id: 6,
            relationship_id: "rId3".into(),
            action_id: Some(2),
        };
        let mut operation = operation_from_lease(
            &1,
            OoxmlPlayerAction::MediaControl,
            &lease(),
            None,
            None,
            3,
        );
        operation.media = Some(identity.clone());
        operation.media_control = Some(presentator_api::commands::MediaControlDto::Play);
        let position = presentator_engine_api::NavigationPosition {
            slide: Some(1),
            step: Some(0),
            step_count: Some(0),
            animation_running: Some(false),
        };
        let mut observation = observation(Some(1), OoxmlPlayerPhase::Playing, Some(OoxmlOperationOutcome::Completed));
        observation.navigation = Some(presentator_engine_api::NavigationObservation {
            outcome: presentator_engine_api::NavigationOutcome::MediaActionApplied,
            before: position,
            after: position,
            execution_ms: Some(1),
        });
        observation.media = Some(presentator_api::OoxmlMediaObservation {
            media: identity,
            control: presentator_api::commands::MediaControlDto::Play,
            playing: true,
            position_ms: Some(100),
            duration_ms: Some(12_000),
            muted: Some(false),
        });
        validate_operation_completion(&operation, OoxmlOperationOutcome::Completed, &observation).unwrap();
        observation.media.as_mut().unwrap().playing = false;
        assert!(validate_operation_completion(&operation, OoxmlOperationOutcome::Completed, &observation).is_err());
        observation.media.as_mut().unwrap().playing = true;
        observation.media.as_mut().unwrap().media.shape_id = 7;
        assert!(validate_operation_completion(&operation, OoxmlOperationOutcome::Completed, &observation).is_err());
        observation.media.as_mut().unwrap().media.shape_id = 6;
        observation.navigation.as_mut().unwrap().outcome = presentator_engine_api::NavigationOutcome::TriggerStarted;
        assert!(validate_operation_completion(&operation, OoxmlOperationOutcome::Completed, &observation).is_err());
    }
}


#[cfg(test)]
mod media_probe_tests {
    use super::*;

    #[test]
    fn media_probe_parses_actual_playhead_and_mute() {
        let probe = parse_media_probe(
            "video:auto:playing=true:position_ms=1250:duration_ms=3000:muted=false",
        )
        .unwrap();
        assert!(probe.playing);
        assert_eq!(probe.position_ms, Some(1250));
        assert_eq!(probe.duration_ms, Some(3000));
        assert_eq!(probe.muted, Some(false));
    }
}

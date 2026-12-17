use presentator_api::{
    ApiError, ApiErrorCode, ApiResult, OoxmlCapabilities, OoxmlInteractionResult,
    OoxmlInteractionStatus, OoxmlPlayerAction, OoxmlPlayerAttachRequest, OoxmlPlayerObservation,
    OoxmlPlayerOperation, OoxmlPlayerPhase, OoxmlPlayerRequest, OoxmlPlayerSession,
    OoxmlPlayerTriggerRequest, OoxmlPlayerInteractionRequest, OoxmlPlayerMediaRequest,
    OoxmlResourceRequest,
};
use presentator_core::interactive::{EmbeddedMedia, InteractiveRegion, InteractiveTrigger};
use presentator_fleet::protocol::{
    FileMeta, InteractiveAction, MediaControl, MediaObjectStatus, MediaPlaybackState,
};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const MAX_OPERATIONS: usize = 32;
const MAX_EVENTS: usize = 64;
const MAX_ACTIVATIONS: usize = 128;
const MAX_RESOURCE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct PseOpen {
    pub operation_id: u64,
    pub show_id: u64,
    pub session_id: u64,
    pub generation: u64,
    pub file: FileMeta,
    pub path: PathBuf,
    pub target_slide: Option<u32>,
    pub target_step: Option<i32>,
    pub suppress_auto_media: bool,
}

#[derive(Clone, Debug)]
struct Lease {
    show_id: u64,
    session_id: u64,
    generation: u64,
    file: FileMeta,
    path: PathBuf,
    current_slide: Option<u32>,
    current_step: Option<i32>,
    step_count: Option<i32>,
    animation_running: Option<bool>,
    authority_epoch: u64,
    interactive_regions: Vec<InteractiveRegion>,
    interactive_triggers: Vec<InteractiveTrigger>,
    embedded_media: Vec<EmbeddedMedia>,
    media_status: BTreeMap<i32, MediaObjectStatus>,
}

#[derive(Clone, Debug)]
pub enum PseInteraction {
    Intent {
        action: InteractiveAction,
        activation_id: String,
        show_id: u64,
        session_id: u64,
        authority_epoch: u64,
    },
    Media {
        media: presentator_core::interactive::MediaIdentity,
        control: MediaControl,
        activation_id: String,
        show_id: u64,
        session_id: u64,
        authority_epoch: u64,
    },
}

#[derive(Clone, Debug)]
pub enum PseEvent {
    Observation(OoxmlPlayerObservation),
    Interaction(PseInteraction),
}

#[derive(Default)]
struct State {
    lease: Option<Lease>,
    player: Option<String>,
    operations: VecDeque<OoxmlPlayerOperation>,
    events: VecDeque<PseEvent>,
    activations: VecDeque<(String, String)>,
    next_player: u64,
    stopped: bool,
}

pub struct PseBridge {
    instance_id: u64,
    state: Mutex<State>,
    wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl PseBridge {
    pub fn new_unique() -> Arc<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_micros() as u64)
            .unwrap_or(1);
        Self::new(NEXT.fetch_max(now, Ordering::SeqCst).saturating_add(1).max(now))
    }

    pub fn new(instance_id: u64) -> Arc<Self> {
        Arc::new(Self {
            instance_id,
            state: Mutex::new(State::default()),
            wake: Mutex::new(None),
        })
    }

    pub fn instance_id(&self) -> u64 {
        self.instance_id
    }

    pub fn set_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        *self.wake.lock().unwrap_or_else(|error| error.into_inner()) = Some(wake);
    }

    fn wake(&self) {
        if let Some(wake) = self
            .wake
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .as_ref()
        {
            wake();
        }
    }

    pub fn set_authority(&self, authority_epoch: u64) {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(lease) = state.lease.as_mut() {
            lease.authority_epoch = authority_epoch;
        }
    }

    pub fn open(&self, open: PseOpen) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.stopped {
            return Err("PSE host остановлен".into());
        }
        if state.lease.is_some() {
            return Err("прежний PSE resource ещё не освобождён".into());
        }
        let (_slides, interactive_regions, interactive_triggers, embedded_media) =
            crate::ui::tauri::ooxml::analyze_interactive_metadata(&open.path, &open.file.sha256);
        let open_operation = operation(open.operation_id, OoxmlPlayerAction::Open, &open);
        state.lease = Some(Lease {
            show_id: open.show_id,
            session_id: open.session_id,
            generation: open.generation,
            file: open.file,
            path: open.path,
            current_slide: open.target_slide.or(Some(1)),
            current_step: open.target_step.or(Some(0)),
            step_count: None,
            animation_running: None,
            authority_epoch: 0,
            interactive_regions,
            interactive_triggers,
            embedded_media,
            media_status: BTreeMap::new(),
        });
        state.player = None;
        state.activations.clear();
        state.operations.push_back(open_operation);
        self.wake();
        Ok(())
    }

    fn enqueue(&self, operation: OoxmlPlayerOperation) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let lease = state.lease.as_ref().ok_or("нет активного PSE resource")?;
        if state.stopped {
            return Err("PSE host остановлен".into());
        }
        if operation.engine_generation.to_u64() != lease.generation
            || operation.show_id.to_u64() != lease.show_id
            || !operation
                .material_sha256
                .eq_ignore_ascii_case(&lease.file.sha256)
        {
            return Err("PSE operation имеет устаревшую identity".into());
        }
        if state.operations.len() >= MAX_OPERATIONS {
            return Err("PSE operation queue заполнена".into());
        }
        state.operations.push_back(operation);
        drop(state);
        self.wake();
        Ok(())
    }

    pub fn navigate(
        &self,
        operation_id: u64,
        show_id: u64,
        action: OoxmlPlayerAction,
        target_slide: Option<u32>,
        target_step: Option<i32>,
        suppress_auto_media: bool,
    ) -> Result<(), String> {
        let generation = self.generation(show_id)?;
        self.enqueue(OoxmlPlayerOperation {
            effect_id: operation_id.into(),
            authority_epoch: 0.into(),
            action,
            engine_generation: generation.into(),
            group_id: show_id.into(),
            show_id: show_id.into(),
            from_group_id: None,
            material_id: Some(show_id.into()),
            material_sha256: self.material_sha256(show_id)?,
            target_slide,
            target_click: target_step,
            suppress_auto_media,
            trigger: None,
            media: None,
            media_control: None,
            standalone: Some(false),
        })
    }

    pub fn trigger(
        &self,
        operation_id: u64,
        show_id: u64,
        trigger: presentator_core::interactive::TriggerIdentity,
    ) -> Result<(), String> {
        let mut operation = self.navigation_operation(operation_id, show_id, OoxmlPlayerAction::ActivateTrigger)?;
        operation.trigger = Some(trigger);
        self.enqueue(operation)
    }

    pub fn media(
        &self,
        operation_id: u64,
        show_id: u64,
        media: presentator_core::interactive::MediaIdentity,
        control: MediaControl,
    ) -> Result<(), String> {
        let mut operation = self.navigation_operation(operation_id, show_id, OoxmlPlayerAction::MediaControl)?;
        operation.media = Some(media);
        operation.media_control = Some(control.into());
        self.enqueue(operation)
    }

    fn navigation_operation(
        &self,
        operation_id: u64,
        show_id: u64,
        action: OoxmlPlayerAction,
    ) -> Result<OoxmlPlayerOperation, String> {
        Ok(OoxmlPlayerOperation {
            effect_id: operation_id.into(),
            authority_epoch: 0.into(),
            action,
            engine_generation: self.generation(show_id)?.into(),
            group_id: show_id.into(),
            show_id: show_id.into(),
            from_group_id: None,
            material_id: Some(show_id.into()),
            material_sha256: self.material_sha256(show_id)?,
            target_slide: None,
            target_click: None,
            suppress_auto_media: false,
            trigger: None,
            media: None,
            media_control: None,
            standalone: Some(false),
        })
    }

    pub fn close(&self, operation_id: u64, show_id: u64) -> Result<(), String> {
        let generation = self.generation(show_id)?;
        let material_sha256 = self.material_sha256(show_id)?;
        self.enqueue(OoxmlPlayerOperation {
            effect_id: operation_id.into(),
            authority_epoch: 0.into(),
            action: OoxmlPlayerAction::Close,
            engine_generation: generation.into(),
            group_id: show_id.into(),
            show_id: show_id.into(),
            from_group_id: None,
            material_id: Some(show_id.into()),
            material_sha256,
            target_slide: None,
            target_click: None,
            suppress_auto_media: true,
            trigger: None,
            media: None,
            media_control: None,
            standalone: Some(false),
        })
    }

    fn generation(&self, show_id: u64) -> Result<u64, String> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .lease
            .as_ref()
            .filter(|lease| lease.show_id == show_id)
            .map(|lease| lease.generation)
            .ok_or_else(|| "PSE show identity не совпадает".into())
    }

    fn material_sha256(&self, show_id: u64) -> Result<String, String> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .lease
            .as_ref()
            .filter(|lease| lease.show_id == show_id)
            .map(|lease| lease.file.sha256.clone())
            .ok_or_else(|| "PSE show identity не совпадает".into())
    }

    pub fn attach(&self, request: OoxmlPlayerAttachRequest) -> ApiResult<OoxmlPlayerSession> {
        self.validate_runtime(request.api_version, request.runtime_instance_id.to_u64())?;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let lease = state.lease.as_ref().cloned().ok_or_else(|| {
            ApiError::new(ApiErrorCode::StaleIdentity, "PSE resource отсутствует")
        })?;
        if state.stopped
            || lease.generation != request.engine_generation.to_u64()
            || lease.show_id != request.group_id.to_u64()
            || lease.show_id != request.material_id.to_u64()
            || !lease.file.sha256.eq_ignore_ascii_case(&request.material_sha256)
        {
            return Err(ApiError::new(ApiErrorCode::StaleIdentity, "PSE attach identity устарела"));
        }
        state.next_player = state.next_player.saturating_add(1).max(1);
        let player = format!("agent-pse-{}-{}", self.instance_id, state.next_player);
        state.player = Some(player.clone());
        let operations = state.operations.drain(..).collect();
        Ok(OoxmlPlayerSession {
            player_instance: player,
            authority_epoch: lease.authority_epoch.into(),
            show_id: lease.show_id.into(),
            restore_slide: lease.current_slide,
            restore_click: lease.current_step,
            operations,
            capabilities: OoxmlCapabilities::default(),
            interactive_regions: lease.interactive_regions,
            interactive_triggers: lease.interactive_triggers,
            embedded_media: lease.embedded_media,
            probe_hyperlinks: false,
        })
    }

    pub fn pending(&self, request: OoxmlPlayerRequest) -> ApiResult<Vec<OoxmlPlayerOperation>> {
        self.validate_player(&request)?;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        Ok(state.operations.drain(..).collect())
    }

    pub fn detach(&self, request: OoxmlPlayerRequest) -> ApiResult<()> {
        self.validate_player(&request)?;
        self.state.lock().unwrap_or_else(|error| error.into_inner()).player = None;
        Ok(())
    }

    pub fn observe(&self, observation: OoxmlPlayerObservation) -> ApiResult<()> {
        self.validate_runtime(observation.api_version, observation.runtime_instance_id.to_u64())?;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.player.as_deref() != Some(observation.player_instance.as_str()) {
            return Err(ApiError::new(ApiErrorCode::StaleIdentity, "PSE player отозван"));
        }
        let lease = state.lease.as_mut().ok_or_else(|| {
            ApiError::new(ApiErrorCode::StaleIdentity, "PSE resource освобождён")
        })?;
        if lease.generation != observation.engine_generation.to_u64()
            || lease.show_id != observation.group_id.to_u64()
            || lease.show_id != observation.material_id.to_u64()
            || !lease.file.sha256.eq_ignore_ascii_case(&observation.material_sha256)
        {
            return Err(ApiError::new(ApiErrorCode::StaleIdentity, "PSE observation identity не совпадает"));
        }
        if observation.error.as_ref().is_some_and(|error| error.len() > 2048) {
            return Err(ApiError::invalid("PSE error превышает 2048 байт"));
        }
        if let Some(slide) = observation.observed_slide {
            lease.current_slide = Some(slide);
        }
        lease.current_step = observation.observed_step.or(lease.current_step);
        lease.step_count = observation.step_count.or(lease.step_count);
        lease.animation_running = observation.animation_running.or(lease.animation_running);
        if let Some(media) = observation.media.as_ref() {
            let Some(known) = lease.embedded_media.iter().find(|known| known.id == media.media).cloned() else {
                return Err(ApiError::invalid("PSE media observation не зарегистрирована в material metadata"));
            };
            let shape_id = i32::try_from(media.media.shape_id)
                .map_err(|_| ApiError::invalid("PSE media Shape.Id вне допустимого диапазона"))?;
            let status = lease.media_status.entry(shape_id).or_insert_with(|| MediaObjectStatus {
                shape_id,
                name: format!("PSE media {shape_id}"),
                video: known.kind == presentator_core::interactive::EmbeddedMediaKind::Video,
                state: None,
                position: None,
                duration: None,
                muted: None,
                rect: [0.0; 4],
            });
            status.state = Some(match media.control {
                presentator_api::commands::MediaControlDto::Stop => MediaPlaybackState::Stopped,
                _ if media.playing => MediaPlaybackState::Playing,
                _ => MediaPlaybackState::Paused,
            });
            status.position = media.position_ms.map(|value| (value / 1000).min(u32::MAX as u64) as u32);
            status.duration = media.duration_ms.map(|value| (value / 1000).min(u32::MAX as u64) as u32);
            status.muted = media.muted.or(status.muted);
        }
        if state.events.len() >= MAX_EVENTS {
            return Err(ApiError::busy("PSE observation queue заполнена"));
        }
        let closed = observation.phase == OoxmlPlayerPhase::Closed;
        state.events.push_back(PseEvent::Observation(observation));
        if closed {
            state.lease = None;
            state.player = None;
            state.operations.clear();
        }
        drop(state);
        self.wake();
        Ok(())
    }

    pub fn resource(&self, request: OoxmlResourceRequest) -> ApiResult<Vec<u8>> {
        self.validate_runtime(request.api_version, request.runtime_instance_id.to_u64())?;
        let path = {
            let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            if state.player.as_deref() != Some(request.player_instance.as_str()) {
                return Err(ApiError::new(ApiErrorCode::AccessDenied, "PSE player access отозван"));
            }
            let lease = state.lease.as_ref().ok_or_else(|| {
                ApiError::new(ApiErrorCode::ResourceNotFound, "PSE resource освобождён")
            })?;
            if lease.generation != request.resource.engine_generation.to_u64()
                || lease.show_id != request.resource.group_id.to_u64()
                || lease.show_id != request.resource.material_id.to_u64()
                || !lease.file.sha256.eq_ignore_ascii_case(&request.resource.material_sha256)
            {
                return Err(ApiError::new(ApiErrorCode::StaleIdentity, "PSE resource identity не совпадает"));
            }
            lease.path.clone()
        };
        let size = std::fs::metadata(&path)
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, format!("PSE resource metadata: {error}")))?
            .len();
        if size == 0 || size > MAX_RESOURCE_BYTES {
            return Err(ApiError::invalid("PSE resource имеет недопустимый размер"));
        }
        let actual = presentator_fleet::transfer::sha256_file_cancellable(&path, &AtomicBool::new(false))
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, error))?;
        if !actual.eq_ignore_ascii_case(&request.resource.material_sha256) {
            return Err(ApiError::new(ApiErrorCode::InternalError, "PSE resource SHA-256 не совпадает"));
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, format!("PSE resource read: {error}")))?;
        if !bytes.starts_with(b"PK\x03\x04") {
            return Err(ApiError::invalid("PSE resource не является OOXML ZIP"));
        }
        Ok(bytes)
    }

    pub fn activate(&self, request: OoxmlPlayerInteractionRequest) -> ApiResult<OoxmlInteractionResult> {
        let action = InteractiveAction::ActivateHyperlink { region: request.region.clone() };
        self.interaction(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            &request.player_instance,
            request.activation_id,
            request.engine_generation.to_u64(),
            request.show_id.to_u64(),
            request.authority_epoch.to_u64(),
            action,
            format!("{:?}", request.region),
        )
    }

    pub fn activate_trigger(&self, request: OoxmlPlayerTriggerRequest) -> ApiResult<OoxmlInteractionResult> {
        self.interaction(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            &request.player_instance,
            request.activation_id,
            request.engine_generation.to_u64(),
            request.show_id.to_u64(),
            request.authority_epoch.to_u64(),
            InteractiveAction::ActivateTrigger { trigger: request.trigger.clone() },
            format!("{:?}", request.trigger),
        )
    }

    pub fn activate_media(&self, request: OoxmlPlayerMediaRequest) -> ApiResult<OoxmlInteractionResult> {
        let control = MediaControl::from(request.control);
        let result = self.validate_interaction(
            request.api_version,
            request.runtime_instance_id.to_u64(),
            &request.player_instance,
            &request.activation_id,
            request.engine_generation.to_u64(),
            request.show_id.to_u64(),
            request.authority_epoch.to_u64(),
            format!("{:?}:{control:?}", request.media),
        )?;
        if result == OoxmlInteractionStatus::Duplicate {
            return Ok(interaction_result(result));
        }
        self.push_interaction(PseInteraction::Media {
            media: request.media,
            control,
            activation_id: request.activation_id,
            show_id: request.show_id.to_u64(),
            session_id: 0,
            authority_epoch: request.authority_epoch.to_u64(),
        })?;
        Ok(interaction_result(OoxmlInteractionStatus::Accepted))
    }

    fn interaction(
        &self,
        api_version: u32,
        runtime_instance_id: u64,
        player: &str,
        activation_id: String,
        generation: u64,
        show_id: u64,
        authority_epoch: u64,
        action: InteractiveAction,
        fingerprint: String,
    ) -> ApiResult<OoxmlInteractionResult> {
        let status = self.validate_interaction(
            api_version,
            runtime_instance_id,
            player,
            &activation_id,
            generation,
            show_id,
            authority_epoch,
            fingerprint,
        )?;
        if status == OoxmlInteractionStatus::Duplicate {
            return Ok(interaction_result(status));
        }
        self.push_interaction(PseInteraction::Intent {
            action,
            activation_id,
            show_id,
            session_id: 0,
            authority_epoch,
        })?;
        Ok(interaction_result(OoxmlInteractionStatus::Accepted))
    }

    fn validate_interaction(
        &self,
        api_version: u32,
        runtime_instance_id: u64,
        player: &str,
        activation_id: &str,
        generation: u64,
        show_id: u64,
        authority_epoch: u64,
        fingerprint: String,
    ) -> ApiResult<OoxmlInteractionStatus> {
        self.validate_runtime(api_version, runtime_instance_id)?;
        if activation_id.is_empty() || activation_id.len() > 80 {
            return Err(ApiError::invalid("PSE activation identity некорректна"));
        }
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let lease = state.lease.as_ref().ok_or_else(|| ApiError::stopped())?;
        if state.player.as_deref() != Some(player)
            || lease.generation != generation
            || lease.show_id != show_id
            || lease.authority_epoch != authority_epoch
            || authority_epoch == 0
        {
            return Err(ApiError::new(ApiErrorCode::AccessDenied, "PSE interaction не имеет текущей authority"));
        }
        if let Some((_, previous)) = state
            .activations
            .iter()
            .find(|(id, _)| id == activation_id)
        {
            if previous != &fingerprint {
                return Err(ApiError::invalid("PSE activation identity уже использована"));
            }
            return Ok(OoxmlInteractionStatus::Duplicate);
        }
        state.activations.push_back((activation_id.to_string(), fingerprint));
        if state.activations.len() > MAX_ACTIVATIONS {
            state.activations.pop_front();
        }
        Ok(OoxmlInteractionStatus::Accepted)
    }

    fn push_interaction(&self, interaction: PseInteraction) -> ApiResult<()> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let session_id = state.lease.as_ref().map_or(0, |lease| lease.session_id);
        let interaction = match interaction {
            PseInteraction::Intent {
                action,
                activation_id,
                show_id,
                authority_epoch,
                ..
            } => PseInteraction::Intent {
                action,
                activation_id,
                show_id,
                session_id,
                authority_epoch,
            },
            PseInteraction::Media {
                media,
                control,
                activation_id,
                show_id,
                authority_epoch,
                ..
            } => PseInteraction::Media {
                media,
                control,
                activation_id,
                show_id,
                session_id,
                authority_epoch,
            },
        };
        if state.events.len() >= MAX_EVENTS {
            return Err(ApiError::busy("PSE interaction queue заполнена"));
        }
        state.events.push_back(PseEvent::Interaction(interaction));
        drop(state);
        self.wake();
        Ok(())
    }

    pub fn drain_events(&self) -> Vec<PseEvent> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .events
            .drain(..)
            .collect()
    }

    pub fn current_media(&self, show_id: u64, slide: Option<u32>) -> Vec<MediaObjectStatus> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .lease
            .as_ref()
            .filter(|lease| lease.show_id == show_id)
            .map(|lease| {
                lease
                    .embedded_media
                    .iter()
                    .filter(|media| Some(media.id.slide_number) == slide)
                    .filter_map(|media| {
                        let shape_id = i32::try_from(media.id.shape_id).ok()?;
                        Some(lease.media_status.get(&shape_id).cloned().unwrap_or(MediaObjectStatus {
                            shape_id,
                            name: format!("PSE media {}", media.id.shape_id),
                            video: media.kind == presentator_core::interactive::EmbeddedMediaKind::Video,
                            state: None,
                            position: None,
                            duration: None,
                            muted: None,
                            rect: [0.0; 4],
                        }))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn diagnostics(&self) -> (usize, usize, usize) {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        (
            usize::from(state.lease.is_some()),
            usize::from(state.player.is_some()),
            state.operations.len() + state.events.len(),
        )
    }

    fn validate_runtime(&self, api_version: u32, runtime_instance_id: u64) -> ApiResult<()> {
        if api_version != presentator_api::APPLICATION_API_VERSION {
            return Err(ApiError::new(ApiErrorCode::InvalidVersion, "PSE API version не совпадает"));
        }
        if runtime_instance_id != self.instance_id {
            return Err(ApiError::new(ApiErrorCode::StaleIdentity, "PSE RuntimeInstanceId не совпадает"));
        }
        Ok(())
    }

    fn validate_player(&self, request: &OoxmlPlayerRequest) -> ApiResult<()> {
        self.validate_runtime(request.api_version, request.runtime_instance_id.to_u64())?;
        if self
            .state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .player
            .as_deref()
            != Some(request.player_instance.as_str())
        {
            return Err(ApiError::new(ApiErrorCode::StaleIdentity, "PSE player не зарегистрирован"));
        }
        Ok(())
    }
}

fn operation(effect_id: u64, action: OoxmlPlayerAction, open: &PseOpen) -> OoxmlPlayerOperation {
    OoxmlPlayerOperation {
        effect_id: effect_id.into(),
        authority_epoch: 0.into(),
        action,
        engine_generation: open.generation.into(),
        group_id: open.show_id.into(),
        show_id: open.show_id.into(),
        from_group_id: None,
        material_id: Some(open.show_id.into()),
        material_sha256: open.file.sha256.clone(),
        target_slide: open.target_slide,
        target_click: open.target_step,
        suppress_auto_media: open.suppress_auto_media,
        trigger: None,
        media: None,
        media_control: None,
        standalone: Some(false),
    }
}

fn interaction_result(status: OoxmlInteractionStatus) -> OoxmlInteractionResult {
    OoxmlInteractionResult {
        status,
        external_kind: None,
        target: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bridge() -> Arc<PseBridge> {
        PseBridge::new(42)
    }

    fn open_with_identity(bridge: &PseBridge, operation_id: u64, generation: u64) -> Result<(), String> {
        let path = std::env::temp_dir().join(format!("pse-bridge-{}.pptx", std::process::id()));
        std::fs::write(&path, b"PK\x03\x04test").unwrap();
        bridge.open(PseOpen {
                operation_id,
                show_id: 2,
                session_id: 3,
                generation,
                file: FileMeta {
                    name: "deck.pptx".into(),
                    sha256: "a".repeat(64),
                    size: 8,
                },
                path,
                target_slide: Some(1),
                target_step: Some(0),
                suppress_auto_media: false,
            })
    }

    fn open(bridge: &PseBridge) {
        open_with_identity(bridge, 1, 4).unwrap();
    }

    fn attach(bridge: &PseBridge, generation: u64) -> OoxmlPlayerSession {
        bridge
            .attach(OoxmlPlayerAttachRequest {
                api_version: 1,
                runtime_instance_id: 42.into(),
                engine_generation: generation.into(),
                group_id: 2.into(),
                material_id: 2.into(),
                material_sha256: "a".repeat(64),
            })
            .unwrap()
    }

    fn observation(player_instance: String, generation: u64, phase: OoxmlPlayerPhase) -> OoxmlPlayerObservation {
        OoxmlPlayerObservation {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance,
            material_id: 2.into(),
            material_sha256: "a".repeat(64),
            engine_generation: generation.into(),
            group_id: 2.into(),
            authority_epoch: 0.into(),
            effect_id: None,
            operation_outcome: None,
            phase,
            observed_slide: Some(2),
            total_slides: Some(5),
            observed_step: Some(3),
            step_count: Some(4),
            animation_running: Some(false),
            navigation: None,
            trigger: None,
            media: None,
            error: None,
        }
    }

    #[test]
    fn attach_claims_open_and_observation_updates_semantic_position() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        assert_eq!(session.operations.len(), 1);
        assert_eq!(session.operations[0].action, OoxmlPlayerAction::Open);
        assert_eq!(session.restore_slide, Some(1));
        bridge
            .observe(observation(session.player_instance, 4, OoxmlPlayerPhase::Ready))
            .unwrap();
        assert_eq!(bridge.drain_events().len(), 1);
        assert_eq!(bridge.diagnostics(), (1, 1, 0));
    }

    #[test]
    fn reopen_waits_for_closed_and_rejects_stale_player() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        bridge.close(5, 2).unwrap();
        let pending = bridge
            .pending(OoxmlPlayerRequest {
                api_version: 1,
                runtime_instance_id: 42.into(),
                player_instance: session.player_instance.clone(),
            })
            .unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].action, OoxmlPlayerAction::Close);
        assert!(open_with_identity(&bridge, 6, 5).is_err());
        bridge
            .observe(observation(session.player_instance.clone(), 4, OoxmlPlayerPhase::Closed))
            .unwrap();
        assert_eq!(bridge.diagnostics(), (0, 0, 1));
        assert!(bridge
            .pending(OoxmlPlayerRequest {
                api_version: 1,
                runtime_instance_id: 42.into(),
                player_instance: session.player_instance,
            })
            .is_err());
        bridge.drain_events();
        open_with_identity(&bridge, 6, 5).unwrap();
        let reopened = attach(&bridge, 5);
        assert_eq!(reopened.operations.len(), 1);
        assert_eq!(reopened.operations[0].action, OoxmlPlayerAction::Open);
        assert_eq!(reopened.operations[0].effect_id.to_u64(), 6);
    }
}

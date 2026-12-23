use presentator_api::{
    ApiError, ApiErrorCode, ApiResult, OoxmlCapabilities, OoxmlInteractionResult,
    OoxmlInteractionStatus, OoxmlOperationOutcome, OoxmlPlayerAction, OoxmlPlayerAttachRequest, OoxmlPlayerCleanup, OoxmlPlayerObservation,
    OoxmlPlayerOperation, OoxmlPlayerPhase, OoxmlPlayerRequest, OoxmlPlayerSession,
    OoxmlPlayerTriggerRequest, OoxmlPlayerInteractionRequest, OoxmlPlayerMediaRequest,
    OoxmlResourceRequest,
};
use presentator_core::interactive::{EmbeddedMedia, InteractiveRegion, InteractiveTrigger};
use presentator_fleet::protocol::{
    FileMeta, InteractiveAction, MediaControl, MediaObjectStatus, MediaPlaybackState,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PseOpenStatus {
    Preparing,
    Ready,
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
    reset_requested: bool,
}

#[derive(Clone, Debug)]
struct PendingOperation {
    operation: OoxmlPlayerOperation,
    claimed_by: Option<String>,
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
    detached: bool,
    cleanup_unconfirmed: Option<String>,
    operations: VecDeque<PendingOperation>,
    events: VecDeque<PseEvent>,
    activations: VecDeque<(String, String)>,
    preparing: Option<super::super::pse_preparation::PreparationIdentity>,
    next_player: u64,
    stopped: bool,
}

pub struct PseBridge {
    instance_id: u64,
    state: Mutex<State>,
    wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    preparation: super::super::pse_preparation::PreparationWorker,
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
            preparation: super::super::pse_preparation::PreparationWorker::new(),
        })
    }

    #[cfg(test)]
    pub fn new_with_analyzer(
        instance_id: u64,
        analyzer: super::super::pse_preparation::Analyzer,
    ) -> Arc<Self> {
        Arc::new(Self {
            instance_id,
            state: Mutex::new(State::default()),
            wake: Mutex::new(None),
            preparation: super::super::pse_preparation::PreparationWorker::with_analyzer(analyzer),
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

    pub fn prepare(&self, operation_id: u64, path: PathBuf, sha256: String) {
        match self.preparation.poll(operation_id, 0, 0, &sha256, &path) {
            Ok(super::super::pse_preparation::PreparationStatus::Pending) => {}
            Ok(super::super::pse_preparation::PreparationStatus::Ready(analysis)) => {
                presentator_diagnostics::jlog!(
                    "[AgentPse] PREPARED_METADATA slides={} regions={} triggers={} media={}",
                    analysis.0.len(),
                    analysis.1.len(),
                    analysis.2.len(),
                    analysis.3.len()
                );
            }
            Ok(super::super::pse_preparation::PreparationStatus::Failed(error)) | Err(error) => {
                presentator_diagnostics::jlog!("[AgentPse] PREPARE_METADATA_FAILED reason={error}");
            }
        }
    }

    pub fn cancel_preparation(&self, show_id: u64) -> bool {
        let identity = {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            let Some(identity) = state.preparing.as_ref().filter(|identity| identity.show_id == show_id).cloned() else {
                return false;
            };
            state.preparing = None;
            identity
        };
        self.preparation.cancel(
            identity.operation_id,
            identity.show_id,
            identity.generation,
            &identity.material_sha256,
        );
        presentator_diagnostics::queue::register("agent.pse.preparation", 1).stale();
        true
    }

    pub fn shutdown_preparation(&self, timeout: std::time::Duration) -> bool {
        self.preparation.shutdown(timeout)
    }

    pub fn open(&self, open: PseOpen) -> Result<PseOpenStatus, String> {
        let identity = super::super::pse_preparation::PreparationIdentity {
            operation_id: open.operation_id,
            show_id: open.show_id,
            generation: open.generation,
            material_sha256: open.file.sha256.to_ascii_lowercase(),
        };
        {
            let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
            if state.stopped {
                return Err("PSE host остановлен".into());
            }
            if state.lease.is_some() {
                return Err("прежний PSE resource ещё не освобождён".into());
            }
            if state.preparing.as_ref().is_some_and(|pending| *pending != identity) {
                return Err("прежняя PSE preparation ещё не отменена".into());
            }
            state.preparing = Some(identity.clone());
        }
        let started = std::time::Instant::now();
        let prepared = self.preparation.poll(
            open.operation_id,
            open.show_id,
            open.generation,
            &open.file.sha256,
            &open.path,
        );
        let analysis = match prepared {
            Ok(super::super::pse_preparation::PreparationStatus::Pending) => {
                return Ok(PseOpenStatus::Preparing);
            }
            Ok(super::super::pse_preparation::PreparationStatus::Ready(analysis)) => analysis,
            Ok(super::super::pse_preparation::PreparationStatus::Failed(error)) | Err(error) => {
                let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
                if state.preparing.as_ref() == Some(&identity) {
                    state.preparing = None;
                }
                return Err(error);
            }
        };
        let open_operation = operation(open.operation_id, OoxmlPlayerAction::Open, &open);
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.stopped || state.lease.is_some() || state.preparing.as_ref() != Some(&identity) {
            return Err("PSE Open устарел или прежний resource ещё не освобождён".into());
        }
        state.preparing = None;
        let (_slides, interactive_regions, interactive_triggers, embedded_media) =
            analysis.as_ref().clone();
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
            reset_requested: false,
        });
        state.player = None;
        state.detached = false;
        state.cleanup_unconfirmed = None;
        state.activations.clear();
        state.operations.push_back(PendingOperation {
            operation: open_operation,
            claimed_by: None,
        });
        presentator_diagnostics::jlog!(
            "[AgentPse] OPEN_PREPARED show={} generation={} elapsed_ms={}",
            open.show_id,
            open.generation,
            started.elapsed().as_millis()
        );
        drop(state);
        self.wake();
        Ok(PseOpenStatus::Ready)
    }

    fn enqueue(&self, operation: OoxmlPlayerOperation) -> Result<(), String> {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let lease = state.lease.as_ref().ok_or("нет активного PSE resource")?;
        if state.stopped {
            return Err("PSE host остановлен".into());
        }
        if lease.reset_requested && operation.action != OoxmlPlayerAction::Close {
            return Err("PSE operation отменена аварийным сбросом".into());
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
        state.operations.push_back(PendingOperation {
            operation,
            claimed_by: None,
        });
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
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.stopped {
            return Err("PSE host остановлен".into());
        }
        let lease = state.lease.as_ref().filter(|lease| lease.show_id == show_id).cloned()
            .ok_or_else(|| "PSE show identity не совпадает".to_string())?;
        let operation = close_operation(operation_id, &lease);
        let open_never_claimed = state.player.is_none()
            && state.operations.iter().any(|pending| {
                pending.operation.action == OoxmlPlayerAction::Open && pending.claimed_by.is_none()
            });
        let cleanup_error = state.cleanup_unconfirmed.clone();
        if state.detached || open_never_claimed || cleanup_error.is_some() {
            if state.player.is_some() || state.events.len() >= MAX_EVENTS {
                return Err("PSE Close без frontend не имеет доказанного resource state или terminal queue заполнена".into());
            }
            // Released detach подтверждает уничтожение viewer. Unclaimed Open
            // означает, что viewer ещё не создавался. Ошибка cleanup даёт Failed.
            state.operations.push_back(PendingOperation { operation: operation.clone(), claimed_by: None });
            let mut observation = closed_observation(self.instance_id, String::new(), &operation);
            if let Some(error) = cleanup_error {
                observation.phase = OoxmlPlayerPhase::Failed;
                observation.operation_outcome = Some(OoxmlOperationOutcome::Failed);
                observation.error = Some(format!("PSE resource release не подтверждён: {error}"));
            }
            accept_observation(&mut state, observation, true)
                .map_err(|error| error.to_string())?;
        } else {
            if state.operations.len() >= MAX_OPERATIONS {
                return Err("PSE operation queue заполнена".into());
            }
            state.operations.push_back(PendingOperation { operation, claimed_by: None });
        }
        drop(state);
        self.wake();
        Ok(())
    }

    pub fn mark_reset(&self, show_id: u64) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let Some(lease) = state.lease.as_mut() else {
            return false;
        };
        if lease.show_id != show_id {
            return false;
        }
        lease.reset_requested = true;
        let generation = lease.generation;
        state.activations.clear();
        fail_reset_operations(&mut state, show_id);
        drop(state);
        presentator_diagnostics::jlog!(
            "[AgentPse] PLAYER_LIFECYCLE_INVALIDATED show={show_id} generation={generation} reason=force_reset"
        );
        self.wake();
        true
    }

    pub fn close_stale(&self, operation_id: u64, current_show_id: u64) -> Result<bool, String> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.stopped {
            return Err("PSE host остановлен".into());
        }
        let Some(lease) = state.lease.as_ref() else {
            return Ok(true);
        };
        if lease.show_id == current_show_id {
            return Ok(false);
        }
        let show_id = lease.show_id;
        drop(state);
        presentator_diagnostics::jlog!(
            "[AgentPse] STALE_CLOSE_QUEUED operation={} stale_show={} current_show={}",
            operation_id,
            show_id,
            current_show_id
        );
        self.close(operation_id, show_id)?;
        Ok(true)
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
        if lease.reset_requested {
            fail_reset_operations(&mut state, lease.show_id);
        }
        state.next_player = state.next_player.saturating_add(1).max(1);
        let player = format!("agent-pse-{}-{}", self.instance_id, state.next_player);
        let operations = handoff_operations(&mut state, Some(&player))?;
        state.player = Some(player.clone());
        state.detached = false;
        drop(state);
        self.wake();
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

    pub fn validate_player_request(&self, request: &OoxmlPlayerRequest) -> ApiResult<()> {
        self.validate_runtime(request.api_version, request.runtime_instance_id.to_u64())?;
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        validate_attached_player(&state, &request.player_instance)
    }

    pub fn validate_player_observation(&self, observation: &OoxmlPlayerObservation) -> ApiResult<()> {
        self.validate_runtime(observation.api_version, observation.runtime_instance_id.to_u64())?;
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        validate_attached_player(&state, &observation.player_instance)?;
        validate_lease_identity(&state, observation)
    }

    pub fn pending(&self, request: OoxmlPlayerRequest) -> ApiResult<Vec<OoxmlPlayerOperation>> {
        self.validate_runtime(request.api_version, request.runtime_instance_id.to_u64())?;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        validate_attached_player(&state, &request.player_instance)?;
        let reset_show = state
            .lease
            .as_ref()
            .filter(|lease| lease.reset_requested)
            .map(|lease| lease.show_id);
        if let Some(show_id) = reset_show {
            fail_reset_operations(&mut state, show_id);
        }
        Ok(claim_operations(&mut state))
    }

    pub fn detach_with_cleanup(
        &self,
        request: OoxmlPlayerRequest,
        cleanup: Option<OoxmlPlayerCleanup>,
    ) -> ApiResult<()> {
        self.validate_runtime(request.api_version, request.runtime_instance_id.to_u64())?;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        validate_attached_player(&state, &request.player_instance)?;
        let close = state.lease.as_ref().and_then(|lease| {
            state.operations.iter().position(|pending| {
                pending.operation.action == OoxmlPlayerAction::Close
                    && pending.operation.show_id.to_u64() == lease.show_id
                    && pending.operation.engine_generation.to_u64() == lease.generation
            })
        });
        if let Some(index) = close.filter(|_| cleanup.is_some()) {
            let operation = state.operations[index].operation.clone();
            let previous_claim = state.operations[index].claimed_by.clone();
            state.operations[index].claimed_by = Some(request.player_instance.clone());
            let mut observation = closed_observation(self.instance_id, request.player_instance.clone(), &operation);
            if let Some(OoxmlPlayerCleanup::Failed { error }) = &cleanup {
                observation.phase = OoxmlPlayerPhase::Failed;
                observation.operation_outcome = Some(OoxmlOperationOutcome::Failed);
                observation.error = Some(bounded_cleanup_error(error));
            }
            if let Err(error) = accept_observation(&mut state, observation, false) {
                if let Some(pending) = state.operations.get_mut(index) {
                    pending.claimed_by = previous_claim;
                }
                return Err(error);
            }
            presentator_diagnostics::jlog!(
                "[AgentPse] DETACH_CLOSE player={} effect={} generation={} released={}",
                request.player_instance,
                operation.effect_id,
                operation.engine_generation,
                matches!(cleanup, Some(OoxmlPlayerCleanup::Released))
            );
        }
        if state.lease.is_some() {
            match &cleanup {
                Some(OoxmlPlayerCleanup::Released) => {
                    state.detached = true;
                    state.cleanup_unconfirmed = None;
                }
                Some(OoxmlPlayerCleanup::Failed { error }) => {
                    state.detached = false;
                    state.cleanup_unconfirmed = Some(bounded_cleanup_error(error));
                }
                None => {
                    state.detached = false;
                }
            }
        }
        handoff_operations(&mut state, None)?;
        state.player = None;
        drop(state);
        self.wake();
        Ok(())
    }

    pub fn validate_presentation(&self, observation: &OoxmlPlayerObservation) -> ApiResult<()> {
        if !matches!(observation.phase, OoxmlPlayerPhase::Ready | OoxmlPlayerPhase::Playing) {
            return Err(ApiError::invalid("PSE surface evidence применимо только к Ready/Playing"));
        }
        self.validate_runtime(observation.api_version, observation.runtime_instance_id.to_u64())?;
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        validate_attached_player(&state, &observation.player_instance)?;
        validate_lease_identity(&state, observation)?;
        if state.operations.iter().any(|pending| pending.operation.action == OoxmlPlayerAction::Close) {
            return Err(ApiError::new(ApiErrorCode::Cancelled, "PSE surface не активируется после запроса Close"));
        }
        Ok(())
    }

    pub fn observe(&self, observation: OoxmlPlayerObservation) -> ApiResult<()> {
        self.validate_runtime(observation.api_version, observation.runtime_instance_id.to_u64())?;
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        accept_observation(&mut state, observation, false)?;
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
        let started = std::time::Instant::now();
        let size = std::fs::metadata(&path)
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, format!("PSE resource metadata: {error}")))?
            .len();
        if size == 0 || size > MAX_RESOURCE_BYTES {
            return Err(ApiError::invalid(
                "PSE поддерживает PPTX размером 1 байт–256 МиБ; для большего файла выберите Native",
            ));
        }
        let mut file = std::fs::File::open(&path)
            .map_err(|error| ApiError::new(ApiErrorCode::InternalError, format!("PSE resource open: {error}")))?;
        let mut bytes = Vec::with_capacity(size as usize);
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 256 * 1024];
        loop {
            let read = std::io::Read::read(&mut file, &mut buffer)
                .map_err(|error| ApiError::new(ApiErrorCode::InternalError, format!("PSE resource read: {error}")))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            bytes.extend_from_slice(&buffer[..read]);
            if bytes.len() as u64 > MAX_RESOURCE_BYTES {
                return Err(ApiError::invalid("PSE resource превысил 256 МиБ во время чтения"));
            }
        }
        let actual = format!("{:x}", hasher.finalize());
        if !actual.eq_ignore_ascii_case(&request.resource.material_sha256) {
            return Err(ApiError::new(ApiErrorCode::InternalError, "PSE resource SHA-256 не совпадает"));
        }
        if !bytes.starts_with(b"PK\x03\x04") {
            return Err(ApiError::invalid("PSE resource не является OOXML ZIP"));
        }
        presentator_diagnostics::jlog!(
            "[AgentPse] RESOURCE_VERIFIED bytes={} elapsed_ms={}",
            bytes.len(),
            started.elapsed().as_millis()
        );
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
        let mut state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let events = state.events.drain(..).collect();
        let reset_show = state
            .lease
            .as_ref()
            .filter(|lease| lease.reset_requested)
            .map(|lease| lease.show_id);
        if let Some(show_id) = reset_show {
            fail_reset_operations(&mut state, show_id);
        }
        events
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

}

fn close_operation(operation_id: u64, lease: &Lease) -> OoxmlPlayerOperation {
    OoxmlPlayerOperation {
        effect_id: operation_id.into(),
        authority_epoch: lease.authority_epoch.into(),
        action: OoxmlPlayerAction::Close,
        engine_generation: lease.generation.into(),
        group_id: lease.show_id.into(),
        show_id: lease.show_id.into(),
        from_group_id: None,
        material_id: Some(lease.show_id.into()),
        material_sha256: lease.file.sha256.clone(),
        target_slide: None,
        target_click: None,
        suppress_auto_media: true,
        trigger: None,
        media: None,
        media_control: None,
        standalone: Some(false),
    }
}

fn closed_observation(instance_id: u64, player_instance: String, operation: &OoxmlPlayerOperation) -> OoxmlPlayerObservation {
    OoxmlPlayerObservation {
        api_version: presentator_api::APPLICATION_API_VERSION,
        runtime_instance_id: instance_id.into(),
        player_instance,
        material_id: operation.material_id.clone().unwrap_or_else(|| operation.show_id.to_u64().into()),
        material_sha256: operation.material_sha256.clone(),
        engine_generation: operation.engine_generation.clone(),
        group_id: operation.group_id.clone(),
        authority_epoch: operation.authority_epoch.clone(),
        effect_id: Some(operation.effect_id.clone()),
        operation_outcome: Some(OoxmlOperationOutcome::Completed),
        phase: OoxmlPlayerPhase::Closed,
        observed_slide: None,
        total_slides: None,
        observed_step: None,
        step_count: None,
        animation_running: None,
        navigation: None,
        trigger: None,
        media: None,
        error: None,
    }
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

fn validate_lease_identity(state: &State, observation: &OoxmlPlayerObservation) -> ApiResult<()> {
    let lease = state.lease.as_ref().ok_or_else(|| {
        ApiError::new(ApiErrorCode::StaleIdentity, "PSE resource освобождён")
    })?;
    if lease.generation != observation.engine_generation.to_u64()
        || lease.show_id != observation.group_id.to_u64()
        || lease.show_id != observation.material_id.to_u64()
        || !lease.file.sha256.eq_ignore_ascii_case(&observation.material_sha256)
    {
        return Err(ApiError::new(ApiErrorCode::StaleIdentity, "PSE observation identity не совпадает"));
    }
    Ok(())
}

fn accept_observation(state: &mut State, observation: OoxmlPlayerObservation, trusted_close: bool) -> ApiResult<()> {
    if trusted_close {
        let open_never_claimed = state.player.is_none()
            && state.operations.iter().any(|pending| {
                pending.operation.action == OoxmlPlayerAction::Open && pending.claimed_by.is_none()
            });
        let cleanup_failed = state.cleanup_unconfirmed.is_some()
            && observation.phase == OoxmlPlayerPhase::Failed
            && observation.operation_outcome == Some(OoxmlOperationOutcome::Failed);
        if (!state.detached && !open_never_claimed && !cleanup_failed) || state.player.is_some() {
            return Err(ApiError::new(ApiErrorCode::AccessDenied, "PSE trusted Close не принадлежит завершённому или не созданному viewer"));
        }
    } else {
        validate_attached_player(state, &observation.player_instance)?;
    }
    validate_lease_identity(state, &observation)?;
    if observation.error.as_ref().is_some_and(|error| error.len() > 2048) {
        return Err(ApiError::invalid("PSE error превышает 2048 байт"));
    }
    let operation_index = validate_operation_claim(state, &observation, trusted_close)?;
    if state.events.len() >= MAX_EVENTS {
        return Err(ApiError::busy("PSE observation queue заполнена"));
    }
    let closed = observation.phase == OoxmlPlayerPhase::Closed;
    let ready = matches!(observation.phase, OoxmlPlayerPhase::Ready | OoxmlPlayerPhase::Playing);
    if let Some(lease) = state.lease.as_mut() {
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
    }
    state.events.push_back(PseEvent::Observation(observation.clone()));
    if let Some(index) = operation_index {
        state.operations.remove(index);
    } else if ready {
        state.operations.retain(|pending| {
            pending.operation.action != OoxmlPlayerAction::Open
                || pending.claimed_by.as_deref() != Some(observation.player_instance.as_str())
        });
    }
    if closed {
        state.lease = None;
        state.player = None;
        state.detached = false;
        state.cleanup_unconfirmed = None;
        state.operations.clear();
    }
    Ok(())
}

fn validate_attached_player(state: &State, player: &str) -> ApiResult<()> {
    if state.player.as_deref() != Some(player) {
        return Err(ApiError::new(ApiErrorCode::StaleIdentity, "PSE player не зарегистрирован"));
    }
    Ok(())
}

fn claim_operations(state: &mut State) -> Vec<OoxmlPlayerOperation> {
    let mut claimed = Vec::new();
    for pending in &mut state.operations {
        if pending.claimed_by.is_none() {
            pending.claimed_by = state.player.clone();
            if pending.claimed_by.is_some() {
                claimed.push(pending.operation.clone());
            }
        }
    }
    claimed
}

fn handoff_operations(state: &mut State, new_player: Option<&str>) -> ApiResult<Vec<OoxmlPlayerOperation>> {
    let uncertain = state
        .operations
        .iter()
        .filter(|pending| {
            pending.claimed_by.is_some() && !pending.operation.action.replay_on_player_change()
        })
        .count();
    if state.events.len().saturating_add(uncertain) > MAX_EVENTS {
        return Err(ApiError::busy("PSE terminal event queue заполнена"));
    }
    let mut index = 0;
    while index < state.operations.len() {
        let claimed = state.operations[index].claimed_by.is_some();
        if claimed && !state.operations[index].operation.action.replay_on_player_change() {
            let pending = state.operations.remove(index).expect("operation index checked");
            state.events.push_back(PseEvent::Observation(uncertain_observation(pending.operation)));
        } else {
            if claimed {
                state.operations[index].claimed_by = None;
            }
            index += 1;
        }
    }
    if let Some(player) = new_player {
        state.player = Some(player.to_string());
        Ok(claim_operations(state))
    } else {
        Ok(Vec::new())
    }
}

fn fail_reset_operations(state: &mut State, show_id: u64) {
    loop {
        if state.events.len() >= MAX_EVENTS {
            return;
        }
        let Some(index) = state.operations.iter().position(|pending| {
            pending.operation.show_id.to_u64() == show_id
                && pending.operation.action != OoxmlPlayerAction::Close
        }) else {
            return;
        };
        let pending = state.operations.remove(index).expect("operation index checked");
        state.events.push_back(PseEvent::Observation(operation_failure(
            pending.operation,
            "операция отменена аварийным сбросом PSE",
        )));
    }
}

fn uncertain_observation(operation: OoxmlPlayerOperation) -> OoxmlPlayerObservation {
    operation_failure(
        operation,
        "результат прежнего player не подтверждён; одноразовая операция не повторяется",
    )
}

fn operation_failure(operation: OoxmlPlayerOperation, error: &str) -> OoxmlPlayerObservation {
    OoxmlPlayerObservation {
        api_version: presentator_api::APPLICATION_API_VERSION,
        runtime_instance_id: 0.into(),
        player_instance: String::new(),
        material_id: operation.material_id.unwrap_or_else(|| operation.show_id.to_u64().into()),
        material_sha256: operation.material_sha256,
        engine_generation: operation.engine_generation,
        group_id: operation.group_id,
        authority_epoch: operation.authority_epoch,
        effect_id: Some(operation.effect_id),
        operation_outcome: Some(OoxmlOperationOutcome::Failed),
        phase: OoxmlPlayerPhase::Failed,
        observed_slide: None,
        total_slides: None,
        observed_step: None,
        step_count: None,
        animation_running: None,
        navigation: None,
        trigger: None,
        media: None,
        error: Some(error.into()),
    }
}

fn validate_operation_claim(state: &State, observation: &OoxmlPlayerObservation, trusted_close: bool) -> ApiResult<Option<usize>> {
    let Some(effect_id) = observation.effect_id.as_ref() else {
        if observation.operation_outcome.is_some() {
            return Err(ApiError::invalid("PSE outcome без EffectId"));
        }
        if observation.phase == OoxmlPlayerPhase::Closed {
            return Err(ApiError::invalid("PSE Closed требует EffectId операции Close"));
        }
        return Ok(None);
    };
    let outcome = observation
        .operation_outcome
        .ok_or_else(|| ApiError::invalid("PSE operation observation без результата"))?;
    let index = state
        .operations
        .iter()
        .position(|pending| pending.operation.effect_id == *effect_id)
        .ok_or_else(|| ApiError::stale("PSE operation уже завершена или отменена"))?;
    let pending = &state.operations[index];
    if !trusted_close && pending.claimed_by.as_deref() != Some(observation.player_instance.as_str()) {
        return Err(ApiError::new(ApiErrorCode::AccessDenied, "PSE operation принадлежит другому player"));
    }
    let operation = &pending.operation;
    if operation.engine_generation != observation.engine_generation
        || operation.group_id != observation.group_id
        || operation.material_id.as_ref() != Some(&observation.material_id)
        || !operation.material_sha256.eq_ignore_ascii_case(&observation.material_sha256)
    {
        return Err(ApiError::stale("PSE operation identity не совпадает"));
    }
    if observation.phase == OoxmlPlayerPhase::Closed
        && (operation.action != OoxmlPlayerAction::Close || outcome != OoxmlOperationOutcome::Completed)
    {
        return Err(ApiError::invalid("PSE Closed требует Close Completed"));
    }
    if operation.action == OoxmlPlayerAction::Close
        && outcome == OoxmlOperationOutcome::Completed
        && observation.phase != OoxmlPlayerPhase::Closed
    {
        return Err(ApiError::invalid("PSE Close Completed требует Closed"));
    }
    Ok(Some(index))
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
        Arc::new(PseBridge {
            instance_id: 42,
            state: Mutex::new(State::default()),
            wake: Mutex::new(None),
            preparation: super::super::super::pse_preparation::PreparationWorker::with_analyzer(
                Arc::new(|_, _| Ok((Vec::new(), Vec::new(), Vec::new(), Vec::new()))),
            ),
        })
    }

    fn open_with_identity(bridge: &PseBridge, operation_id: u64, generation: u64) -> Result<PseOpenStatus, String> {
        let path = std::env::temp_dir().join(format!("pse-bridge-{}.pptx", std::process::id()));
        std::fs::write(&path, b"PK\x03\x04test").unwrap();
        let open = PseOpen {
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
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        loop {
            match bridge.open(open.clone())? {
                PseOpenStatus::Ready => return Ok(PseOpenStatus::Ready),
                PseOpenStatus::Preparing if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                PseOpenStatus::Preparing => return Err("test PSE preparation timeout".into()),
            }
        }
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
    fn ready_surface_requires_attached_current_player_and_no_close() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        bridge
            .validate_presentation(&observation(session.player_instance.clone(), 4, OoxmlPlayerPhase::Ready))
            .unwrap();
        let stale = observation(session.player_instance.clone(), 3, OoxmlPlayerPhase::Ready);
        assert_eq!(
            bridge.validate_presentation(&stale).unwrap_err().code,
            ApiErrorCode::StaleIdentity
        );
        bridge.close(5, 2).unwrap();
        assert_eq!(
            bridge
                .validate_presentation(&observation(session.player_instance, 4, OoxmlPlayerPhase::Ready))
                .unwrap_err()
                .code,
            ApiErrorCode::Cancelled
        );
    }

    #[test]
    fn stale_identity_closes_actual_old_lease_once() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        assert_eq!(bridge.close_stale(9, 7), Ok(true));
        assert_eq!(bridge.close_stale(10, 2), Ok(false));
        let pending = bridge
            .pending(OoxmlPlayerRequest {
                api_version: 1,
                runtime_instance_id: 42.into(),
                player_instance: session.player_instance.clone(),
            })
            .unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].action, OoxmlPlayerAction::Close);
        assert_eq!(pending[0].show_id.to_u64(), 2);
        let mut closed = observation(session.player_instance, 4, OoxmlPlayerPhase::Closed);
        closed.effect_id = Some(9.into());
        closed.operation_outcome = Some(OoxmlOperationOutcome::Completed);
        bridge.observe(closed).unwrap();
        assert_eq!(bridge.diagnostics().0, 0);
    }

    #[test]
    fn close_observation_identity_is_checked_before_surface_release() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        bridge.close(5, 2).unwrap();
        let mut closed = observation(session.player_instance, 4, OoxmlPlayerPhase::Closed);
        closed.effect_id = Some(5.into());
        closed.operation_outcome = Some(OoxmlOperationOutcome::Completed);
        bridge.validate_player_observation(&closed).unwrap();
        closed.engine_generation = 99.into();
        assert!(bridge.validate_player_observation(&closed).is_err());
        assert!(bridge.validate_player_request(&OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: "stale-player".into(),
        }).is_err());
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
        let mut closed = observation(session.player_instance.clone(), 4, OoxmlPlayerPhase::Closed);
        closed.effect_id = Some(5.into());
        closed.operation_outcome = Some(OoxmlOperationOutcome::Completed);
        bridge.observe(closed).unwrap();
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

    #[test]
    fn double_attach_hands_open_to_latest_player_without_stale_detach() {
        let bridge = bridge();
        open(&bridge);
        let first = attach(&bridge, 4);
        assert_eq!(first.operations.len(), 1);
        let second = attach(&bridge, 4);
        assert_eq!(second.operations.len(), 1);
        assert_eq!(second.operations[0].action, OoxmlPlayerAction::Open);
        let stale_request = OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: first.player_instance,
        };
        assert!(bridge.pending(stale_request.clone()).is_err());
        assert!(bridge.detach_with_cleanup(stale_request, None).is_err());
        bridge
            .observe(observation(second.player_instance, 4, OoxmlPlayerPhase::Ready))
            .unwrap();
        assert_eq!(bridge.diagnostics(), (1, 1, 1));
    }

    #[test]
    fn claimed_one_shot_is_failed_instead_of_replayed_after_attach() {
        let bridge = bridge();
        open(&bridge);
        let first = attach(&bridge, 4);
        bridge.navigate(8, 2, OoxmlPlayerAction::Next, None, None, false).unwrap();
        let request = OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: first.player_instance,
        };
        let pending = bridge.pending(request).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].action, OoxmlPlayerAction::Next);
        let second = attach(&bridge, 4);
        assert!(second.operations.iter().all(|operation| operation.action != OoxmlPlayerAction::Next));
        assert!(bridge.drain_events().iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(8)
                    && observation.operation_outcome == Some(presentator_api::OoxmlOperationOutcome::Failed)
        )));
    }

    #[test]
    fn detach_and_reattach_preserves_unconfirmed_open() {
        let bridge = bridge();
        open(&bridge);
        let first = attach(&bridge, 4);
        bridge.detach_with_cleanup(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: first.player_instance,
        }, None).unwrap();
        let second = attach(&bridge, 4);
        assert_eq!(second.operations.len(), 1);
        assert_eq!(second.operations[0].action, OoxmlPlayerAction::Open);
        assert_eq!(bridge.diagnostics(), (1, 1, 1));
    }

    #[test]
    fn close_is_handed_off_until_matching_closed() {
        let bridge = bridge();
        open(&bridge);
        let first = attach(&bridge, 4);
        bridge.close(5, 2).unwrap();
        let pending = bridge.pending(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: first.player_instance.clone(),
        }).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].action, OoxmlPlayerAction::Close);
        let second = attach(&bridge, 4);
        assert!(second.operations.iter().any(|operation| operation.action == OoxmlPlayerAction::Close));
        assert!(bridge.pending(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: first.player_instance,
        }).is_err());
        let mut closed = observation(second.player_instance, 4, OoxmlPlayerPhase::Closed);
        closed.effect_id = Some(5.into());
        closed.operation_outcome = Some(OoxmlOperationOutcome::Completed);
        bridge.observe(closed).unwrap();
        assert_eq!(bridge.diagnostics().0, 0);
    }

    #[test]
    fn every_claimed_one_shot_action_gets_failure_instead_of_replay() {
        let bridge = bridge();
        open(&bridge);
        let first = attach(&bridge, 4);
        let actions = [
            OoxmlPlayerAction::Next,
            OoxmlPlayerAction::Previous,
            OoxmlPlayerAction::GoToSlide,
            OoxmlPlayerAction::ActivateTrigger,
            OoxmlPlayerAction::MediaControl,
        ];
        for (index, action) in actions.into_iter().enumerate() {
            bridge.enqueue(OoxmlPlayerOperation {
                effect_id: (10 + index as u64).into(),
                authority_epoch: 0.into(),
                action,
                engine_generation: 4.into(),
                group_id: 2.into(),
                show_id: 2.into(),
                from_group_id: None,
                material_id: Some(2.into()),
                material_sha256: "a".repeat(64),
                target_slide: None,
                target_click: None,
                suppress_auto_media: false,
                trigger: None,
                media: None,
                media_control: None,
                standalone: Some(false),
            }).unwrap();
        }
        let claimed = bridge.pending(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: first.player_instance,
        }).unwrap();
        assert_eq!(claimed.len(), actions.len());
        let second = attach(&bridge, 4);
        assert!(second.operations.iter().all(|operation| operation.action.replay_on_player_change()));
        let events = bridge.drain_events();
        for effect_id in 10..15 {
            assert!(events.iter().any(|event| matches!(
                event,
                PseEvent::Observation(observation)
                    if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(effect_id)
                        && observation.operation_outcome == Some(OoxmlOperationOutcome::Failed)
            )));
        }
    }

    #[test]
    fn close_before_frontend_attach_releases_unclaimed_open() {
        let bridge = bridge();
        open(&bridge);

        bridge.close(5, 2).unwrap();

        assert_eq!(bridge.diagnostics(), (0, 0, 1));
        assert!(bridge.drain_events().iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(5)
                    && observation.phase == OoxmlPlayerPhase::Closed
        )));
    }

    #[test]
    fn detach_after_viewer_close_completes_unclaimed_pending_close() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        bridge.close(5, 2).unwrap();

        bridge.detach_with_cleanup(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: session.player_instance,
        }, Some(OoxmlPlayerCleanup::Released)).unwrap();

        assert_eq!(bridge.diagnostics(), (0, 0, 1));
        assert!(bridge.drain_events().iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(5)
                    && observation.phase == OoxmlPlayerPhase::Closed
                    && observation.operation_outcome == Some(OoxmlOperationOutcome::Completed)
        )));
    }

    #[test]
    fn close_after_viewer_detach_completes_without_another_frontend() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        bridge.detach_with_cleanup(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: session.player_instance,
        }, Some(OoxmlPlayerCleanup::Released)).unwrap();

        bridge.close(5, 2).unwrap();

        assert_eq!(bridge.diagnostics(), (0, 0, 1));
        assert!(bridge.drain_events().iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(5)
                    && observation.phase == OoxmlPlayerPhase::Closed
        )));
    }

    #[test]
    fn stale_recovery_close_after_detach_uses_same_terminal_path() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        bridge.detach_with_cleanup(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: session.player_instance,
        }, Some(OoxmlPlayerCleanup::Released)).unwrap();

        assert_eq!(bridge.close_stale(9, 7), Ok(true));
        assert_eq!(bridge.diagnostics(), (0, 0, 1));
        assert!(bridge.drain_events().iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(9)
                    && observation.phase == OoxmlPlayerPhase::Closed
        )));
    }

    #[test]
    fn failed_cleanup_never_synthesizes_closed_or_releases_lease() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        bridge.close(5, 2).unwrap();

        bridge.detach_with_cleanup(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: session.player_instance,
        }, Some(OoxmlPlayerCleanup::Failed {
            error: "viewer.destroy failed".into(),
        })).unwrap();

        assert_eq!(bridge.diagnostics().0, 1, "unconfirmed resource must retain its lease");
        let events = bridge.drain_events();
        assert!(events.iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(5)
                    && observation.phase == OoxmlPlayerPhase::Failed
                    && observation.operation_outcome == Some(OoxmlOperationOutcome::Failed)
                    && observation.error.as_deref().is_some_and(|error| error.contains("viewer.destroy"))
        )));
        assert!(!events.iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.phase == OoxmlPlayerPhase::Closed
                    && observation.operation_outcome == Some(OoxmlOperationOutcome::Completed)
        )));
        assert!(open_with_identity(&bridge, 6, 5).is_err());
    }

    #[test]
    fn close_after_failed_cleanup_returns_failure_instead_of_release() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        bridge.detach_with_cleanup(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: session.player_instance,
        }, Some(OoxmlPlayerCleanup::Failed {
            error: "media cleanup failed".into(),
        })).unwrap();

        bridge.close(5, 2).unwrap();

        assert_eq!(bridge.diagnostics().0, 1);
        let events = bridge.drain_events();
        assert!(events.iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(5)
                    && observation.phase == OoxmlPlayerPhase::Failed
                    && observation.operation_outcome == Some(OoxmlOperationOutcome::Failed)
        )));
        assert!(!events.iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation) if observation.phase == OoxmlPlayerPhase::Closed
        )));
    }

    #[test]
    fn detach_without_cleanup_evidence_keeps_close_pending_for_reattach() {
        let bridge = bridge();
        open(&bridge);
        let first = attach(&bridge, 4);
        bridge.close(5, 2).unwrap();

        bridge.detach_with_cleanup(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: first.player_instance,
        }, None).unwrap();

        assert_eq!(bridge.diagnostics(), (1, 0, 2));
        assert!(bridge.drain_events().is_empty());
        let second = attach(&bridge, 4);
        assert!(second.operations.iter().any(|operation| operation.action == OoxmlPlayerAction::Close));
        let mut closed = observation(second.player_instance, 4, OoxmlPlayerPhase::Closed);
        closed.effect_id = Some(5.into());
        closed.operation_outcome = Some(OoxmlOperationOutcome::Completed);
        bridge.observe(closed).unwrap();
        assert_eq!(bridge.diagnostics().0, 0);
    }

    #[test]
    fn reset_keeps_lease_until_matching_closed_and_cancels_open() {
        let bridge = bridge();
        open(&bridge);
        let session = attach(&bridge, 4);
        assert!(!bridge.mark_reset(7));
        assert!(bridge.mark_reset(2));
        assert_eq!(bridge.diagnostics().0, 1);
        assert!(open_with_identity(&bridge, 6, 5).is_err());
        assert!(bridge.navigate(8, 2, OoxmlPlayerAction::Next, None, None, false).is_err());
        assert!(bridge.drain_events().iter().any(|event| matches!(
            event,
            PseEvent::Observation(observation)
                if observation.effect_id.as_ref().map(|id| id.to_u64()) == Some(1)
                    && observation.operation_outcome == Some(OoxmlOperationOutcome::Failed)
        )));
        bridge.close(5, 2).unwrap();
        let pending = bridge.pending(OoxmlPlayerRequest {
            api_version: 1,
            runtime_instance_id: 42.into(),
            player_instance: session.player_instance.clone(),
        }).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].action, OoxmlPlayerAction::Close);
        let mut closed = observation(session.player_instance, 4, OoxmlPlayerPhase::Closed);
        closed.effect_id = Some(5.into());
        closed.operation_outcome = Some(OoxmlOperationOutcome::Completed);
        bridge.observe(closed).unwrap();
        assert_eq!(bridge.diagnostics().0, 0);
        assert!(open_with_identity(&bridge, 6, 5).is_ok());
    }
}

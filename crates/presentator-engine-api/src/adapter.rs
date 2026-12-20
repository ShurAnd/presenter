use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::Instant;

use presentator_core::interactive::{InteractiveRegionId, MediaIdentity, TriggerIdentity};
use presentator_core::material::{DisplayMode, MaterialKind};

use crate::{
    EngineKind, EngineObservation, PlaybackPosition, PlayerCapabilities, PlayerEvent,
    PlayerIdentity, PlayerResource,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerOpen {
    pub material: MaterialKind,
    pub display_mode: DisplayMode,
    pub target: PlaybackPosition,
    pub total_slides: Option<u32>,
    pub suppress_auto_media: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbeddedMediaControl {
    Play,
    Pause,
    Resume,
    Stop,
    Restart,
    Mute,
    Unmute,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerCommand {
    Prepare(PlayerOpen),
    Open(PlayerOpen),
    Close,
    Cancel { target_operation_id: u64 },
    ReleaseObservation,
    Rebind { from_group_id: u64, standalone: bool },
    Next,
    Previous,
    GoToSlide { slide: u32, semantic_step: Option<i32> },
    GoToClick { slide: u32, click: i32, absolute: bool },
    Recover(PlaybackPosition),
    LastViewed { slide: u32 },
    Play,
    Pause,
    Resume,
    Stop,
    Restart,
    Seek { seconds: f64, relative: bool },
    Mute(bool),
    Hyperlink(InteractiveRegionId),
    Trigger(TriggerIdentity),
    EmbeddedMedia {
        slide: u32,
        shape_id: i32,
        media: Option<MediaIdentity>,
        control: EmbeddedMediaControl,
    },
}

#[derive(Clone, Debug)]
pub struct PlayerRequest {
    pub identity: PlayerIdentity,
    pub command: PlayerCommand,
    pub deadline: Option<Instant>,
}

impl PlayerRequest {
    pub fn validate(&self) -> Result<(), PlayerSubmission> {
        if self.identity.engine == EngineKind::None
            || (self.identity.operation_id == 0
                && !matches!(self.command, PlayerCommand::Close | PlayerCommand::ReleaseObservation))
        {
            return Err(PlayerSubmission::Rejected(
                "player identity содержит пустой engine или operation".into(),
            ));
        }
        if self.identity.material_sha256.is_empty() {
            return Err(PlayerSubmission::Rejected(
                "player identity не содержит Material SHA-256".into(),
            ));
        }
        let invalid_slide = match self.command {
            PlayerCommand::GoToSlide { slide, .. }
            | PlayerCommand::GoToClick { slide, .. }
            | PlayerCommand::LastViewed { slide } => slide == 0,
            PlayerCommand::Seek { seconds, .. } => !seconds.is_finite(),
            PlayerCommand::Cancel { target_operation_id } => target_operation_id == 0,
            _ => false,
        };
        if invalid_slide {
            return Err(PlayerSubmission::Rejected(
                "player command содержит некорректную позицию или operation".into(),
            ));
        }
        if matches!(self.deadline, Some(deadline) if deadline <= Instant::now()) {
            return Err(PlayerSubmission::Cancelled(
                "player request истёк до постановки".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerSubmission {
    Accepted,
    Dispatched,
    Rejected(String),
    Busy(String),
    Cancelled(String),
    Failed(String),
    Unconfirmed(String),
    Unsupported(String),
}

impl PlayerSubmission {
    pub fn is_accepted(&self) -> bool {
        matches!(self, Self::Accepted | Self::Dispatched)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilitySupport {
    Supported,
    Unsupported,
    Unknown,
}

#[derive(Clone, Debug, Default)]
pub struct PlayerDiagnostics {
    pub observed: Option<EngineObservation>,
    pub resource: Option<PlayerResource>,
    pub last_progress: Option<String>,
    pub last_error: Option<String>,
}

pub trait PlayerAdapter {
    fn capabilities(&self) -> PlayerCapabilities;

    fn supports(&self, command: &PlayerCommand) -> CapabilitySupport {
        self.capabilities().supports(command)
    }

    fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission;

    fn poll_events(&mut self, _events: &mut Vec<PlayerEvent>) {}

    fn diagnostics(&self) -> PlayerDiagnostics {
        PlayerDiagnostics::default()
    }
}

pub type PlayerAdapterFactory =
    Arc<dyn Fn() -> Box<dyn PlayerAdapter> + Send + Sync + 'static>;

#[derive(Clone)]
pub struct PlayerDescriptor {
    pub engine: EngineKind,
    pub capabilities: PlayerCapabilities,
    pub factory: PlayerAdapterFactory,
}

impl fmt::Debug for PlayerDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PlayerDescriptor")
            .field("engine", &self.engine)
            .field("capabilities", &self.capabilities)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerRegistrationError {
    Duplicate(EngineKind),
    Unknown(EngineKind),
    Resolution(String),
}

impl fmt::Display for PlayerRegistrationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(engine) => write!(formatter, "player adapter уже зарегистрирован: {engine:?}"),
            Self::Unknown(engine) => write!(formatter, "player adapter не зарегистрирован: {engine:?}"),
            Self::Resolution(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for PlayerRegistrationError {}

#[derive(Default)]
pub struct PlayerRegistry {
    descriptors: BTreeMap<EngineKind, PlayerDescriptor>,
}

impl PlayerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        descriptor: PlayerDescriptor,
    ) -> Result<(), PlayerRegistrationError> {
        if self.descriptors.contains_key(&descriptor.engine) {
            return Err(PlayerRegistrationError::Duplicate(descriptor.engine));
        }
        self.descriptors.insert(descriptor.engine, descriptor);
        Ok(())
    }

    pub fn descriptor(
        &self,
        engine: EngineKind,
    ) -> Result<&PlayerDescriptor, PlayerRegistrationError> {
        self.descriptors
            .get(&engine)
            .ok_or(PlayerRegistrationError::Unknown(engine))
    }

    pub fn resolve(
        &self,
        material: Option<MaterialKind>,
        display_mode: DisplayMode,
    ) -> Result<&PlayerDescriptor, PlayerRegistrationError> {
        let engine = EngineKind::resolve(material, display_mode)
            .map_err(|error| PlayerRegistrationError::Resolution(error.to_string()))?;
        self.descriptor(engine)
    }

    pub fn create(
        &self,
        engine: EngineKind,
    ) -> Result<Box<dyn PlayerAdapter>, PlayerRegistrationError> {
        Ok((self.descriptor(engine)?.factory)())
    }

    pub fn len(&self) -> usize {
        self.descriptors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.descriptors.is_empty()
    }
}

pub fn unsupported(command: &PlayerCommand) -> PlayerSubmission {
    PlayerSubmission::Unsupported(format!("операция не поддерживается player adapter: {command:?}"))
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use crate::PlayerEventKind;
    use std::collections::VecDeque;

    pub struct MockHtmlPlayer {
        events: VecDeque<PlayerEvent>,
        open: Option<PlayerIdentity>,
        closing: bool,
        capacity: usize,
        panic_on_submit: bool,
        lose_worker: bool,
        fail_open: Option<String>,
        fail_close: bool,
    }

    impl MockHtmlPlayer {
        pub fn new() -> Self {
            Self {
                events: VecDeque::new(),
                open: None,
                closing: false,
                capacity: 1,
                panic_on_submit: false,
                lose_worker: false,
                fail_open: None,
                fail_close: false,
            }
        }

        pub fn with_capacity(capacity: usize) -> Self {
            Self { capacity, ..Self::new() }
        }

        pub fn panic_on_submit(&mut self) {
            self.panic_on_submit = true;
        }

        pub fn lose_worker(&mut self) {
            self.lose_worker = true;
        }

        pub fn fail_open(&mut self, error: impl Into<String>) {
            self.fail_open = Some(error.into());
        }

        pub fn fail_close(&mut self) {
            self.fail_close = true;
        }

        pub fn is_open(&self) -> bool {
            self.open.is_some()
        }

        pub fn closed_without_release(&mut self) {
            let Some(identity) = self.open.clone() else { return };
            self.events.push_back(PlayerEvent::new(
                identity,
                PlayerEventKind::Closed,
            ));
        }

        pub fn finish_close(&mut self) {
            let Some(identity) = self.open.clone() else { return };
            self.events.push_back(PlayerEvent::new(
                identity.clone(),
                PlayerEventKind::Closed,
            ));
            self.events.push_back(PlayerEvent::new(
                identity,
                PlayerEventKind::ResourceReleased,
            ));
            self.open = None;
            self.closing = false;
        }

        pub fn descriptor() -> PlayerDescriptor {
            PlayerDescriptor {
                engine: EngineKind::Html,
                capabilities: PlayerCapabilities {
                    first_frame_observation: true,
                    confirmed_release: true,
                    ..PlayerCapabilities::default()
                },
                factory: Arc::new(|| Box::new(Self::new())),
            }
        }
    }

    impl PlayerAdapter for MockHtmlPlayer {
        fn capabilities(&self) -> PlayerCapabilities {
            PlayerCapabilities {
                first_frame_observation: true,
                confirmed_release: true,
                ..PlayerCapabilities::default()
            }
        }

        fn try_submit(&mut self, request: PlayerRequest) -> PlayerSubmission {
            if self.panic_on_submit {
                panic!("MockHtmlPlayer injected panic");
            }
            if self.lose_worker {
                return PlayerSubmission::Unconfirmed(
                    "MockHtmlPlayer worker завершился без результата".into(),
                );
            }
            if let Err(error) = request.validate() {
                return error;
            }
            if request.identity.engine != EngineKind::Html {
                return PlayerSubmission::Rejected(
                    "MockHtmlPlayer получил identity другого engine".into(),
                );
            }
            if self.supports(&request.command) == CapabilitySupport::Unsupported {
                return unsupported(&request.command);
            }
            if matches!(request.command, PlayerCommand::Open(_)) && self.capacity == 0 {
                return PlayerSubmission::Busy("MockHtmlPlayer queue заполнена".into());
            }
            if matches!(request.command, PlayerCommand::Open(_)) {
                if let Some(error) = self.fail_open.clone() {
                    return PlayerSubmission::Failed(error);
                }
            }
            if matches!(request.command, PlayerCommand::Close) && self.closing {
                return PlayerSubmission::Accepted;
            }
            if matches!(request.command, PlayerCommand::Close) && self.fail_close {
                return PlayerSubmission::Failed(
                    "MockHtmlPlayer Close после создания ресурса".into(),
                );
            }
            match request.command {
                PlayerCommand::Open(_) if self.closing => {
                    PlayerSubmission::Busy("MockHtmlPlayer Closing".into())
                }
                PlayerCommand::Open(_) if self.open.is_some() => {
                    PlayerSubmission::Busy("MockHtmlPlayer уже открыт".into())
                }
                PlayerCommand::Open(_) => {
                    self.events.push_back(PlayerEvent::new(
                        request.identity.clone(),
                        PlayerEventKind::CommandAccepted(
                            crate::PlayerOperationKind::Open,
                        ),
                    ));
                    self.events.push_back(PlayerEvent::new(
                        request.identity.clone(),
                        PlayerEventKind::ResourceCreated { surface: None },
                    ));
                    self.events.push_back(PlayerEvent::new(
                        request.identity.clone(),
                        PlayerEventKind::Opened,
                    ));
                    self.events.push_back(PlayerEvent::new(
                        request.identity.clone(),
                        PlayerEventKind::FirstFrame,
                    ));
                    self.events.push_back(PlayerEvent::new(
                        request.identity.clone(),
                        PlayerEventKind::Shown,
                    ));
                    self.open = Some(request.identity);
                    PlayerSubmission::Accepted
                }
                PlayerCommand::Close => {
                    if self.open.is_none() {
                        return PlayerSubmission::Rejected(
                            "MockHtmlPlayer не открыт".into(),
                        );
                    }
                    self.closing = true;
                    self.events.push_back(PlayerEvent::new(
                        request.identity,
                        PlayerEventKind::CloseRequested,
                    ));
                    PlayerSubmission::Dispatched
                }
                PlayerCommand::Prepare(_) => PlayerSubmission::Accepted,
                _ => unsupported(&request.command),
            }
        }

        fn poll_events(&mut self, events: &mut Vec<PlayerEvent>) {
            events.extend(self.events.drain(..));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_is_explicit_and_lazy() {
        let mut registry = PlayerRegistry::new();
        registry.register(test_support::MockHtmlPlayer::descriptor()).unwrap();
        assert_eq!(registry.len(), 1);
        assert!(registry.descriptor(EngineKind::Html).is_ok());
        assert!(registry.create(EngineKind::Html).is_ok());
        assert!(matches!(
            registry.register(test_support::MockHtmlPlayer::descriptor()),
            Err(PlayerRegistrationError::Duplicate(EngineKind::Html))
        ));
        assert!(matches!(
            registry.descriptor(EngineKind::Pdf),
            Err(PlayerRegistrationError::Unknown(EngineKind::Pdf))
        ));
    }
}


#[cfg(test)]
mod contract_tests {
    use super::*;
    use crate::{
        EngineGeneration, PlayerApply, PlayerEventKind, PlayerPhase, PlayerResource, PlayerScope,
        PlayerSlot, PlayerStartDecision,
    };
    use test_support::MockHtmlPlayer;

    fn identity(engine: EngineKind, generation: u64) -> PlayerIdentity {
        PlayerIdentity {
            scope: PlayerScope {
                runtime_instance: 1,
                session_id: 7,
                session_epoch: 9,
                group_id: 22,
            },
            show_id: 33,
            generation: EngineGeneration(generation),
            player: generation,
            operation_id: generation * 100,
            material_sha256: "a".repeat(64),
            engine,
        }
    }

    fn open_command() -> PlayerCommand {
        PlayerCommand::Open(PlayerOpen {
            material: MaterialKind::Image,
            display_mode: DisplayMode::Native,
            target: PlaybackPosition::default(),
            total_slides: None,
            suppress_auto_media: false,
        })
    }

    struct Fixture {
        adapter: MockHtmlPlayer,
        slot: PlayerSlot,
        identity: PlayerIdentity,
    }

    impl Fixture {
        fn new() -> Self {
            let identity = identity(EngineKind::Html, 1);
            let mut slot = PlayerSlot::new();
            assert_eq!(slot.start(identity.clone()).decision, PlayerStartDecision::Start);
            Self {
                adapter: MockHtmlPlayer::new(),
                slot,
                identity,
            }
        }

        fn request(&self, command: PlayerCommand) -> PlayerRequest {
            PlayerRequest {
                identity: self.identity.clone(),
                command,
                deadline: None,
            }
        }

        fn open(&mut self) -> PlayerSubmission {
            self.adapter.try_submit(self.request(open_command()))
        }

        fn close(&mut self) -> PlayerSubmission {
            self.adapter.try_submit(self.request(PlayerCommand::Close))
        }

        fn drain(&mut self) -> Vec<PlayerApply> {
            let mut events = Vec::new();
            self.adapter.poll_events(&mut events);
            events
                .into_iter()
                .map(|event| self.slot.apply(event))
                .collect()
        }

        fn shown(&mut self) {
            assert_eq!(self.open(), PlayerSubmission::Accepted);
            self.drain();
            assert_eq!(self.slot.current().unwrap().phase(), PlayerPhase::Shown);
        }
    }

    #[test]
    fn a01_registration_and_engine_selection() {
        let mut registry = PlayerRegistry::new();
        registry.register(MockHtmlPlayer::descriptor()).unwrap();
        assert_eq!(registry.len(), 1);
        assert!(registry.create(EngineKind::Html).is_ok());
        assert_eq!(
            EngineKind::resolve(Some(MaterialKind::PowerPoint), DisplayMode::Pse),
            Ok(EngineKind::OoxmlPowerPoint)
        );
        assert!(EngineKind::resolve(Some(MaterialKind::Pdf), DisplayMode::Raster).is_err());
    }

    #[test]
    fn a02_unsupported_operation_is_explicit() {
        let mut fixture = Fixture::new();
        assert!(matches!(
            fixture.adapter.try_submit(fixture.request(PlayerCommand::Next)),
            PlayerSubmission::Unsupported(_)
        ));
        assert!(fixture.drain().is_empty());
    }

    #[test]
    fn a03_open_uses_the_supplied_identity() {
        let mut fixture = Fixture::new();
        assert_eq!(fixture.open(), PlayerSubmission::Accepted);
        fixture.drain();
        assert_eq!(fixture.slot.current().unwrap().identity(), &fixture.identity);
        assert_eq!(fixture.slot.current().unwrap().phase(), PlayerPhase::Shown);
    }

    #[test]
    fn a04_repeated_open_does_not_create_second_player() {
        let mut fixture = Fixture::new();
        fixture.shown();
        assert_eq!(fixture.slot.start(fixture.identity.clone()).decision, PlayerStartDecision::Existing);
        assert!(matches!(fixture.open(), PlayerSubmission::Busy(_)));
        assert!(fixture.drain().is_empty());
    }

    #[test]
    fn a05_open_during_closing_is_busy() {
        let mut fixture = Fixture::new();
        fixture.shown();
        assert_eq!(fixture.close(), PlayerSubmission::Dispatched);
        assert!(matches!(fixture.open(), PlayerSubmission::Busy(_)));
    }

    #[test]
    fn a06_failure_before_resource_creation() {
        let mut fixture = Fixture::new();
        fixture.adapter.fail_open("injected before create");
        assert!(matches!(fixture.open(), PlayerSubmission::Failed(_)));
        assert!(!fixture.adapter.is_open());
        assert_eq!(fixture.slot.current().unwrap().resource(), PlayerResource::NotCreated);
        assert!(fixture.drain().is_empty());
    }

    #[test]
    fn a07_failure_after_resource_creation_retains_ownership() {
        let mut fixture = Fixture::new();
        fixture.shown();
        fixture.adapter.fail_close();
        assert!(matches!(fixture.close(), PlayerSubmission::Failed(_)));
        assert!(fixture.adapter.is_open());
        assert_eq!(fixture.slot.current().unwrap().resource(), PlayerResource::Created);
    }

    #[test]
    fn a08_first_frame_and_shown_are_separate_evidence() {
        let mut fixture = Fixture::new();
        assert_eq!(fixture.open(), PlayerSubmission::Accepted);
        fixture.drain();
        let evidence = fixture.slot.current().unwrap().evidence();
        assert!(evidence.opened && evidence.first_frame && evidence.shown);
        assert!(!evidence.resource_released);
    }

    #[test]
    fn a09_close_and_resource_release() {
        let mut fixture = Fixture::new();
        fixture.shown();
        assert_eq!(fixture.close(), PlayerSubmission::Dispatched);
        fixture.drain();
        assert!(fixture.slot.current().unwrap().evidence().close_requested);
        fixture.adapter.finish_close();
        fixture.drain();
        fixture.slot.reap();
        assert!(fixture.slot.current().is_none());
    }

    #[test]
    fn a10_closed_without_release_is_retained() {
        let mut fixture = Fixture::new();
        fixture.shown();
        fixture.close();
        fixture.drain();
        fixture.adapter.closed_without_release();
        fixture.drain();
        assert_eq!(fixture.slot.current().unwrap().phase(), PlayerPhase::Closed);
        assert_ne!(fixture.slot.current().unwrap().resource(), PlayerResource::Released);
    }

    #[test]
    fn a11_release_after_timeout_is_addressed_to_original_player() {
        let mut fixture = Fixture::new();
        fixture.shown();
        fixture.slot.apply(PlayerEvent::with_detail(
            fixture.identity.clone(),
            PlayerEventKind::Timeout,
            "injected timeout",
        ));
        assert_eq!(fixture.slot.current().unwrap().resource(), PlayerResource::Unknown);
        fixture.adapter.finish_close();
        fixture.drain();
        assert_eq!(fixture.slot.current().unwrap().resource(), PlayerResource::Released);
    }

    #[test]
    fn a12_repeated_close_does_not_dispatch_twice() {
        let mut fixture = Fixture::new();
        fixture.shown();
        assert_eq!(fixture.close(), PlayerSubmission::Dispatched);
        fixture.drain();
        assert_eq!(fixture.close(), PlayerSubmission::Accepted);
        assert!(fixture.drain().is_empty());
    }

    #[test]
    fn a13_stale_generation_is_ignored() {
        let mut fixture = Fixture::new();
        fixture.shown();
        let stale = PlayerEvent::new(identity(EngineKind::Html, 99), PlayerEventKind::Shown);
        assert_eq!(fixture.slot.apply(stale), PlayerApply::Stale);
        assert_eq!(fixture.slot.current().unwrap().identity().generation.0, 1);
    }

    #[test]
    fn a14_stale_session_is_ignored() {
        let mut fixture = Fixture::new();
        fixture.shown();
        let mut stale = fixture.identity.clone();
        stale.scope.session_id = 99;
        assert_eq!(fixture.slot.apply(PlayerEvent::new(stale, PlayerEventKind::Shown)), PlayerApply::Stale);
        assert_eq!(fixture.slot.current().unwrap().identity().scope.session_id, 7);
    }

    #[test]
    fn a15_reconnect_does_not_reopen_existing_player() {
        let mut fixture = Fixture::new();
        fixture.shown();
        let original = fixture.slot.current().unwrap().identity().clone();
        let mut reconnected = fixture.request(open_command());
        reconnected.identity.scope.session_id = 8;
        reconnected.identity.operation_id += 1;
        assert!(matches!(fixture.adapter.try_submit(reconnected), PlayerSubmission::Busy(_)));
        assert_eq!(fixture.slot.current().unwrap().identity(), &original);
    }

    #[test]
    fn a16_display_mode_change_changes_engine_identity() {
        let mut fixture = Fixture::new();
        fixture.shown();
        let native = identity(EngineKind::NativePowerPoint, 2);
        let pse = identity(EngineKind::OoxmlPowerPoint, 3);
        let raster = identity(EngineKind::Raster, 4);
        assert_ne!(native.engine, pse.engine);
        assert_ne!(native.engine, raster.engine);
        let decision = fixture.slot.start(raster.clone());
        assert_eq!(decision.decision, PlayerStartDecision::Start);
        assert_eq!(decision.retire, Some(fixture.identity));
        assert_eq!(fixture.slot.current().unwrap().identity().engine, EngineKind::Raster);
    }

    #[test]
    fn a17_cancelled_queued_start_never_reaches_adapter() {
        let mut fixture = Fixture::new();
        fixture.shown();
        fixture.close();
        fixture.drain();
        let queued = identity(EngineKind::Html, 2);
        assert_eq!(fixture.slot.start(queued.clone()).decision, PlayerStartDecision::Queue);
        let mut cancel = queued;
        cancel.operation_id += 1;
        assert_eq!(fixture.slot.close(&cancel), PlayerApply::CancelledQueued);
        assert!(fixture.drain().is_empty());
    }

    #[test]
    fn a18_adapter_queue_overflow_is_busy() {
        let mut fixture = Fixture::new();
        fixture.adapter = MockHtmlPlayer::with_capacity(0);
        assert!(matches!(fixture.open(), PlayerSubmission::Busy(_)));
        assert!(fixture.drain().is_empty());
    }

    #[test]
    fn a19_worker_loss_is_unconfirmed() {
        let mut fixture = Fixture::new();
        fixture.adapter.lose_worker();
        assert!(matches!(fixture.open(), PlayerSubmission::Unconfirmed(_)));
        assert_eq!(fixture.slot.current().unwrap().phase(), PlayerPhase::Preparing);
    }

    #[test]
    fn a20_adapter_panic_does_not_fabricate_release() {
        let mut fixture = Fixture::new();
        fixture.adapter.panic_on_submit();
        let request = fixture.request(open_command());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fixture.adapter.try_submit(request)
        }));
        assert!(result.is_err());
        fixture.slot.apply(PlayerEvent::new(
            fixture.identity.clone(),
            PlayerEventKind::Panicked,
        ));
        assert_eq!(fixture.slot.current().unwrap().phase(), PlayerPhase::Failed);
        assert_ne!(fixture.slot.current().unwrap().resource(), PlayerResource::Released);
    }

    #[test]
    fn a21_agents_fail_independently() {
        let mut slow = Fixture::new();
        let mut healthy = Fixture::new();
        slow.shown();
        slow.close();
        assert!(matches!(slow.open(), PlayerSubmission::Busy(_)));
        assert_eq!(healthy.open(), PlayerSubmission::Accepted);
        healthy.drain();
        assert_eq!(healthy.slot.current().unwrap().phase(), PlayerPhase::Shown);
    }

    #[test]
    fn a22_unconfirmed_result_has_no_success_evidence() {
        let mut fixture = Fixture::new();
        fixture.adapter.lose_worker();
        assert!(matches!(fixture.open(), PlayerSubmission::Unconfirmed(_)));
        assert!(!fixture.slot.current().unwrap().evidence().shown);
    }

    #[test]
    fn a23_dispatched_action_is_not_replayed_after_reconnect() {
        let mut fixture = Fixture::new();
        fixture.shown();
        assert_eq!(fixture.close(), PlayerSubmission::Dispatched);
        fixture.drain();
        let mut duplicate = fixture.request(PlayerCommand::Close);
        duplicate.identity.scope.session_id = 8;
        assert_eq!(fixture.adapter.try_submit(duplicate), PlayerSubmission::Accepted);
        assert!(fixture.drain().is_empty());
    }

    #[test]
    fn a24_mock_html_proves_extension_boundary() {
        let mut registry = PlayerRegistry::new();
        registry.register(MockHtmlPlayer::descriptor()).unwrap();
        let mut adapter = registry.create(EngineKind::Html).unwrap();
        let mut fixture = Fixture::new();
        assert_eq!(fixture.open(), PlayerSubmission::Accepted);
        fixture.drain();
        assert!(matches!(
            adapter.try_submit(fixture.request(PlayerCommand::Next)),
            PlayerSubmission::Unsupported(_)
        ));
        assert_eq!(fixture.close(), PlayerSubmission::Dispatched);
        fixture.adapter.finish_close();
        fixture.drain();
        fixture.slot.reap();
        assert!(fixture.slot.current().is_none());
    }

    #[test]
    fn a25_shutdown_retains_resource_until_release() {
        let mut fixture = Fixture::new();
        fixture.shown();
        let shutdown = fixture.slot.shutdown();
        assert_eq!(shutdown.retained, 1);
        assert_eq!(fixture.slot.start(identity(EngineKind::Html, 2)).decision, PlayerStartDecision::Rejected);
        fixture.adapter.finish_close();
        fixture.drain();
        fixture.slot.reap();
        assert!(fixture.slot.current().is_none());
    }
}

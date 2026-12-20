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

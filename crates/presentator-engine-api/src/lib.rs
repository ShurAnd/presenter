mod adapter;
mod contracts;
mod image;
mod lifecycle;
mod media;
mod navigation;
mod player;
pub mod powerpoint;

pub use media::{AudioCommand, AudioEvent, AudioInfo, AudioState, Deck, TrackInfo};
pub use adapter::{
    unsupported, CapabilitySupport, EmbeddedMediaControl, PlayerAdapter, PlayerAdapterFactory,
    PlayerCommand, PlayerDescriptor, PlayerDiagnostics, PlayerOpen, PlayerRegistrationError,
    PlayerRegistry, PlayerRequest, PlayerSubmission,
};
pub use contracts::{
    EngineCapabilities, EngineGeneration, EngineIdentity, EngineKind, EngineObservation,
    EngineOperation, EngineRequest, EngineResolutionError, ExecutionOutcome, PlaybackPhase,
    PlaybackPosition, PlayerCapabilities, RecoveryCapability, ReleaseOutcome, RequestId,
    VideoObservation,
};
pub use image::{AlphaRepresentation, ImageBuffer, ImageBufferError, PixelFormat};
pub use lifecycle::{EngineObservationQueue, EngineResourceLedger, EngineResourceState};
pub use navigation::{
    AgentNavigationPhase, AgentNavigationSnapshot, NavigationIntentSnapshot, NavigationIntentSource,
    NavigationObservation, NavigationOutcome, NavigationPosition, NavigationSynchronization,
};
pub use player::{
    PlayerApply, PlayerEvidence, PlayerEvent, PlayerEventKind, PlayerIdentity, PlayerInstanceId,
    PlayerOperation, PlayerOperationId, PlayerOperationKind, PlayerPhase, PlayerRecord,
    PlayerResource, PlayerScope, PlayerShutdown, PlayerSlot, PlayerSlotPolicy, PlayerStart,
    PlayerStartDecision,
};

mod contracts;
mod image;
mod lifecycle;
mod media;
mod navigation;
pub mod powerpoint;

pub use media::{AudioCommand, AudioEvent, AudioInfo, AudioState, Deck, TrackInfo};
pub use contracts::{
    EngineCapabilities, EngineGeneration, EngineIdentity, EngineKind, EngineObservation,
    EngineOperation, EngineRequest, ExecutionOutcome, PlaybackPhase, PlaybackPosition,
    ReleaseOutcome, RequestId, VideoObservation,
};
pub use image::{AlphaRepresentation, ImageBuffer, ImageBufferError, PixelFormat};
pub use lifecycle::{EngineObservationQueue, EngineResourceLedger, EngineResourceState};
pub use navigation::{
    AgentNavigationPhase, AgentNavigationSnapshot, NavigationIntentSnapshot, NavigationIntentSource,
    NavigationObservation, NavigationOutcome, NavigationPosition, NavigationSynchronization,
};

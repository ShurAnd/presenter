//! Стабильный frontend contract поверх единственного Application Runtime.
//!
//! Crate не зависит от GUI, Tauri, concrete Windows adapters и transport
//! composition. Внешние DTO отделены от внутренних AppCommand/ApplicationSnapshot.

pub mod commands;
pub mod error;
pub mod events;
pub mod fleet_setup;
pub mod identity;
pub mod lifecycle;
pub mod probe;
pub mod resources;
pub mod secrets;
pub mod snapshots;
pub mod submission;
pub mod trusted;
pub mod version;

pub use commands::{map_user_command, UserCommand, UserWorkflowAdapter};
pub use error::{ApiError, ApiErrorCode, ApiResult};
pub use events::{EventBatch, EventEnvelope, EventSubscription, FrontendEvent, OperationOutcomeDto};
pub use fleet_setup::*;
pub use identity::*;
pub use lifecycle::{ApplicationRuntimeOwner, LifecycleStatusDto};
pub use resources::{
    ImageFormatDto, OoxmlResource, OoxmlResourceRef, OoxmlResourceRequest, PreviewResource,
    PreviewResourceMetadata, PreviewResourceRef, PreviewResourceRequest, ThumbnailResource,
    ThumbnailResourceMetadata, ThumbnailResourceRequest, MAX_OOXML_RESOURCE_BYTES,
    MAX_PREVIEW_RESOURCE_BYTES,
};
pub use secrets::{SecretCommandRequest, SecretString, SecretUserCommand};
pub use snapshots::*;
pub use submission::{
    ApplicationApi, CancelCommandRequest, CancellationReceipt, CancellationStatus, CommandReceipt,
    CommandRequest, CommandResultRequest, CommandStatus, ShowDispatchDto,
};
pub use trusted::{
    effect_identity, EffectPumpReport, MaterialEffectExecutor, OoxmlCapabilities,
    OoxmlCapability, OoxmlInteractionResult, OoxmlInteractionStatus, OoxmlMediaObservation,
    OoxmlOperationOutcome, OoxmlPlayerAction, OoxmlPlayerAttachRequest, OoxmlPlayerCleanup, OoxmlPlayerInteractionRequest,
    OoxmlPlayerMediaRequest, OoxmlPlayerObservation, OoxmlPlayerOperation, OoxmlPlayerPhase, OoxmlPlayerRequest,
    OoxmlPlayerSession, OoxmlPlayerTriggerRequest, OoxmlProbeRegion, OoxmlProbeRegionsRequest, PlatformEffectExecutor,
    TrustedEffectDispatcher, TrustedEffectIdentity,
    TrustedExecution, TrustedResult,
};
pub use version::{ApiVersioned, APPLICATION_API_VERSION};

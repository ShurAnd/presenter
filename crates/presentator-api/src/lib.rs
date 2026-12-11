//! Стабильный frontend contract поверх единственного Application Runtime.
//!
//! Crate не зависит от GUI, Tauri, concrete Windows adapters и transport
//! composition. Внешние DTO отделены от внутренних AppCommand/ApplicationSnapshot.

pub mod commands;
pub mod error;
pub mod events;
pub mod identity;
pub mod resources;
pub mod snapshots;
pub mod submission;
pub mod version;

pub use commands::{map_user_command, UserCommand, UserWorkflowAdapter};
pub use error::{ApiError, ApiErrorCode, ApiResult};
pub use events::{EventBatch, EventEnvelope, EventSubscription, FrontendEvent, OperationOutcomeDto};
pub use identity::*;
pub use resources::{
    ImageFormatDto, PreviewResource, PreviewResourceMetadata, PreviewResourceRef,
    PreviewResourceRequest, MAX_PREVIEW_RESOURCE_BYTES,
};
pub use snapshots::*;
pub use submission::{
    ApplicationApi, CancelCommandRequest, CancellationReceipt, CancellationStatus, CommandReceipt,
    CommandRequest, CommandResultRequest, CommandStatus, ShowDispatchDto,
};
pub use version::{ApiVersioned, APPLICATION_API_VERSION};

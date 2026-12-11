//! Стабильный frontend contract поверх единственного Application Runtime.
//!
//! Crate не зависит от GUI, Tauri, concrete Windows adapters и transport
//! composition. Внешние DTO отделены от внутренних AppCommand/ApplicationSnapshot.

pub mod commands;
pub mod error;
pub mod identity;
pub mod version;

pub use commands::{map_user_command, UserCommand, UserWorkflowAdapter};
pub use error::{ApiError, ApiErrorCode, ApiResult};
pub use identity::*;
pub use version::{ApiVersioned, APPLICATION_API_VERSION};

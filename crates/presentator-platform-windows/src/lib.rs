mod clock;
pub mod file_lock;
mod secrets;

pub use clock::{local_time, SystemClock};
pub use secrets::{protect, unprotect, DpapiSecretProtector};

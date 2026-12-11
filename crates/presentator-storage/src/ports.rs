use std::path::Path;
use std::time::Duration;

pub trait FileLockGuard {}

pub trait FileLockProvider: Send + Sync {
    fn acquire(&self, path: &Path) -> Result<Box<dyn FileLockGuard>, String>;
    fn acquire_with(
        &self,
        path: &Path,
        wait: Duration,
    ) -> Result<Box<dyn FileLockGuard>, String>;
}

pub trait ConfigFileLockGuard {}

pub trait ConfigFileLockProvider: Send + Sync {
    fn acquire(&self, path: &Path) -> Result<Box<dyn ConfigFileLockGuard>, String>;
}

pub trait FileSafety: Send + Sync {
    fn is_plain_dir(&self, path: &Path) -> bool;
    /// `None` означает, что ёмкость на этой платформе не подтверждена.
    fn free_space(&self, path: &Path) -> Option<u64>;
}

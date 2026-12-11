use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LOCK_WAIT: Duration = Duration::from_millis(500);
const LOCK_POLL: Duration = Duration::from_millis(10);

/// Блокировка read-modify-write настроек Vinteo. Активный PID не удаляется;
/// на не-Windows чужая блокировка считается активной, потому что надёжной
/// проверки процесса там нет.
pub struct ConfigFileLock {
    path: PathBuf,
}

impl ConfigFileLock {
    pub fn acquire(settings: &Path) -> Result<Self, String> {
        let path = settings.with_extension("lock");
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("не удалось создать папку настроек: {e}"))?;
        }
        let deadline = Instant::now() + LOCK_WAIT;
        loop {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    let _ = write!(f, "{}", std::process::id());
                    return Ok(Self { path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let owner = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<u32>().ok());
                    // Блокировку упавшего процесса снимаем: проверяем сам процесс,
                    // а не возраст файла (активную не трогаем никогда).
                    if let Some(pid) = owner {
                        if !process_alive(pid) {
                            let _ = std::fs::remove_file(&path);
                            continue;
                        }
                    }
                    if Instant::now() >= deadline {
                        return Err("файл настроек занят другим экземпляром программы — повторите".into());
                    }
                    std::thread::sleep(LOCK_POLL);
                }
                Err(e) => return Err(format!("не удалось заблокировать файл настроек: {e}")),
            }
        }
    }
}

impl presentator_storage::ports::ConfigFileLockGuard for ConfigFileLock {}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsConfigFileLockProvider;

impl presentator_storage::ports::ConfigFileLockProvider for WindowsConfigFileLockProvider {
    fn acquire(
        &self,
        path: &Path,
    ) -> Result<Box<dyn presentator_storage::ports::ConfigFileLockGuard>, String> {
        ConfigFileLock::acquire(path)
            .map(|lock| Box::new(lock) as Box<dyn presentator_storage::ports::ConfigFileLockGuard>)
    }
}

impl Drop for ConfigFileLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Жив ли процесс-владелец блокировки (Windows). На других платформах считаем
/// живым: удалять чужую блокировку без надёжной проверки нельзя.
fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        if pid == 0 {
            return false;
        }
        unsafe {
            match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                Ok(h) => {
                    let _ = CloseHandle(h);
                    true
                }
                Err(_) => false,
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        true
    }
}

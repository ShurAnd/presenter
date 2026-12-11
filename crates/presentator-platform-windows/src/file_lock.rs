//! Межпроцессная блокировка на системном объекте Windows (named mutex).
//!
//! Имя mutex выводится из нормализованного пути, поэтому один и тот же профиль
//! или файл настроек блокируется для всех процессов. Ядро снимает владение при
//! аварийном завершении процесса, а ожидание `WAIT_ABANDONED` корректно
//! захватывает осиротевший mutex. Файл `.lock` больше не является источником
//! истины: нет гонки «создали файл — ещё не записали PID».
//!
//! На не-Windows (CI) остаётся простая файловая реализация.

use std::path::{Path, PathBuf};
use std::time::Duration;

const LOCK_WAIT: Duration = Duration::from_millis(750);

#[cfg(windows)]
pub struct FileLock {
    handle: isize,
    #[allow(dead_code)] // используется тестами для диагностики
    path: PathBuf,
}

#[cfg(not(windows))]
pub struct FileLock {
    path: PathBuf,
}

impl FileLock {
    pub fn acquire(path: &Path) -> Result<Self, String> {
        Self::acquire_with(path, LOCK_WAIT)
    }

    pub fn acquire_with(path: &Path, wait: Duration) -> Result<Self, String> {
        let lock_path = path.with_extension("lock");
        if let Some(dir) = lock_path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("не удалось создать папку: {e}"))?;
        }
        #[cfg(windows)]
        {
            let handle = open_named_mutex(&lock_path)?;
            match wait_named_mutex(handle, wait) {
                MutexWait::Acquired => Ok(Self { handle, path: lock_path }),
                MutexWait::Busy => {
                    close_named_mutex(handle);
                    Err("файл занят другим экземпляром программы — повторите".into())
                }
                MutexWait::Error(e) => {
                    close_named_mutex(handle);
                    Err(format!("не удалось заблокировать файл: {e}"))
                }
            }
        }
        #[cfg(not(windows))]
        {
            let deadline = std::time::Instant::now() + wait;
            loop {
                match std::fs::OpenOptions::new().write(true).create_new(true).open(&lock_path) {
                    Ok(mut f) => {
                        use std::io::Write;
                        let _ = write!(f, "{}", std::process::id());
                        let _ = f.flush();
                        return Ok(Self { path: lock_path });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                        if std::time::Instant::now() >= deadline {
                            return Err("файл занят другим экземпляром программы — повторите".into());
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => return Err(format!("не удалось заблокировать файл: {e}")),
                }
            }
        }
    }
}

impl presentator_storage::ports::FileLockGuard for FileLock {}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsFileLockProvider;

impl presentator_storage::ports::FileLockProvider for WindowsFileLockProvider {
    fn acquire(
        &self,
        path: &Path,
    ) -> Result<Box<dyn presentator_storage::ports::FileLockGuard>, String> {
        FileLock::acquire(path).map(|lock| Box::new(lock) as Box<dyn presentator_storage::ports::FileLockGuard>)
    }

    fn acquire_with(
        &self,
        path: &Path,
        wait: Duration,
    ) -> Result<Box<dyn presentator_storage::ports::FileLockGuard>, String> {
        FileLock::acquire_with(path, wait)
            .map(|lock| Box::new(lock) as Box<dyn presentator_storage::ports::FileLockGuard>)
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            release_named_mutex(self.handle);
            close_named_mutex(self.handle);
        }
        #[cfg(not(windows))]
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Проверить, удерживает ли кто-либо блокировку, не оставляя её за собой.
/// Используется лабораторным стендом перед изменением чужого профиля.
pub fn is_locked(path: &Path) -> bool {
    let lock_path = path.with_extension("lock");
    #[cfg(windows)]
    {
        let Ok(handle) = open_named_mutex(&lock_path) else { return false };
        match wait_named_mutex(handle, Duration::ZERO) {
            // WAIT_ABANDONED — владелец умер; блокировка фактически свободна.
            MutexWait::Acquired => {
                release_named_mutex(handle);
                close_named_mutex(handle);
                false
            }
            MutexWait::Busy => {
                close_named_mutex(handle);
                true
            }
            MutexWait::Error(_) => {
                close_named_mutex(handle);
                false
            }
        }
    }
    #[cfg(not(windows))]
    {
        lock_path.exists()
    }
}

#[cfg(windows)]
fn mutex_name_string(lock_path: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let normalized = std::fs::canonicalize(lock_path)
        .unwrap_or_else(|_| lock_path.to_path_buf())
        .to_string_lossy()
        .to_ascii_lowercase();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    normalized.hash(&mut hasher);
    format!("Local\\PresentatorLock-{:016x}", hasher.finish())
}

#[cfg(windows)]
fn mutex_name(lock_path: &Path) -> Vec<u16> {
    mutex_name_string(lock_path).encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(all(windows, test))]
pub fn mutex_name_for_test(lock_path: &Path) -> String {
    mutex_name_string(lock_path)
}

#[cfg(windows)]
fn open_named_mutex(lock_path: &Path) -> Result<isize, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Threading::CreateMutexW;
    let name = mutex_name(lock_path);
    unsafe {
        CreateMutexW(None, false, PCWSTR(name.as_ptr()))
            .map(|h: HANDLE| h.0 as isize)
            .map_err(|e| format!("не удалось создать системную блокировку: {e}"))
    }
}

#[cfg(windows)]
enum MutexWait {
    Acquired,
    Busy,
    Error(String),
}

#[cfg(windows)]
fn wait_named_mutex(handle: isize, wait: Duration) -> MutexWait {
    use windows::Win32::Foundation::{HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    let millis = if wait.is_zero() {
        0
    } else {
        let ms = wait.as_millis().min(INFINITE as u128 - 1) as u32;
        if ms == 0 { 1 } else { ms }
    };
    let r = unsafe { WaitForSingleObject(HANDLE(handle as *mut _), millis) };
    if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
        MutexWait::Acquired
    } else if r.0 == 258 {
        // WAIT_TIMEOUT
        MutexWait::Busy
    } else {
        MutexWait::Error(format!("WaitForSingleObject: {r:?}"))
    }
}

#[cfg(windows)]
fn release_named_mutex(handle: isize) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Threading::ReleaseMutex;
    unsafe {
        let _ = ReleaseMutex(HANDLE(handle as *mut _));
    }
}

#[cfg(windows)]
fn close_named_mutex(handle: isize) {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    unsafe {
        let _ = CloseHandle(HANDLE(handle as *mut _));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_is_exclusive_and_released_on_drop() {
        let dir = std::env::temp_dir().join(format!("presentator_lock_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("state.json");
        let first = FileLock::acquire_with(&target, Duration::from_millis(50)).unwrap();
        // Windows mutex рекурсивен для одного потока, поэтому конкурента
        // проверяем из другого потока, как отдельный экземпляр.
        let t = target.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let probe = std::thread::spawn(move || {
            let locked = is_locked(&t);
            let second = FileLock::acquire_with(&t, Duration::from_millis(50));
            tx.send((locked, second.is_err())).unwrap();
        });
        let (locked, blocked) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        probe.join().unwrap();
        assert!(locked, "блокировка видна другому потоку");
        assert!(blocked, "второй захват отклонён");
        drop(first);
        let t = target.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let probe = std::thread::spawn(move || {
            let locked = is_locked(&t);
            let free = FileLock::acquire_with(&t, Duration::from_millis(200)).is_ok();
            tx.send((locked, free)).unwrap();
        });
        let (locked, free) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        probe.join().unwrap();
        assert!(!locked);
        assert!(free);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn different_files_have_different_locks() {
        let dir = std::env::temp_dir().join(format!("presentator_lock_diff_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = FileLock::acquire_with(&dir.join("a.json"), Duration::from_millis(20)).unwrap();
        let b = FileLock::acquire_with(&dir.join("b.json"), Duration::from_millis(20)).unwrap();
        assert!(!is_locked(&a.path));
        drop(a);
        drop(b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn system_lock_is_cross_process_and_released_on_crash() {
        use std::process::{Command, Stdio};
        let dir = std::env::temp_dir().join(format!("presentator_lock_proc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("state.json");
        let marker = dir.join("ready.txt");
        let name = mutex_name_for_test(&target.with_extension("lock"));
        let script = format!(
            "$m=[System.Threading.Mutex]::new($false,'{name}');$m.WaitOne(5000)|Out-Null;Set-Content -LiteralPath '{}' -Value 'ready';Start-Sleep -Seconds 30",
            marker.to_string_lossy().replace('\'', "''")
        );
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("powershell для проверки системной блокировки");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !marker.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(marker.exists(), "второй процесс захватил системную блокировку");
        assert!(is_locked(&target), "блокировка видна из нашего процесса");
        assert!(FileLock::acquire_with(&target, Duration::from_millis(100)).is_err());
        // Аварийное завершение владельца: ОС освобождает mutex.
        child.kill().expect("остановить держателя блокировки");
        let _ = child.wait();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut acquired = false;
        while std::time::Instant::now() < deadline {
            if FileLock::acquire_with(&target, Duration::from_millis(100)).is_ok() {
                acquired = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(acquired, "после аварийного завершения профиль снова доступен");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

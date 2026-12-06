//! FIX №6.5.1: служебная временная область предпросмотра.
//!
//! Снимки для COM-экспорта миниатюр больше не создаются рядом с исходной
//! презентацией, на рабочем столе или рядом с EXE. Каждый экземпляр получает
//! отдельный каталог внутри данных профиля:
//! `<data_dir>\temp\preview\session-<pid>-<nonce>\`.
//!
//! Каталог защищён именованным системным mutex (`session.lock`). При аварийном
//! завершении ядро освобождает mutex, и следующий запуск безопасно удаляет
//! осиротевший каталог. Постоянный дисковый кэш предпросмотра, SharedCache,
//! Raster-пакеты, `.part`-файлы и пользовательские материалы не затрагиваются.

use crate::lockfile::{self, FileLock};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

const SESSION_PREFIX: &str = "session-";
const OWNER_FILE: &str = "owner.json";
const ORPHAN_WITHOUT_OWNER: Duration = Duration::from_secs(60 * 60);
const REMOVE_ATTEMPTS: usize = 3;
const REMOVE_RETRY_DELAY: Duration = Duration::from_millis(50);

/// Каталоги, открытые этим процессом. Нужны для тестовых/служебных
/// экземпляров: именованный mutex рекурсивен для одного потока, поэтому
/// проверка блокировки сама по себе не отличит свой же активный каталог.
fn active_sessions() -> &'static Mutex<HashSet<PathBuf>> {
    static ACTIVE: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(crate) struct PreviewTemp {
    #[cfg(test)]
    root: PathBuf,
    session: PathBuf,
    /// Именованный mutex живёт до конца процесса/экземпляра. Он не оставляет
    /// файла-блокировки, который мог бы быть ошибочно удалён.
    _lock: FileLock,
}

impl PreviewTemp {
    /// Служебный корень вне профиля: `%LOCALAPPDATA%\Presentator\temp\preview`.
    /// Профиль влияет на кэш и материалы, но временные снимки всех экземпляров
    /// безопасно разделяют один корень благодаря сессионным каталогам и
    /// системной блокировке.
    pub(crate) fn service_root() -> PathBuf {
        match std::env::var_os("LOCALAPPDATA") {
            Some(local) => PathBuf::from(local)
                .join("Presentator")
                .join("temp")
                .join("preview"),
            None => crate::profile::data_dir().join("temp").join("preview"),
        }
    }

    pub(crate) fn open() -> Result<Self, String> {
        Self::open_at(Self::service_root())
    }

    #[cfg(test)]
    pub(crate) fn open_in(data_dir: &Path) -> Result<Self, String> {
        Self::open_at(data_dir.join("temp").join("preview"))
    }

    fn open_at(root: PathBuf) -> Result<Self, String> {
        ensure_plain_dir(&root)?;
        cleanup_stale(&root);
        let nonce = crate::net::unique_prefix();
        let name = format!(
            "{SESSION_PREFIX}{}-{}-{nonce}",
            std::process::id(),
            process_creation_stamp()
        );
        let session = root.join(name);
        // FileLock создаёт каталог и захватывает системный mutex. Владелец
        // каталога определяется блокировкой, а не PID: PID может быть
        // переиспользован другим процессом.
        let lock = FileLock::acquire(&session.join("session"))
            .map_err(|error| format!("не удалось занять временный каталог предпросмотра: {error}"))?;
        let owner = format!(
            "{{\"pid\":{},\"started_ms\":{},\"nonce\":\"{}\"}}",
            std::process::id(),
            unix_ms(),
            nonce
        );
        let _ = std::fs::write(session.join(OWNER_FILE), owner);
        active_sessions()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(session.clone());
        crate::jlog!(
            "[Preview] PREVIEW_TEMP_ROOT_CREATED path={}",
            session.display()
        );
        Ok(Self {
            #[cfg(test)]
            root,
            session,
            _lock: lock,
        })
    }

    pub(crate) fn session_dir(&self) -> &Path {
        &self.session
    }

    /// Каталог мог быть удалён при смене режима; перед новой подготовкой
    /// возвращаем его на место. Блокировка остаётся той же.
    pub(crate) fn ensure_session_dir(&self) -> Result<(), String> {
        ensure_plain_dir(&self.session)
    }

    /// Best-effort очистка текущего экземпляра. Ограниченные повторы не
    /// блокируют завершение приложения: занятый файл останется, а следующий
    /// запуск удалит осиротевший каталог после освобождения mutex.
    pub(crate) fn finish(&self) -> Result<(), String> {
        for attempt in 1..=REMOVE_ATTEMPTS {
            let _ = remove_children(&self.session);
            match std::fs::remove_dir(&self.session) {
                Ok(()) => {
                    crate::jlog!(
                        "[Preview] PREVIEW_TEMP_CLEANUP_COMPLETED path={}",
                        self.session.display()
                    );
                    return Ok(());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(error) if attempt < REMOVE_ATTEMPTS => {
                    std::thread::sleep(REMOVE_RETRY_DELAY);
                    crate::jlog!(
                        "[Preview] PREVIEW_TEMP_CLEANUP_RETRY attempt={attempt} reason={error}"
                    );
                }
                Err(error) => {
                    crate::jlog!(
                        "[Preview] PREVIEW_TEMP_CLEANUP_DEFERRED path={} reason={error}",
                        self.session.display()
                    );
                    return Err(format!(
                        "временный каталог предпросмотра будет очищен при следующем запуске: {error}"
                    ));
                }
            }
        }
        Err("временный каталог предпросмотра не удалён".into())
    }

    #[cfg(test)]
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
}

impl Drop for PreviewTemp {
    fn drop(&mut self) {
        active_sessions()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.session);
    }
}

fn cleanup_stale(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(SESSION_PREFIX) {
            continue;
        }
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => meta,
            _ => continue,
        };
        if lockfile::is_locked(&path.join("session")) {
            // Каталог принадлежит работающему экземпляру.
            continue;
        }
        if active_sessions()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .contains(&path)
        {
            continue;
        }
        let owner_present = path.join(OWNER_FILE).is_file();
        if !owner_present {
            // Каталог мог быть создан между mkdir и захватом mutex другим
            // запускающимся экземпляром. Свежий каталог не трогаем.
            let age = meta
                .modified()
                .ok()
                .and_then(|modified| SystemTime::now().duration_since(modified).ok())
                .unwrap_or_default();
            if age < ORPHAN_WITHOUT_OWNER {
                continue;
            }
        }
        if remove_children(&path).is_ok() && std::fs::remove_dir(&path).is_ok() {
            crate::jlog!(
                "[Preview] PREVIEW_TEMP_STALE_REMOVED path={}",
                path.display()
            );
        } else {
            crate::jlog!(
                "[Preview] PREVIEW_TEMP_CLEANUP_DEFERRED path={} reason=stale_locked_or_in_use",
                path.display()
            );
        }
    }
}

fn ensure_plain_dir(path: &Path) -> Result<(), String> {
    if path.exists() {
        let meta = std::fs::symlink_metadata(path)
            .map_err(|error| format!("не удалось проверить {}: {error}", path.display()))?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(format!(
                "временный путь предпросмотра не является обычным каталогом: {}",
                path.display()
            ));
        }
        return Ok(());
    }
    std::fs::create_dir_all(path)
        .map_err(|error| format!("не удалось создать {}: {error}", path.display()))
}

/// Удаляет только обычные файлы и каталоги внутри принадлежащего нам корня.
/// Symlink/reparse point не пересекается: такой элемент пропускается.
fn remove_children(dir: &Path) -> Result<(), String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|error| format!("не удалось прочитать {}: {error}", dir.display()))?;
    let mut first_error = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let result = if meta.is_dir() {
            remove_children(&path).and_then(|_| {
                std::fs::remove_dir(&path)
                    .map_err(|error| format!("не удалось удалить {}: {error}", path.display()))
            })
        } else if meta.is_file() {
            std::fs::remove_file(&path)
                .map_err(|error| format!("не удалось удалить {}: {error}", path.display()))
        } else {
            Ok(())
        };
        if let Err(error) = result {
            first_error.get_or_insert(error);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

fn process_creation_stamp() -> String {
    // Для имени каталога достаточно различимости; владение подтверждает
    // системный mutex, а не этот штамп.
    let stamp = std::time::SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    format!("{:x}", stamp ^ (u64::from(std::process::id()) << 32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    fn root(tag: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "presentator_preview_temp_{tag}_{}_{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sessions_are_isolated_under_service_root_and_removed_on_finish() {
        let data = root("finish");
        let a = PreviewTemp::open_in(&data).unwrap();
        let b = PreviewTemp::open_in(&data).unwrap();
        assert_ne!(a.session_dir(), b.session_dir());
        assert!(a.session_dir().starts_with(data.join("temp").join("preview")));
        std::fs::write(a.session_dir().join("deck.pptx"), b"bytes").unwrap();
        std::fs::write(b.session_dir().join("keep.pptx"), b"bytes").unwrap();
        a.finish().unwrap();
        assert!(!a.session_dir().exists());
        assert!(b.session_dir().exists(), "чужой активный каталог не удалён");
        b.finish().unwrap();
    }

    #[test]
    fn stale_unlocked_session_is_removed_but_live_session_is_kept() {
        let data = root("stale");
        let live = PreviewTemp::open_in(&data).unwrap();
        let stale = live.root().join("session-1-dead-old");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join(OWNER_FILE), b"{\"pid\":1}").unwrap();
        std::fs::write(stale.join("snapshot.pptx"), b"old").unwrap();
        let restarted = PreviewTemp::open_in(&data).unwrap();
        assert!(!stale.exists(), "осиротевший каталог удаляется при старте");
        assert!(live.session_dir().exists(), "активный каталог не удалён");
        assert!(restarted.session_dir().exists());
        let _ = live.finish();
        let _ = restarted.finish();
    }

    #[test]
    fn fresh_session_without_owner_is_not_treated_as_orphan() {
        let data = root("fresh");
        let root_dir = data.join("temp").join("preview");
        std::fs::create_dir_all(root_dir.join("session-2-new")).unwrap();
        let live = PreviewTemp::open_in(&data).unwrap();
        assert!(
            root_dir.join("session-2-new").exists(),
            "каталог, созданный параллельным запуском, не удаляется"
        );
        let _ = live.finish();
    }

    #[test]
    fn symlink_inside_session_is_not_followed() {
        let data = root("symlink");
        let temp = PreviewTemp::open_in(&data).unwrap();
        let outside = data.join("outside.txt");
        std::fs::write(&outside, b"keep").unwrap();
        #[cfg(windows)]
        {
            let link = temp.session_dir().join("link.txt");
            let status = std::process::Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    &link.display().to_string(),
                    &outside.display().to_string(),
                ])
                .status();
            if status.is_ok_and(|status| status.success()) {
                let _ = temp.finish();
                assert!(outside.exists(), "цель symlink не удаляется");
            }
        }
    }
}

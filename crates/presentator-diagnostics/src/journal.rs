//! Единственный файловый журнал Presentator. Composition задаёт каталог, часы и
//! версию; библиотека не выбирает профиль и не зависит от GUI.

use presentator_core::Clock;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

const MAX: u64 = 2 * 1024 * 1024;

struct JournalContext {
    path: PathBuf,
    clock: Arc<dyn Clock>,
    version: String,
}

static CONTEXT: OnceLock<JournalContext> = OnceLock::new();
static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn isolated_path() -> PathBuf {
    std::env::temp_dir()
        .join("presentator-tests")
        .join(format!("presentator-{}.log", std::process::id()))
}

/// Путь к журналу. До явной инициализации возвращается только безопасный
/// изолированный путь; `write` в этом состоянии ничего не открывает.
pub fn path() -> PathBuf {
    CONTEXT.get().map(|c| c.path.clone()).unwrap_or_else(isolated_path)
}

/// Путь к журналу конкретного каталога данных (для профилей и тестов).
pub fn path_for(data_dir: &Path) -> PathBuf {
    data_dir.join("presentator.log")
}

/// Начало работы: строка о запуске и запись сбоев (паник) в журнал.
pub fn init(path: PathBuf, clock: Arc<dyn Clock>, version: impl Into<String>) {
    let context = CONTEXT.get_or_init(|| JournalContext {
        path,
        clock,
        version: version.into(),
    });
    let args: Vec<String> = std::env::args().skip(1).collect();
    write(&format!("=== Запуск Presentator v{} {}", context.version, args.join(" ")));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write(&format!("СБОЙ ПРОГРАММЫ: {info}"));
        default(info);
    }));
}

/// Записать строку. Ошибки записи молча пропускаем — журнал не должен мешать показу.
/// Без явного destination запись пропускается: dependency crate не получает
/// `cfg(test)` desktop package и поэтому не может полагаться на него для изоляции.
pub fn write(msg: &str) {
    let Some(context) = CONTEXT.get() else { return };
    let t = context.clock.now();
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [{}] {}\r\n",
        t.year, t.month, t.day, t.h, t.m, t.s, t.ms, std::process::id(), msg.replace('\n', " / ")
    );
    let mut g = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let path = path();
    // Большой — в .old, начинаем новый.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX) {
        *g = None;
        let old = path.with_file_name("presentator.old.log");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    if g.is_none() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        *g = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok();
    }
    if let Some(f) = g.as_mut() {
        if f.write_all(line.as_bytes()).and_then(|_| f.flush()).is_err() {
            *g = None; // файл переименовали или удалили — откроем заново в следующий раз
        }
    }
}

/// Запись в журнал в духе `format!`.
#[macro_export]
macro_rules! jlog {
    ($($t:tt)*) => { $crate::journal::write(&format!($($t)*)) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn automatic_tests_do_not_write_user_journal() {
        let path = super::path();
        assert!(
            path.starts_with(std::env::temp_dir()),
            "тестовый журнал изолирован: {}",
            path.display()
        );
        assert!(
            path.to_string_lossy().contains("presentator-tests"),
            "тестовый журнал имеет отдельный каталог"
        );
    }
}

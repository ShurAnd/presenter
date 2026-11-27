//! Настройки интеграции Vinteo — в отдельном файле `vinteo_settings.json`, рядом с
//! основными настройками (`config_path()`). Основной `presentator_settings.json` не
//! меняется: серверная копия программы не должна затирать настройки ВКС устаревшим
//! состоянием, а старые версии Presentator читают свои настройки без сюрпризов.
//! Пишем только при фактическом изменении (по кнопке «Применить» и в похожих местах),
//! не на каждом кадре и не на выходе из любой копии.

use super::models::Favorite;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Настройки интеграции. `serde(default)` на всех полях и на всей структуре: файлы
/// старых версий и файлы, правленные руками, читаются без потерь.
#[derive(Clone)]
pub(crate) struct VinteoConfig {
    /// Интеграция выключена по умолчанию; выключенной — ни одного сетевого запроса.
    pub(crate) enabled: bool,
    /// Адрес веб-интерфейса кодека: `http://…` или `https://…`, порт при необходимости.
    /// Пуст до настройки пользователем.
    pub(crate) base_url: String,
    pub(crate) username: String,
    /// Пароль — только в виде DPAPI-blob (base64, см. `credentials`); в открытом виде
    /// не хранится нигде, включая Debug (он замаскирован).
    pub(crate) credential: Option<String>,
    /// К какому origin и логину относится сохранённый пароль (14.1). Пусто —
    /// файл старой версии: привязка неизвестна, пароль используется как раньше.
    pub(crate) credential_origin: String,
    pub(crate) credential_username: String,
    /// Запоминать ли пароль между запусками.
    pub(crate) save_password: bool,
    /// Тайм-аут подключения, с.
    pub(crate) connection_timeout: f64,
    /// Тайм-аут запроса, с.
    pub(crate) request_timeout: f64,
    /// Опрос состояния кодека, с.
    pub(crate) poll_interval: f64,
    /// Отключить проверку TLS-сертификата (только для теста, с предупреждением в интерфейсе).
    pub(crate) insecure_skip_tls_verify: bool,
    /// Протокол исходящего вызова: auto / H323 / SIP (значение поля type).
    pub(crate) call_protocol: String,
    pub(crate) favorites: Vec<Favorite>,
}

impl Default for VinteoConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: String::new(),
            username: String::new(),
            credential: None,
            credential_origin: String::new(),
            credential_username: String::new(),
            save_password: true,
            connection_timeout: 3.0,
            request_timeout: 5.0,
            poll_interval: 2.0,
            insecure_skip_tls_verify: false,
            call_protocol: "auto".into(),
            favorites: Vec::new(),
        }
    }
}

/// Debug без секретов: blob пароля показываем заглушкой.
impl std::fmt::Debug for VinteoConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VinteoConfig")
            .field("enabled", &self.enabled)
            .field("base_url", &self.base_url)
            .field("username", &self.username)
            .field("credential", &self.credential.as_ref().map(|_| "<защищено>"))
            .field("credential_origin", &self.credential_origin)
            .field("credential_username", &self.credential_username)
            .field("save_password", &self.save_password)
            .field("connection_timeout", &self.connection_timeout)
            .field("request_timeout", &self.request_timeout)
            .field("poll_interval", &self.poll_interval)
            .field("insecure_skip_tls_verify", &self.insecure_skip_tls_verify)
            .field("call_protocol", &self.call_protocol)
            .field("favorites", &self.favorites)
            .finish()
    }
}

#[derive(Serialize, Deserialize)]
struct FileConfig {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    credential: Option<String>,
    #[serde(default)]
    credential_origin: String,
    #[serde(default)]
    credential_username: String,
    #[serde(default)]
    save_password: bool,
    #[serde(default)]
    connection_timeout: f64,
    #[serde(default)]
    request_timeout: f64,
    #[serde(default)]
    poll_interval: f64,
    #[serde(default)]
    insecure_skip_tls_verify: bool,
    #[serde(default)]
    call_protocol: String,
    #[serde(default)]
    favorites: Vec<Favorite>,
}

impl From<&VinteoConfig> for FileConfig {
    fn from(c: &VinteoConfig) -> Self {
        Self {
            enabled: c.enabled,
            base_url: c.base_url.clone(),
            username: c.username.clone(),
            credential: c.credential.clone(),
            credential_origin: c.credential_origin.clone(),
            credential_username: c.credential_username.clone(),
            save_password: c.save_password,
            connection_timeout: c.connection_timeout,
            request_timeout: c.request_timeout,
            poll_interval: c.poll_interval,
            insecure_skip_tls_verify: c.insecure_skip_tls_verify,
            call_protocol: sane_protocol(&c.call_protocol),
            favorites: c.favorites.clone(),
        }
    }
}

impl From<FileConfig> for VinteoConfig {
    fn from(c: FileConfig) -> Self {
        // Некудышные тайминги (файл правили руками) — заменяем на разумные.
        let sane = |v: f64, def: f64| if v.is_finite() && v > 0.0 && v < 3600.0 { v } else { def };
        Self {
            enabled: c.enabled,
            base_url: c.base_url,
            username: c.username,
            credential: c.credential,
            credential_origin: c.credential_origin,
            credential_username: c.credential_username,
            save_password: c.save_password,
            connection_timeout: sane(c.connection_timeout, 3.0),
            request_timeout: sane(c.request_timeout, 5.0),
            poll_interval: sane(c.poll_interval, 2.0),
            insecure_skip_tls_verify: c.insecure_skip_tls_verify,
            call_protocol: sane_protocol(&c.call_protocol),
            favorites: c.favorites,
        }
    }
}

fn sane_protocol(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "h323" | "h.323" => "H323".into(),
        "sip" => "SIP".into(),
        _ => "auto".into(),
    }
}

/// Файл настроек ВКС: та же папка, что у основных настроек.
pub(crate) fn settings_path() -> PathBuf {
    crate::config_path()
        .parent()
        .map(|p| p.join("vinteo_settings.json"))
        .unwrap_or_else(|| crate::app_dir().join("vinteo_settings.json"))
}

/// Прочитать настройки; нет файла или не разобрался — значения по умолчанию
/// (по умолчанию интеграция выключена).
pub(crate) fn load() -> VinteoConfig {
    load_from(&settings_path())
}

pub(crate) fn load_from(path: &std::path::Path) -> VinteoConfig {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<FileConfig>(&s).ok())
        .map(VinteoConfig::from)
        .unwrap_or_default()
}

/// Сохранить (атомарно, через временный файл с номером процесса — как основные настройки).
#[allow(dead_code)] // полная запись нужна тестам и будущим ручным операциям
pub(crate) fn save(cfg: &VinteoConfig) -> Result<(), String> {
    save_to(&settings_path(), cfg)
}

#[allow(dead_code)] // полная запись нужна тестам; рабочий код пишет через `update`
pub(crate) fn save_to(path: &Path, cfg: &VinteoConfig) -> Result<(), String> {
    let _lock = FileLock::acquire(path)?;
    write_file(path, cfg)
}

/// Изменить настройки «прочитать — изменить — записать» под межпроцессной блокировкой
/// (этап 2, VK-06). Так две копии Presentator, меняющие разные поля одного файла
/// (избранное, пароль, адрес), не затирают изменения друг друга устаревшим снимком.
/// Возвращает конфигурацию, которая фактически легла на диск.
pub(crate) fn update(path: &Path, change: impl FnOnce(&mut VinteoConfig)) -> Result<VinteoConfig, String> {
    let _lock = FileLock::acquire(path)?;
    let mut cfg = load_from(path);
    change(&mut cfg);
    write_file(path, &cfg)?;
    Ok(cfg)
}

fn write_file(path: &Path, cfg: &VinteoConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&FileConfig::from(cfg)).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("не удалось создать папку настроек: {e}"))?;
    }
    crate::config::write_atomic(path, &text).map_err(|e| e.to_string())
}

/// Блокировочный файл рядом с настройками. Ожидание короткое (это GUI-поток),
/// блокировку снимаем только если процесс-владелец действительно завершился —
/// не по возрасту файла (14.5).
const LOCK_WAIT: Duration = Duration::from_millis(500);
const LOCK_POLL: Duration = Duration::from_millis(10);

struct FileLock {
    path: PathBuf,
}

impl FileLock {
    fn acquire(settings: &Path) -> Result<Self, String> {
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

impl Drop for FileLock {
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

//! Настройки интеграции Vinteo — в отдельном файле `vinteo_settings.json`, путь
//! передаёт desktop composition. Основной `presentator_settings.json` не
//! меняется: серверная копия программы не должна затирать настройки ВКС устаревшим
//! состоянием, а старые версии Presentator читают свои настройки без сюрпризов.
//! Пишем только при фактическом изменении (по кнопке «Применить» и в похожих местах),
//! не на каждом кадре и не на выходе из любой копии.

use super::models::Favorite;
use presentator_storage::ports::ConfigFileLockProvider;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Настройки интеграции. `serde(default)` на всех полях и на всей структуре: файлы
/// старых версий и файлы, правленные руками, читаются без потерь.
#[derive(Clone)]
pub struct VinteoConfig {
    /// Интеграция выключена по умолчанию; выключенной — ни одного сетевого запроса.
    pub enabled: bool,
    /// Адрес веб-интерфейса кодека: `http://…` или `https://…`, порт при необходимости.
    /// Пуст до настройки пользователем.
    pub base_url: String,
    pub username: String,
    /// Пароль — только в виде DPAPI-blob (base64, см. `credentials`); в открытом виде
    /// не хранится нигде, включая Debug (он замаскирован).
    pub credential: Option<String>,
    /// К какому origin и логину относится сохранённый пароль (14.1). Пусто —
    /// файл старой версии: привязка неизвестна, пароль используется как раньше.
    pub credential_origin: String,
    pub credential_username: String,
    /// Запоминать ли пароль между запусками.
    pub save_password: bool,
    /// Тайм-аут подключения, с.
    pub connection_timeout: f64,
    /// Тайм-аут запроса, с.
    pub request_timeout: f64,
    /// Опрос состояния кодека, с.
    pub poll_interval: f64,
    /// Отключить проверку TLS-сертификата (только для теста, с предупреждением в интерфейсе).
    pub insecure_skip_tls_verify: bool,
    /// Протокол исходящего вызова: auto / H323 / SIP (значение поля type).
    pub call_protocol: String,
    pub favorites: Vec<Favorite>,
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

pub fn load_from(path: &std::path::Path) -> VinteoConfig {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<FileConfig>(&s).ok())
        .map(VinteoConfig::from)
        .unwrap_or_default()
}

#[cfg(any(test, debug_assertions))]
pub fn save_to(
    path: &Path,
    locks: &dyn ConfigFileLockProvider,
    cfg: &VinteoConfig,
) -> Result<(), String> {
    let _lock = locks.acquire(path)?;
    write_file(path, cfg)
}

/// Изменить настройки «прочитать — изменить — записать» под межпроцессной блокировкой
/// (этап 2, VK-06). Так две копии Presentator, меняющие разные поля одного файла
/// (избранное, пароль, адрес), не затирают изменения друг друга устаревшим снимком.
/// Возвращает конфигурацию, которая фактически легла на диск.
pub fn update(
    path: &Path,
    locks: &dyn ConfigFileLockProvider,
    change: impl FnOnce(&mut VinteoConfig),
) -> Result<VinteoConfig, String> {
    let _lock = locks.acquire(path)?;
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
    presentator_storage::config::write_atomic(path, &text).map_err(|e| e.to_string())
}

//! Desktop adapter путей настроек Vinteo. Формат и read-modify-write реализация
//! находятся в `presentator-vinteo`.

use std::path::PathBuf;

pub(crate) use presentator_vinteo::config::{load_from, VinteoConfig};

#[cfg(test)]
pub(crate) fn save_to(path: &std::path::Path, cfg: &VinteoConfig) -> Result<(), String> {
    presentator_vinteo::config::save_to(
        path,
        &presentator_platform_windows::WindowsConfigFileLockProvider,
        cfg,
    )
}

#[cfg(test)]
pub(crate) fn update(
    path: &std::path::Path,
    change: impl FnOnce(&mut VinteoConfig),
) -> Result<VinteoConfig, String> {
    presentator_vinteo::config::update(
        path,
        &presentator_platform_windows::WindowsConfigFileLockProvider,
        change,
    )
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

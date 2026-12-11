//! Desktop adapter путей настроек Vinteo. Формат и read-modify-write реализация
//! находятся в `presentator-vinteo`.

use std::path::PathBuf;

pub(crate) use presentator_vinteo::config::{load_from, VinteoConfig};
#[cfg(test)]
pub(crate) use presentator_vinteo::config::{save_to, update};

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

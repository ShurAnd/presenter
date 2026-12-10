//! Быстрые регрессионные тесты Presentator.
//!
//! Только чистая логика: без GUI, PowerPoint, сети, аудиоустройств,
//! пользовательских документов и изменений конфигурации на диске.

use super::*;

fn healthy_sample() -> health::HealthInfo {
    health::HealthInfo {
        ui_ok: true, cpu: 10.0, ram_total_mb: 16_000, ram_used_mb: 4000,
        disk_total_mb: 100_000, disk_free_mb: 40_000,
        monitors: vec!["1920×1080".into()], monitors_max: 1,
        ..Default::default()
    }
}

fn level(rows: &[health::Row], name: &str) -> health::Level {
    rows.iter().find(|r| r.name == name).unwrap().level
}

#[path = "regression_tests/application.rs"]
mod application;
#[path = "regression_tests/media.rs"]
mod media;
#[path = "regression_tests/storage.rs"]
mod storage;

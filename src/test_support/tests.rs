use super::*;
use std::time::{Duration, Instant};

/// Сквозной тест против запущенного экземпляра `presentator --server`:
/// TEST_FILES="a.pdf;b.pptx" cargo test e2e -- --ignored --nocapture
/// Порт сервера для сквозных тестов: TEST_PORT, по умолчанию 14999.
fn test_port() -> u16 {
    std::env::var("TEST_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(14999)
}

fn srv(name: &str, port: &str) -> SavedServer {
    SavedServer { name: name.into(), ip: "10.0.0.1".into(), port: port.into(), password: "p".into() }
}

#[path = "tests/application.rs"]
mod application;
#[path = "tests/legacy_e2e.rs"]
mod legacy_e2e;
#[path = "tests/storage.rs"]
mod storage;

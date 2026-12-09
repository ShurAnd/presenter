//! Тесты подсистемы Vinteo: настоящий исполнитель (`worker::run`) с Mock-кодеком,
//! настоящие каналы и настоящий `App::poll_vinteo`/`act_vinteo`. Сети, реального
//! кодека и чтения пользовательских настроек здесь нет. Mock доказывает
//! работоспособность архитектуры, но НЕ совместимость с физическим Vinteo —
//! протокол веб-интерфейса не исследован (docs/testing/VINTEO_TESTING.md).
//!
//! Второй этап добавил проверки backoff, пароля без сохранения, управляющих
//! операций, отмены, свежести состояния, конкурентных настроек и redirect-политики
//! (последняя — в `client::tests`). Существующие 22 теста сохранены; их ожидания
//! уточнены только там, где изменилась модель (`pending` стал состоянием, у события
//! вызова появилась свежесть).

use super::*;
use crate::test_support::{temp_dir, test_app};
use mock::{DialScript, HangupScript, MockDevice};
use models::{AuthState, Availability, CallState, Favorite, Freshness, PendingOp};
use protocol::CallProtocol;
use std::sync::atomic::AtomicBool;

const ADDR: &str = "10.20.30.40";
const PARTICIPANT: &str = "H323/10.20.30.40";

fn mock_cfg() -> VinteoConfig {
    VinteoConfig { enabled: true, base_url: "http://mock".into(), connection_timeout: 1.0, request_timeout: 1.0, poll_interval: 0.1, ..Default::default() }
}

/// Запустить исполнителя с Mock-кодеком; вернёт ручку и приёмник событий.
fn spawn_mock(device: &MockDevice, cfg: VinteoConfig, secret: Option<String>) -> (VinteoHandle, std::sync::mpsc::Receiver<VinteoEvent>) {
    let (tx, rx) = channel();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    (start_with(1, cfg, secret, Box::new(device.api()), tx, wake), rx)
}

/// Ждать событие, подходящее под условие; остальные по пути обрабатываем молча.
fn wait_event(rx: &std::sync::mpsc::Receiver<VinteoEvent>, secs: f64, f: &dyn Fn(&VinteoEvent) -> bool) -> Option<VinteoEvent> {
    let deadline = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(ev) if f(&ev) => return Some(ev),
            Ok(_) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => return None,
        }
    }
    None
}

fn call_state(rx: &std::sync::mpsc::Receiver<VinteoEvent>, state: CallState, secs: f64) -> Option<VinteoEvent> {
    wait_event(rx, secs, &|e| matches!(e, VinteoEvent::Call { state: s, .. } if *s == state))
}

// ---------------------------------------------------------------- конфигурация и секреты

// ---------------------------------------------------------------- backoff (VK-01)

// ---------------------------------------------------------------- пароль (VK-02)

// ---------------------------------------------------------------- исполнитель + Mock-кодек

// ---------------------------------------------------------------- отказ команды не вешает GUI

fn wait_operation(rx: &std::sync::mpsc::Receiver<VinteoEvent>, op: u64, state: PendingOp) -> bool {
    wait_event(rx, 5.0, &|e| matches!(e, VinteoEvent::Operation { op: o, state: s, .. } if *o == op && *s == state)).is_some()
}

// ---------------------------------------------------------------- отмена исполнителя (VK-04)

// ---------------------------------------------------------------- интеграция с App (GUI-поток)

/// App с работающим Mock-исполнителем ВКС: handle/rx подставлены напрямую,
/// как это сделал бы `vinteo_sync` при включённой интеграции.
fn app_with_mock(device: &MockDevice, secret: Option<String>) -> App {
    let mut a = integration_base();
    let (h, rx) = spawn_mock(device, mock_cfg(), secret);
    a.vinteo.handle = Some(h);
    a.vinteo.rx = Some(rx);
    a
}

/// App с подставным каналом событий: исполнителя нет, события шлёт сам тест.
fn app_with_events() -> (App, std::sync::mpsc::Sender<VinteoEvent>, std::sync::mpsc::Receiver<VinteoRequest>) {
    let mut a = integration_base();
    // Ручной канал: событий исполнителя нет, тест сам присылает подтверждённый Idle.
    a.vinteo.call = CallState::Idle;
    a.vinteo.call_fresh = Freshness::Fresh;
    a.vinteo.call_confirmed_at = Some(Instant::now());
    let (req_tx, req_rx) = std::sync::mpsc::sync_channel(16);
    a.vinteo.handle = Some(VinteoHandle { tx: req_tx, cancel: Arc::new(AtomicBool::new(false)), done: Arc::new(AtomicBool::new(false)) });
    let (tx, rx) = channel();
    a.vinteo.rx = Some(rx);
    (a, tx, req_rx)
}

fn integration_base() -> App {
    let mut a = test_app();
    a.vinteo.cfg = mock_cfg();
    a.vinteo.requested = true; // тесты изображают уже выполненное подключение
    a.vinteo.gen = 1;
    a.vinteo.avail = Availability::Online;
    a.vinteo.confirmed = true;
    a.vinteo.auth_required = false;
    a.vinteo.auth = AuthState::NotRequired;
    // Состояние вызова ещё не подтверждено: исполнитель подтвердит его опросом.
    a.vinteo.call = CallState::Unknown;
    a.vinteo.call_fresh = Freshness::Unknown;
    a
}

fn drain_vinteo(a: &mut App) {
    let ctx = a.ctx.clone();
    a.poll_vinteo(&ctx);
}

fn wait_until(a: &mut App, f: impl Fn(&App) -> bool, secs: f64) -> bool {
    let deadline = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < deadline {
        drain_vinteo(a);
        if f(a) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    drain_vinteo(a);
    f(a)
}

// ---------------------------------------------------------------- управляющие операции (VK-03)

// ---------------------------------------------------------------- свежесть состояния (VK-05)

// ---------------------------------------------------------------- доступность действий (VK-09)

// ---------------------------------------------------------------- конкурентные настройки (VK-06)

// ---------------------------------------------------------------- ошибки применения (VK-07)

// ---------------------------------------------------------------- прочее (P2)

// ---------------------------------------------------------------- ручное подключение (этап 4)

fn manual_app(device: &MockDevice, password: &str) -> App {
    let mut a = test_app();
    a.vinteo.cfg = mock_cfg();
    a.vinteo.cfg.username = "op".into();
    a.vinteo.requested = false;
    a.vinteo.gen = 0;
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: password.into() });
    let d = device.clone();
    a.vinteo.test_api = Some(Arc::new(move |_, _| Ok(Box::new(d.api()))));
    a
}

// ---------------------------------------------------------------- неопределённость через Disconnect

fn disconnect_and_wait(a: &mut App) {
    let ctx = egui::Context::default();
    a.vinteo_disconnect();
    for _ in 0..100 {
        a.vinteo_sync(&ctx);
        drain_vinteo(a);
        if !a.vinteo_is_closing() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

mod application;
mod calls;
mod configuration;
mod worker_lifecycle;

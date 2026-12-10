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
use protocol::{CallProtocol, VinteoApi};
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
    install_worker(&mut a, h, rx);
    a
}

/// App с подставным каналом событий: исполнителя нет, события шлёт сам тест.
fn app_with_events() -> (App, std::sync::mpsc::Sender<VinteoEvent>, std::sync::mpsc::Receiver<VinteoRequest>) {
    let mut a = integration_base();
    // Ручной канал: событий исполнителя нет, тест сам присылает подтверждённый Idle.
    set_call(&mut a, CallState::Idle);
    set_call_fresh(&mut a, Freshness::Fresh);
    set_call_confirmed_at(&mut a, Some(Instant::now()));
    let (req_tx, req_rx) = std::sync::mpsc::sync_channel(16);
    let handle = VinteoHandle::from_parts(
        req_tx,
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (tx, rx) = channel();
    install_worker(&mut a, handle, rx);
    (a, tx, req_rx)
}

fn integration_base() -> App {
    let mut a = test_app();
    set_cfg(&mut a, mock_cfg());
    set_requested(&mut a, true); // тесты изображают уже выполненное подключение
    set_generation(&mut a, 1);
    set_avail(&mut a, Availability::Online);
    set_confirmed(&mut a, true);
    set_auth_required(&mut a, false);
    set_auth(&mut a, AuthState::NotRequired);
    // Состояние вызова ещё не подтверждено: исполнитель подтвердит его опросом.
    set_call(&mut a, CallState::Unknown);
    set_call_fresh(&mut a, Freshness::Unknown);
    a
}

// -------- доступ к авторитетному VinteoService без второго VinteoState --------

fn set_cfg(a: &mut App, cfg: VinteoConfig) {
    a.vinteo_test(move |service| service.test_set_config(cfg));
}

fn service_cfg(a: &mut App) -> VinteoConfig {
    a.vinteo_test(|service| service.test_config().clone())
}

fn cfg_mut(a: &mut App, change: impl FnOnce(&mut VinteoConfig) + Send + 'static) {
    a.vinteo_test(move |service| service.test_config_mut(change));
}

fn set_cfg_path(a: &mut App, path: std::path::PathBuf) {
    a.vinteo_test(move |service| service.test_set_cfg_path(path));
}

fn set_base_url(a: &mut App, url: &str) {
    let url = url.to_string();
    cfg_mut(a, move |cfg| cfg.base_url = url);
}

fn set_username(a: &mut App, username: &str) {
    let username = username.to_string();
    cfg_mut(a, move |cfg| cfg.username = username);
}

fn set_enabled(a: &mut App, enabled: bool) {
    a.vinteo_test(move |service| service.test_set_enabled(enabled));
}

fn set_requested(a: &mut App, requested: bool) {
    a.vinteo_test(move |service| service.test_set_requested(requested));
}

fn set_generation(a: &mut App, generation: u64) {
    a.vinteo_test(move |service| service.test_set_generation(generation));
}

fn set_secret(a: &mut App, secret: &str) {
    let secret = secret.to_string();
    a.vinteo_test(move |service| service.test_set_session_secret(&secret));
}

fn secret_for_start(a: &mut App) -> Option<String> {
    a.vinteo_test(|service| service.test_secret_for_start())
}

fn install_worker(
    a: &mut App,
    handle: VinteoHandle,
    rx: std::sync::mpsc::Receiver<VinteoEvent>,
) {
    a.vinteo_test(move |service| service.test_install_worker(handle, rx));
}

fn set_test_api(
    a: &mut App,
    factory: Arc<
        dyn Fn(&VinteoConfig, Arc<AtomicBool>) -> Result<Box<dyn VinteoApi>, String>
            + Send
            + Sync,
    >,
) {
    a.vinteo_test(move |service| service.test_set_api(factory));
}

fn unresolved_len(a: &mut App) -> usize {
    a.vinteo_test(|service| service.test_unresolved_len())
}

fn unresolved_op(a: &mut App, origin: &str) -> Option<u64> {
    let origin = origin.to_string();
    a.vinteo_test(move |service| service.test_unresolved_op(&origin))
}

fn has_unresolved(a: &mut App, origin: &str) -> bool {
    let origin = origin.to_string();
    a.vinteo_test(move |service| service.test_has_unresolved(&origin))
}

fn set_call(a: &mut App, call: CallState) {
    a.vinteo_test(move |service| service.test_set_call(call));
}

fn set_call_fresh(a: &mut App, fresh: Freshness) {
    a.vinteo_test(move |service| service.test_set_call_fresh(fresh));
}

fn set_participants(a: &mut App, participants: usize) {
    a.vinteo_test(move |service| service.test_set_participants(participants));
}

fn set_call_participant(a: &mut App, participant: &str) {
    let participant = participant.to_string();
    a.vinteo_test(move |service| service.test_set_call_participant(participant));
}

fn set_auth(a: &mut App, auth: AuthState) {
    a.vinteo_test(move |service| service.test_set_auth(auth));
}

fn set_auth_required(a: &mut App, required: bool) {
    a.vinteo_test(move |service| service.test_set_auth_required(required));
}

fn set_confirmed(a: &mut App, confirmed: bool) {
    a.vinteo_test(move |service| service.test_set_confirmed(confirmed));
}

fn set_avail(a: &mut App, avail: Availability) {
    a.vinteo_test(move |service| service.test_set_avail(avail));
}

fn set_pending(a: &mut App, pending: PendingOp) {
    a.vinteo_test(move |service| service.test_set_pending(pending));
}

fn set_pending_id(a: &mut App, id: u64) {
    a.vinteo_test(move |service| service.test_set_pending_id(id));
}

fn set_call_at(a: &mut App, at: Option<(Instant, bool)>) {
    a.vinteo_test(move |service| service.test_set_call_at(at));
}

fn set_call_confirmed_at(a: &mut App, at: Option<Instant>) {
    a.vinteo_test(move |service| service.test_set_call_confirmed_at(at));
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
    set_cfg(&mut a, mock_cfg());
    set_username(&mut a, "op");
    set_requested(&mut a, false);
    set_generation(&mut a, 0);
    set_secret(&mut a, password);
    let d = device.clone();
    set_test_api(&mut a, Arc::new(move |_, _| Ok(Box::new(d.api()))));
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

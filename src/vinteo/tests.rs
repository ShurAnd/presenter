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
use crate::commands::flow_tests::test_app;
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

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("presentator_vinteo_{tag}_{}", net::unique_prefix()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// ---------------------------------------------------------------- конфигурация и секреты

#[test]
fn disabled_by_default_and_no_worker_without_network() {
    // Интеграция выключена по умолчанию: vinteo_sync не запускает исполнителя,
    // то есть при выключенной интеграции нет ни одного сетевого запроса.
    let mut a = test_app();
    assert!(!a.vinteo.cfg.enabled, "интеграция должна быть выключена по умолчанию");
    let ctx = egui::Context::default();
    a.vinteo_sync(&ctx);
    assert!(a.vinteo.handle.is_none() && a.vinteo.rx.is_none());
    assert_eq!(a.vinteo.avail, Availability::Disabled);
}

#[test]
fn settings_roundtrip_and_favorites() {
    let dir = temp_dir("cfg");
    let path = dir.join("vinteo_settings.json");
    let cfg = VinteoConfig {
        enabled: true,
        base_url: "https://codec.example".into(),
        username: "operator".into(),
        credential: Some("blob".into()),
        credential_origin: String::new(),
        credential_username: String::new(),
        save_password: false,
        connection_timeout: 4.0,
        request_timeout: 6.0,
        poll_interval: 3.0,
        insecure_skip_tls_verify: false,
        call_protocol: "auto".into(),
        favorites: vec![Favorite { name: "Зал 1".into(), address: "10.1.2.3".into() }],
    };
    config::save_to(&path, &cfg).unwrap();
    // Файл на диске — рядом с настройками, отдельный от основных.
    assert_ne!(path, crate::config_path());
    let loaded = config::load_from(&path);
    assert_eq!(loaded.base_url, "https://codec.example");
    assert_eq!((loaded.enabled, loaded.username.as_str(), loaded.connection_timeout), (true, "operator", 4.0));
    assert_eq!(loaded.favorites.len(), 1);
    assert_eq!(loaded.favorites[0].name, "Зал 1");
    // Повреждённый файл — значения по умолчанию (выключено), а не паника.
    std::fs::write(&path, "{ не json").unwrap();
    assert!(!config::load_from(&path).enabled);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_file_keeps_password_only_encrypted() {
    // Пароль не попадает в файл настроек в открытом виде; DPAPI-blob расшифровывается
    // обратно (проверка на Windows, где DPAPI доступен).
    if let Ok(blob) = credentials::protect("секретный пароль 123") {
        assert!(!blob.contains("секретный"), "blob не содержит пароль открытым текстом");
        assert_eq!(credentials::unprotect(&blob).unwrap(), "секретный пароль 123");
        let dir = temp_dir("sec");
        let path = dir.join("vinteo_settings.json");
        let cfg = VinteoConfig { credential: Some(blob), ..mock_cfg() };
        config::save_to(&path, &cfg).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("секретный"), "в файле настроек нет открытого пароля");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn config_debug_masks_secret() {
    let cfg = VinteoConfig { credential: Some("TOPSECRET".into()), ..mock_cfg() };
    let text = format!("{cfg:?}");
    assert!(!text.contains("TOPSECRET"), "Debug не выдаёт секрет: {text}");
    assert!(text.contains("<защищено>"));
}

#[test]
fn base_url_validation() {
    assert!(client::validate_base_url("192.168.10.50").unwrap().starts_with("http://192.168.10.50"));
    // Корневой путь нормализуется в «/» — reqwest::Url так печатает корень.
    assert_eq!(client::validate_base_url("https://codec.local:8443/"), Ok("https://codec.local:8443/".into()));
    assert!(client::validate_base_url("ws://codec").is_err(), "только http/https");
    assert!(client::validate_base_url("http://user:pass@codec").is_err(), "учётные данные в адресе не допускаются");
    assert!(client::validate_base_url("").is_err());
    assert!(client::validate_base_url("ftp://x").is_err());
}

// ---------------------------------------------------------------- backoff (VK-01)

#[test]
fn backoff_grows_for_each_stage_and_is_capped() {
    // Ошибки любого этапа увеличивают интервал; успех этапа сбрасывает только свой счётчик.
    assert_eq!(worker::backoff_steps(0, 0, 0), 0);
    assert_eq!(worker::backoff_steps(1, 0, 0), 1);
    assert_eq!(worker::backoff_steps(0, 3, 0), 3);
    assert_eq!(worker::backoff_steps(0, 0, 2), 2);
    assert_eq!(worker::backoff_steps(7, 7, 9), worker::MAX_BACKOFF_STEPS, "backoff ограничен");
    let poll = Duration::from_secs(2);
    assert_eq!(worker::poll_delay(poll, 0), poll, "успешный цикл — обычный интервал");
    assert_eq!(worker::poll_delay(poll, 2), Duration::from_secs(6));
    assert_eq!(worker::poll_delay(poll, 99), Duration::from_secs(12), "не больше 6× базового");
    // Срок подтверждения команды: разумные границы, без длинных ожиданий в тестах.
    assert_eq!(worker::confirm_timeout(0.1), Duration::from_secs(2));
    assert_eq!(worker::confirm_timeout(2.0), Duration::from_secs(6));
    assert_eq!(worker::confirm_timeout(600.0), Duration::from_secs(15));
}

#[test]
fn worker_healthy_poll_uses_configured_interval() {
    // После входа доступность и сессию подтверждает /terminal/participants:
    // страница входа больше не запрашивается, опрос идёт с настроенным интервалом.
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some());
    let probes = device.probe_count();
    let states_before = device.state_count();
    std::thread::sleep(Duration::from_millis(550));
    let polls = device.state_count() - states_before;
    assert!((2..=8).contains(&polls), "за 0,55 с при интервале 0,1 с ожидалось ~5 опросов, было {polls}");
    assert_eq!(device.probe_count(), probes, "после входа страница логина не загружается циклически");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_network_errors_increase_delay() {
    let device = MockDevice::online();
    device.set_online(false);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(wait_event(&rx, 3.0, &|e| matches!(e, VinteoEvent::Availability { state: Availability::Offline, .. })).is_some());
    let before = device.probe_count();
    std::thread::sleep(Duration::from_millis(700));
    let probes = device.probe_count() - before;
    // Без backoff было бы ~7 опросов; с накоплением ошибок — заметно меньше.
    assert!(probes <= 5, "backoff должен сокращать частоту опроса, было {probes}");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_state_errors_increase_delay_even_when_probe_ok() {
    let device = MockDevice::online();
    device.fail_state_times(20, "сбой чтения состояния");
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(wait_event(&rx, 3.0, &|e| matches!(e, VinteoEvent::Availability { state: Availability::Online, .. })).is_some());
    assert!(wait_event(&rx, 3.0, &|e| matches!(e, VinteoEvent::Call { fresh: Freshness::Stale, .. })).is_some(), "ошибка состояния помечает данные устаревшими");
    assert!(device.state_count() > 0);
    let before = device.state_count();
    std::thread::sleep(Duration::from_millis(700));
    let polls = device.state_count() - before;
    assert!(polls <= 5, "ошибки состояния включают backoff: было {polls} опросов");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_recovers_normal_interval_after_errors() {
    let device = MockDevice::online();
    device.fail_state_times(2, "временный сбой");
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    // Дождаться восстановления: свежие данные приходят, даже если состояние не изменилось.
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Call { fresh: Freshness::Fresh, .. })).is_some());
    let before = device.state_count();
    std::thread::sleep(Duration::from_millis(550));
    let polls = device.state_count() - before;
    assert!(polls >= 3, "после восстановления интервал вернулся к обычному: {polls}");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn repeated_check_does_not_flood_requests() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some());
    let before = device.probe_count();
    for _ in 0..12 {
        let _ = h.send(VinteoRequest::Check);
    }
    std::thread::sleep(Duration::from_millis(300));
    let probes = device.probe_count() - before;
    assert!(probes <= 3, "частые «Проверить» не создают поток запросов, было {probes}");
    let _ = h.send(VinteoRequest::Stop);
}

// ---------------------------------------------------------------- пароль (VK-02)

#[test]
fn password_without_saving_is_used_in_session_only() {
    let device = MockDevice::online();
    device.set_password("SuperSecret42");
    let dir = temp_dir("pw_nosave");
    let path = dir.join("vinteo_settings.json");
    let mut a = test_app();
    a.vinteo.cfg_path = Some(path.clone());
    a.vinteo.cfg.enabled = false; // исполнителя не запускаем: проверяем подготовку секрета
    a.vinteo.form.base_url = "http://mock".into();
    a.vinteo.form.username = "op".into();
    a.vinteo.form.password = "SuperSecret42".into();
    a.vinteo.form.save_password = false;
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.form.password.is_empty(), "открытый пароль стёрт из формы");
    assert!(a.vinteo.cfg.credential.is_none(), "при выключенном сохранении blob не пишется");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("SuperSecret42"), "пароля нет в JSON");
    // Пароль текущего сеанса доступен исполнителю — авторизация проходит.
    let secret = a.vinteo.secret_for_start();
    assert_eq!(secret.as_deref(), Some("SuperSecret42"));
    let (h, rx) = spawn_mock(&device, mock_cfg(), secret);
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Authenticated, .. })).is_some());
    let _ = h.send(VinteoRequest::Stop);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saved_password_works_after_restart_and_never_in_json() {
    let Ok(blob) = credentials::protect("SavedSecret77") else { return };
    let dir = temp_dir("pw_saved");
    let path = dir.join("vinteo_settings.json");
    let cfg = VinteoConfig { credential: Some(blob), save_password: true, ..mock_cfg() };
    config::save_to(&path, &cfg).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("SavedSecret77"), "на диске только защищённое представление");
    // «Новый запуск»: состояние создаётся из файла, session_secret пуст — пароль
    // расшифровывается из DPAPI-blob при старте исполнителя.
    let mut a = test_app();
    a.vinteo.cfg = config::load_from(&path);
    assert_eq!(a.vinteo.secret_for_start().as_deref(), Some("SavedSecret77"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enabling_save_protects_the_session_password() {
    let dir = temp_dir("pw_toggle");
    let path = dir.join("vinteo_settings.json");
    let mut a = test_app();
    a.vinteo.cfg_path = Some(path.clone());
    a.vinteo.cfg.enabled = false;
    a.vinteo.form.base_url = "http://10.0.0.1".into();
    a.vinteo.form.password = "SessionSecret".into();
    a.vinteo.form.save_password = false;
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.cfg.credential.is_none());
    // Включили сохранение, пароль не вводили заново — он должен сохраниться.
    a.vinteo.form.save_password = true;
    a.vinteo_apply(&ctx);
    let blob = a.vinteo.cfg.credential.clone().expect("пароль сохранён");
    assert_eq!(credentials::unprotect(&blob).as_deref(), Ok("SessionSecret"));
    assert_eq!(config::load_from(&path).credential.as_deref(), Some(blob.as_str()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changing_codec_does_not_pass_old_password_to_new_device() {
    let dir = temp_dir("pw_change");
    let path = dir.join("vinteo_settings.json");
    let mut a = test_app();
    a.vinteo.cfg_path = Some(path.clone());
    a.vinteo.cfg.enabled = false;
    a.vinteo.form.base_url = "http://10.0.0.1".into();
    a.vinteo.form.username = "op".into();
    a.vinteo.form.password = "OldSecret".into();
    a.vinteo.form.save_password = false;
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.secret_for_start().is_some());
    // Сменили кодек без ввода пароля — старый пароль новому устройству не передаём.
    a.vinteo.form.base_url = "http://10.0.0.2".into();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.secret_for_start().is_none(), "старый пароль не уходит на новый кодек");
    assert!(a.vinteo.cfg.credential.is_none());
    assert!(a.vinteo.status.contains("пароль"), "оператор предупреждён: {}", a.vinteo.status);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explicit_delete_clears_saved_and_session_password() {
    let dir = temp_dir("pw_delete");
    let path = dir.join("vinteo_settings.json");
    let mut a = test_app();
    a.vinteo.cfg_path = Some(path.clone());
    a.vinteo.cfg.enabled = false;
    a.vinteo.form.base_url = "http://10.0.0.1".into();
    a.vinteo.form.password = "ToDelete".into();
    a.vinteo.form.save_password = true;
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.cfg.credential.is_some());
    assert!(a.vinteo.secret_for_start().is_some());
    a.vinteo_clear_credentials().unwrap();
    assert!(a.vinteo.cfg.credential.is_none());
    assert!(a.vinteo.secret_for_start().is_none(), "временный пароль тоже удалён");
    assert!(config::load_from(&path).credential.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn corrupted_dpapi_blob_is_reported_and_not_destroyed() {
    let dir = temp_dir("pw_bad");
    let path = dir.join("vinteo_settings.json");
    let cfg = VinteoConfig { credential: Some("не-base64!!!".into()), save_password: true, base_url: "http://10.0.0.1".into(), ..mock_cfg() };
    config::save_to(&path, &cfg).unwrap();
    let mut a = test_app();
    a.vinteo.cfg_path = Some(path.clone());
    a.vinteo.cfg = config::load_from(&path);
    a.vinteo.cfg.enabled = false;
    a.vinteo.form = VinteoForm::from_cfg(&a.vinteo.cfg);
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.status.contains("расшифровать"), "ошибка DPAPI видна оператору: {}", a.vinteo.status);
    assert!(a.vinteo.status.contains("введите пароль"));
    assert!(a.vinteo.cfg.credential.is_some(), "повреждённый blob не уничтожается молча");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------- исполнитель + Mock-кодек

#[test]
fn worker_connects_and_sees_idle() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Availability { state: Availability::Online, .. })).is_some());
    // Подтверждённое «нет вызова» — только после опроса состояния.
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some());
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn app_keeps_last_confirmed_call_when_codec_disappears() {
    // Кодек пропал во время разговора: оператор видит последнее подтверждённое
    // состояние (Connected), а не «нет вызова» и не «завершён»; кодеку мы
    // ничего не шлём. Состояние помечено устаревшим — это видно интерфейсу.
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.avail == Availability::Offline && a.vinteo.call_fresh == Freshness::Stale, 5.0));
    assert_eq!(a.vinteo.call, CallState::Connected, "последнее подтверждённое состояние сохранено");
    assert_eq!(device.hangup_count(), 0, "разговор не завершаем сами");
    assert!(!a.vinteo.can_hangup().is_ok(), "при неизвестном состоянии завершать нельзя");
    a.vinteo_stop();
}

#[test]
fn worker_authenticates_and_recovers_expired_session() {
    let device = MockDevice::online();
    device.set_password("pw");
    let (h, rx) = spawn_mock(&device, mock_cfg(), Some("pw".into()));
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Authenticated, .. })).is_some());
    // Перезапуск кодека: сессия истекла — исполнитель входит заново и продолжает
    // работать; разговор он не трогает.
    device.restart();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Expired, .. })).is_some());
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Authenticated, .. })).is_some());
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Call { fresh: Freshness::Fresh, .. })).is_some(), "после входа состояние снова свежее");
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_bad_password_is_reported_not_retried() {
    let device = MockDevice::online();
    device.set_password("правильный");
    let (h, rx) = spawn_mock(&device, mock_cfg(), Some("неправильный".into()));
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Failed, ref note, .. } if note.contains("пароль"))).is_some());
    // Неверный пароль не долбит повторными попытками входа.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(device.auth_count(), 1, "повторных попыток входа нет");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_auth_network_error_backs_off() {
    let device = MockDevice::online();
    device.set_password("pw");
    device.set_auth_network_error(true);
    let (h, rx) = spawn_mock(&device, mock_cfg(), Some("pw".into()));
    assert!(wait_event(&rx, 3.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Unknown, ref note, .. } if note.contains("сеть"))).is_some());
    std::thread::sleep(Duration::from_millis(500));
    let attempts = device.auth_count();
    assert!(attempts <= 4, "сетевые ошибки входа не должны вызывать шквал попыток: {attempts}");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_dial_accepted_then_confirmed_connected() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    // Принятая команда — не соединение: Connected только от опроса состояния.
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: true, .. })).is_some());
    assert_eq!(device.last_protocol(), "auto", "протокол передан в команду");
    let ev = call_state(&rx, CallState::Connected, 5.0).unwrap();
    match ev {
        VinteoEvent::Call { peer, started, fresh, .. } => {
            assert_eq!(peer, ADDR);
            assert!(started.is_some(), "начало разговора — от кодека");
            assert_eq!(fresh, Freshness::Fresh);
        }
        _ => panic!("ожидлось событие вызова"),
    }
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_dial_timeout_is_never_resent() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: false, uncertain: true, ref note, .. } if note.contains("тайм-аут"))).is_some());
    // Неизвестно, принял ли кодек вызов, — команду не повторяем, состояние уточняем.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(device.dial_count(), 1, "повторной отправки команды вызова нет");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn accepted_dial_with_timeout_is_confirmed_by_state() {
    // Кодек фактически принял вызов, но клиент получил тайм-аут: команда не
    // повторяется, а состояние подтверждает вызов.
    let device = MockDevice::online();
    device.set_script(DialScript::AcceptedTimeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: false, uncertain: true, .. })).is_some());
    assert!(call_state(&rx, CallState::Connected, 5.0).is_some(), "вызов подтверждён опросом");
    assert_eq!(device.dial_count(), 1);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_dial_refused_shows_failed_with_reason() {
    let device = MockDevice::online();
    device.set_script(DialScript::Refuse);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    match call_state(&rx, CallState::Failed, 5.0) {
        Some(VinteoEvent::Call { note, .. }) => assert!(note.contains("отказ"), "причина отказа видна оператору: {note}"),
        _ => panic!("отказ абонента должен давать Failed"),
    }
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_dial_blocked_when_call_is_active() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    // Существующую конференцию новым вызовом не прерываем.
    h.send(VinteoRequest::Call { address: "10.9.9.9".into(), op: 2, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: false, ref note, .. } if note.contains("уже идёт"))).is_some());
    assert_eq!(device.dial_count(), 1);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_rejects_conflicting_direct_commands() {
    // Даже в обход GUI (прямо в канал исполнителя) конфликтующая команда не уходит.
    // Тайм-аут вызова: результат неизвестен, ждём сверки — завершение в этот момент
    // недопустимо (можно завершить чужой вызов).
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(
        wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, ref note, .. } if note.contains("не подтверждена"))).is_some(),
        "завершение до подтверждения вызова отклонено"
    );
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_hangup_confirmed_as_idle() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: true, .. })).is_some());
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some());
    assert!(!call_state(&rx, CallState::Failed, 0.5).is_some(), "наше завершение — не Failed");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn hanging_up_with_timeout_is_never_resent() {
    let device = MockDevice::online();
    device.set_hangup_script(HangupScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, uncertain: true, .. })).is_some());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(device.hangup_count(), 1, "неоднозначное завершение не повторяем");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn accepted_hangup_with_timeout_is_confirmed_by_state() {
    // Завершение выполнено кодеком, но ответ потерян: повторной команды нет,
    // состояние подтверждает Idle.
    let device = MockDevice::online();
    device.set_hangup_script(HangupScript::AcceptedTimeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, uncertain: true, .. })).is_some());
    assert!(call_state(&rx, CallState::Idle, 5.0).is_some(), "завершение подтверждено опросом");
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(device.hangup_count(), 1, "повторного завершения нет");
    let _ = h.send(VinteoRequest::Stop);
}

// ---------------------------------------------------------------- отказ команды не вешает GUI

fn wait_operation(rx: &std::sync::mpsc::Receiver<VinteoEvent>, op: u64, state: PendingOp) -> bool {
    wait_event(rx, 5.0, &|e| matches!(e, VinteoEvent::Operation { op: o, state: s, .. } if *o == op && *s == state)).is_some()
}

#[test]
fn rejected_commands_send_their_own_operation_none() {
    let device = MockDevice::online();
    device.set_password("pw");
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Auth { state: AuthState::Failed, .. })).expect("нет пароля");
    // Пустой адрес.
    h.send(VinteoRequest::Call { address: String::new(), op: 5, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 5, PendingOp::None), "отказ имеет собственный op=5");
    // Нет авторизации.
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 6, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 6, PendingOp::None));
    assert_eq!(device.dial_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn rejection_does_not_clear_running_operation() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, op: 1, .. })).is_some());
    // Конфликтующая команда получает свой отказ, но op1 остаётся в ожидании.
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 2, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 2, PendingOp::None));
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 3, protocol: CallProtocol::Auto }).unwrap();
    assert!(
        wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, op: 3, ok: false, ref note, .. } if note.contains("не подтверждена"))).is_some(),
        "первая операция всё ещё блокирует новые команды"
    );
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn call_rejected_when_codec_busy_or_state_fails() {
    let device = MockDevice::online();
    device.external_call("10.44.44.44");
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 10, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 10, PendingOp::None), "занятый кодек: отказ разблокирует команду");
    device.external_hangup("конец");
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    let _ = h.send(VinteoRequest::Stop);

    let device2 = MockDevice::online();
    let (h2, rx2) = spawn_mock(&device2, mock_cfg(), None);
    call_state(&rx2, CallState::Idle, 5.0).unwrap();
    device2.fail_state_times(10, "сбой");
    h2.send(VinteoRequest::Call { address: ADDR.into(), op: 11, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx2, 11, PendingOp::None), "ошибка сверки: отказ разблокирует команду");
    assert_eq!(device2.dial_count(), 0);
    let _ = h2.send(VinteoRequest::Stop);
}

#[test]
fn hangup_rejections_send_operation_none() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    // Нет активного вызова.
    h.send(VinteoRequest::HangUp { op: 20, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_operation(&rx, 20, PendingOp::None));
    // Активный вызов, но состояние не читается.
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 21, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    device.fail_state_times(10, "сбой");
    h.send(VinteoRequest::HangUp { op: 22, participant: PARTICIPANT.into() }).unwrap();
    assert!(wait_operation(&rx, 22, PendingOp::None));
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn after_rejection_operator_can_call_again() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: String::new(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_operation(&rx, 1, PendingOp::None));
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 2, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, op: 2, ok: true, .. })).is_some());
    assert_eq!(device.dial_count(), 1);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn gui_unblocks_after_rejected_operation_events() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.pending = PendingOp::DialRequest;
    a.vinteo.pending_id = 77;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op: 77, what: VinteoWhat::Call, ok: false, uncertain: false, note: "кодек занят".into() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op: 77, state: PendingOp::None });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::None, "отказ разблокировал собственную команду");
    assert!(a.vinteo.can_dial().is_ok(), "после отказа можно вызвать снова");
}

#[test]
fn worker_rejects_hangup_in_multi_participant_conference() {
    // Даже прямое обращение к исполнителю не завершает конференцию.
    let device = MockDevice::online();
    device.set_two_participants(true);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(
        wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, ref note, .. } if note.contains("несколько участников"))).is_some(),
        "конференция не завершается из Presentator"
    );
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn acknowledge_success_releases_reconcile() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 7, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, ok: false, uncertain: true, .. })).is_some());
    // Переводим в Reconcile (в бою — по тайм-ауту подтверждения).
    h.send(VinteoRequest::ForceReconcile { op: 7 }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Operation { op: 7, state: PendingOp::Reconcile, .. })).is_some());
    // Повторный вызов при неопределённости отклоняется.
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 8, protocol: CallProtocol::Auto }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Call, op: 8, ok: false, .. })).is_some());
    // Явная сверка: Idle безопасен — блокировка снимается, вызов не повторялся.
    h.send(VinteoRequest::Acknowledge { op: 7 }).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::Reconcile, op: 7, ok: true, .. })).is_some());
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Operation { op: 7, state: PendingOp::None, .. })).is_some());
    assert_eq!(device.dial_count(), 1, "автоматического повтора вызова нет");
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_rejects_hangup_when_participant_changed() {
    // Между показом состояния и нажатием «Завершить» абонент сменился (внешний
    // вызов): завершать нового чужого участника нельзя.
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    device.external_hangup("завершён");
    device.external_call("10.77.77.77");
    assert!(call_state(&rx, CallState::Connected, 5.0).is_some());
    h.send(VinteoRequest::HangUp { op: 2, participant: PARTICIPANT.into() }).unwrap();
    assert!(
        wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::CommandDone { what: VinteoWhat::HangUp, ok: false, ref note, .. } if note.contains("изменился"))).is_some(),
        "завершение сменившегося участника отклонено"
    );
    assert_eq!(device.hangup_count(), 0);
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_detects_external_call_and_external_hangup() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    // Кто-то позвонил на кодек сам — оператор это видит.
    device.external_call("10.55.55.55");
    match call_state(&rx, CallState::Connected, 5.0) {
        Some(VinteoEvent::Call { peer, .. }) => assert_eq!(peer, "10.55.55.55"),
        _ => panic!("внешний вызов не обнаружен"),
    }
    // Внешнее завершение — чистый Idle с причиной, без ложного Failed.
    device.external_hangup("дальняя сторона завершила");
    match call_state(&rx, CallState::Idle, 5.0) {
        Some(VinteoEvent::Call { note, .. }) => assert!(note.contains("завершила"), "причина видна: {note}"),
        _ => panic!("внешнее завершение не обнаружено"),
    }
    assert!(!call_state(&rx, CallState::Failed, 0.5).is_some());
    let _ = h.send(VinteoRequest::Stop);
}

#[test]
fn worker_stop_never_hangs_up_the_call() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    call_state(&rx, CallState::Connected, 5.0).unwrap();
    // Остановка исполнителя (смена настроек, роли, выход из программы):
    // разговор на кодеке продолжает жить.
    h.send(VinteoRequest::Stop).unwrap();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Stopped { .. })).is_some());
    drop(h);
    std::thread::sleep(Duration::from_millis(200)); // поток успевает выйти
    assert_eq!(device.hangup_count(), 0, "остановка исполнителя не завершает разговор");
    assert!(device.call_is_connected(), "разговор на кодеке продолжается");
}

// ---------------------------------------------------------------- отмена исполнителя (VK-04)

#[test]
fn stop_with_full_queue_completes() {
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    // Набиваем очередь: часть команд может не поместиться — это нормально.
    for i in 0..40 {
        let _ = h.send(VinteoRequest::Call { address: format!("10.0.0.{i}"), op: 100 + i, protocol: CallProtocol::Auto });
    }
    let started = Instant::now();
    h.stop();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Stopped { .. })).is_some(), "остановка не зависит от очереди");
    assert!(started.elapsed() < Duration::from_secs(4), "остановка не ждёт разбора очереди");
    assert_eq!(device.hangup_count(), 0);
}

#[test]
fn stop_during_slow_probe_prevents_new_requests() {
    let device = MockDevice::online();
    device.set_delays(300, 0, 0, 0, 0);
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    // Даём исполнителю войти в медленный probe и сразу останавливаем.
    std::thread::sleep(Duration::from_millis(50));
    h.stop();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Stopped { .. })).is_some());
    let after_stop = device.probe_count();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(device.probe_count(), after_stop, "отменённый исполнитель не делает новых запросов");
}

#[test]
fn stop_before_dial_prevents_call() {
    let device = MockDevice::online();
    device.set_delays(0, 250, 0, 0, 0); // медленная сверка перед вызовом
    let (h, rx) = spawn_mock(&device, mock_cfg(), None);
    call_state(&rx, CallState::Idle, 5.0).unwrap();
    h.send(VinteoRequest::Call { address: ADDR.into(), op: 1, protocol: CallProtocol::Auto }).unwrap();
    // Команда уже в работе (сверка состояния), отменяем до dial.
    std::thread::sleep(Duration::from_millis(60));
    h.stop();
    assert!(wait_event(&rx, 5.0, &|e| matches!(e, VinteoEvent::Stopped { .. })).is_some());
    assert_eq!(device.dial_count(), 0, "после отмены вызов не отправляется");
    assert!(!device.has_call());
}

#[test]
fn stopped_handle_rejects_new_commands() {
    let device = MockDevice::online();
    let (h, _rx) = spawn_mock(&device, mock_cfg(), None);
    h.stop();
    assert!(h.send(VinteoRequest::Call { address: ADDR.into(), op: 9, protocol: CallProtocol::Auto }).is_err(), "остановленная ручка не принимает команды");
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(device.dial_count(), 0);
}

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

#[test]
fn app_vinteo_commands_do_not_touch_show_state() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    a.session.dirty = false;
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    // Команды ВКС не выставляют session.dirty и не уходят на сервер презентаций:
    // они не проходят через App::act/apply вовсе.
    assert!(!a.session.dirty, "Vinteo не трогает session.dirty");
    assert!(a.net.srv_rx.try_recv().is_err(), "на сервер презентаций ничего не ушло");
    // Команда реально дошла до исполнителя (счётчик Mock-кодека растёт).
    assert!(wait_until(&mut a, |_| device.dial_count() >= 1, 5.0));
    assert_eq!(device.dial_count(), 1, "команда дошла до исполнителя");
    a.vinteo_stop();
}

#[test]
fn app_blocks_call_when_state_unknown_and_double_press() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    // «Новый» исполнитель: состояние ещё не подтверждено — вызов не делаем.
    a.vinteo.call = CallState::Unknown;
    a.vinteo.call_fresh = Freshness::Unknown;
    assert_eq!(a.vinteo.call, CallState::Unknown);
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(a.vinteo.status.contains("не подтверждено"), "{}", a.vinteo.status);
    assert_eq!(device.dial_count(), 0);
    // Ждём подтверждённого Idle, вызываем; команда в полёте — вторая не уходит.
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle && a.vinteo.call_fresh.is_fresh(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(a.vinteo.pending.busy());
    a.act_vinteo(VinteoAction::HangUp); // pending — защищает от повторного нажатия
    assert!(a.vinteo.status.contains("выполняется"), "двойное нажатие блокируется: {}", a.vinteo.status);
    a.vinteo_stop();
}

#[test]
fn app_ignores_events_of_stale_generation() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.gen = 2; // настройки уже сменились — поколение 1 устарело
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Connected, peer: "чужой".into(), started: None, fresh: Freshness::Fresh, note: String::new(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_ne!(a.vinteo.call, CallState::Connected, "события старого поколения отбрасываются");
    // Своё поколение — применяется.
    let _ = tx.send(VinteoEvent::Call { gen: 2, state: CallState::Connected, peer: ADDR.into(), started: Some(Duration::from_secs(5)), fresh: Freshness::Fresh, note: String::new(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.call, CallState::Connected);
    assert_eq!(a.vinteo.call_peer, ADDR);
    // Начало от кодека (5 с назад) — длительность уже не нулевая и без «примерно».
    let d = a.vinteo_duration().unwrap();
    assert!(d.starts_with("00:0") && !d.contains("примерно"), "длительность от кодека: {d}");
    a.vinteo_stop();
}

#[test]
fn app_vinteo_sync_stops_worker_when_window_becomes_server() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    let ctx = egui::Context::default();
    assert!(a.vinteo.handle.is_some());
    // Окно стало машиной показа (toggle_server) — исполнителя останавливаем:
    // серверу не нужен фоновый трафик к кодеку.
    let (state_tx, _state_rx) = tokio::sync::watch::channel(String::new());
    let (health_tx, _health_rx) = tokio::sync::watch::channel(String::new());
    let (thumbs_tx, _thumbs_rx) = tokio::sync::watch::channel(crate::net::Thumbs::default());
    let (stop_tx, _stop_rx) = tokio::sync::oneshot::channel::<()>();
    a.net.server = Some(crate::net::ServerHandle {
        state_tx,
        health_tx: Arc::new(health_tx),
        thumbs_tx,
        _stop: stop_tx,
    });
    a.vinteo_sync(&ctx);
    assert!(a.vinteo.handle.is_none(), "на машине показа исполнитель не работает");
    assert!(!a.vinteo.requested, "смена роли снимает намерение подключения");
    assert_eq!(device.hangup_count(), 0, "смена роли не завершает разговор");
    // Роль вернули, но автоматического подключения больше нет: нужно нажать
    // «Подключиться» заново.
    a.net.server = None;
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(a.vinteo.handle.is_none(), "автоматического подключения после смены роли нет");
    assert!(!a.vinteo.requested);
}

#[test]
fn app_vinteo_tab_disables_show_hotkeys() {
    let mut a = test_app();
    // Набранный номер слайда сбрасывается при переходе на вкладку ВКС, и ввод
    // (адрес абонента, логин, пароль) не управляет показом.
    a.ui.tab = Tab::Vinteo;
    a.ui.goto_buf = "12".into();
    a.ui.goto_at = Some(Instant::now());
    let ctx = egui::Context::default();
    let view = a.view();
    a.keys(&ctx, &view);
    assert!(a.ui.goto_buf.is_empty(), "незавершённый номер слайда сброшен");
}

#[test]
fn app_vinteo_form_apply_roundtrip_and_bad_url() {
    let mut a = test_app();
    // Сохранение — во временный файл, не в настройки пользователя.
    let dir = temp_dir("apply");
    a.vinteo.cfg_path = Some(dir.join("vinteo_settings.json"));
    a.vinteo.form.base_url = "10.1.2.3".into();
    a.vinteo.form.username = "op".into();
    a.vinteo.form.password = "pw".into();
    a.vinteo.form.poll_interval = "7".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.cfg.base_url.starts_with("http://10.1.2.3"), "адрес нормализован");
    assert_eq!(a.vinteo.cfg.username, "op");
    assert_eq!(a.vinteo.cfg.poll_interval, 7.0);
    assert!(a.vinteo.cfg.credential.is_some(), "пароль зашифрован и сохранён");
    assert!(a.vinteo.form.password.is_empty(), "открытый пароль стёрт из формы");
    // Плохой адрес не применяется.
    a.vinteo.form.base_url = "ws://плохо".into();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.status.contains("Vinteo"));
    a.vinteo_stop();
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------- управляющие операции (VK-03)

#[test]
fn check_done_does_not_clear_call_or_hangup_lock() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.pending = PendingOp::AwaitHangUp;
    a.vinteo.pending_id = 7;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op: 0, what: VinteoWhat::Check, ok: true, uncertain: false, note: String::new() });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitHangUp, "Check не снимает блокировку");
    assert_eq!(a.vinteo.pending_id, 7);
}

#[test]
fn dial_http_accept_still_waits_for_codec_confirmation() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    let op = a.vinteo.pending_id;
    assert!(op > 0);
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op, what: VinteoWhat::Call, ok: true, uncertain: false, note: String::new() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::AwaitDial });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial);
    // Повторный вызов до подтверждения состояния запрещён.
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(a.vinteo.status.contains("выполняется"));
    // Участник появился, но terminal ещё не активен — это не подтверждение.
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Dialing, peer: ADDR.into(), started: None, fresh: Freshness::Fresh, note: String::new(), protocol: "H323".into(), participant: PARTICIPANT.into(), participants: 1 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial, "промежуточное состояние не подтверждает вызов");
    // Активное соединение с нашим участником — подтверждение.
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Connected, peer: ADDR.into(), started: Some(Duration::from_secs(1)), fresh: Freshness::Fresh, note: String::new(), protocol: "H323".into(), participant: PARTICIPANT.into(), participants: 1 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial, "GUI не снимает блокировку сам");
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::None });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::None, "worker подтвердил соединение");
}

#[test]
fn intermediate_idle_does_not_unlock_awaiting_dial() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    let op = a.vinteo.pending_id;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op, what: VinteoWhat::Call, ok: true, uncertain: false, note: String::new() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::AwaitDial });
    drain_vinteo(&mut a);
    // Промежуточный Idle, пока команда ещё обрабатывается кодеком.
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Idle, peer: String::new(), started: None, fresh: Freshness::Fresh, note: String::new(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial, "промежуточный Idle не разрешает новый вызов");
    // Worker по тайм-ауту переводит операцию в сверку — GUI не угадывает сам.
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::Reconcile });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::Reconcile);
    assert!(a.vinteo.can_dial().is_err());
}

#[test]
fn late_command_done_of_previous_operation_is_ignored() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.pending = PendingOp::AwaitDial;
    a.vinteo.pending_id = 10;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op: 9, what: VinteoWhat::Call, ok: false, uncertain: false, note: "старая операция".into() });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial, "запоздалое событие не разблокирует текущую операцию");
}

#[test]
fn state_error_after_successful_command_keeps_waiting() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    let op = a.vinteo.pending_id;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op, what: VinteoWhat::Call, ok: true, uncertain: false, note: String::new() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::AwaitDial });
    drain_vinteo(&mut a);
    // Первый опрос состояния не удался — данные устарели, но команда не отменяется.
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Idle, peer: String::new(), started: None, fresh: Freshness::Stale, note: "состояние неизвестно: сеть".into(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitDial);
    assert_eq!(a.vinteo.call_fresh, Freshness::Stale);
}

#[test]
fn hangup_timeout_requires_reconcile_before_new_commands() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Fresh;
    a.vinteo.participants = 1;
    a.vinteo.call_participant = PARTICIPANT.into();
    a.act_vinteo(VinteoAction::HangUp);
    let op = a.vinteo.pending_id;
    let _ = tx.send(VinteoEvent::CommandDone { gen: 1, op, what: VinteoWhat::HangUp, ok: true, uncertain: false, note: String::new() });
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::AwaitHangUp });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::AwaitHangUp);
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::Reconcile });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::Reconcile);
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_err());
    // Автоматически неопределённость не снимается: только worker после Acknowledge.
    a.vinteo.call = CallState::Idle;
    a.vinteo.call_fresh = Freshness::Fresh;
    assert_eq!(a.vinteo.pending, PendingOp::Reconcile);
    let _ = tx.send(VinteoEvent::Operation { gen: 1, op, state: PendingOp::None });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::None);
}

// ---------------------------------------------------------------- свежесть состояния (VK-05)

#[test]
fn probe_error_marks_call_state_stale() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh == Freshness::Stale, 5.0));
    assert!(a.vinteo.call_note.contains("неизвестно") || a.vinteo.call_note.contains("сеть"), "причина видна: {}", a.vinteo.call_note);
    a.vinteo_stop();
}

#[test]
fn call_state_error_marks_stale_even_when_probe_ok() {
    // После входа отдельный probe не выполняется: ошибка состояния сама помечает
    // данные устаревшими (страница логина больше не подтверждает актуальность).
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh.is_fresh(), 5.0));
    device.fail_state_times(3, "сбой состояния");
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh == Freshness::Stale, 5.0));
    a.vinteo_stop();
}

#[test]
fn auth_expired_marks_call_state_stale() {
    let (mut a, tx, _req_rx) = app_with_events();
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Fresh;
    let _ = tx.send(VinteoEvent::Auth { gen: 1, state: AuthState::Expired, note: "сессия истекла".into() });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.call_fresh, Freshness::Stale);
}

#[test]
fn recovery_with_same_state_marks_data_fresh() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh.is_fresh(), 5.0));
    let state = a.vinteo.call;
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh == Freshness::Stale, 5.0));
    device.set_online(true);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh.is_fresh(), 5.0), "восстановление снимает устаревание, даже если состояние то же");
    assert_eq!(a.vinteo.call, state);
    a.vinteo_stop();
}

#[test]
fn successful_poll_updates_time_even_without_state_change() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle && a.vinteo.call_fresh.is_fresh(), 5.0));
    let first = a.vinteo.call_ok_text.clone();
    assert!(!first.is_empty());
    std::thread::sleep(Duration::from_millis(1100));
    assert!(wait_until(&mut a, |a| a.vinteo.call_ok_text != first, 5.0), "время подтверждения обновляется при неизменившемся состоянии");
    a.vinteo_stop();
}

#[test]
fn stale_state_blocks_dial_and_hangup() {
    let (mut a, _tx, _req_rx) = app_with_events();
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Stale;
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_err());
    a.vinteo.call = CallState::Idle;
    assert!(a.vinteo.can_dial().is_err(), "устаревший Idle — не разрешение на вызов");
}

#[test]
fn external_hangup_while_offline_is_seen_after_recovery() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.call_fresh == Freshness::Stale, 5.0));
    device.external_hangup("внешнее завершение");
    device.set_online(true);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle && a.vinteo.call_fresh.is_fresh(), 6.0));
    assert!(a.vinteo.call_note.contains("внешнее"), "причина видна: {}", a.vinteo.call_note);
    assert_eq!(device.hangup_count(), 0, "мы вызов не завершали");
    a.vinteo_stop();
}

#[test]
fn stale_timer_is_not_shown_as_current_duration() {
    let (mut a, _tx, _req_rx) = app_with_events();
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Stale;
    a.vinteo.call_at = Some((Instant::now() - Duration::from_secs(30), true));
    a.vinteo.call_confirmed_at = Some(Instant::now() - Duration::from_secs(20));
    let text = a.vinteo_duration().unwrap();
    assert!(text.contains("по последним данным"), "{text}");
    assert!(text.contains("00:10"), "показано значение на момент подтверждения: {text}");
    // Свежие данные снова показывают текущую длительность.
    a.vinteo.call_fresh = Freshness::Fresh;
    let text = a.vinteo_duration().unwrap();
    assert!(!text.contains("по последним данным"));
}

#[test]
fn huge_started_duration_does_not_panic() {
    let (mut a, tx, _req_rx) = app_with_events();
    let _ = tx.send(VinteoEvent::Call { gen: 1, state: CallState::Connected, peer: ADDR.into(), started: Some(Duration::from_secs(u64::MAX)), fresh: Freshness::Fresh, note: String::new(), protocol: String::new(), participant: String::new(), participants: 0 });
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.call, CallState::Connected);
    let text = a.vinteo_duration().unwrap();
    assert!(text.contains("примерно"), "некорректная длительность не выдаётся за точную: {text}");
}

#[test]
fn device_change_resets_freshness_and_timer() {
    let device = MockDevice::online();
    let mut a = app_with_mock(&device, None);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Idle, 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    assert!(a.vinteo.call_at.is_some());
    a.vinteo_stop();
    assert_eq!(a.vinteo.pending, PendingOp::None);
    assert_eq!(a.vinteo.call_fresh, Freshness::Stale);
}

// ---------------------------------------------------------------- доступность действий (VK-09)

#[test]
fn availability_matrix_is_shared_by_gui_and_actions() {
    let (mut a, _tx, req_rx) = app_with_events();
    // Готов к вызову, но не к завершению.
    assert!(a.vinteo.can_dial().is_ok());
    assert!(a.vinteo.can_hangup().is_err());
    // Активный вызов с одним участником: вызов запрещён, завершение разрешено.
    a.vinteo.call = CallState::Connected;
    a.vinteo.participants = 1;
    a.vinteo.call_participant = PARTICIPANT.into();
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_ok());
    // В конференции участник не выбирается произвольно.
    a.vinteo.participants = 2;
    assert!(a.vinteo.can_hangup().is_err());
    a.vinteo.participants = 1;
    // Неизвестное состояние — запрещены обе.
    a.vinteo.call = CallState::Unknown;
    a.vinteo.call_fresh = Freshness::Unknown;
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_err());
    // Устаревшее состояние — тоже.
    a.vinteo.call = CallState::Connected;
    a.vinteo.call_fresh = Freshness::Stale;
    assert!(a.vinteo.can_hangup().is_err());
    // Нет авторизации при требовании входа.
    a.vinteo.call_fresh = Freshness::Fresh;
    a.vinteo.auth_required = true;
    a.vinteo.auth = AuthState::Unknown;
    assert!(a.vinteo.can_hangup().is_err());
    // Неподтверждённый протокол.
    a.vinteo.auth_required = false;
    a.vinteo.confirmed = false;
    assert!(a.vinteo.can_dial().is_err());
    // Кодек недоступен.
    a.vinteo.confirmed = true;
    a.vinteo.avail = Availability::Offline;
    assert!(a.vinteo.can_dial().is_err());
    // Операция в полёте.
    a.vinteo.avail = Availability::Online;
    a.vinteo.call = CallState::Idle;
    a.vinteo.pending = PendingOp::DialRequest;
    assert!(a.vinteo.can_dial().is_err());
    // Проверка доступна даже во время операции.
    assert!(a.vinteo.can_check().is_ok());
    // Команда через act_vinteo подчиняется тем же правилам: в канал ничего не ушло.
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(req_rx.try_recv().is_err(), "запрещённая команда не отправлена исполнителю");
    // Выключенная интеграция.
    a.vinteo.pending = PendingOp::None;
    a.vinteo.cfg.enabled = false;
    assert!(a.vinteo.can_dial().is_err());
}

#[test]
fn check_rejected_too_often() {
    let (mut a, _tx, req_rx) = app_with_events();
    a.act_vinteo(VinteoAction::Check);
    assert!(req_rx.try_recv().is_ok(), "первая проверка отправлена");
    a.act_vinteo(VinteoAction::Check);
    assert!(req_rx.try_recv().is_err(), "повторная проверка сразу — не отправляется");
    assert!(a.vinteo.status.contains("только что"));
}

// ---------------------------------------------------------------- конкурентные настройки (VK-06)

#[test]
fn two_instances_merge_different_fields() {
    let dir = temp_dir("merge");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &VinteoConfig::default()).unwrap();
    let a = config::update(&path, |c| c.favorites.push(Favorite { name: "Зал".into(), address: "10.1.1.1".into() })).unwrap();
    let b = config::update(&path, |c| c.credential = Some("blob".into())).unwrap();
    assert_eq!(a.favorites.len(), 1);
    assert!(b.credential.is_some());
    let fin = config::load_from(&path);
    assert_eq!(fin.favorites.len(), 1, "избранное первой копии сохранено");
    assert!(fin.credential.is_some(), "пароль второй копии сохранён");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_updates_do_not_lose_changes() {
    let dir = temp_dir("concurrent");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &VinteoConfig::default()).unwrap();
    let p1 = path.clone();
    let t1 = std::thread::spawn(move || {
        for i in 0..10 {
            config::update(&p1, |c| c.favorites.push(Favorite { name: format!("A{i}"), address: format!("10.0.1.{i}") })).unwrap();
        }
    });
    let p2 = path.clone();
    let t2 = std::thread::spawn(move || {
        for i in 0..10 {
            config::update(&p2, |c| c.favorites.push(Favorite { name: format!("B{i}"), address: format!("10.0.2.{i}") })).unwrap();
        }
    });
    t1.join().unwrap();
    t2.join().unwrap();
    assert_eq!(config::load_from(&path).favorites.len(), 20, "ни одно изменение не потеряно");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn favorites_change_keeps_password_and_vice_versa() {
    let dir = temp_dir("fields");
    let path = dir.join("vinteo_settings.json");
    let Ok(blob) = credentials::protect("pw") else { return };
    let mut a = test_app();
    a.vinteo.cfg_path = Some(path.clone());
    a.vinteo.cfg.credential = Some(blob.clone());
    config::save_to(&path, &a.vinteo.cfg).unwrap();
    a.vinteo_fav_save(None, Favorite { name: "Зал".into(), address: "10.1.1.1".into() }).unwrap();
    assert_eq!(config::load_from(&path).credential.as_deref(), Some(blob.as_str()), "пароль не затёрт избранным");
    // Правка адреса существующего абонента не плодит дубликат при внешнем изменении.
    let mut a2 = test_app();
    a2.vinteo.cfg_path = Some(path.clone());
    a2.vinteo_fav_save(Some(&Favorite { name: "Зал".into(), address: "10.1.1.1".into() }), Favorite { name: "Зал 2".into(), address: "10.1.1.1".into() }).unwrap();
    assert_eq!(config::load_from(&path).favorites.len(), 1);
    // Удаление сохраняется.
    a2.vinteo_fav_remove(&Favorite { name: "Зал 2".into(), address: "10.1.1.1".into() }).unwrap();
    assert!(config::load_from(&path).favorites.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn external_address_change_stops_worker_and_drops_session_password() {
    // Другая копия Presentator сменила адрес; сохранение избранного этой копией
    // не должно оставить исполнитель на старом кодеке или старый пароль.
    let dir = temp_dir("external_addr");
    let path = dir.join("vinteo_settings.json");
    let mut a = test_app();
    a.vinteo.cfg_path = Some(path.clone());
    config::save_to(&path, &VinteoConfig { base_url: "http://10.0.0.1/".into(), username: "op".into(), ..mock_cfg() }).unwrap();
    a.vinteo.cfg = config::load_from(&path);
    a.vinteo.form = VinteoForm::from_cfg(&a.vinteo.cfg);
    let device = MockDevice::online();
    let (h, rx) = spawn_mock(&device, a.vinteo.cfg.clone(), None);
    a.vinteo.handle = Some(h);
    a.vinteo.rx = Some(rx);
    // Другая копия меняет устройство.
    config::update(&path, |c| c.base_url = "http://10.0.0.2/".into()).unwrap();
    a.vinteo_fav_save(None, Favorite { name: "Зал".into(), address: "10.1.1.1".into() }).unwrap();
    assert!(a.vinteo.handle.is_none(), "исполнитель остановлен после смены устройства");
    assert!(a.vinteo.secret_for_start().is_none(), "старый пароль не переносится на новый адрес");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saved_password_is_bound_to_device_and_login() {
    let Ok(blob) = credentials::protect("DeviceSecret") else { return };
    let dir = temp_dir("pw_bind");
    let path = dir.join("vinteo_settings.json");
    let cfg = VinteoConfig {
        base_url: "http://10.0.0.1/".into(),
        username: "op".into(),
        credential: Some(blob),
        credential_origin: "http://10.0.0.1".into(),
        credential_username: "op".into(),
        save_password: true,
        ..mock_cfg()
    };
    config::save_to(&path, &cfg).unwrap();
    let mut a = test_app();
    a.vinteo.cfg = config::load_from(&path);
    assert!(a.vinteo.secret_for_start().is_some());
    // Другая копия сменила адрес: blob остался, но к новому устройству не применяется.
    a.vinteo.cfg.base_url = "http://10.0.0.2/".into();
    assert!(a.vinteo.secret_for_start().is_none(), "старый пароль не уходит на другой кодек");
    assert!(a.vinteo.status.contains("другому устройству"));
    // Смена логина — та же защита.
    a.vinteo.cfg.base_url = "http://10.0.0.1/".into();
    a.vinteo.cfg.username = "other".into();
    assert!(a.vinteo.secret_for_start().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enable_toggle_does_not_revert_other_instance_address() {
    let dir = temp_dir("enable");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &VinteoConfig::default()).unwrap();
    config::update(&path, |c| c.base_url = "http://10.9.9.9".into()).unwrap();
    config::update(&path, |c| c.enabled = true).unwrap();
    let fin = config::load_from(&path);
    assert_eq!(fin.base_url, "http://10.9.9.9", "включение не откатило новый адрес");
    assert!(fin.enabled);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------- ошибки применения (VK-07)

#[test]
fn invalid_timeout_names_the_field_and_keeps_config() {
    let dir = temp_dir("bad_to");
    let mut a = test_app();
    a.vinteo.cfg_path = Some(dir.join("vinteo_settings.json"));
    a.vinteo.cfg.base_url = "http://old.local".into();
    a.vinteo.form.base_url = "http://new.local".into();
    a.vinteo.form.connection_timeout = "1000".into();
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.status.contains("тайм-аут подключения"), "{}", a.vinteo.status);
    assert_eq!(a.vinteo.cfg.base_url, "http://old.local", "конфигурация не изменена");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn invalid_poll_interval_is_reported() {
    let dir = temp_dir("bad_poll");
    let mut a = test_app();
    a.vinteo.cfg_path = Some(dir.join("vinteo_settings.json"));
    a.vinteo.form.base_url = "http://10.1.1.1".into();
    a.vinteo.form.poll_interval = "0.2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.status.contains("интервал опроса"), "{}", a.vinteo.status);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_error_keeps_working_config_and_shows_no_false_success() {
    let dir = temp_dir("save_err");
    // Родитель пути — файл: создать папку настроек невозможно.
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, "x").unwrap();
    let mut a = test_app();
    a.vinteo.cfg_path = Some(blocker.join("vinteo_settings.json"));
    a.vinteo.cfg.base_url = "http://old.local".into();
    a.vinteo.form.base_url = "http://new.local".into();
    a.vinteo.form.password = "KeepMe".into();
    a.vinteo.form.save_password = false;
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    assert!(a.vinteo.status.contains("не сохранены"), "{}", a.vinteo.status);
    assert!(!a.vinteo.status.contains("применены"), "ложного успеха нет: {}", a.vinteo.status);
    assert_eq!(a.vinteo.cfg.base_url, "http://old.local", "прежняя конфигурация сохранена");
    assert_eq!(a.vinteo.form.password, "KeepMe", "введённый пароль не уничтожен");
    let _ = std::fs::remove_dir_all(&dir);
}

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

#[test]
fn startup_and_tab_do_not_connect_or_send_requests() {
    let device = MockDevice::online();
    device.set_password("pw");
    let mut a = manual_app(&device, "pw");
    a.vinteo.cfg.enabled = true;
    let ctx = egui::Context::default();
    a.vinteo_sync(&ctx);
    a.ui.tab = Tab::Vinteo;
    let _ = a.view();
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(a.vinteo.handle.is_none() && !a.vinteo.requested);
    assert_eq!((device.probe_count(), device.state_count(), device.auth_count()), (0, 0, 0), "до Connect нет ни одного запроса");
}

#[test]
fn saving_disconnected_settings_does_not_start_worker() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let dir = temp_dir("manual_save");
    a.vinteo.cfg_path = Some(dir.join("vinteo_settings.json"));
    a.vinteo.form.base_url = "http://mock".into();
    a.vinteo.form.username = "op".into();
    a.vinteo.form.poll_interval = "2".into();
    let ctx = egui::Context::default();
    a.vinteo_apply(&ctx);
    a.vinteo_sync(&ctx);
    assert!(a.vinteo.handle.is_none() && !a.vinteo.requested);
    assert_eq!(device.probe_count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn connect_starts_single_worker_and_authorizes() {
    let device = MockDevice::online();
    device.set_password("pw");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(a.vinteo.requested && a.vinteo.handle.is_some());
    let gen = a.vinteo.gen;
    a.vinteo_connect(&ctx); // повторное нажатие не создаёт второй исполнитель
    assert_eq!(a.vinteo.gen, gen);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0), "вход и состояние после Connect");
    assert_eq!(device.auth_count(), 1, "авторизация выполнена после явного подключения");
    a.vinteo_disconnect();
}

#[test]
fn disconnect_stops_polling_without_hanging_up() {
    let device = MockDevice::online();
    device.external_call("10.55.55.55");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    a.vinteo_disconnect();
    assert!(!a.vinteo.requested && a.vinteo.handle.is_none());
    for _ in 0..50 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        if !a.vinteo_is_closing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let states = device.state_count();
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(device.state_count(), states, "после Disconnect новых запросов нет");
    assert_eq!(device.hangup_count(), 0, "Disconnect не завершает разговор");
    assert!(device.has_call(), "конференция не тронута");
}

#[test]
fn disconnect_during_outage_stops_reconnect_and_no_auto_after() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    device.set_online(false);
    assert!(wait_until(&mut a, |a| a.vinteo.avail == Availability::Offline, 5.0));
    a.vinteo_disconnect();
    for _ in 0..50 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        if !a.vinteo_is_closing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let probes = device.probe_count();
    device.set_online(true);
    for _ in 0..20 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(a.vinteo.handle.is_none() && !a.vinteo.requested, "после Disconnect нет автоподключения");
    assert_eq!(device.probe_count(), probes, "после Disconnect попытки прекращены");
}

#[test]
fn tab_switch_keeps_connection_and_polling() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    let gen = a.vinteo.gen;
    a.ui.tab = Tab::List;
    let states = device.state_count();
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(a.vinteo.gen, gen);
    assert!(a.vinteo.requested && a.vinteo.handle.is_some());
    assert!(device.state_count() > states, "опрос продолжается на другой вкладке");
    a.vinteo_disconnect();
}

#[test]
fn one_shot_check_does_not_start_periodic_polling() {
    let device = MockDevice::online();
    device.set_password("pw");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_check_once(&ctx);
    assert!(a.vinteo.diagnostic && a.vinteo.handle.is_some());
    assert!(wait_until(&mut a, |a| !a.vinteo.diagnostic, 5.0), "диагностика завершается сама");
    assert!(!a.vinteo.requested);
    let states = device.state_count();
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(device.state_count(), states, "постоянного опроса после разовой проверки нет");
    assert!((1..=2).contains(&states), "разовая проверка делает один снимок состояния, было {states}");
}

#[test]
fn repeated_check_is_throttled() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_check_once(&ctx);
    let gen = a.vinteo.gen;
    assert!(a.vinteo.handle.is_some());
    a.vinteo_check_once(&ctx);
    assert_eq!(a.vinteo.gen, gen, "второй диагностический исполнитель не создаётся");
}

#[test]
fn controls_unavailable_without_connection() {
    let device = MockDevice::online();
    let a = manual_app(&device, "pw");
    assert!(a.vinteo.can_dial().is_err());
    assert!(a.vinteo.can_hangup().is_err());
    assert!(a.vinteo.can_check().is_ok(), "разовая проверка доступна без подключения");
}

#[test]
fn external_call_is_seen_after_connect() {
    let device = MockDevice::online();
    device.external_call("10.77.77.77");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected && a.vinteo.call_peer == "10.77.77.77", 5.0));
    a.vinteo_disconnect();
}

#[test]
fn websocket_loss_does_not_disconnect_vinteo() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.net.connected = false;
    a.vinteo_sync(&ctx);
    assert!(a.vinteo.requested && a.vinteo.handle.is_some(), "ВКС независима от WebSocket ПК1");
    a.vinteo_disconnect();
}

#[test]
fn address_change_disconnects_and_clears_old_session() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let dir = temp_dir("manual_addr");
    a.vinteo.cfg_path = Some(dir.join("vinteo_settings.json"));
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.vinteo.form.base_url = "http://10.9.9.9".into();
    a.vinteo.form.username = "op".into();
    a.vinteo.form.poll_interval = "2".into();
    a.vinteo_apply(&ctx);
    assert!(!a.vinteo.requested, "смена устройства переводит в отключённое состояние");
    assert!(a.vinteo.handle.is_none());
    assert!(a.vinteo.secret_for_start().is_none(), "старый пароль не переносится");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn favorites_change_does_not_restart_connected_worker() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let dir = temp_dir("manual_fav");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &a.vinteo.cfg).unwrap();
    a.vinteo.cfg_path = Some(path);
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    let gen = a.vinteo.gen;
    a.vinteo_fav_save(None, Favorite { name: "Зал".into(), address: "10.1.1.1".into() }).unwrap();
    assert_eq!(a.vinteo.gen, gen);
    assert!(a.vinteo.requested && a.vinteo.handle.is_some(), "избранное не перезапускает исполнитель");
    a.vinteo_disconnect();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_restart_does_not_repeat_control_command() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let dir = temp_dir("manual_restart");
    let path = dir.join("vinteo_settings.json");
    config::save_to(&path, &a.vinteo.cfg).unwrap();
    a.vinteo.cfg_path = Some(path);
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |_| device.dial_count() == 1, 5.0));
    // Меняем интервал опроса того же устройства — исполнитель перезапускается,
    // но команду вызова повторно не отправляет.
    a.vinteo.form.base_url = "http://mock".into();
    a.vinteo.form.username = "op".into();
    a.vinteo.form.poll_interval = "3".into();
    a.vinteo_apply(&ctx);
    for _ in 0..20 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(device.dial_count(), 1, "повторной команды вызова нет");
    a.vinteo_disconnect();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancel_connect_stops_worker_and_allows_single_reconnect() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(a.vinteo.handle.is_some());
    // Отмена подключения до готовности.
    a.vinteo_disconnect();
    assert!(!a.vinteo.requested && a.vinteo.handle.is_none());
    for _ in 0..50 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        if !a.vinteo_is_closing() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let gen = a.vinteo.gen;
    a.vinteo_connect(&ctx);
    assert!(a.vinteo.requested && a.vinteo.handle.is_some());
    assert!(a.vinteo.gen > gen, "после отмены создаётся один новый исполнитель");
    a.vinteo_disconnect();
}

#[test]
fn app_close_stops_polling() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.vinteo_stop(); // то же, что делает on_exit
    let states = device.state_count();
    for _ in 0..10 {
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(device.state_count(), states, "после закрытия опрос прекращён");
    assert_eq!(device.hangup_count(), 0, "закрытие не завершает разговор");
}

#[test]
fn restart_does_not_restore_connection_automatically() {
    let device = MockDevice::online();
    let mut a = manual_app(&device, "pw");
    a.vinteo.cfg.enabled = true;
    let ctx = egui::Context::default();
    // Как новый запуск: намерения подключения нет, хотя адрес/пароль сохранены.
    a.vinteo.requested = false;
    a.vinteo_sync(&ctx);
    for _ in 0..10 {
        a.vinteo_sync(&ctx);
        drain_vinteo(&mut a);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(a.vinteo.handle.is_none() && !a.vinteo.requested);
    assert_eq!(device.probe_count(), 0);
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

#[test]
fn unresolved_call_survives_disconnect_and_requires_ack_after_reconnect() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    let op = a.vinteo.pending_id;
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    let origin = client::origin_key(&a.vinteo.cfg.base_url).unwrap();
    assert!(a.vinteo.unresolved.get(&origin).is_some(), "неподтверждённый вызов сохранён");
    // Повторное подключение: Reconcile, промежуточный Idle не снимает.
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    std::thread::sleep(Duration::from_millis(500));
    drain_vinteo(&mut a);
    assert_eq!(a.vinteo.pending, PendingOp::Reconcile, "Idle после переподключения не разблокирует");
    // Acknowledge после перезапуска Worker.
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert_eq!(device.dial_count(), 1, "POST вызова не повторялся");
    assert_eq!(a.vinteo.pending_id, op, "идентификатор операции сохранён");
    a.vinteo_disconnect();
}

#[test]
fn unresolved_hangup_survives_disconnect() {
    let device = MockDevice::online();
    device.set_hangup_script(HangupScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.call == CallState::Connected, 5.0));
    a.act_vinteo(VinteoAction::HangUp);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitHangUp, 5.0));
    disconnect_and_wait(&mut a);
    assert!(a.vinteo.unresolved.get(&client::origin_key(&a.vinteo.cfg.base_url).unwrap()).is_some());
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert_eq!(device.hangup_count(), 1, "POST завершения не повторялся");
    assert_eq!(device.hangup_count(), 1);
    a.vinteo_disconnect();
}

#[test]
fn disconnect_during_blocking_dial_keeps_uncertainty() {
    let device = MockDevice::online();
    device.set_delays(0, 0, 0, 400, 0);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    std::thread::sleep(Duration::from_millis(80));
    disconnect_and_wait(&mut a);
    assert!(a.vinteo.unresolved.get(&client::origin_key(&a.vinteo.cfg.base_url).unwrap()).is_some(), "результат блокирующего POST неизвестен");
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    // Команда успела дойти: после переподключения ждём безопасное состояние.
    assert!(wait_until(&mut a, |a| matches!(a.vinteo.call, CallState::Connected | CallState::Idle), 5.0));
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert_eq!(device.dial_count(), 1);
    a.vinteo_disconnect();
}

#[test]
fn diagnostic_does_not_clear_unresolved_operation() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    let origin = client::origin_key(&a.vinteo.cfg.base_url).unwrap();
    let saved = a.vinteo.unresolved.get(&origin).cloned().unwrap();
    a.vinteo_check_once(&ctx);
    assert!(wait_until(&mut a, |a| !a.vinteo.diagnostic && a.vinteo.handle.is_none(), 5.0));
    assert!(a.vinteo.unresolved.get(&origin).is_some(), "диагностика не снимает неопределённость");
    assert_eq!(a.vinteo.unresolved.get(&origin).unwrap().op, saved.op);
    assert_eq!(a.vinteo.pending, PendingOp::None);
}

#[test]
fn unresolved_belongs_to_origin_not_login() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    // Смена логина на том же origin: неопределённость остаётся.
    a.vinteo.cfg.username = "other".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    disconnect_and_wait(&mut a);
    // Другой origin: старое состояние не блокирует управление другим кодеком.
    a.vinteo.cfg.base_url = "http://other-mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    assert_ne!(a.vinteo.pending, PendingOp::Reconcile, "другой кодек не блокируется");
    disconnect_and_wait(&mut a);
    // Возврат к прежнему origin: неопределённость снова доступна.
    a.vinteo.cfg.base_url = "http://mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    a.vinteo_disconnect();
}

#[test]
fn diagnostic_reports_history_and_freezes_timer() {
    let device = MockDevice::online();
    device.external_call("10.66.66.66");
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    a.vinteo_check_once(&ctx);
    assert!(wait_until(&mut a, |a| !a.vinteo.diagnostic && a.vinteo.handle.is_none(), 5.0));
    assert_eq!(a.vinteo.last_check_ok, Some(true));
    assert!(!a.vinteo.last_check_text.is_empty());
    assert_eq!(a.vinteo.call, CallState::Connected, "историческое состояние сохранено");
    assert_eq!(a.vinteo.call_fresh, Freshness::Stale, "снимок больше не свежий");
    assert!(!a.vinteo.requested);
    let d1 = a.vinteo_duration().unwrap();
    assert!(d1.contains("по последним данным"), "{d1}");
    std::thread::sleep(Duration::from_millis(1200));
    let d2 = a.vinteo_duration().unwrap();
    assert_eq!(d1, d2, "таймер не продолжает идти после диагностики");
    assert!(a.vinteo.can_dial().is_err() && a.vinteo.can_hangup().is_err());
}

#[test]
fn diagnostic_auth_error_is_preserved() {
    let device = MockDevice::online();
    device.set_password("pw");
    let mut a = test_app();
    a.vinteo.cfg = mock_cfg();
    a.vinteo.requested = false;
    let d = device.clone();
    a.vinteo.test_api = Some(Arc::new(move |_, _| Ok(Box::new(d.api()))));
    let ctx = egui::Context::default();
    a.vinteo_check_once(&ctx);
    assert!(wait_until(&mut a, |a| !a.vinteo.diagnostic && a.vinteo.handle.is_none(), 5.0));
    assert_eq!(a.vinteo.auth, AuthState::Failed);
    assert_eq!(a.vinteo.last_check_ok, Some(false));
    assert!(a.vinteo.status.contains("авторизация"), "причина не перекрыта: {}", a.vinteo.status);
    assert!(!a.vinteo.requested);
}

#[test]
fn unresolved_operations_are_independent_per_origin() {
    let device = MockDevice::online();
    device.set_script(DialScript::Timeout);
    let mut a = manual_app(&device, "pw");
    let ctx = egui::Context::default();
    let origins = |a: &App| client::origin_key(&a.vinteo.cfg.base_url).unwrap();

    // Кодек A: неопределённый вызов.
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: ADDR.into() });
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    let origin_a = origins(&a);
    // Эквивалентное представление origin (завершающий слеш) — та же запись.
    assert_eq!(client::origin_key("http://mock/").as_deref(), Some(origin_a.as_str()));
    let op_a = a.vinteo.unresolved.get(&origin_a).unwrap().op;

    // Кодек B: своя неопределённая операция, запись A не затирается.
    a.vinteo.cfg.base_url = "http://b-mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.connected(), 5.0));
    a.act_vinteo(VinteoAction::Call { address: "10.9.9.9".into() });
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::AwaitDial, 5.0));
    disconnect_and_wait(&mut a);
    let origin_b = origins(&a);
    assert_ne!(origin_a, origin_b);
    assert_eq!(a.vinteo.unresolved.len(), 2, "записи двух устройств независимы");
    let op_b = a.vinteo.unresolved.get(&origin_b).unwrap().op;

    // Возврат к A: восстанавливается именно A, Acknowledge удаляет только A.
    a.vinteo.cfg.base_url = "http://mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    assert_eq!(a.vinteo.pending_id, op_a);
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert!(a.vinteo.unresolved.get(&origin_a).is_none());
    assert!(a.vinteo.unresolved.get(&origin_b).is_some(), "запись B сохранена");
    disconnect_and_wait(&mut a);

    // Возврат к B: его Reconcile восстанавливается и снимается отдельно.
    a.vinteo.cfg.base_url = "http://b-mock".into();
    let key = VinteoState::device_key(&a.vinteo.cfg).unwrap();
    a.vinteo.session_secret = Some(SessionSecret { key, secret: "pw".into() });
    a.vinteo_connect(&ctx);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::Reconcile, 5.0));
    assert_eq!(a.vinteo.pending_id, op_b);
    a.act_vinteo(VinteoAction::Acknowledge);
    assert!(wait_until(&mut a, |a| a.vinteo.pending == PendingOp::None, 5.0));
    assert!(a.vinteo.unresolved.is_empty());
    assert_eq!(device.dial_count(), 2, "переключение устройства не повторяет POST");
    a.vinteo_disconnect();
}

#[test]
fn diagnostic_status_text_is_historical_not_active() {
    let ok = crate::ui_vinteo::diagnostic_status_text(true, AuthState::Authenticated);
    assert!(ok.contains("Последняя проверка") && ok.contains("Постоянное подключение отсутствует"));
    assert!(!ok.contains("Авторизация выполнена"));
    let bad = crate::ui_vinteo::diagnostic_status_text(false, AuthState::Failed);
    assert!(bad.contains("ошибка авторизации") && bad.contains("Постоянное подключение отсутствует"));
    // Формулировка действующей сессии отличается.
    assert_ne!(ok, "Авторизация выполнена");
}

#[test]
fn poll_vinteo_caps_events_per_frame() {
    let (mut a, tx, _req_rx) = app_with_events();
    for i in 0..600 {
        let _ = tx.send(VinteoEvent::Call {
            gen: 1,
            state: CallState::Connected,
            peer: format!("10.1.{}.{}", i / 250, i % 250),
            started: Some(Duration::from_secs(1)),
            fresh: Freshness::Fresh,
            note: String::new(),
            protocol: String::new(),
            participant: String::new(),
            participants: 0,
        });
    }
    // Один кадр не должен обрабатывать всю очередь: интерфейс не блокируется.
    drain_vinteo(&mut a);
    assert_ne!(a.vinteo.call_peer, "10.1.2.99", "очередь обработана порциями");
    // Несколько кадров — очередь разбирается полностью.
    for _ in 0..4 {
        drain_vinteo(&mut a);
    }
    assert_eq!(a.vinteo.call_peer, "10.1.2.99");
}

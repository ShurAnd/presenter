use super::*;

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

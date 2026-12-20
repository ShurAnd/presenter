use crate::*;

/// Режим для выбора лёгкого окна Agent ещё до создания App.
fn launch_mode() -> fleet::AppMode {
    let cfg = load_main_config();
    resolve_app_mode(&cfg).0
}

/// Настройки этого экземпляра. С профилем «запасной» файл рядом с EXE не
/// читаем: лабораторный профиль не должен наследовать рабочие настройки.
pub(crate) fn load_main_config() -> Config {
    let mut read = std::fs::read_to_string(config_path());
    if read.is_err() && !profile::is_active() {
        read = std::fs::read_to_string(app_dir().join(CONFIG_FILE));
    }
    read.ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Заголовок окна Agent: имя и профиль видны в панели задач.
pub(crate) fn agent_window_title() -> String {
    let cfg = fleet::config::load_from(&fleet::settings_path());
    let name = if cfg.agent.name.trim().is_empty() { "Агент".to_string() } else { cfg.agent.name };
    match profile::name() {
        Some(p) => format!("Presentator Agent — {name} [{p}]"),
        None => format!("Presentator Agent — {name}"),
    }
}

fn message_box(text: &str, error: bool) {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, utype: u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (t, c) = (wide(text), wide("Presentator"));
        unsafe {
            MessageBoxW(
                0,
                t.as_ptr(),
                c.as_ptr(),
                if error { 0x10 } else { 0x30 },
            );
        }
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

fn automated_launch(args: &[String]) -> bool {
    args.iter().any(|arg| {
        arg == "--lab"
            || arg == "--visual-lab"
            || arg == "--lab-prepare-only"
            || arg == "--webview2-check"
            || arg == "--tauri-auto-close"
            || arg == "--agent-auto-close"
            || (arg.starts_with("--")
                && !arg.starts_with("--profile")
                && arg.ends_with("-probe"))
    })
}

/// Понятная ошибка до создания окна (некорректный профиль, занятый профиль).
fn fatal_message(text: &str, automated: bool) {
    jlog!("[Запуск] {text}");
    if automated {
        eprintln!("Presentator startup error: {text}");
    } else {
        message_box(text, true);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControllerShell {
    Legacy,
    Tauri,
}

fn controller_shell(args: &[String]) -> ControllerShell {
    let value = args
        .iter()
        .position(|arg| arg == "--ui")
        .and_then(|index| args.get(index + 1).cloned())
        .or_else(|| {
            args.iter().find_map(|arg| {
                arg.strip_prefix("--ui=")
                    .map(|value| value.to_string())
            })
        });
    match value.as_deref() {
        None | Some("tauri") => ControllerShell::Tauri,
        Some("legacy") => ControllerShell::Legacy,
        Some(other) => {
            jlog!(
                "[Запуск] Неизвестная оболочка «{other}»; используется Tauri"
            );
            ControllerShell::Legacy
        }
    }
}

pub(crate) fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Профиль должен быть разрешён до журнала, конфигурации и выбора режима.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = profile::init(&args) {
        let _journal_guard = journal::init(
            journal::path_for(&profile::base_root()),
            Arc::new(presentator_platform_windows::SystemClock),
            env!("CARGO_PKG_VERSION"),
        );
        let message = format!("Не удалось применить профиль:\n{e}");
        let automated = automated_launch(&args);
        fatal_message(&message, automated);
        if automated {
            return Err(message.into());
        }
        return Ok(());
    }
    let _journal_guard = journal::init(
        journal::path_for(&profile::data_dir()),
        Arc::new(presentator_platform_windows::SystemClock),
        env!("CARGO_PKG_VERSION"),
    );
    // Старые установки могли оставить автозапуск `--watchdog --server`.
    // Удаляем только запись, которая указывает на этот EXE и именно на старый
    // сценарий. Лабораторные и именованные профили глобальный Run не трогают.
    if !profile::is_active() && !profile::is_lab() {
        match watchdog::migrate_legacy_autostart() {
            Ok(true) => jlog!("[Watchdog] Устаревший автозапуск удалён"),
            Ok(false) => {}
            Err(e) => jlog!("[Watchdog] Не удалось проверить старый автозапуск: {e}"),
        }
    }
    // `--watchdog --server`: старый сценарий отключён. Watchdog-исходники
    // сохранены для будущего автозапуска/самовосстановления Agent.
    if args.iter().any(|a| a == "--watchdog") {
        if args.iter().any(|a| a == "--server") {
            jlog!("[Watchdog] Устаревший сценарий --watchdog --server отключён");
            return Ok(());
        }
        watchdog::run(args.into_iter().filter(|a| a != "--watchdog").collect());
        return Ok(());
    }
    // Один экземпляр на профиль; без профиля прежнее поведение сохраняется.
    let _instance_lock = match profile::acquire_instance_lock() {
        Ok(lock) => lock,
        Err(e) => {
            let automated = automated_launch(&args);
            fatal_message(&e, automated);
            if automated {
                return Err(e.into());
            }
            return Ok(());
        }
    };
    if let Some(run_dir) = profile::cli().visual_lab.clone() {
        let participant = profile::cli().visual_lab_participant.clone().unwrap_or_default();
        if let Err(error) = presentator_visual_lab::session::initialize(
            run_dir,
            &participant,
            profile::name().unwrap_or("default").to_string(),
        ) {
            let message = format!("Не удалось инициализировать Visual Test Lab: {error}");
            jlog!("[VisualLab] {message}");
            eprintln!("{message}");
            return Err(message.into());
        }
        jlog!("[VisualLab] SESSION participant={participant}");
    }
    // Headless-проверка стабильного Application API поверх того же Runtime.
    if args.iter().any(|a| a == "--application-api-probe") {
        match presentator_api::probe::run() {
            Ok(message) => {
                jlog!("{message}");
                println!("{message}");
            }
            Err(error) => {
                jlog!("APPLICATION_API_PROBE FAIL: {error}");
                eprintln!("APPLICATION_API_PROBE FAIL: {error}");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    // Headless-проверка прикладного runtime без окна и без пользовательского
    // профиля восстановления. Не является штатным режимом работы.
    if args.iter().any(|a| a == "--application-probe") {
        match application::probe::run().and_then(|message| {
            diagnostics::application::run().map(|desktop| format!("{message}\n{desktop}"))
        }) {
            Ok(message) => {
                jlog!("{message}");
                println!("{message}");
            }
            Err(error) => {
                // Headless-режим не должен открывать модальное окно: иначе
                // автоматическая проверка зависнет без оператора.
                jlog!("APPLICATION_PROBE FAIL: {error}");
                eprintln!("APPLICATION_PROBE FAIL: {error}");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--native-trigger-probe") {
        match ppt::native_trigger_probe() {
            Ok(message) => {
                jlog!("{message}");
                println!("{message}");
            }
            Err(error) => {
                jlog!("NATIVE_TRIGGER_PROBE FAIL: {error}");
                eprintln!("NATIVE_TRIGGER_PROBE FAIL: {error}");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--agent-lifecycle-probe") {
        match ui::agent::runtime::lifecycle_probe() {
            Ok(message) => {
                jlog!("{message}");
                println!("{message}");
            }
            Err(error) => {
                jlog!("AGENT_LIFECYCLE_PROBE FAIL: {error}");
                eprintln!("AGENT_LIFECYCLE_PROBE FAIL: {error}");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--agent-stage-probe") {
        match ui::agent::native_stage::native_stage_probe().and_then(|message| {
            ui::agent::supervisor::stage_host_probe()
                .map(|stage| format!("{message}\n{stage}"))
        }) {
            Ok(message) => {
                jlog!("{message}");
                println!("{message}");
            }
            Err(error) => {
                jlog!("AGENT_STAGE_PROBE FAIL: {error}");
                eprintln!("AGENT_STAGE_PROBE FAIL: {error}");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--webview2-check") {
        match ui::tauri::webview2::installed_version() {
            Some(version) => println!("WEBVIEW2 OK version={version}"),
            None => println!("WEBVIEW2 MISSING"),
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--tauri-executor-probe") {
        match ui::tauri::lifecycle::executor_probe() {
            Ok(message) => {
                jlog!("{message}");
                println!("{message}");
            }
            Err(error) => {
                jlog!("TAURI_EXECUTOR_PROBE FAIL: {error}");
                eprintln!("TAURI_EXECUTOR_PROBE FAIL: {error}");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    // Headless Tauri production-composition probe: no WebView2, no GUI.
    if args.iter().any(|a| a == "--tauri-shell-probe") {
        match ui::tauri::lifecycle::probe() {
            Ok(message) => {
                jlog!("{message}");
                println!("{message}");
            }
            Err(error) => {
                jlog!("TAURI_SHELL_PROBE FAIL: {error}");
                eprintln!("TAURI_SHELL_PROBE FAIL: {error}");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--lab-prepare-only") {
        let result = (|| {
            let cli = profile::cli();
            if !cli.lab {
                return Err("--lab-prepare-only требует --lab".to_string());
            }
            let count = cli
                .lab_agents
                .ok_or_else(|| "--lab-prepare-only требует --lab-agents".to_string())?;
            let port = cli.lab_port.unwrap_or(fleet::protocol::DEFAULT_PORT);
            let requests = (1..=count)
                .map(|index| fleet::lab::SpawnRequest {
                    index,
                    controller_profile: profile::name().map(str::to_string),
                    server: "127.0.0.1".into(),
                    port,
                    lab_disconnect_after: None,
                    visual_lab: None,
                    engine: None,
                })
                .collect::<Vec<_>>();
            fleet::lab::prepare_profiles(&requests, cli.lab_port)
        })();
        match result {
            Ok(count) => {
                let message = format!("FLEET_LAB_PREPARE_ONLY OK agents={count} gui=none");
                jlog!("{message}");
                println!("{message}");
            }
            Err(error) => {
                jlog!("FLEET_LAB_PREPARE_ONLY FAIL: {error}");
                eprintln!("FLEET_LAB_PREPARE_ONLY FAIL: {error}");
                std::process::exit(2);
            }
        }
        return Ok(());
    }
    let initial_mode = launch_mode();
    let light_agent = initial_mode == fleet::AppMode::Agent;
    if controller_shell(&args) == ControllerShell::Tauri {
        match ui::tauri::webview2::installed_version() {
            Some(version) => {
                jlog!("[Запуск] Tauri {}; WebView2 {version}", initial_mode.as_str());
                match ui::tauri::run(initial_mode) {
                    Ok(()) => return Ok(()),
                    Err(error) => {
                        jlog!("[Tauri] Запуск не удался: {error}");
                        let message = format!(
                            "Не удалось запустить Tauri {}:\n{error}\n\n\
                             Legacy GUI можно запустить только явно: --ui legacy.",
                            initial_mode.as_str()
                        );
                        let automated = automated_launch(&args);
                        fatal_message(&message, automated);
                        if automated {
                            return Err(message.into());
                        }
                        return Ok(());
                    }
                }
            }
            None => {
                jlog!("[Запуск] WebView2 Runtime не найден; Tauri GUI не создаётся");
                let message = "Microsoft Edge WebView2 Runtime не найден.\n\n\
                     Установите Microsoft Edge WebView2 Evergreen Runtime и запустите Presentator снова.\n\
                     Для диагностики можно использовать: presentator.exe --webview2-check\n\
                     Временный Legacy GUI доступен только по явному параметру --ui legacy.";
                if automated_launch(&args) {
                    eprintln!("Presentator startup error: {message}");
                    return Err(message.into());
                }
                message_box(message, true);
                return Ok(());
            }
        }
    }
    let (w, h) = if light_agent {
        (AGENT_INITIAL_WIDTH, AGENT_INITIAL_HEIGHT)
    } else {
        (CONTROLLER_INITIAL_WIDTH, CONTROLLER_INITIAL_HEIGHT)
    };
    let title = if light_agent { agent_window_title() } else { format!("Presentator v{}", env!("CARGO_PKG_VERSION")) };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size([w, h])
        .with_min_inner_size(if light_agent { [640.0, 480.0] } else { [640.0, 430.0] })
        .with_icon(app_icon());
    // По центру рабочей области: иначе Windows при каскадной раскладке мог открыть окно так низко,
    // что нижняя панель с кнопками уходила за край экрана (1080p при масштабе 150 %).
    let geometry = initial_geometry(light_agent);
    if let Some((pos, size)) = geometry {
        viewport = viewport.with_position(pos).with_inner_size(size);
    }
    let options = eframe::NativeOptions { viewport, centered: geometry.is_none(), ..Default::default() };
    Ok(eframe::run_native(
        "presentator",
        options,
        Box::new(move |cc| Ok(Box::new(AppShell::new(cc, initial_mode)))),
    )?)
}

/// Положение и размер главного окна: по центру рабочей области (экран без панели задач)
/// и не выше неё. В логических точках — как их ждёт egui.
fn initial_geometry(agent: bool) -> Option<(egui::Pos2, egui::Vec2)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
        let mut r = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut RECT as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        // До создания окна процесс может ещё не учитывать масштаб — тогда Windows уже отдаёт
        // логические единицы и системный DPI = 96; в обоих случаях деление даёт точки egui.
        let k = windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.0;
        let (x, y) = (r.left as f32 / k, r.top as f32 / k);
        let (w, h) = ((r.right - r.left) as f32 / k, (r.bottom - r.top) as f32 / k);
        let (preferred, min) = if agent {
            (
                egui::vec2(AGENT_INITIAL_WIDTH, AGENT_INITIAL_HEIGHT),
                egui::vec2(640.0, 480.0),
            )
        } else {
            (
                egui::vec2(CONTROLLER_INITIAL_WIDTH, CONTROLLER_INITIAL_HEIGHT),
                egui::vec2(640.0, 430.0),
            )
        };
        let size = fit_initial_size(preferred, egui::vec2(w, h), min);
        let pos = egui::pos2(x + (w - size.x) / 2.0, y + (h - size.y - 45.0) / 2.0).max(egui::pos2(x, y));
        Some((pos, size))
    }
    #[cfg(not(windows))]
    {
        let _ = agent;
        None
    }
}

/// Дескриптор главного окна — своего, а не найденного по заголовку (у двух копий программы
/// на одном компьютере заголовки одинаковые). 0 — не Windows или не удалось.
pub(crate) fn main_hwnd(cc: &eframe::CreationContext<'_>) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Значок окон (тот же, что вшит в exe). Декодируется один раз.
pub(crate) fn app_icon() -> Arc<egui::IconData> {
    static ICON: std::sync::OnceLock<Arc<egui::IconData>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        let img = image::load_from_memory(include_bytes!("../assets/icon_256.png")).map(|i| i.to_rgba8());
        Arc::new(img.map_or_else(|_| egui::IconData::default(), |i| egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }))
    })
    .clone()
}

pub(crate) fn persist_app_mode(mode: fleet::AppMode) -> std::io::Result<()> {
    let mut cfg = load_main_config();
    if cfg.app_mode == mode.as_str() {
        return Ok(());
    }
    cfg.app_mode = mode.as_str().into();
    write_main_preference(&cfg)
}

pub(crate) fn write_main_preference(cfg: &Config) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(cfg).map_err(std::io::Error::other)?;
    let path = config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    config::write_atomic(&path, &text)
}

#[cfg(test)]
mod tests {
    use super::automated_launch;

    #[test]
    fn diagnostic_launches_are_non_interactive_before_profile_validation() {
        for args in [
            vec!["--embedded-player-probe".into()],
            vec!["--application-api-probe".into()],
            vec!["--mode".into(), "agent".into(), "--lab".into()],
            vec!["--webview2-check".into()],
        ] {
            assert!(automated_launch(&args));
        }
        assert!(!automated_launch(&["--mode".into(), "controller".into()]));
        assert!(!automated_launch(&["--profile=my-probe".into()]));
        assert!(!automated_launch(&["--profile".into(), "my-probe".into()]));
    }
}

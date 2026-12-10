#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod application;
pub(crate) use application::show_coordinator;
mod agent_show;
mod commands;
mod core;
pub(crate) use core::material;
mod diagnostics;
pub(crate) use diagnostics::{health, journal};
mod engines;
pub(crate) use engines::image::{agent as agent_image, background, raster as agent_raster};
pub(crate) use engines::pdf::{agent as agent_pdf, preview as pdf_preview, render};
pub(crate) use engines::powerpoint as ppt;
pub(crate) use engines::video::{self, agent as agent_video};
mod fleet;
mod materials;
pub(crate) use materials::{material_prep, pptx_analysis, pptx_analysis_app, preview, raster, thumbnails, video_thumb};
mod network;
pub(crate) use network::net;
mod operator_runtime;
mod platform;
pub(crate) use platform::windows::{display, watchdog};
mod screen;
mod stage;
#[cfg(feature = "stage761-test-driver")]
mod stage761_test_driver;
mod storage;
pub(crate) use storage::{config, preview_temp, profile};
mod theme;
mod dashboard;
mod ui;
mod ui_operator;
mod ui_player;
mod ui_preview;
mod ui_fleet;
mod ui_fleet_agent;
mod ui_settings;
mod ui_vinteo;
mod vinteo;
#[cfg(test)]
mod test_support;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Color32, RichText};
use net::{MediaAction, MediaInfo, AudioInfo, AudioState, CliEvent, CliReq, ClientHandle, Cmd, ItemInfo, PptFocus, Screen, ServerHandle, SrvEvent, StateMsg, VideoInfo, VideoState};
use render::{Out, PageKey, Renderer, AUDIO_EXTS, FULL_VIEW, THUMB_H, THUMB_W, VIDEO_EXTS, ZOOMS};
use serde::{Deserialize, Serialize};

// Общие помощники модулей интерфейса и настроек — видны во всех модулях программы.
use config::*;
use theme::*;
use ui::*;
use ui_preview::*;

const BLUE: Color32 = Color32::from_rgb(0x5b, 0xc0, 0xde);
const GREEN: Color32 = Color32::from_rgb(0x28, 0xa7, 0x45);
const RED: Color32 = Color32::from_rgb(0xd9, 0x53, 0x4f);
const GRAY: Color32 = Color32::from_rgb(0x88, 0x88, 0x88);
const OFF: Color32 = Color32::from_rgb(0x6c, 0x75, 0x7d);
/// Вставка (фанфары) в плеере.
const INSERT: Color32 = Color32::from_rgb(0xe0, 0x8a, 0x00);
/// Управление видимостью операторского окна.
const PURPLE: Color32 = Color32::from_rgb(0x79, 0x56, 0xb5);
/// Рамка видимой части увеличенного слайда на миниатюре.
const ZOOM_FRAME: Color32 = Color32::from_rgb(0xf0, 0x8c, 0x00);
/// Фон сцены, если картинки фона нет.
const STAGE_BG: Color32 = Color32::from_rgb(0x1f, 0x6f, 0xc8);
/// PowerPoint не открыл показ за это время — считаем, что он завис, и перезапускаем мост.
const PPT_TIMEOUT: Duration = Duration::from_secs(25);
/// Сколько ждём реального окна фоновой сцены перед запуском PowerPoint.
const STAGE_READY_TIMEOUT: Duration = Duration::from_secs(2);
/// Сколько ждём подтверждения сворачивания главного окна (IsIconic). Не сворачивание —
/// не повод отменять показ: просто идём дальше и пишем в журнал.
const MINIMIZE_TIMEOUT: Duration = Duration::from_millis(1500);
/// Сколько ждём готовности окна slideshow после `Ready` от COM.
const SLIDESHOW_PREPARE_TIMEOUT: Duration = Duration::from_millis(1500);
/// Временная невидимость окна показа после Run — не ошибка. Повторяем
/// подтверждение ограниченно, не дольше этого срока и с этим интервалом.
const REVEAL_CONFIRM_TIMEOUT: Duration = Duration::from_millis(1200);
const REVEAL_RETRY: Duration = Duration::from_millis(50);
/// Отдельный срок ожидания фактического завершения COM `Activate`. Таймаут не
/// означает, что вызов завершён: Win32-активацию в этот момент не запускаем.
const COM_ACTIVATION_TIMEOUT: Duration = Duration::from_secs(2);
/// Ограниченная серия попыток активации: общий срок и интервал между попытками.
const FOCUS_TIMEOUT: Duration = Duration::from_millis(1500);
const FOCUS_RETRY: Duration = Duration::from_millis(150);
/// Подтверждение потери фокуса: короткое переключение окон не считается.
const FOCUS_LOST_CONFIRM: Duration = Duration::from_millis(300);
/// Устойчивый фокус, после которого эпизод авто-восстановления считается закрытым.
const FOCUS_OK_RESET: Duration = Duration::from_secs(1);
/// Сколько автоматических восстановлений допускается без устойчивого фокуса.
const AUTO_RESTORE_MAX: u8 = 2;
/// Сколько ждём фактического завершения подсистем при смене режима/выходе.
/// Не сокращаем ради видимой скорости: это предел, а не цель.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(8);
/// Сколько минимум виден фон при открытии презентации (и при переключении между ними).
const SWITCH_BG: Duration = Duration::from_millis(500);
/// Сколько страниц PDF вперёд готовить заранее (на очень больших экранах — на одну меньше).
const PREFETCH_AHEAD: usize = 3;
/// Набранный с клавиатуры номер слайда забывается, если Enter не нажали за это время.
const GOTO_TIMEOUT: Duration = Duration::from_secs(4);
/// Два нажатия Esc с интервалом не больше этого скрывают сцену.
/// С «Показать курсор» курсор на сцене виден столько после последнего движения мыши.
const CURSOR_IDLE: Duration = Duration::from_secs(3);
const DOUBLE_ESC: Duration = Duration::from_millis(600);

/// Режим для выбора лёгкого окна Agent ещё до создания App.
fn launch_mode() -> fleet::AppMode {
    let cfg = load_main_config();
    resolve_app_mode(&cfg).0
}

/// Настройки этого экземпляра. С профилем «запасной» файл рядом с EXE не
/// читаем: лабораторный профиль не должен наследовать рабочие настройки.
fn load_main_config() -> Config {
    let mut read = std::fs::read_to_string(config_path());
    if read.is_err() && !profile::is_active() {
        read = std::fs::read_to_string(app_dir().join(CONFIG_FILE));
    }
    read.ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Заголовок окна Agent: имя и профиль видны в панели задач.
fn agent_window_title() -> String {
    let cfg = fleet::config::load_from(&fleet::config::settings_path());
    let name = if cfg.agent.name.trim().is_empty() { "Агент".to_string() } else { cfg.agent.name };
    match profile::name() {
        Some(p) => format!("Presentator Agent — {name} [{p}]"),
        None => format!("Presentator Agent — {name}"),
    }
}

/// Понятная ошибка до создания окна (некорректный профиль, занятый профиль).
fn fatal_message(text: &str) {
    jlog!("[Запуск] {text}");
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, utype: u32) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (t, c) = (wide(text), wide("Presentator"));
        unsafe {
            MessageBoxW(0, t.as_ptr(), c.as_ptr(), 0x10);
        }
    }
    #[cfg(not(windows))]
    eprintln!("{text}");
}

fn main() -> eframe::Result {
    // Профиль должен быть разрешён до журнала, конфигурации и выбора режима.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = profile::init(&args) {
        fatal_message(&format!("Не удалось применить профиль:\n{e}"));
        return Ok(());
    }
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
            fatal_message(&e);
            return Ok(());
        }
    };
    journal::init();
    // Headless-проверка прикладного runtime без окна и без пользовательского
    // профиля восстановления. Не является штатным режимом работы.
    if args.iter().any(|a| a == "--application-probe") {
        match application::probe::run() {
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
    let initial_mode = launch_mode();
    let light_agent = initial_mode == fleet::AppMode::Agent;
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
    eframe::run_native(
        "presentator",
        options,
        Box::new(move |cc| Ok(Box::new(AppShell::new(cc, initial_mode)))),
    )
}

/// Один физический Esc: keydown учитывается только после отпускания.
/// Автоповтор удерживаемой клавиши не должен давать второе нажатие.
pub(crate) fn esc_key_edge(pressed: bool, released: bool, held: &mut bool) -> bool {
    if released {
        *held = false;
    }
    if pressed && !*held {
        *held = true;
        true
    } else {
        false
    }
}

/// Вкладки главного окна.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    List,
    Player,
    Vinteo,
    Agents,
    Settings,
}

/// Режим запуска: `--mode controller|agent` важнее сохранённой настройки.
/// `--mode classic` сохранён как устаревший алиас Controller.
/// Неизвестный режим не включает случайную сетевую роль: запускается Controller.
fn resolve_app_mode(cfg: &Config) -> (fleet::AppMode, Option<String>) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = args.iter().position(|a| a == "--mode").and_then(|i| args.get(i + 1).cloned()).or_else(|| {
        args.iter().find_map(|a| a.strip_prefix("--mode=").map(|s| s.to_string()))
    });
    let value = cli.unwrap_or_else(|| cfg.app_mode.clone());
    match fleet::AppMode::parse(&value) {
        Ok(m) => (m, None),
        Err(e) => (fleet::AppMode::Controller, Some(format!("Режим не применён: {e}. Запущен Controller."))),
    }
}

/// Вид элемента списка «картинка» (открывается как презентация из одного слайда).
const KIND_IMAGE: &str = "КАРТИНКА";

/// Папка в рабочей папке для слайдов PPTX в картинках (превью).
const SLIDES_DIR: &str = "slides";

/// Элемент списка в list.json.
#[derive(Serialize, Deserialize)]
struct SavedItem {
    name: String,
    src: PathBuf,
    /// Видео: повтор по кругу.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    repeat: bool,
}

/// Автопереподключение: попыток и пауза между ними (всего около 30 с).
const RECONNECT_TRIES: u32 = 15;
const RECONNECT_EVERY: Duration = Duration::from_secs(2);

/// Что открыть на резервном сервере после переключения.
struct Resume {
    name: String,
    page: usize,
    /// Уже отправлено «открыть» (номер элемента на резерве).
    opened: Option<u64>,
    since: Instant,
}

const AGENT_INITIAL_WIDTH: f32 = 720.0;
const AGENT_INITIAL_HEIGHT: f32 = 560.0;
/// 960 (широкое рабочее место оператора) + 52 (компактное меню) + 20 (поля
/// центральной панели) + 8 запаса. При этой ширине панели «Материалы»,
/// «Показ» и «Устройства» видны сразу, без разворота окна вручную.
const CONTROLLER_INITIAL_WIDTH: f32 =
    crate::ui_operator::OPERATOR_WIDE_MIN_WIDTH + 52.0 + 20.0 + 8.0;
const CONTROLLER_INITIAL_HEIGHT: f32 = 700.0;

/// Движок PDF на старте: Controller всегда сначала пробует PDFium, Agent
/// сохраняет свою политику.
fn startup_pdf_engine(mode: fleet::AppMode, saved: &str) -> &str {
    if mode == fleet::AppMode::Controller {
        "pdfium"
    } else {
        saved
    }
}

/// Вписать начальный размер в рабочую область, не выходя за её края.
fn fit_initial_size(
    preferred: egui::Vec2,
    work: egui::Vec2,
    min: egui::Vec2,
) -> egui::Vec2 {
    let max = egui::vec2((work.x - 20.0).max(1.0), (work.y - 45.0 - 10.0).max(1.0));
    egui::vec2(
        preferred.x.min(max.x).max(min.x.min(max.x)),
        preferred.y.min(max.y).max(min.y.min(max.y)),
    )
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
fn main_hwnd(cc: &eframe::CreationContext<'_>) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Пока работает сервер или на экране сцена — не давать Windows гасить экран и засыпать
/// (иначе посреди мероприятия экран показа мог погаснуть по таймеру энергосбережения).
fn keep_awake(on: bool) {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
        const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
        unsafe {
            SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS });
        }
    }
    #[cfg(not(windows))]
    let _ = on;
}

/// Значок окон (тот же, что вшит в exe). Декодируется один раз.
fn app_icon() -> Arc<egui::IconData> {
    static ICON: std::sync::OnceLock<Arc<egui::IconData>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        let img = image::load_from_memory(include_bytes!("../assets/icon_256.png")).map(|i| i.to_rgba8());
        Arc::new(img.map_or_else(|_| egui::IconData::default(), |i| egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }))
    })
    .clone()
}

fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir)
}

pub(crate) const CONFIG_FILE: &str = "presentator_settings.json";

/// Настройки — в каталоге данных экземпляра (профиля): по умолчанию
/// `%APPDATA%\presenter\`, с `--profile` — `%APPDATA%\presenter\profiles\<имя>\`.
fn config_path() -> PathBuf {
    profile::data_dir().join(CONFIG_FILE)
}

#[derive(Clone)]
enum Status {
    Preparing,
    Ready,
    Error(String),
}

#[derive(Clone)]
struct Item {
    id: u64,
    name: String,
    kind: String,
    src: PathBuf,
    pdf: Option<PathBuf>,
    pages: usize,
    status: Status,
    /// Папка, куда мост к PowerPoint сохраняет слайды PPTX картинками (для превью).
    slides: Option<PathBuf>,
    /// Видео: по окончании начинать заново (значок повтора в строке списка).
    repeat: bool,
    /// PPTX: видео и звук, вставленные ссылкой на файлы, которых нет на этом компьютере
    /// («файл (слайд N)») — на экране их не будет.
    linked: Vec<String>,
}

enum ShowKind {
    /// PDF рисуем сами в своём окне.
    Pdf(PathBuf),
    /// PPTX показывает PowerPoint; мы им управляем.
    Ppt(PptShow),
    /// Видео — встроенный проигрыватель поверх сцены.
    Video(VideoShow),
    /// Картинка — рисуем сами на сцене, как страницу PDF (анимированная GIF движется).
    Image(Option<background::Background>),
}

struct VideoShow {
    player: video::Video,
    /// Актуальное окно основного проигрывателя этого поколения.
    hwnd: Option<isize>,
    /// Классическое состояние списка материалов; не заменяет групповую фазу.
    state: VideoState,
    /// Фактическая фаза для группового видеопульта: Ready/Stopped/Ended
    /// различаются, хотя Classic показывает Armed.
    phase: crate::fleet::protocol::VideoPhase,
    pos: f64,
    dur: f64,
    muted_desired: bool,
    muted_confirmed: Option<bool>,
    mute_error: Option<String>,
    playback_error: Option<String>,
}

/// Показ PowerPoint запускается за сценой и выходит на экран, только когда готов.
struct PptShow {
    phase: PptPhase,
    /// Окно слайд-шоу (из ответа `ready`).
    hwnd: isize,
    /// Увеличение: слайд крупной картинкой (номер слайда с нуля) — сцена показывает её поверх
    /// слайд-шоу; какой слайд сейчас готовится; была ли сцена с увеличением наверху.
    zoom_img: Option<(usize, egui::TextureHandle)>,
    zoom_busy: Option<usize>,
    zoom_up: bool,
    /// Видео и звук на слайде (номер слайда с единицы) — по сообщению моста.
    media: (usize, Vec<ppt::Media>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum PptPhase {
    /// Этап 1: ждём реальное окно сцены и отрисовку фона.
    PreparingBackground,
    /// Этап 2: попросили свернуть главное окно, ждём `IsIconic` (или таймаут).
    WaitingMainWindow(Instant),
    /// Этап 3: COM-мост получил `Open`, ждём `Ready(hwnd)` от PowerPoint.
    PreparingPowerPoint,
    /// Этап 4: окно показа создано и скрыто за сценой; ждём подтверждения HWND.
    WaitingSlideshow(Instant),
    /// Этап 5: однократный финальный вывод — слайд-шоу наверх, сцена под ним.
    Revealing(Instant),
    /// Этап 5б: ждём фактического завершения COM `Activate` (ответ с request_id).
    WaitingComActivation { request_id: u64, since: Instant },
    /// Этап 6: ограниченные попытки Win32-активации и проверка клавиатурного фокуса.
    ActivatingFocus { since: Instant, next: Instant },
    /// Показ на экране. Фокус больше не забираем — только наблюдаем.
    Shown,
    /// Увеличение сняли: вернуть slideshow поверх сцены (действие оператора).
    RestoreReveal(Instant),
}

impl PptPhase {
    /// Слайд-шоу уже выводится/выведено: сцена должна лежать под ним.
    fn slideshow_on_screen(self) -> bool {
        matches!(
            self,
            PptPhase::Revealing(_)
                | PptPhase::WaitingComActivation { .. }
                | PptPhase::ActivatingFocus { .. }
                | PptPhase::Shown
        )
    }

    /// Координатор ещё ведёт запуск: конкурирующим механизмам фокуса трогать нельзя.
    fn launching(self) -> bool {
        matches!(
            self,
            PptPhase::PreparingBackground
                | PptPhase::WaitingMainWindow(_)
                | PptPhase::PreparingPowerPoint
                | PptPhase::WaitingSlideshow(_)
                | PptPhase::Revealing(_)
                | PptPhase::WaitingComActivation { .. }
                | PptPhase::ActivatingFocus { .. }
        )
    }

    fn label(self) -> &'static str {
        match self {
            PptPhase::PreparingBackground => "PreparingBackground",
            PptPhase::WaitingMainWindow(_) => "WaitingMainWindow",
            PptPhase::PreparingPowerPoint => "PreparingPowerPoint",
            PptPhase::WaitingSlideshow(_) => "WaitingSlideshow",
            PptPhase::Revealing(_) => "Revealing",
            PptPhase::WaitingComActivation { .. } => "WaitingComActivation",
            PptPhase::ActivatingFocus { .. } => "ActivatingFocus",
            PptPhase::Shown => "Shown",
            PptPhase::RestoreReveal(_) => "RestoreReveal",
        }
    }
}

/// Один шаг конвейера запуска. Чистая функция: реальные проверки Windows и COM
/// выполняет `tick_ppt`, а порядок и таймауты проверяются тестами без окон.
#[derive(Clone, Copy, Debug, PartialEq)]
enum LaunchStep {
    Wait(u64),
    /// Запуск завершён: координатор больше ничего не делает.
    Idle,
    RequestMinimize,
    StartPowerPoint,
    PositionSlideshow,
    Reveal,
    ActivateFocus,
    ConfirmFocus,
    /// COM `Activate` не завершился за отведённое время (сам вызов не отменяем).
    ComActivationTimeout,
    Fail(&'static str),
}

#[derive(Clone, Copy)]
struct LaunchInput {
    now: Instant,
    opened: Instant,
    background_ready: bool,
    minimize_needed: bool,
    main_minimized: bool,
    slideshow_ready: bool,
    focus_ok: bool,
    /// Минимальная выдержка фона после открытия, чтобы не было быстрой вспышки.
    background_hold_ok: bool,
}

/// Ограниченный повтор подтверждения Reveal: временно скрытое окно не
/// считается потерянным, но бесконечного ожидания нет.
fn reveal_retry_delay(elapsed: Duration) -> Option<Duration> {
    (elapsed < REVEAL_CONFIRM_TIMEOUT).then_some(REVEAL_RETRY)
}

/// Разрешён ровно один следующий шаг; предыдущий уже подтверждён вызывающим.
fn launch_step(phase: PptPhase, i: LaunchInput) -> LaunchStep {
    match phase {
        PptPhase::PreparingBackground => {
            if !i.background_ready {
                if i.opened.elapsed() >= STAGE_READY_TIMEOUT {
                    LaunchStep::Fail("фоновая сцена не создалась")
                } else {
                    LaunchStep::Wait(16)
                }
            } else if i.minimize_needed && !i.main_minimized {
                LaunchStep::RequestMinimize
            } else {
                LaunchStep::StartPowerPoint
            }
        }
        PptPhase::WaitingMainWindow(since) => {
            if i.main_minimized || since.elapsed() >= MINIMIZE_TIMEOUT {
                LaunchStep::StartPowerPoint
            } else {
                LaunchStep::Wait(30)
            }
        }
        PptPhase::PreparingPowerPoint => {
            if i.opened.elapsed() >= PPT_TIMEOUT {
                LaunchStep::Fail("PowerPoint не отвечает")
            } else {
                LaunchStep::Wait(250)
            }
        }
        PptPhase::WaitingSlideshow(since) => {
            if i.slideshow_ready && i.background_hold_ok {
                LaunchStep::PositionSlideshow
            } else if since.elapsed() >= SLIDESHOW_PREPARE_TIMEOUT {
                LaunchStep::Fail("окно показа не готово")
            } else {
                LaunchStep::Wait(30)
            }
        }
        PptPhase::Revealing(_) | PptPhase::RestoreReveal(_) => LaunchStep::Reveal,
        PptPhase::WaitingComActivation { since, .. } => {
            // Никакой Win32-активации и никаких повторных COM-запросов до ответа.
            if since.elapsed() >= COM_ACTIVATION_TIMEOUT {
                LaunchStep::ComActivationTimeout
            } else {
                LaunchStep::Wait(40)
            }
        }
        PptPhase::ActivatingFocus { since, next } => {
            if i.focus_ok {
                LaunchStep::ConfirmFocus
            } else if since.elapsed() >= FOCUS_TIMEOUT {
                LaunchStep::Fail("клавиатурный фокус не подтверждён")
            } else if i.now >= next {
                LaunchStep::ActivateFocus
            } else {
                LaunchStep::Wait(40)
            }
        }
        PptPhase::Shown => LaunchStep::Idle,
    }
}

/// Политика автоматического восстановления фокуса (полноэкранный показ).
#[derive(Clone, Copy, Debug, PartialEq)]
enum AutoFocusDecision {
    Request,
    Deferred(&'static str),
    Failed,
}

#[derive(Clone, Copy)]
struct AutoFocusContext {
    windowed: bool,
    eligible: bool,
    com_busy: bool,
    restoring: bool,
    own_foreground: bool,
    attempts: u8,
}

fn auto_focus_decision(c: AutoFocusContext) -> AutoFocusDecision {
    if c.windowed {
        return AutoFocusDecision::Deferred("windowed");
    }
    if c.com_busy {
        return AutoFocusDecision::Deferred("com_busy");
    }
    if c.restoring {
        return AutoFocusDecision::Deferred("restoring");
    }
    if !c.eligible {
        return AutoFocusDecision::Deferred("not_shown");
    }
    if c.own_foreground {
        return AutoFocusDecision::Deferred("controller_focus");
    }
    if c.attempts >= AUTO_RESTORE_MAX {
        return AutoFocusDecision::Failed;
    }
    AutoFocusDecision::Request
}

impl Show {
    fn is_ppt(&self) -> bool {
        matches!(self.kind, ShowKind::Ppt(_))
    }

    fn video(&self) -> Option<&VideoShow> {
        match &self.kind {
            ShowKind::Video(v) => Some(v),
            _ => None,
        }
    }

    /// Сцена должна быть поверх всех окон всегда, кроме времени, когда на экране
    /// PowerPoint или существует окно видео текущего показа.
    fn stage_on_top(&self) -> bool {
        self.stage_on_top_with(video::own_window_valid)
    }

    fn stage_on_top_with(&self, is_valid: impl FnOnce(isize) -> bool) -> bool {
        match &self.kind {
            ShowKind::Ppt(p) => (!p.phase.slideshow_on_screen() && !matches!(p.phase, PptPhase::RestoreReveal(_))) || self.ppt_zoom_on(),
            ShowKind::Video(v) => v.hwnd.is_none_or(|hwnd| !is_valid(hwnd)),
            ShowKind::Pdf(_) | ShowKind::Image(_) => true,
        }
    }

    /// PowerPoint увеличен и крупная картинка этого слайда готова — сцена показывает её поверх слайд-шоу.
    fn ppt_zoom_on(&self) -> bool {
        match &self.kind {
            ShowKind::Ppt(p) => p.phase == PptPhase::Shown && self.zoom > 1.0 && p.zoom_img.as_ref().is_some_and(|(pg, _)| *pg == self.page),
            _ => false,
        }
    }

    fn video_on_screen(&self) -> bool {
        self.video()
            .and_then(|video| video.hwnd)
            .is_some_and(video::own_window_valid)
    }
}

struct Show {
    id: u64,
    page: usize,
    pages: usize,
    kind: ShowKind,
    gen: u64,
    opened: Instant,
    /// Увеличение слайда (1 — весь слайд) и центр видимой части в долях страницы.
    zoom: f32,
    center: (f32, f32),
}

/// Шина событий фоновых потоков: единственный путь «потоки → интерфейс».
struct EventBus {
    tx: Sender<Out>,
    rx: Receiver<Out>,
}

/// Локальное представление для существующего egui. `items` — проекция
/// authoritative MaterialSnapshot, а не второй источник истины.
struct Session {
    items: Vec<Item>,
    next_id: u64,
    show: Option<Show>,
    show_gen: u64,
    /// После любого изменения состояния — разослать его клиентам и сохранить список.
    dirty: bool,
    /// Серверы, удалённые из списка в этом сеансе, — при сохранении не возвращаем их с диска.
    forgotten: HashSet<String>,
    /// Файлы из ключей `--add` — добавить (загрузить) после запуска / подключения.
    pending_add: Vec<PathBuf>,
    /// Что последним было на экране сервера (имя файла, слайд) — переживает обрыв связи.
    last_show: Option<(String, usize)>,
}

/// Сцена: полноэкранное окно показа, фон, часы, таймер и курсор.
struct StageState {    /// Сцена сейчас на экране.
    visible: bool,
    /// Что уже отправлено окну сцены: (поверх всех окон, на весь экран).
    sent: Option<(bool, bool)>,
    bg: Option<background::Background>,
    /// Фон загружен (или грузится) для этого появления сцены; номер загрузки.
    bg_checked: bool,
    bg_gen: u64,
    /// На прошлом кадре фон был виден — анимацию двигаем только тогда.
    bg_shown: bool,
    esc_at: Option<Instant>,
    /// Клавиша Esc физически удерживается: автоповтор не считается вторым нажатием.
    esc_held: bool,
    /// Дескриптор главного окна (Windows) и свернули ли мы его на время сцены.
    main_hwnd: isize,
    main_minimized: bool,
    /// Сцена была на экране на прошлом кадре (сворачиваем только в момент её появления).
    was_up: bool,
    /// Авто-восстановление фокуса приостановлено (смена режима, завершение, старт).
    auto_focus_paused: bool,
    /// Adapter-проекция application SceneService: экран без показа.
    screen: Screen,
    /// Adapter-проекция таймера SceneService; authoritative state — в Runtime.
    timer: screen::Timer,
    /// Поля «минуты» и «секунды» таймера в главном окне.
    timer_min: String,
    timer_sec: String,
    /// Когда пришло последнее состояние сервера — от него клиент досчитывает идущий таймер.
    remote_at: Instant,
    /// Размер сцены в пикселях и пропорции (ширина / высота) текущего слайда — для увеличения.
    px: (f32, f32),
    aspect: f32,
    /// «Показать курсор» на экране показа (после перезапуска — снова выключено) и когда мышь
    /// последний раз двигали над сценой (курсор виден 3 с после движения).
    show_cursor: bool,
    cursor_moved: Option<Instant>,
}

impl StageState {
    fn auto_focus_allowed(&self) -> bool {
        !self.auto_focus_paused
    }
}

/// Фактический шаг обычных анимаций Native PowerPoint. Поколение и слайд
/// обязательны: запоздавшее событие предыдущего слайда или материала не
/// должно менять доступность кнопок текущего показа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PptClickState {
    gen: u64,
    slide: u32,
    index: Option<i32>,
    count: Option<i32>
}

/// Явное состояние подтверждаемого завершения локального PowerPoint. Пока оно
/// активно, повторный Open, Restore и автофокус запрещены.
#[derive(Clone, Debug)]
pub(crate) struct PptClosing {
    pub gen: u64,
    /// Полный путь управляемого документа для ограниченного восстановления
    /// после CloseFailed/Unknown.
    pub path: Option<std::path::PathBuf>,
    pub started: Instant,
    pub attempts: u8,
    pub retry_at: Option<Instant>,
    /// Не спамить запросами восстановления при повторных Open/Restore.
    pub recovery_at: Option<Instant>,
}

/// Постоянный мост к PowerPoint и контроль фокуса на машине показа.
struct PptState {
    /// Один мост на всё время работы программы.
    host: ppt::Host,
    /// Состояние фокуса на машине показа; через StateMsg передаётся оператору.
    focus: PptFocus,
    focus_polled: Instant,
    /// Два одинаковых наблюдения подряд защищают от кратких переключений окон.
    focus_candidate: Option<isize>,
    /// Ручная активация: ждём результат до двух секунд, не трогая сам показ.
    focus_restore_deadline: Option<Instant>,
    /// С какого момента foreground стабильно на нужном окне.
    focus_stable_since: Option<Instant>,
    /// Счётчик запросов подтверждаемой COM-активации (защита от накопления в очереди).
    activate_seq: u64,
    /// Незавершённая COM-операция активации: request_id, если вызов ещё не вернулся.
    /// Хранится независимо от фазы: таймаут не освобождает признак занятости.
    activation_in_flight: Option<u64>,
    /// Эпизод авто-восстановления: попытки без устойчивого Ok.
    auto_attempts: u8,
    /// Поколения, для которых был поставлен COM Open.
    opened_gens: HashSet<u64>,
    /// Поколения, для которых COM подтвердил `Closed`.
    closed_gens: HashSet<u64>,
    /// Последняя фактическая позиция COM: (поколение, слайд, всего).
    pos: Option<(u64, u32, u32)>,
    /// 6.7.2/8.9.8: фактический шаг анимации, привязанный к поколению и слайду.
    click: Option<PptClickState>,
    /// Проверяемый локальный переход, ожидающий `GotoCompleted`.
    goto_in_flight: Option<(u64, u64)>,
    /// Когда потеря фокуса впервые замечена (для подтверждения ~300 мс).
    lost_since: Option<Instant>,
    /// С какого момента фокус устойчиво в порядке.
    focus_ok_since: Option<Instant>,
    /// Последняя причина, по которой авто-восстановление отложено (лог без спама).
    auto_defer: Option<&'static str>,
    /// 8.10 FIX №4: поколение встроенного runtime, принятое в Closing.
    closing: Option<PptClosing>,
    /// Материал, открытие которого ждёт подтверждённого освобождения.
    pending_open: Option<u64>,
    /// В тестах: детерминированно задать «передний план — наш процесс».
    #[cfg(test)]
    auto_foreground_override: Option<bool>,
}

/// Сеть: сервер, клиент, состояние показа и показатели машины показа.
struct Net {
    server: Option<ServerHandle>,
    server_online: bool,
    srv_tx: Sender<SrvEvent>,
    srv_rx: Receiver<SrvEvent>,
    clients: usize,
    client: Option<ClientHandle>,
    connected: bool,
    cli_tx: Sender<CliEvent>,
    cli_rx: Receiver<CliEvent>,
    /// Состояние сервера, которое рисует клиент.
    remote: StateMsg,
    /// Сборщик показателей этого компьютера — работает, пока запущен сервер.
    collector: Option<health::Collector>,
    local_health: Option<health::HealthInfo>,
    /// Показатели сервера, к которому подключены, задержка связи и когда сервер последний раз отвечал.
    remote_health: Option<health::HealthInfo>,
    rtt: Option<u32>,
    last_seen: Option<Instant>,
    /// Сервер отвечает на пинг (новая версия) — только тогда тревожим из-за молчания.
    remote_live: bool,
    health_at: Option<Instant>,
    /// Связь с сервером оборвалась не по нашей команде — причина (для красной полосы).
    lost: Option<String>,
    /// Автопереподключение после обрыва: номер попытки и когда делать следующую.
    reconnect: Option<(u32, Instant)>,
    /// Дублирование загружаемых файлов на резервный сервер: загрузчик (и для какого сервера) и его события.
    mirror: Option<(String, net::Uploader)>,
    mirror_tx: Sender<CliEvent>,
    mirror_rx: Receiver<CliEvent>,
    /// После переключения на резерв — открыть там ту же презентацию на том же слайде.
    resume: Option<Resume>,
    /// Счётчик кадров интерфейса: по нему сборщик понимает, что программа не зависла.
    ui_frames: Arc<AtomicU64>,
}

/// Рендер страниц и превью: пул потоков, текстуры и кеш миниатюр.
struct RenderState {
    engine: Renderer,
    textures: HashMap<PageKey, egui::TextureHandle>,
    /// Страницы, которые не удалось отрендерить, — повторно не заказываем.
    failed: HashSet<PageKey>,
    last_tex: Option<egui::TextureHandle>,
    render_error: Option<String>,
    /// Миниатюры текущего и соседних слайдов (у клиента — присланные сервером).
    previews: HashMap<(u64, usize), egui::TextureHandle>,
    /// Те же миниатюры в JPEG — для рассылки клиентам (на сервере).
    thumb_jpg: HashMap<(u64, usize), Arc<Vec<u8>>>,
    /// Миниатюры PPTX, которые сейчас читаются с диска, и те, что не удались.
    thumb_busy: HashSet<(u64, usize)>,
    thumb_failed: HashSet<(u64, usize)>,
}

/// Плеер: состояние выбора в интерфейсе. Авторитетный список и playback
/// policy принадлежат Application Runtime (`application::audio`).
struct PlayerState {
    /// Test-only legacy policy object; production GUI к нему не обращается.
    #[cfg(test)]
    engine: crate::engines::audio::player::Player,
    /// Что последний раз записано в audio_<порт>.json.
    saved_audio: String,
    /// Последняя обработанная revision удалённых аудиофайлов.
    applied_audio_removal: u64,
    /// Выбранный трек в списке плеера и позиция, которую сейчас тянут мышью.
    selected: Option<u64>,
    seek: Option<f32>,
}

/// Интерфейс: вкладка, сообщения, диалоги и ввод.
struct Ui {
    nav_compact: Option<bool>,
    settings_page: usize,
    fleet_page: usize,
    tab: Tab,
    status: String,
    net_status: String,
    /// Что последним записано в журнал из строки состояния и сетевого статуса (пишем только перемены),
    /// уровень состояния сервера, не даём ли системе уснуть.
    logged_status: String,
    logged_net: String,
    logged_level: Option<health::Level>,
    awake: bool,
    /// Тёмный заголовок окна уже применён: DWM вызываем на первом кадре, когда окно уже видно.
    titlebar: bool,
    /// Ждёт подтверждения: текст вопроса, надпись на кнопке и команда (удалить, очистить).
    confirm: Option<(String, &'static str, Cmd)>,
    /// 7.6.3: подтверждение принудительного завершения группового показа.
    force_finish_confirm: bool,
    /// Состояние от сервера уже пришло (до этого версия сервера неизвестна).
    got_state: bool,
    /// Последняя применённая application-сцена и её сообщение (read-only).
    scene_revision: u64,
    scene_message: String,
    selected: Option<u64>,
    help_open: bool,
    /// Видео на слайде, над строкой которого мышь в списке, — его рамка на миниатюре ярче.
    media_hover: Option<usize>,
    /// Набираемый с клавиатуры номер слайда (цифры, затем Enter) и время последней цифры.
    goto_buf: String,
    goto_at: Option<Instant>,
    /// Поле «перейти к слайду» в главном окне.
    goto_field: String,
}
/// Полноэкранная фоновая сцена нужна только обычному показу PowerPoint.
/// Оконный показ не требует отдельной сцены и не должен блокировать запуск.
fn local_ppt_background_required(windowed: bool) -> bool {
    !windowed
}

struct App {
    cfg: Config,
    ctx: egui::Context,
    work_dir: PathBuf,
    bus: EventBus,
    session: Session,
    stage: StageState,
    ppt: PptState,
    net: Net,
    render: RenderState,
    player: PlayerState,
    ui: Ui,
    /// ВКС Vinteo: управление кодеком через его веб-интерфейс — отдельно от показа.
    vinteo: vinteo::VinteoState,
    /// Режим приложения: Controller / Agent.
    mode: fleet::AppMode,
    /// Запрос пользователя на смену режима; обрабатывается общей оболочкой процесса.
    switch_to: Option<fleet::AppMode>,
    /// Подсистема агентов показа (изолирована от классической сети и Vinteo).
    fleet: fleet::FleetState,
    /// Выбор целей и активная группа синхронного показа.
    show: application::show::ShowSnapshot,
    /// Последнее переданное runtime состояние локального PowerPoint.
    ppt_closing_reported: bool,
    pending_effect_results: std::collections::VecDeque<crate::application::effects::PlatformEffectResult>,
    pending_show_start: Option<crate::ui_fleet::PendingShowStart>,
    pending_local_operator_click: Option<operator_runtime::PendingLocalOperatorClick>,
    /// Read-only MaterialSnapshot/EventSnapshot прикладного runtime.
    material_snapshot: application::material_snapshot::MaterialSnapshot,
    event_snapshot: application::material_snapshot::EventSnapshot,
    /// Локальные платформенные токены preparation worker → MaterialId+generation.
    material_prep_workers: HashMap<u64, (u64, u64)>,
    /// request_id hash worker → MaterialId+generation.
    material_hash_requests: HashMap<u64, (u64, u64)>,
    /// Hash-запросы, ожидающие освобождения preview worker.
    pending_material_hashes: std::collections::VecDeque<(u64, u64, PathBuf)>,
    /// Terminal results материалов, которые не поместились в канал runtime.
    pending_material_commands: std::collections::VecDeque<application::commands::AppCommand>,
    /// Прикладной runtime: владелец восстановления и его сроков. GUI читает
    /// snapshot и отправляет команды, но не хранит writer lock и не планирует
    /// сохранение.
    application: application::runtime::ApplicationHandle,
    /// Attach, по которому runtime вернул Pending. Результат проверяется по
    /// CommandId; сервер не останавливается автоматически.
    pending_fleet_attach: Option<(
        application::commands::CommandId,
        std::sync::Arc<fleet::ControllerHandle>,
    )>,
    /// Sync Start, по которому runtime вернул Pending; продолжение запуска
    /// Controller выполняется по CommandId.
    pending_fleet_sync_start: Option<ui_fleet::PendingFleetSyncStart>,
    /// Окно оператора (один immediate viewport общего App).
    operator: ui_operator::OperatorState,
    /// FIX №6.4: независимый оконный runtime материала оператора.
    operator_runtime: operator_runtime::OperatorRuntime,
    /// 8.11: целевая сцена с привязкой к конкретным Agent и их сессиям.
    /// Завершение уже начато: повторные shutdown не ждут подсистемы заново.
    shutdown_begun: bool,
    /// Предпросмотр оператора без локального показа (этап 5.2.1).
    preview: preview::PreviewEngine,
    /// FIX №6.5.7: подтверждённый SHA-256 содержимого материалов.
    material_identity: thumbnails::MaterialIdentityBook,
    /// Постоянные manifest подготовленных миниатюр.
    thumbnail_store: Option<thumbnails::ThumbnailStore>,
    /// Ограниченная очередь предварительной подготовки.
    thumb_prep: material_prep::ThumbnailPrep,
    /// Подготовка и публикация производных PNG для Fleet (7.IMG.2).
    raster: raster::RasterPreparation,
    /// 6.9: офлайн-пакеты материалов.
    offline: fleet::offline::ExportUi,
    pdf_preview: pdf_preview::PdfPreview,
    /// Поколения, открытые веткой статического изображения (6.3), без COM/PDF.
    image_preview_generations: HashSet<u64>,
    /// Фоновое чтение картинок, SHA-256 и OOXML-анализа для предпросмотра.
    preview_worker: preview::PreviewWorker,
    /// Автоматический анализ PPTX по идентичности содержимого (6.7.1).
    pptx_analysis: pptx_analysis_app::PptxAnalysisBook,
    /// Текущее фоновое вычисление SHA-256/снимка для предпросмотра.
    preview_hash: Option<PreviewHashJob>,
    /// Последний проверенный SHA-256 и отпечаток снимка.
    preview_verified: Option<PreviewVerified>,
    /// Текущий и вытесненные проверенные снимки (удаляются после Closed).
    preview_snapshot: Option<PathBuf>,
    preview_retired_snapshots: Vec<PathBuf>,
    /// Пути, которые этот процесс действительно создал и ещё не удалил.
    /// Удаление разрешено только для них, а не по одному совпадению имени.
    preview_created_snapshots: HashMap<PathBuf, SnapshotIdentity>,
    /// Материал активной группы, выбранный для предпросмотра.
    preview_group_source: Option<PreviewGroupSource>,
    /// Явная ошибка проверки исходника (не подменяет удалённое управление).
    preview_material_error: Option<String>,
    /// Презентация, выбранная в диагностической панели.
    preview_selected: Option<u64>,
    /// Последнее отправленное наблюдение thumbnail cache / standalone slide.
    preview_cache_reported: Option<(u64, String, u32)>,
    preview_slide_reported: Option<(u64, String, u64, u32)>,
    raster_prepare_generation_reported: u64,
    /// Поколение application-owned offline export, к которому относятся
    /// progress/finished от платформенного worker'а.
    offline_export_generation: u64,
    /// OfflineExport, ожидающий подтверждения CommandId.
    pending_offline_export: Option<ui_operator::PendingOfflineExport>,
    /// Лабораторный автовыбор уже сработал: «Сбросить» не запускает его снова.
    preview_lab_auto: bool,
    /// Номер запроса хеширования — поздние результаты отбрасываются.
    preview_hash_seq: u64,
    /// Ошибка открытия дискового кэша предпросмотра.
    preview_cache_error: Option<String>,
    /// FIX №6.5.1: принадлежащая этому экземпляру временная область
    /// предпросмотра. Снимки не создаются рядом с исходными материалами.
    preview_temp: Option<preview_temp::PreviewTemp>,
    /// Ограниченный фоновый декодер первого кадра видео и его текстура.
    video_thumbs: video_thumb::VideoThumbnailer,
    video_thumb_texture:
        Option<(u64, video_thumb::VideoThumbIdentity, egui::TextureHandle)>,
    video_thumb_error: Option<(video_thumb::VideoThumbIdentity, String)>,
    /// Локальные видео-проигрыватели, ожидающие фактического `Closed` после Close.
    /// HWND сохраняется, чтобы сцена не перекрыла ещё живое окно; для группового
    /// участника элемент также удерживает подтверждение завершения группы.
    local_video_closing: Vec<(u64, Option<isize>, video::Video)>,
}

/// Фоновое вычисление SHA-256 выбранного материала для диагностики.
pub(crate) struct PreviewHashJob {
    request_id: u64,
    path: PathBuf,
    dest: PathBuf,
    cancel: Arc<AtomicBool>,
    purpose: PreviewHashPurpose,
}

#[derive(Clone)]
pub(crate) enum PreviewHashPurpose {
    Diagnostic { item_id: u64 },
    Group { sha256: String, name: String },
}

/// Отпечаток файла, созданного Presentator. Удаление разрешено только пока
/// текущий файл совпадает с этим отпечатком; подменённый обычный файл
/// сохраняется.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SnapshotIdentity {
    len: u64,
    modified: SystemTime,
}

#[derive(Clone)]
pub(crate) struct PreviewVerified {
    sha256: String,
    source_path: PathBuf,
    path: PathBuf,
    /// Отпечаток проверенного снимка: он неизменяем и не зависит от исходника.
    fingerprint: (u64, SystemTime),
    /// Отпечаток исходника после создания снимка. Для диагностического
    /// предпросмотра замена исходника делает снимок устаревшим; активная
    /// группа продолжает показывать снимок своего SHA-256.
    source_fingerprint: Option<(u64, SystemTime)>,
}

#[derive(Clone)]
pub(crate) struct PreviewGroupSource {
    sha256: String,
    name: String,
    path: PathBuf,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (mode, mode_error) = resolve_app_mode(&load_main_config());
        let mut app = Self::new_with_ctx(&cc.egui_ctx, main_hwnd(cc), mode, true);
        if let Some(err) = mode_error {
            app.ui.status = err;
        }
        app
    }

    /// Создать Controller внутри уже работающего процесса. `run_startup_cli`
    /// отключается при смене режима: одноразовые аргументы не повторяются.
    pub(crate) fn new_with_ctx(
        ctx: &egui::Context,
        main_hwnd: isize,
        mode: fleet::AppMode,
        run_startup_cli: bool,
    ) -> Self {
        // Если в %APPDATA% настроек ещё нет — берём прежний файл рядом с exe (старые версии хранили их там).
        // Для профиля этот запасной путь отключён: рабочие настройки не копируются.
        let mut cfg: Config = load_main_config();
        let operator_local_muted = cfg.operator_local_muted;
        theme::configure(ctx, cfg.dark);
        // Идемпотентная миграция: classic и отсутствующий режим уже означают
        // Controller; сохраняем каноническое значение в памяти.
        if cfg.app_mode != mode.as_str() {
            cfg.app_mode = mode.as_str().into();
        }
        // Отдельный файл настроек агентов; классический конфиг не затрагивается.
        let fleet_path = fleet::config::settings_path();
        let mut fleet_cfg = fleet::config::load_for_profile(&fleet_path, mode == fleet::AppMode::Controller);
        if profile::is_lab() && mode == fleet::AppMode::Controller && fleet_cfg.controller.listen.trim().is_empty() {
            // Лабораторный Controller по умолчанию слушает только loopback.
            // Обычный Controller без --lab этим не затрагивается.
            fleet_cfg.controller.listen = "127.0.0.1".into();
        }
        if fleet_cfg.ensure_agent_id() {
            let _ = fleet::config::save_section(&fleet_path, &fleet_cfg, fleet::config::FleetSection::Agent);
        }
        let fleet = fleet::FleetState::new(fleet_cfg, Some(fleet_path));

        let (out_tx, out_rx) = channel();
        let ctx = ctx.clone();
        let esc_ctx = ctx.clone();
        let render_ctx = ctx.clone();
        // Владелец требует PDFium при обычном запуске оператора. Сохранённое
        // значение Hayro не должно этому мешать; ручной выбор остаётся
        // доступным в настройках текущего сеанса. Agent не затрагивается.
        let requested_pdf = startup_pdf_engine(mode, &cfg.pdf_engine);
        let renderer = Renderer::new(
            out_tx.clone(),
            move || render_ctx.request_repaint(),
            requested_pdf,
        );
        let actual_pdf = renderer.engine().as_str();
        if requested_pdf == "pdfium" && actual_pdf != "pdfium" {
            jlog!(
                "[PDF] PDFium недоступен при запуске; используется Hayro: {}",
                renderer.pdfium_error().unwrap_or("причина не указана")
            );
        } else {
            jlog!("[PDF] движок при запуске: {actual_pdf}");
        }
        // Предпросмотр обязан использовать тот же фактический движок, а не
        // повторно запрошенный PDFium, который мог не загрузиться.
        let pdf_preview = pdf_preview::PdfPreview::new(actual_pdf);
        let (srv_tx, srv_rx) = channel();
        let (mirror_tx, mirror_rx) = channel();
        let (cli_tx, cli_rx) = channel();

        // Единый обработчик Esc для PowerPoint и видео. Callback заменяется при
        // пересоздании Controller, поэтому старый канал не остаётся активным.
        {
            let (tx, c) = (out_tx.clone(), esc_ctx);
            ppt::install_esc_hook(move || {
                let _ = tx.send(Out::ShowEsc);
                c.request_repaint();
            });
        }

        // Мост к PowerPoint: события приходят с номером показа (он же поколение `gen`).
        let ppt_host = {
            let (tx, ctx) = (out_tx.clone(), ctx.clone());
            ppt::Host::new(move |gen, ev| {
                let _ = tx.send(Out::Ppt { gen, ev });
                ctx.request_repaint();
            })
        };
        #[cfg(test)]
        let player = crate::engines::audio::player::Player::new(cfg.audio_list, cfg.audio_repeat, cfg.audio_volume, |_| {});
        // Предпросмотр оператора: отдельный дисковый кэш профиля, не кэш Agent.
        let (preview_cache, preview_cache_error) = match preview::PreviewCache::open_unbounded(preview::cache_dir_for_profile()) {
            Ok(cache) => (cache, None),
            Err(error) => {
                jlog!("Не удалось открыть кэш предпросмотра: {error}");
                let fallback = std::env::temp_dir().join(format!("presentator-preview-cache-{}", std::process::id()));
                let cache = preview::PreviewCache::open_unbounded(&fallback)
                    .unwrap_or_else(|e| panic!("кэш предпросмотра недоступен: {error}; {e}"));
                (cache, Some(error))
            }
        };
        let raster = raster::RasterPreparation::new(preview_cache.root());
        let preview = preview::PreviewEngine::new(preview_cache);
        let thumbnail_store = match thumbnails::ThumbnailStore::open() {
            Ok(store) => Some(store),
            Err(error) => {
                jlog!("[Thumbnails] manifest store недоступен: {error}");
                None
            }
        };
        let preview_worker = {
            let ctx = ctx.clone();
            preview::PreviewWorker::new(out_tx.clone(), move || ctx.request_repaint())
        };
        let preview_temp = if mode == fleet::AppMode::Controller {
            match preview_temp::PreviewTemp::open() {
                Ok(temp) => Some(temp),
                Err(error) => {
                    jlog!("[Preview] временная область предпросмотра недоступна: {error}");
                    None
                }
            }
        } else {
            None
        };
        // Прикладной runtime создаётся до GUI-структуры: он сразу становится
        // владельцем восстановления и не зависит от первого кадра.
        let application = {
            let wake_ctx = ctx.clone();
            let store = (mode == fleet::AppMode::Controller)
                .then(|| fleet::recovery::state_path());
            application::runtime::ApplicationHandle::start(
                mode,
                store,
                Arc::new(move || wake_ctx.request_repaint()),
            )
        };
        let mut app = Self {
            cfg,
            ctx: ctx.clone(),
            work_dir: if profile::is_active() { profile::data_dir().join("files") } else { app_dir().join("presentator_files") },
            bus: EventBus { tx: out_tx, rx: out_rx },
            session: Session {
                items: Vec::new(),
                next_id: 1,
                show: None,
                show_gen: 0,
                dirty: false,
                forgotten: HashSet::new(),
                pending_add: Vec::new(),
                last_show: None,
            },
            stage: StageState {
                visible: false,
                sent: None,
                bg: None,
                bg_checked: false,
                bg_gen: 0,
                bg_shown: false,
                esc_at: None,
                esc_held: false,
                main_hwnd,
                main_minimized: false,
                was_up: false,
                auto_focus_paused: false,
                screen: Screen::Background,
                timer: screen::Timer::default(),
                timer_min: String::new(),
                timer_sec: String::new(),
                remote_at: Instant::now(),
                px: (1920.0, 1080.0),
                aspect: 16.0 / 9.0,
                show_cursor: false,
                cursor_moved: None,
            },
            ppt: PptState {
                host: ppt_host,
                focus: PptFocus::Unknown,
                focus_polled: Instant::now(),
                focus_candidate: None,
                focus_restore_deadline: None,
                focus_stable_since: None,
                activate_seq: 0,
                activation_in_flight: None,
                auto_attempts: 0,
                opened_gens: HashSet::new(),
                closed_gens: HashSet::new(),
                pos: None,
                click: None,
                goto_in_flight: None,
                lost_since: None,
                focus_ok_since: None,
                auto_defer: None,
                closing: None,
                pending_open: None,
                #[cfg(test)]
                auto_foreground_override: None,
            },
            net: Net {
                server: None,
                server_online: false,
                srv_tx,
                srv_rx,
                clients: 0,
                client: None,
                connected: false,
                cli_tx,
                cli_rx,
                remote: StateMsg::default(),
                collector: None,
                local_health: None,
                remote_health: None,
                rtt: None,
                last_seen: None,
                remote_live: false,
                health_at: None,
                lost: None,
                reconnect: None,
                mirror: None,
                mirror_tx,
                mirror_rx,
                resume: None,
                ui_frames: Arc::new(AtomicU64::new(0)),
            },
            render: RenderState {
                engine: renderer,
                textures: HashMap::new(),
                failed: HashSet::new(),
                last_tex: None,
                render_error: None,
                previews: HashMap::new(),
                thumb_jpg: HashMap::new(),
                thumb_busy: HashSet::new(),
                thumb_failed: HashSet::new(),
            },
            player: PlayerState {
                #[cfg(test)]
                engine: player,
                saved_audio: String::new(),
                applied_audio_removal: 0,
                selected: None,
                seek: None,
            },
            ui: Ui {
                nav_compact: None,
                settings_page: 0,
                fleet_page: 0,
                tab: Tab::List,
                status: String::new(),
                net_status: String::new(),
                logged_status: String::new(),
                logged_net: String::new(),
                logged_level: None,
                awake: false,
                titlebar: false,
                confirm: None,
                force_finish_confirm: false,
                got_state: false,
                scene_revision: 0,
                scene_message: String::new(),
                selected: None,
                help_open: false,
                media_hover: None,
                goto_buf: String::new(),
                goto_at: None,
                goto_field: String::new(),
            },
            // ВКС: настройки читаем из своего файла; исполнитель стартует позже —
            // только если интеграция включена и это окно не машина показа.
            vinteo: vinteo::VinteoState::new(),
            mode,
            switch_to: None,
            fleet,
            show: application::show::ShowSnapshot::default(),
            ppt_closing_reported: false,
            pending_effect_results: std::collections::VecDeque::new(),
            pending_show_start: None,
            pending_local_operator_click: None,
            material_snapshot: Default::default(),
            event_snapshot: Default::default(),
            material_prep_workers: HashMap::new(),
            material_hash_requests: HashMap::new(),
            pending_material_hashes: std::collections::VecDeque::new(),
            pending_material_commands: std::collections::VecDeque::new(),
            application,
            pending_fleet_attach: None,
            pending_fleet_sync_start: None,
            operator: ui_operator::OperatorState::default(),
            operator_runtime: operator_runtime::OperatorRuntime::new(operator_local_muted),
            shutdown_begun: false,
            preview,
            material_identity: thumbnails::MaterialIdentityBook::default(),
            thumbnail_store,
            thumb_prep: material_prep::ThumbnailPrep::default(),
            raster,
            offline: fleet::offline::ExportUi::default(),
            pdf_preview,
            image_preview_generations: HashSet::new(),
            preview_worker,
            pptx_analysis: pptx_analysis_app::PptxAnalysisBook::default(),
            preview_hash: None,
            preview_verified: None,
            preview_snapshot: None,
            preview_retired_snapshots: Vec::new(),
            preview_created_snapshots: HashMap::new(),
            preview_group_source: None,
            preview_material_error: None,
            preview_selected: None,
            preview_cache_reported: None,
            preview_slide_reported: None,
            raster_prepare_generation_reported: 0,
            offline_export_generation: 0,
            pending_offline_export: None,
            preview_lab_auto: false,
            preview_hash_seq: 0,
            preview_cache_error,
            preview_temp,
            video_thumbs: video_thumb::VideoThumbnailer::default(),
            video_thumb_texture: None,
            video_thumb_error: None,
            local_video_closing: Vec::new(),
        };
        // Начальная настройка локального показа передаётся прикладному
        // PlaybackRuntime, который владеет open/close решениями.
        let _ = app.application.submit(
            application::commands::AppCommand::Playback(
                application::playback::PlaybackCommand::SetEnabled(
                    app.cfg.operator_show_material,
                ),
            ),
        );
        let _ = app.application.submit(
            application::commands::AppCommand::Audio(
                application::audio::AudioCommand::Initialize {
                    list: app.cfg.audio_list,
                    repeat: app.cfg.audio_repeat,
                    volume: app.cfg.audio_volume,
                },
            ),
        );
        // Постоянная TLS-идентичность и реестр доверия нужны только Controller.
        if app.mode == fleet::AppMode::Controller {
            let display_name = match profile::name() {
                Some(p) => format!("Presentator Controller ({p})"),
                None => "Presentator Controller".into(),
            };
            let validity_years = app.fleet.controller.cfg.certificate_validity_years;
            match fleet::tls::load_or_create(&fleet::identity_file(), &display_name, validity_years) {
                Ok(id) => {
                    let controller_id = id.info.controller_id.clone();
                    match fleet::trust::SecurityStore::load(&fleet::trust_file(), &controller_id) {
                        Ok(store) => {
                            if app.fleet.controller.cfg.manual_approval.is_none()
                                && store.has_legacy_manual_invites()
                            {
                                app.fleet.controller.cfg.manual_approval = Some(true);
                            }
                            app.fleet.controller.security = Some(store);
                        }
                        Err(e) => app.fleet.controller.security_error = e,
                    }
                    app.fleet.controller.identity = Some(id);
                    if app.fleet.controller.export_address.trim().is_empty() {
                        app.fleet.controller.export_address = fleet::default_export_address();
                    }
                }
                Err(e) => app.fleet.controller.identity_error = e,
            }
        }
        // Автозапуск: `presentator --server` или `presentator --connect`.
        // Локальный Controller всегда восстанавливает свой список, в том числе
        // после Controller → Agent → Controller.
        app.load_list(&ctx);
        apply_titlebar(app.stage.main_hwnd, app.cfg.dark);
        if run_startup_cli {
            // Лабораторный Controller: скрипт запускает стенд одним процессом,
            // дальше дочерних агентов создаёт штатный LabManager (тот же, что в GUI).
            if app.mode == fleet::AppMode::Controller && profile::is_lab() {
                let cli = profile::cli();
                if cli.lab_port.is_some() || cli.lab_agents.is_some() {
                    fleet::lab::apply_lab_controller_defaults(&mut app.fleet.controller.cfg, cli.lab_port);
                }
                if let Some(n) = cli.lab_agents {
                    app.fleet.controller.lab_count = n;
                    app.fleet.controller.lab_pending_spawn = n;
                    app.fleet_controller_start(&ctx);
                }
            }
            // Controller — основной режим: открывается привычный список презентаций,
            // вкладка «Агенты» доступна сразу в общем меню.
            let args: Vec<String> = std::env::args().collect();
            // `--add <файл>` (можно несколько): добавить в локальный список.
            app.session.pending_add = args.windows(2).filter(|w| w[0] == "--add").map(|w| PathBuf::from(&w[1])).collect();
            if args.iter().any(|a| a == "--server" || a == "--connect") {
                app.ui.status =
                    "Классическое сетевое подключение больше не поддерживается. Используйте Fleet Agent на вкладке «Агенты».".into();
                jlog!("[App] Устаревший аргумент --server/--connect проигнорирован; классические сетевые службы не запускаются");
            }
            let add = std::mem::take(&mut app.session.pending_add);
            if !add.is_empty() {
                app.add_files(add, &ctx);
            }
        }
        app
    }

    /// Запросить смену режима. Сохранение и переключение выполняет оболочка
    /// процесса после подтверждения; текущий режим до этого остаётся рабочим.
    pub(crate) fn request_mode_switch(&mut self, target: fleet::AppMode) {
        if target == self.mode {
            return;
        }
        self.switch_to = Some(target);
        self.ui.status = "Переключение режима…".into();
    }

    /// Есть ли работающие подсистемы, которые прервёт переход в Agent.
    pub(crate) fn mode_switch_needs_confirmation(&self) -> bool {
        self.session.show.is_some()
            || self.stage.visible
            || self.fleet.controller.handle.is_some()
            || !self.fleet.controller.lab.agents().is_empty()
            || self.vinteo.worker_present
            || self.application.snapshot().audio.info.state != AudioState::Stopped
    }

    /// PPTX и видео получают Esc через глобальный обработчик; PDF/изображения —
    /// через сцену. Один физический Esc не должен учитываться дважды.
    pub(crate) fn show_uses_global_esc(&self) -> bool {
        self.session
            .show
            .as_ref()
            .is_some_and(|s| matches!(s.kind, ShowKind::Ppt(_) | ShowKind::Video(_)))
    }

    /// Локальный показ использует выбранный пользователем оконный режим.
    /// Controller не запускает демонстрационный runtime автоматически.
    pub(crate) fn local_ppt_windowed(&self) -> bool {
        self.cfg.windowed
    }

    /// Фактический режим локального показа. Runtime больше не переключается
    /// скрытым host-механизмом: используется выбранный оконный режим.
    pub(crate) fn local_ppt_runtime_windowed(&self) -> bool {
        self.local_ppt_windowed()
    }

    /// Начать неблокирующее завершение Controller: быстрые действия — сразу,
    /// остановка подсистем — сигналами, ожидание — в `ShutdownBarrier`.
    pub(crate) fn begin_shutdown_controller(&mut self) -> ShutdownBarrier {
        let mut barrier = ShutdownBarrier::new();
        if self.shutdown_begun {
            return barrier;
        }
        self.shutdown_begun = true;
        // Авто-восстановление фокуса немедленно прекращаем.
        self.stage.auto_focus_paused = true;
        keep_awake(false);
        ppt::grab_esc(false);

        // Предпросмотр: отменить подготовку снимка, закрыть собственный
        // COM-документ и подтверждаемо остановить фоновый worker.
        self.preview_cancel_pending();
        for (name, done) in self.thumbnail_prep_shutdown() {
            barrier.add_done(name, done);
        }
        self.preview.shutdown();
        let preview_actions = self.preview.tick();
        let preview_ctx = self.ctx.clone();
        self.preview_dispatch(&preview_ctx, preview_actions);
        if let Some(done) = self.preview_worker.stop_async() {
            barrier.add_done("PreviewWorker", done);
        }
        if let Some(done) = self.video_thumbs.stop_async() {
            barrier.add_done("MediaThumbnail", done);
        }
        if let Some(done) = self.pdf_preview.stop_async() {
            barrier.add_done("PreviewPdfRenderer", done);
        }
        self.offline_export_cancel();
        if let Some(job) = &self.offline.job {
            barrier.add_flag("OfflineExport", job.done.clone());
        }

        let t = Instant::now();
        self.fleet_recovery_flush();
        self.close_show();
        jlog!("[Shutdown] Show elapsed={}ms", t.elapsed().as_millis());

        let t = Instant::now();
        self.act(Cmd::AudioStop);
        jlog!("[Shutdown] Audio elapsed={}ms", t.elapsed().as_millis());

        let t = Instant::now();
        for (name, done) in self.operator_runtime_shutdown() {
            barrier.add_done(name, done);
        }
        if let Some(done) = self.ppt.host.stop_async() {
            barrier.add_done("PowerPoint", done);
            jlog!("[Shutdown] PowerPoint posted elapsed={}ms", t.elapsed().as_millis());
        } else {
            jlog!("[Shutdown] PowerPoint elapsed={}ms (мост не запущен)", t.elapsed().as_millis());
        }
        // Отдельное подтверждение освобождения документа предпросмотра:
        // завершение потока PowerPoint само по себе не доказывает Closed.
        barrier.add_flag("PreviewPowerPoint", self.ppt.host.preview_release_flag());

        let t = Instant::now();
        self.vinteo_stop();
        // Подтверждение остановки VinteoService ждёт ApplicationRuntime
        // (barrier "ApplicationRuntime") и попадает в ShutdownReport. Отдельный
        // флаг GUI здесь не создаётся: receiver loss не считается подтверждением.
        jlog!("[Shutdown] Vinteo posted elapsed={}ms", t.elapsed().as_millis());

        let t = Instant::now();
        self.fleet.controller.lab_spawn_cancel.store(true, Ordering::SeqCst);
        // Лабораторные процессы закрываются в своём потоке: это самая долгая
        // операция (штатное закрытие + принудительное, до 7 с). Сначала дожидаемся
        // фоновой подготовки, чтобы не потерять только что созданные процессы и приглашения.
        let mut lab = std::mem::take(&mut self.fleet.controller.lab);
        let spawn_rx = self.fleet.controller.lab_spawn_rx.take();
        let spawn_pending: Vec<String> = self.fleet.controller.lab_spawn_pending.drain().collect();
        let security = self.fleet.controller.security.clone();
        barrier.add_thread("FleetLab", move || {
            // Всё ожидание (включая позднюю подготовку) — внутри одного элемента
            // барьера: FleetLab не подтверждается раньше, чем закончится подготовка
            // и будут убраны процессы и приглашения.
            fleet::lab::finish_shutdown(&mut lab, spawn_rx, &spawn_pending, security.as_deref());
        });
        jlog!("[Shutdown] FleetLab posted elapsed={}ms", t.elapsed().as_millis());

        let t = Instant::now();
        let fleet_flags = self.fleet_stop_done_flags();
        self.fleet_stop_all();
        for (name, flag) in fleet_flags {
            barrier.add_flag(name, flag);
        }
        jlog!("[Shutdown] Fleet posted elapsed={}ms", t.elapsed().as_millis());

        // Runtime останавливается последним среди подсистем: поздние события
        // закрытия уже не могут изменить восстановимое состояние. Подтверждение
        // приходит только после финальной записи.
        self.application.request_shutdown();
        barrier.add_flag("ApplicationRuntime", self.application.done_flag());

        let t = Instant::now();
        if let Some(done) = self.render.engine.stop_async() {
            barrier.add_done("Renderer", done);
            jlog!("[Shutdown] Renderer posted elapsed={}ms", t.elapsed().as_millis());
        } else {
            jlog!("[Shutdown] Renderer elapsed={}ms (потоков нет)", t.elapsed().as_millis());
        }

        let t = Instant::now();
        self.save_cfg();
        self.save_list();
        jlog!("[Shutdown] SaveState elapsed={}ms", t.elapsed().as_millis());

        // События Esc старого Controller больше не должны попадать в новый режим.
        ppt::install_esc_hook(|| {});
        jlog!("[Shutdown] Total posted elapsed={}ms", barrier.started.elapsed().as_millis());
        barrier
    }

    /// Корректно освободить ресурсы Controller перед переходом в Agent или выходом.
    pub(crate) fn shutdown_controller(&mut self) {
        if self.shutdown_begun {
            return;
        }
        self.shutdown_begun = true;
        keep_awake(false);
        ppt::grab_esc(false);
        self.preview_cancel_pending();
        let _ = self.thumbnail_prep_shutdown();
        self.preview.shutdown();
        let preview_actions = self.preview.tick();
        let preview_ctx = self.ctx.clone();
        self.preview_dispatch(&preview_ctx, preview_actions);
        self.preview_worker.stop();
        if let Some(done) = self.video_thumbs.stop_async() {
            // Синхронная ветка выхода: worker не должен пережить приложение.
            let _ = done.recv_timeout(Duration::from_secs(2));
        }
        if let Some(job) = &self.offline.job {
            job.cancel.store(true, Ordering::SeqCst);
        }
        self.offline_export_cancel();
        self.fleet_recovery_flush();
        self.close_show();
        self.act(Cmd::AudioStop);
        // PowerPoint закрываем до выхода: скрытый процесс не должен остаться с файлом.
        let _ = self.operator_runtime_shutdown();
        self.ppt.host.shutdown();
        self.preview_cleanup_all_snapshots();
        self.preview_temp_finish();
        // Vinteo: только локальный исполнитель; разговор на физическом кодеке не трогаем.
        self.vinteo_stop();
        self.fleet.controller.lab_spawn_cancel.store(true, Ordering::SeqCst);
        let invites = self.fleet.controller.lab.shutdown(std::time::Duration::from_secs(5));
        if let Some(store) = &self.fleet.controller.security {
            for invite_id in invites {
                let _ = store.delete_lab_invite(&invite_id);
            }
        }
        jlog!("[FleetLab] FLEET_LAB_CLOSE_ALL");
        self.fleet_stop_all();
        // Синхронная ветка выхода ждёт фактического подтверждения runtime, а
        // не только отправки запроса. Runtime останавливается последним.
        match self.application.shutdown_blocking() {
            Some(report) => {
                if let Some(error) = report.flush_error {
                    jlog!("[Shutdown] Application final recovery flush failed: {error}");
                }
                if let Some(error) = report.material_save_error {
                    jlog!("[Shutdown] Application material save failed: {error}");
                }
            }
            None => jlog!("[Shutdown] ApplicationRuntime did not confirm stop within timeout"),
        }
        self.save_cfg();
        self.save_list();
        // События Esc старого Controller больше не должны попадать в новый режим.
        ppt::install_esc_hook(|| {});
    }

    fn save_cfg(&self) {
        // Список серверов объединяем с тем, что сейчас на диске: две копии программы на одном
        // компьютере пишут один файл, и одна не должна стирать серверы, запомненные другой.
        let mut cfg = self.cfg.clone();
        let disk: Option<Config> = std::fs::read_to_string(config_path()).ok().and_then(|s| serde_json::from_str(&s).ok());
        merge_servers(&mut cfg.servers, disk.map(|c| c.servers).unwrap_or_default(), &self.session.forgotten);
        if let Ok(s) = serde_json::to_string_pretty(&cfg) {
            let path = config_path();
            if let Some(dir) = path.parent() {
                if let Err(e) = std::fs::create_dir_all(dir) {
                    jlog!("Не удалось создать папку настроек: {e}");
                    return;
                }
            }
            // Через временный файл: при сбое посреди записи прежние настройки останутся целыми.
            if let Err(e) = config::write_atomic(&path, &s) {
                jlog!("Не удалось сохранить настройки: {e}");
            }
        }
    }

    // ------------------------------------------------------------ состояние

}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.net.ui_frames.fetch_add(1, Ordering::SeqCst);
        if !self.ui.titlebar {
            apply_titlebar(self.stage.main_hwnd, self.cfg.dark);
            self.ui.titlebar = true;
        }
        // Основной режим: события Fleet и классических подсистем разбираются
        // одновременно, независимо от выбранной вкладки.
        // Сроки восстановления, запись состояния и события runtime идут в
        // собственном потоке. GUI только забирает события и публикует
        // наблюдение о показе, когда runtime его запросит.
        self.application_pump();
        {
            let vinteo = self.application.snapshot().vinteo.clone();
            if vinteo.call.active() && vinteo.call_fresh.is_fresh() {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        self.fleet_poll(ctx);
        self.show_control_tick();
        self.operator_tick(Instant::now());
        self.operator_runtime_tick(Instant::now());
        self.offline_export_tick(ctx);
        #[cfg(feature = "stage761-test-driver")]
        stage761_test_driver::tick(self);
        if self.mode == fleet::AppMode::Agent {
            // На случай встроенного запуска: компактный интерфейс агента.
            self.fleet_agent_ui(ctx);
            return;
        }
        self.poll(ctx);
        // Предпросмотр оператора: целевой слайд берётся из ShowCoordinator,
        // экспорт идёт через тот же COM-мост без запуска показа.
        self.preview_tick(ctx);
        self.media_thumbnail_tick(ctx);
        // ВКС: события исполнителя разбираем всегда (не только на вкладке), старт и
        // остановка — по роли окна и настройкам.
        // Vinteo worker events и deadlines обслуживает Application Runtime.
        self.journal_tick();
        // Классическое сетевое подключение отключено: автоматических
        // переподключений и фоновых попыток старого клиента нет.

        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.add_files(dropped, ctx);
        }

        self.tick_ppt_focus(ctx);
        let view = self.view();
        let main_focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        if main_focused {
            self.keys(ctx, &view);
        }
        self.tick_previews(&view);
        // Идущий таймер в главном окне — обновлять при смене секунды.
        if view.active.is_none() && view.screen == Screen::Timer && view.timer.running {
            ctx.request_repaint_after(screen::timer_tick(&view.timer, self.timer_extra()));
        }

        let margin = egui::Frame::new().fill(ui_bg()).inner_margin(10.0);
        // Превью — компактнее по вертикали: над списком и без лишних полей.
        let preview_margin = egui::Frame::new().fill(ui_bg()).inner_margin(egui::Margin::symmetric(10, 6));
        // Левое меню — разделы окна; верхняя и нижняя панели занимают оставшуюся ширину.
        let compact = self.ui.nav_compact.unwrap_or(ctx.available_rect().width() < 1180.0);
        let bar = egui::Frame::new().fill(ui_nav()).inner_margin(egui::Margin::symmetric(8, 4));
        egui::TopBottomPanel::top("top").frame(bar).show(ctx, |ui| self.top_bar(ui));
        egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(if compact { 52.0 } else { 162.0 })
            .frame(egui::Frame::new().fill(ui_nav()).inner_margin(6.0))
            .show(ctx, |ui| self.sidebar(ui, compact));
        // Локальная панель фокуса: не зависит от старого сетевого клиента.
        self.ppt_focus_bar(ctx, &view);
        self.confirm_window(ctx);
        if !self.operator.open {
            self.force_finish_window(ctx);
        }
        self.help_window(ctx);
        self.fleet_recovery_window(ctx);
        self.offline_export_window(ctx);
        let controller_workspace = self.mode == fleet::AppMode::Controller
            && self.ui.tab == Tab::List;
        if controller_workspace {
            egui::TopBottomPanel::top("controller_controls")
                .exact_height(64.0)
                .frame(
                    egui::Frame::new()
                        .fill(ui_surface())
                        .inner_margin(egui::Margin::symmetric(8, 4)),
                )
                .show(ctx, |ui| self.controller_controls_bar(ui, &view));
        }
        if controller_workspace {
            egui::TopBottomPanel::bottom("controller_status")
                .exact_height(36.0)
                .frame(
                    egui::Frame::new()
                        .fill(ui_bg())
                        .inner_margin(egui::Margin::symmetric(10, 2)),
                )
                .show(ctx, |ui| self.controller_status_bar(ui, &view));
        } else {
            egui::TopBottomPanel::bottom("bottom")
                .frame(margin)
                .show(ctx, |ui| self.bottom_bar(ui, &view));
        }
        // Во время группового показа основной предпросмотр находится в центре
        // рабочего места; старая панель остаётся для независимого локального показа.
        if !controller_workspace
            && self.ui.tab == Tab::List
            && view.active.is_some()
            && view.video.is_none()
            && self.show.active().is_none()
        {
            egui::TopBottomPanel::bottom("preview").frame(preview_margin).show(ctx, |ui| self.preview_bar(ui, &view));
        }
        egui::CentralPanel::default().frame(margin).show(ctx, |ui| {
            self.fleet_sync_notice(ui);
            self.tab_row(ui, &view);
            ui.add_space(6.0);
            match self.ui.tab {
                Tab::List => self.operator_workspace(ui, &view),
                Tab::Player => self.player_panel(ui, &view),
                Tab::Vinteo => self.vinteo_panel(ui),
                Tab::Agents => self.fleet_controller_panel(ui),
                Tab::Settings => self.settings_panel(ui),
            }
        });

        self.tick_ppt(ctx);
        self.minimize_for_stage(ctx);
        if !self.net.connected {
            self.stage_window(ctx);
        }
        self.operator_window(ctx);
        self.operator_runtime_material_window(ctx);
        // Флаг ставится и после окна оператора: его фокус подавляет глобальный
        // Esc локального показа, не отключая перехват для самого показа.
        ppt::grab_esc(self.show_uses_global_esc());
        if self.operator.open
            || self.show.active().is_some()
            || self.operator_runtime.has_material()
        {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        if self.session.dirty {
            self.session.dirty = false;
            if let Some(s) = &self.net.server {
                s.publish(&self.local_state());
            }
            self.save_list();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        jlog!("Выход из программы");
        self.shutdown_controller();
        // При асинхронном ShutdownBarrier синхронная ветка могла уже выйти
        // по shutdown_begun; собственные снимки всё равно убираем best-effort.
        self.preview_cleanup_all_snapshots();
        self.preview_temp_finish();
    }
}

/// Результат проверки барьера: подтверждённое завершение, ожидание или предел.
#[derive(Clone, Debug, PartialEq)]
enum ShutdownStatus {
    Pending,
    Completed,
    TimedOut(Vec<&'static str>),
}

/// Что делать при смене режима: таймаут не разрешает создавать новый runtime.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SwitchAction {
    Wait,
    Proceed,
}

fn switch_action(status: &ShutdownStatus) -> SwitchAction {
    match status {
        ShutdownStatus::Completed => SwitchAction::Proceed,
        ShutdownStatus::Pending | ShutdownStatus::TimedOut(_) => SwitchAction::Wait,
    }
}

/// Что делать при закрытии окна: после таймаута приложение можно безопасно закрыть
/// (новый runtime не создаётся).
#[derive(Clone, Copy, Debug, PartialEq)]
enum CloseAction {
    Wait,
    Close,
}

fn close_action(status: &ShutdownStatus) -> CloseAction {
    match status {
        ShutdownStatus::Pending => CloseAction::Wait,
        ShutdownStatus::Completed | ShutdownStatus::TimedOut(_) => CloseAction::Close,
    }
}

/// Что делать с запросом закрытия окна. Пока барьер работает, каждый повторный
/// запрос отменяется, но новый барьер не создаётся.
#[derive(Clone, Copy, Debug, PartialEq)]
enum CloseStep {
    Ignore,
    CancelOnly,
    CancelAndBegin,
}

fn close_step(allow_close: bool, close_requested: bool, closing: bool) -> CloseStep {
    if allow_close || !close_requested {
        CloseStep::Ignore
    } else if closing {
        CloseStep::CancelOnly
    } else {
        CloseStep::CancelAndBegin
    }
}

/// Ожидание фактического завершения подсистем без блокировки GUI.
/// Сигналы (флаги/каналы) приходят из потоков, которые уже попросили остановиться.
enum ShutdownItem {
    Flag(Arc<AtomicBool>),
    /// Поток/COM-мост шлёт `()` только при штатном завершении; разрыв канала — не успех.
    Done(Receiver<()>),
    /// Не удалось даже запустить поток завершения: подтверждения не будет.
    Broken,
}

struct ShutdownPending {
    name: &'static str,
    started: Instant,
    warned: bool,
    item: ShutdownItem,
}

struct ShutdownBarrier {
    started: Instant,
    timeout: Duration,
    pending: Vec<ShutdownPending>,
    finished: bool,
    timeout_reported: bool,
}

impl ShutdownBarrier {
    fn new() -> Self {
        Self::new_with_timeout(SHUTDOWN_TIMEOUT)
    }

    fn new_with_timeout(timeout: Duration) -> Self {
        Self {
            started: Instant::now(),
            timeout,
            pending: Vec::new(),
            finished: false,
            timeout_reported: false,
        }
    }

    fn add_flag(&mut self, name: &'static str, flag: Arc<AtomicBool>) {
        self.pending.push(ShutdownPending { name, started: Instant::now(), warned: false, item: ShutdownItem::Flag(flag) });
    }

    fn add_done(&mut self, name: &'static str, done: Receiver<()>) {
        self.pending.push(ShutdownPending { name, started: Instant::now(), warned: false, item: ShutdownItem::Done(done) });
    }

    /// Выполнить блокирующее завершение в отдельном потоке и ждать его сигнал.
    /// Ошибка запуска потока не считается завершением: подсистема остаётся в списке.
    fn add_thread<F>(&mut self, name: &'static str, f: F)
    where
        F: FnOnce() + Send + 'static,
    {
        let (tx, rx) = channel();
        let started = Instant::now();
        let spawned = std::thread::Builder::new()
            .name(format!("shutdown-{name}").to_lowercase())
            .spawn(move || {
                f();
                let _ = tx.send(());
            });
        match spawned {
            Ok(_) => self.pending.push(ShutdownPending { name, started, warned: false, item: ShutdownItem::Done(rx) }),
            Err(e) => {
                jlog!("[Shutdown] {name} spawn_failed: {e}");
                self.pending.push(ShutdownPending { name, started, warned: true, item: ShutdownItem::Broken });
            }
        }
    }

    /// Проверить состояние. Таймаут сообщается один раз; ожидание можно продолжить,
    /// и позже подсистемы могут подтвердить завершение (`Completed`).
    fn poll(&mut self) -> ShutdownStatus {
        if self.finished {
            return ShutdownStatus::Completed;
        }
        let mut still = Vec::new();
        for mut p in self.pending.drain(..) {
            let done = match &p.item {
                ShutdownItem::Flag(f) => f.load(Ordering::SeqCst),
                ShutdownItem::Done(rx) => match rx.try_recv() {
                    Ok(()) => true,
                    Err(std::sync::mpsc::TryRecvError::Empty) => false,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        // Канал закрылся без подтверждения: поток упал/не отправил сигнал.
                        if !p.warned {
                            p.warned = true;
                            jlog!("[Shutdown] {} channel_closed_without_ack", p.name);
                        }
                        false
                    }
                },
                ShutdownItem::Broken => false,
            };
            if done {
                jlog!("[Shutdown] {} elapsed={}ms", p.name, p.started.elapsed().as_millis());
            } else {
                still.push(p);
            }
        }
        self.pending = still;
        if self.pending.is_empty() {
            self.finished = true;
            jlog!("[Shutdown] Total elapsed={}ms", self.started.elapsed().as_millis());
            return ShutdownStatus::Completed;
        }
        if self.started.elapsed() >= self.timeout && !self.timeout_reported {
            self.timeout_reported = true;
            let names: Vec<&'static str> = self.pending.iter().map(|p| p.name).collect();
            jlog!(
                "[Shutdown] Timeout elapsed={}ms pending={}",
                self.started.elapsed().as_millis(),
                names.join(",")
            );
            return ShutdownStatus::TimedOut(names);
        }
        ShutdownStatus::Pending
    }
}

/// Общая оболочка одного процесса: внутри неё живёт либо полный Controller,
/// либо облегчённый Agent. Смена режима не запускает второй EXE.
enum Runtime {
    Controller(Box<App>),
    Agent(Box<ui_fleet_agent::AgentApp>),
}

struct SwitchPhase {
    target: fleet::AppMode,
    started: Instant,
    barrier: Option<ShutdownBarrier>,
    /// Подсистемы, не подтвердившие завершение после общего предела.
    pending: Vec<&'static str>,
}

struct AppShell {
    runtime: Runtime,
    main_hwnd: isize,
    pending_switch: Option<fleet::AppMode>,
    switching: Option<SwitchPhase>,
    /// Идёт штатное завершение перед закрытием окна.
    closing: Option<ShutdownBarrier>,
    /// Окно уже можно закрывать (не перехватываем close_requested снова).
    allow_close: bool,
}

impl Runtime {
    fn mode(&self) -> fleet::AppMode {
        match self {
            Runtime::Controller(_) => fleet::AppMode::Controller,
            Runtime::Agent(_) => fleet::AppMode::Agent,
        }
    }

    fn requested_switch(&mut self) -> Option<fleet::AppMode> {
        match self {
            Runtime::Controller(app) => app.switch_to.take(),
            Runtime::Agent(app) => app.switch_to.take(),
        }
    }

    fn needs_confirmation(&self) -> bool {
        match self {
            Runtime::Controller(app) => app.mode_switch_needs_confirmation(),
            Runtime::Agent(app) => app.mode_switch_needs_confirmation(),
        }
    }

    fn shutdown(&mut self) {
        match self {
            Runtime::Controller(app) => app.shutdown_controller(),
            Runtime::Agent(app) => app.shutdown_agent(),
        }
    }

    /// Идемпотентная очистка временных снимков после подтверждённого барьера.
    /// Вызывается перед заменой runtime; при timeout cleanup останется
    /// отложенной до следующего запуска.
    fn finish_shutdown_cleanup(&mut self) {
        if let Runtime::Controller(app) = self {
            app.preview_cleanup_all_snapshots();
            app.preview_temp_finish();
        }
    }

    /// Начать неблокирующее завершение текущего runtime.
    fn begin_shutdown(&mut self) -> ShutdownBarrier {
        match self {
            Runtime::Controller(app) => app.begin_shutdown_controller(),
            Runtime::Agent(app) => {
                let mut barrier = ShutdownBarrier::new();
                let shutdown = app.begin_shutdown_agent();
                for flag in shutdown.flags {
                    barrier.add_flag("FleetAgent", flag);
                }
                if let Some(done) = shutdown.show_done {
                    barrier.add_done("AgentShow", done);
                }
                barrier
            }
        }
    }
}

impl eframe::App for Runtime {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        match self {
            Runtime::Controller(app) => eframe::App::update(app.as_mut(), ctx, frame),
            Runtime::Agent(app) => eframe::App::update(app.as_mut(), ctx, frame),
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.shutdown();
        let _ = gl;
    }
}

impl AppShell {
    fn new(cc: &eframe::CreationContext<'_>, mode: fleet::AppMode) -> Self {
        let runtime = match mode {
            fleet::AppMode::Controller => Runtime::Controller(Box::new(App::new(cc))),
            fleet::AppMode::Agent => Runtime::Agent(Box::new(ui_fleet_agent::AgentApp::new(cc))),
        };
        Self { runtime, main_hwnd: main_hwnd(cc), pending_switch: None, switching: None, closing: None, allow_close: false }
    }

    fn create_runtime(&mut self, ctx: &egui::Context, target: fleet::AppMode) {
        let t = Instant::now();
        self.runtime = match target {
            fleet::AppMode::Controller => Runtime::Controller(Box::new(App::new_with_ctx(
                ctx,
                self.main_hwnd,
                fleet::AppMode::Controller,
                false,
            ))),
            fleet::AppMode::Agent => Runtime::Agent(Box::new(
                ui_fleet_agent::AgentApp::new_with_ctx(ctx, false, self.main_hwnd),
            )),
        };
        let elapsed = t.elapsed().as_millis();
        match target {
            fleet::AppMode::Controller => jlog!("[ModeSwitch] CreateController elapsed={elapsed}ms"),
            fleet::AppMode::Agent => jlog!("[ModeSwitch] CreateAgent elapsed={elapsed}ms"),
        }
    }

    fn status_overlay(ctx: &egui::Context, text: &str) {
        egui::Area::new("mode_switch_status".into())
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(RichText::new(text).size(14.0).strong());
            });
    }

    fn switch_confirmation_text(current: fleet::AppMode) -> &'static str {
        match current {
            fleet::AppMode::Controller => {
                "Переключение в Agent остановит Fleet-сервер, лабораторные агенты, локальный показ и управление Vinteo в этом окне. Индивидуальное доверие и приглашения сохранятся. Продолжить?"
            }
            fleet::AppMode::Agent => {
                "Переключение в Controller отключит этого Agent от управляющего сервера и остановит автоматическое переподключение. Продолжить?"
            }
        }
    }
}

impl eframe::App for AppShell {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.allow_close {
            return;
        }

        // Крестик: не закрываем окно сразу, а сначала штатно освобождаем ресурсы.
        // Окно остаётся отзывчивым и показывает «Завершение работы…».
        match close_step(self.allow_close, ctx.input(|i| i.viewport().close_requested()), self.closing.is_some()) {
            CloseStep::Ignore => {}
            CloseStep::CancelOnly => {
                // Повторный крестик во время барьера: отменяем закрытие,
                // но новый барьер не создаём.
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::CancelClose);
            }
            CloseStep::CancelAndBegin => {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::CancelClose);
                if let Some(mut phase) = self.switching.take() {
                    // Переключение уже вышло за предел: новый runtime не создаём,
                    // приложение можно безопасно закрыть, зафиксировав причину.
                    if !phase.pending.is_empty() {
                        jlog!(
                            "[Shutdown] Закрытие без подтверждения: {}",
                            phase.pending.join(",")
                        );
                        self.allow_close = true;
                        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                        return;
                    }
                    let barrier = phase.barrier.take().unwrap_or_else(|| self.runtime.begin_shutdown());
                    jlog!("[Shutdown] Закрытие окна: начато");
                    self.closing = Some(barrier);
                } else {
                    self.pending_switch = None;
                    jlog!("[Shutdown] Закрытие окна: начато");
                    self.closing = Some(self.runtime.begin_shutdown());
                }
            }
        }
        if let Some(barrier) = &mut self.closing {
            let status = barrier.poll();
            match close_action(&status) {
                CloseAction::Close => {
                    if let ShutdownStatus::TimedOut(pending) = &status {
                        // Новый runtime уже не создаётся: безопасно завершаем приложение.
                        jlog!("[Shutdown] Закрытие без подтверждения: {}", pending.join(","));
                    }
                    Self::status_overlay(ctx, "Завершение работы…");
                    self.allow_close = true;
                    self.closing = None;
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
                CloseAction::Wait => {
                    Self::status_overlay(ctx, "Завершение работы…");
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
            return;
        }

        if let Some(target) = self.pending_switch {
            let mut confirm = false;
            let mut cancel = false;
            let text = Self::switch_confirmation_text(self.runtime.mode());
            egui::Window::new("Смена режима")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.label(text);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(cbutton("Переключить", BLUE)).clicked() {
                            confirm = true;
                        }
                        if ui.add(cbutton("Отмена", GRAY)).clicked() {
                            cancel = true;
                        }
                    });
                });
            if confirm {
                self.pending_switch = None;
                self.switching = Some(SwitchPhase { target, started: Instant::now(), barrier: None, pending: Vec::new() });
                ctx.request_repaint();
            } else if cancel {
                self.pending_switch = None;
            }
            return;
        }

        // Переключение режима: сначала завершаем старый runtime, затем создаём новый.
        // Повторное переключение в это время недоступно. При таймауте новый runtime
        // не создаётся: ждём дальше и показываем незавершённые подсистемы.
        if self.switching.is_some() {
            let mut phase = self.switching.take().unwrap();
            if phase.barrier.is_none() {
                jlog!("[ModeSwitch] {} начато", phase.target.as_str());
                phase.barrier = Some(self.runtime.begin_shutdown());
            }
            let status = phase.barrier.as_mut().map(|b| b.poll()).unwrap_or(ShutdownStatus::Pending);
            if let ShutdownStatus::TimedOut(pending) = &status {
                jlog!(
                    "[ModeSwitch] {} ожидает завершения: {}",
                    phase.target.as_str(),
                    pending.join(",")
                );
                phase.pending = pending.clone();
            }
            match switch_action(&status) {
                SwitchAction::Proceed => {
                    let from = self.runtime.mode();
                    // Барьер подтвердил остановку worker/COM — только теперь
                    // можно удалить временную область текущего экземпляра.
                    self.runtime.finish_shutdown_cleanup();
                    self.create_runtime(ctx, phase.target);
                    let total = phase.started.elapsed().as_millis();
                    persist_app_mode(phase.target);
                    let title = match phase.target {
                        fleet::AppMode::Controller => format!("Presentator v{}", env!("CARGO_PKG_VERSION")),
                        fleet::AppMode::Agent => agent_window_title(),
                    };
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Title(title));
                    let name = match (from, phase.target) {
                        (fleet::AppMode::Controller, fleet::AppMode::Agent) => "ControllerToAgent",
                        (fleet::AppMode::Agent, fleet::AppMode::Controller) => "AgentToController",
                        _ => "SameMode",
                    };
                    jlog!("[ModeSwitch] {name} total={total}ms");
                    jlog!("[App] Режим переключён: {}", phase.target.as_str());
                    ctx.request_repaint();
                }
                SwitchAction::Wait => {
                    if phase.pending.is_empty() {
                        Self::status_overlay(ctx, "Переключение режима…");
                    } else {
                        let text = format!("Ожидание завершения: {}", phase.pending.join(", "));
                        Self::status_overlay(ctx, &text);
                    }
                    self.switching = Some(phase);
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
            return;
        }

        self.runtime.update(ctx, frame);
        if let Some(target) = self.runtime.requested_switch() {
            if target == self.runtime.mode() {
                return;
            }
            if self.runtime.needs_confirmation() {
                self.pending_switch = Some(target);
            } else {
                self.switching = Some(SwitchPhase { target, started: Instant::now(), barrier: None, pending: Vec::new() });
            }
            ctx.request_repaint();
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.runtime.on_exit(gl);
    }
}

fn persist_app_mode(mode: fleet::AppMode) {
    let mut cfg = load_main_config();
    if cfg.app_mode == mode.as_str() {
        return;
    }
    cfg.app_mode = mode.as_str().into();
    if let Err(error) = write_main_preference(&cfg) {
        jlog!("Не удалось сохранить режим: {error}");
    }
}

fn write_main_preference(cfg: &Config) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(cfg).map_err(std::io::Error::other)?;
    let path = config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    config::write_atomic(&path, &text)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod regression_tests;

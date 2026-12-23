//! Показ PPTX через установленный PowerPoint: запускается настоящее слайд-шоу,
//! которым мы управляем (вперёд, назад, переход к слайду) и за которым следим.
//! Мост к PowerPoint — свой поток программы, работающий с ним по COM (`IDispatch`) напрямую.
//! До 18.10.2026 мостом был скрытый процесс PowerShell со скриптом — его отвергли: скрытый
//! `powershell -ExecutionPolicy Bypass` антивирусы считают подозрительным.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

#[cfg(windows)]
mod native_trigger;

pub use presentator_engine_api::powerpoint::{
    absolute_click_range, next_step_decision, sequential_step_guard, step_plan, ClickRange,
    NavAction, NextStepDecision, PptAnimationMetadata, SequentialGuard, StepPlan,
};

pub enum PptEvent {
    /// Показ запущен; число слайдов и дескриптор окна слайд-шоу (0 — неизвестен).
    Ready(usize, isize),
    /// Управляемый PowerPoint заменил окно показа. Runtime должен обновить
    /// сохранённый HWND, но это не новый показ и не повторный Reveal.
    WindowChanged { old: isize, hwnd: isize },
    /// Атомарный снимок COM-телеметрии текущего слайда. Один seq связан с
    /// позицией и ClickIndex/ClickCount, поэтому устаревшее событие нельзя
    /// перепутать со следующим Pos/Click. Законный переход 10 → 3 не считается
    /// устаревшим.
    Telemetry {
        seq: u64,
        slide: usize,
        total: usize,
        click_index: Option<i32>,
        click_count: Option<i32>
    },
    /// Текущий слайд (с единицы) и всего слайдов.
    Pos(usize, usize),
    /// 6.7.2: текущий шаг обычных анимаций и их количество на слайде.
    /// `None` — COM не дал достоверного неотрицательного значения; служебные
    /// MsoClickState (-1/-2) не публикуются как шаг.
    Click {
        slide: usize,
        click_index: Option<i32>,
        click_count: Option<i32>
    },
    /// Показ завершён (в том числе закрыт на самом сервере).
    Ended,
    /// Запрошенное через Host::close закрытие фактически выполнено COM worker.
    Closed,
    /// Попытка закрытия не подтверждена; показ и его файл могут быть ещё живы.
    CloseFailed(String),
    /// Слайд (с единицы) сохранён картинкой для превью.
    Slide(usize),
    /// Слайд (с единицы) сохранён крупной картинкой для увеличения (`Host::export_zoom`).
    Zoom(usize),
    ZoomFailed(String),
    /// Видео и звук на текущем слайде (номер слайда с единицы) — их можно запускать без мыши.
    Media(usize, Vec<Media>),
    /// 6.7.3: перечисление медиа текущего слайда недоступно; пустой список
    /// нельзя выдавать за подтверждённое отсутствие объектов.
    MediaError(usize, String),    /// 6.7.3: подтверждение команды медиа. Успешный COM-вызов не означает
    /// Playing; состояние берётся из следующего Media/Player-опроса.
    MediaCompleted { request_id: u64, result: Result<(), String> },
    /// Ответ на `Host::activate`: COM `Activate` действительно завершился (успех или ошибка).
    ActivateCompleted { request_id: u64, result: Result<(), String> },
    /// FIX №6.5.1: фактическая видимость управляемого окна подтверждена или
    /// отклонена COM worker. Устаревший request не меняет новое поколение.
    VisibilityConfirmed {
        request_id: u64,
        generation: u64,
        visible: bool,
        result: Result<(), String>
    },
    /// Вызов COM GotoSlide завершился; только после этого ожидание снимается.
    GotoCompleted { request_id: u64, result: Result<(), String> },
    /// Резервный `SlideShowView.Next` действительно завершился в COM-потоке.
    /// Успешная постановка в канал не является подтверждением навигации.
    /// `executed=false` — команда намеренно удержана защитой последнего слайда;
    /// это не ошибка COM и не выполненный шаг.
    NextCompleted {
        request_id: u64,
        executed: bool,
        result: Result<(), String>
    },
    /// 6.6.4: прямое действие Native PowerPoint завершилось в COM-потоке.
    NativeActionCompleted {
        request_id: u64,
        action: NavAction,
        executed: bool,
        result: Result<(), String>
    },
    NativeTriggerCompleted {
        request_id: u64,
        trigger: presentator_core::interactive::TriggerIdentity,
        attempted: bool,
        visual_change: bool,
        result: Result<(), String>,
    },
    /// Независимое уточнение анимационных метаданных соседнего слайда через
    /// объектную модель PowerPoint. Не меняет текущий слайд и видимость.
    AnimationMetadata {
        request_id: u64,
        slide: u32,
        result: Result<PptAnimationMetadata, String>
    },
    /// Документ открыт без слайд-шоу для предпросмотра оператора.
    /// `(слайдов, ширина в пунктах, высота в пунктах)`.
    PreviewOpened { request_id: u64, result: Result<(usize, f64, f64), String> },
    /// Слайд предпросмотра экспортирован в файл; вызов COM действительно завершился.
    PreviewExported { request_id: u64, slide: usize, result: Result<(), String> },
    /// Принадлежащий предпросмотру COM-документ закрыт (или закрытие не подтверждено).
    PreviewClosed { request_id: u64, result: Result<(), String> },
    Error(String),
}

/// Видео или звук, вставленные в слайд. В слайд-шоу они запускаются щелчком мыши, а оператор
/// за другим компьютером (и курсор на экране показа обычно скрыт) — поэтому запускаем их командой моста.
#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    /// Номер фигуры на слайде (`Shape.Id`) — по нему мост находит проигрыватель.
    pub id: i32,
    pub name: String,
    /// Видео (иначе звук).
    pub video: bool,
    /// Состояние проигрывателя PowerPoint: 0 — играет, 1 — пауза, 2 — остановлен, 3 — «не готов»
    /// (так до первого запуска; `Play` при этом работает — проверено 16.10.2026).
    pub state: u8,
    /// COM действительно вернул State/CurrentPosition.
    pub state_known: bool,
    pub pos_known: bool,
    /// Позиция и длительность, с. `dur_known=false` — Length недоступна.
    pub pos: u32,
    pub dur: u32,
    pub dur_known: bool,
    pub muted: Option<bool>,
    /// Где на слайде: лево, верх, право, низ в долях слайда — для рамок на миниатюре.
    pub rect: [f32; 4],
}

#[cfg(test)]
mod step_plan_tests {
    use super::{
        absolute_click_range, sequential_step_guard, step_plan, ClickRange, SequentialGuard,
        StepPlan
    };

    #[test]
    fn adjacent_steps_use_next_and_previous_not_gotoclick() {
        assert_eq!(step_plan(2, Some(1), Some(3), 2, 2), StepPlan::Next(1));
        assert_eq!(step_plan(2, Some(2), Some(3), 2, 1), StepPlan::Previous(1));
        assert_eq!(step_plan(2, Some(1), Some(3), 2, 3), StepPlan::Next(1));
        assert_eq!(step_plan(2, Some(3), Some(3), 2, 1), StepPlan::Previous(1));
        assert_eq!(step_plan(2, Some(1), Some(3), 2, 1), StepPlan::Noop);
    }

    #[test]
    fn several_sequential_steps_are_planned_one_by_one() {
        assert_eq!(step_plan(1, Some(0), Some(4), 1, 4), StepPlan::Next(1));
        assert_eq!(step_plan(1, Some(4), Some(4), 1, 1), StepPlan::Previous(1));
        assert_eq!(step_plan(1, Some(4), Some(4), 1, 0), StepPlan::GotoClick(0));
        assert_eq!(step_plan(1, Some(2), Some(4), 1, 2), StepPlan::Noop);
    }

    #[test]
    fn absolute_and_slide_steps_keep_existing_semantics() {
        assert_eq!(step_plan(2, Some(1), Some(3), 2, 0), StepPlan::GotoClick(0));
        assert_eq!(step_plan(2, None, Some(3), 2, 2), StepPlan::GotoClick(2));
        assert_eq!(step_plan(1, Some(0), Some(0), 2, 0), StepPlan::GotoSlide { slide: 2 });
        assert_eq!(
            step_plan(1, Some(0), Some(2), 2, 2),
            StepPlan::GotoSlideClick { slide: 2, click: 2 }
        );
        assert_eq!(
            step_plan(3, Some(0), Some(0), 2, -2),
            StepPlan::GotoSlideClick { slide: 2, click: -2 }
        );
        assert_eq!(step_plan(2, Some(1), Some(3), 2, 5), StepPlan::Invalid);
    }

    #[test]
    fn cross_slide_step_uses_the_new_slide_count_not_the_old_one() {
        // Слайд без анимаций -> слайд с анимациями.
        assert_eq!(
            step_plan(1, Some(0), Some(0), 5, 3),
            StepPlan::GotoSlideClick { slide: 5, click: 3 }
        );
        assert_eq!(absolute_click_range(3, Some(4)), ClickRange::Ok);
        // Старый ClickCount 9 не должен отклонять шаг 1 нового слайда с count 2.
        assert_eq!(
            step_plan(2, Some(5), Some(9), 3, 1),
            StepPlan::GotoSlideClick { slide: 3, click: 1 }
        );
        assert_eq!(absolute_click_range(1, Some(2)), ClickRange::Ok);
        // А фактический диапазон нового слайда соблюдается.
        assert_eq!(absolute_click_range(3, Some(1)), ClickRange::OutOfRange);
        assert_eq!(absolute_click_range(2, None), ClickRange::Unknown);
        assert_eq!(absolute_click_range(-2, None), ClickRange::Ok);
        // Неизвестное количество не мешает выбрать слайд, но абсолютный шаг
        // на нём будет запрещён до подтверждения фактического ClickCount.
        assert_eq!(
            step_plan(2, Some(5), None, 3, 1),
            StepPlan::GotoSlideClick { slide: 3, click: 1 }
        );
        assert_eq!(absolute_click_range(1, None), ClickRange::Unknown);
    }

    #[test]
    fn sequential_guard_stops_at_slide_edges_and_unknown_state() {
        // Обычный шаг вперёд и повтор уже достигнутой цели.
        assert_eq!(
            sequential_step_guard(2, 2, 2, Some(1), Some(2), true),
            Ok(SequentialGuard::Proceed)
        );
        assert_eq!(
            sequential_step_guard(2, 2, 2, Some(2), Some(2), true),
            Ok(SequentialGuard::Reached)
        );
        // Последний шаг: Next закрыл бы показ или ушёл дальше.
        assert!(sequential_step_guard(2, 3, 2, Some(2), Some(2), true).is_err());
        // Первый шаг: повтор цели не вызывает Previous; уход на предыдущий
        // слайд исключён.
        assert_eq!(
            sequential_step_guard(2, 0, 2, Some(0), Some(2), false),
            Ok(SequentialGuard::Reached)
        );
        assert_eq!(
            sequential_step_guard(2, 0, 2, Some(1), Some(2), false),
            Ok(SequentialGuard::Proceed)
        );
        // Неожиданная смена слайда и неизвестные позиция/количество.
        assert!(sequential_step_guard(2, 2, 3, Some(1), Some(2), true).is_err());
        assert!(sequential_step_guard(2, 2, 2, None, Some(2), true).is_err());
        assert!(sequential_step_guard(2, 2, 2, Some(1), None, true).is_err());
        // Шаг уже перескочил цель — не продолжать вслепую.
        assert!(sequential_step_guard(2, 1, 2, Some(2), Some(4), true).is_err());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CloseRequest {
    generation: u64,
    show_id: u64,
    operation_id: u64,
}

impl CloseRequest {
    fn new(generation: u64) -> Self {
        Self { generation, show_id: 0, operation_id: 0 }
    }
}

/// Запросы к потоку моста.
enum Req {
    Open {
        sid: u64,
        path: PathBuf,
        windowed: bool,
        monitor: String,
        slides: Option<PathBuf>,
        width: u32,
        /// Только операторский standalone/group runtime разрешает скрывать
        /// служебные рамки принадлежащего нам PowerPoint.
        operator_auxiliary: bool,
        operator_cursor: bool,
        /// Подтверждённый SHA-256 открываемого материала.
        sha256: String,
    },
    Next,
    /// Безопасный последовательный Next только для актуального поколения.
    /// `expected_steps > 0` разрешает один шаг на последнем слайде при
    /// временном ClickCount=0, не снимая защиту от выхода из показа.
    NextChecked { gen: u64, request_id: u64, expected_steps: u32 },
    /// 6.6.4: одно прямое действие Native PowerPoint без ClickIndex.
    NativeAction { gen: u64, request_id: u64, action: NavAction },
    NativeTrigger {
        gen: u64,
        request_id: u64,
        trigger: presentator_core::interactive::InteractiveTrigger,
    },
    Prev,
    /// Перейти к слайду (с единицы).
    Goto(usize),
    /// Подтверждаемый переход конкретного поколения удалённого показа.
    GotoChecked { gen: u64, request_id: u64, slide: usize },
    /// 6.7.2: абсолютный переход к слайду и шагу анимации. `click < 0`
    /// допускается только как служебное значение -2 (после всех анимаций).
    GotoClickChecked { gen: u64, request_id: u64, slide: usize, click: i32, absolute: bool },
    /// Внутренняя абсолютная операция перехода к слайду/шагу.
    GotoClick { gen: u64, slide: usize, click: i32 },
    /// 7.6.4.4: абсолютное восстановление шага без серии Next.
    GotoClickAbsolute { gen: u64, slide: usize, click: i32 },
    /// 6.7.3: подтверждаемое управление встроенным медиа.
    MediaChecked {
        gen: u64,
        request_id: u64,
        slide: usize,
        shape_id: i32,
        control: crate::fleet::protocol::MediaControl,
        media: Option<presentator_core::interactive::MediaIdentity>
    },
    /// Подтверждаемая активация окна показа: ответ придёт событием `ActivateCompleted`
    /// с тем же `request_id` (и поколением показа `gen`).
    Activate { gen: u64, request_id: u64 },
    /// FIX №6.5.1: Hide/Show операторского окна внутри COM worker. Проверка
    /// актуального SlideShowWindow и ShowWindow выполняются одной операцией.
    OperatorVisibility {
        gen: u64,
        request_id: u64,
        visible: bool,
        foreground: bool
    },
    /// Сохранить слайд крупной картинкой: слайд, ширина, файл.
    Zoom(usize, u32, PathBuf),
    /// Открыть документ для предпросмотра без запуска слайд-шоу.
    PreviewOpen {
        generation: u64,
        request_id: u64,
        path: PathBuf,
        /// Подтверждённый SHA-256 запрошенного материала.
        sha256: String,
    },
    /// Экспортировать слайд предпросмотра в файл; поколение проверяется мостом.
    PreviewExport {
        generation: u64,
        request_id: u64,
        slide: usize,
        width: u32,
        height: u32,
        format: crate::materials::preview::PreviewImageFormat,
        path: PathBuf,
    },
    /// Закрыть только документ предпросмотра, не затрагивая показ.
    PreviewClose { generation: u64, request_id: u64 },
    /// Указатель мыши в слайд-шоу: 3 — всегда скрыт, 4 — стрелка при движении.
    Cursor(i32),
    /// Видео на слайде: `Play` / `Pause` / `Stop` и номер фигуры.
    Media(String, i32),
    /// Периодический опрос фактического состояния медиа текущего слайда.
    MediaPoll,
    Close(CloseRequest),
    /// Низкоприоритетное чтение метаданных анимаций соседнего слайда через
    /// уже открытый управляемый документ. Текущий слайд не меняется.
    AnimationMetadata { gen: u64, request_id: u64, slide: u32 },
    /// Ограниченное восстановление после неизвестного состояния документа:
    /// повторно найти управляемый документ по пути и безопасно отпустить runtime.
    Recover { gen: u64, path: PathBuf },
    Quit,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy)]
struct GuiThreadInfo {
    cb_size: u32,
    flags: u32,
    hwnd_active: isize,
    hwnd_focus: isize,
    hwnd_capture: isize,
    hwnd_menu_owner: isize,
    hwnd_move_size: isize,
    hwnd_caret: isize,
    rc_caret: [i32; 4],
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn AllowSetForegroundWindow(pid: u32) -> i32;
    fn GetWindow(hwnd: isize, command: u32) -> isize;
    fn GetWindowLongW(hwnd: isize, index: i32) -> i32;
    fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn IsWindow(hwnd: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn IsIconic(hwnd: isize) -> i32;
    fn GetWindowRect(hwnd: isize, rect: *mut i32) -> i32;
    fn GetForegroundWindow() -> isize;
    fn GetAncestor(hwnd: isize, flags: u32) -> isize;
    fn GetWindowTextW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
    fn GetClassNameW(hwnd: isize, buf: *mut u16, max: i32) -> i32;
    fn SetForegroundWindow(hwnd: isize) -> i32;
    fn SetFocus(hwnd: isize) -> isize;
    fn GetGUIThreadInfo(tid: u32, info: *mut GuiThreadInfo) -> i32;
    fn EnumWindows(callback: unsafe extern "system" fn(isize, isize) -> i32, data: isize) -> i32;
    fn EnumChildWindows(hwnd: isize, callback: unsafe extern "system" fn(isize, isize) -> i32, data: isize) -> i32;
    fn GetParent(hwnd: isize) -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn AttachThreadInput(from: u32, to: u32, attach: i32) -> i32;
    fn BringWindowToTop(hwnd: isize) -> i32;
    fn ShowWindow(hwnd: isize, command: i32) -> i32;
    fn SetActiveWindow(hwnd: isize) -> isize;
    fn GetAsyncKeyState(vkey: i32) -> i16;
}

pub fn native_trigger_probe() -> Result<String, String> {
    #[cfg(windows)]
    {
        native_trigger::probe()
    }
    #[cfg(not(windows))]
    {
        Err("Native trigger probe требует Windows PowerPoint".into())
    }
}

/// 6.6.4: минимальное чтение физической стрелки без hook и без перехвата.
/// Вызывать только после подтверждения фокуса управляемого окна PowerPoint.
pub fn navigation_arrow_down(action: NavAction) -> bool {
    #[cfg(windows)]
    unsafe {
        let vk = match action {
            NavAction::Next => 0x27,     // VK_RIGHT
            NavAction::Previous => 0x25, // VK_LEFT
        };
        (GetAsyncKeyState(vk) as u16 & 0x8000) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = action;
        false
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" { fn GetCurrentThreadId() -> u32; }

#[cfg(windows)]
unsafe fn activate_existing_window(hwnd: isize) {
    if hwnd == 0 || IsWindow(hwnd) == 0 { return; }
    let current_thread = GetCurrentThreadId();
    let foreground = GetForegroundWindow();
    let foreground_thread = if foreground != 0 { GetWindowThreadProcessId(foreground, std::ptr::null_mut()) } else { 0 };
    let target_thread = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
    // Для SetForegroundWindow полезно присоединиться к потоку текущего
    // foreground, а для SetFocus — именно к потоку целевого slideshow.
    let attach_fg = foreground_thread != 0
        && foreground_thread != current_thread
        && AttachThreadInput(current_thread, foreground_thread, 1) != 0;
    let attach_target = target_thread != 0
        && target_thread != current_thread
        && target_thread != foreground_thread
        && AttachThreadInput(current_thread, target_thread, 1) != 0;
    AllowSetForegroundWindow(u32::MAX);
    const SW_RESTORE: i32 = 9;
    ShowWindow(hwnd, SW_RESTORE);
    BringWindowToTop(hwnd);
    SetForegroundWindow(hwnd);
    SetActiveWindow(hwnd);
    SetFocus(hwnd);
    if attach_target { AttachThreadInput(current_thread, target_thread, 0); }
    if attach_fg { AttachThreadInput(current_thread, foreground_thread, 0); }
}

/// Реальное окно сцены уже создано Windows и видимо. Поля stage.visible
/// недостаточно: egui viewport появляется на кадр позже.
pub fn stage_window_ready() -> bool {
    #[cfg(windows)]
    unsafe {
        let hwnd = own_stage_window();
        if hwnd == 0 || IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let mut rect = [0i32; 4];
        if GetWindowRect(hwnd, rect.as_mut_ptr()) == 0 {
            return false;
        }
        rect[2] > rect[0] && rect[3] > rect[1]
    }
    #[cfg(not(windows))]
    true
}

#[cfg(any(windows, test))]
fn own_window_class_accepts_show_input(class: &str) -> bool {
    !matches!(class, "ConsoleWindowClass" | "PresentatorVideo")
}

/// Свой GUI/диалог может принимать ввод оператора; консоль и нативное окно
/// видео клавиши сцены не обрабатывают и не должны считаться подтверждением.
#[cfg(windows)]
unsafe fn own_window_accepts_show_input(hwnd: isize) -> bool {
    let mut pid = 0u32;
    if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid != std::process::id() {
        return false;
    }
    let mut class = [0u16; 64];
    let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
    n > 0 && own_window_class_accepts_show_input(&String::from_utf16_lossy(&class[..n as usize]))
}

/// Передний план принадлежит окну, через которое оператор может работать.
/// Нужно, чтобы авто-восстановление не отбирало фокус у собственного интерфейса.
pub fn foreground_is_own_process() -> bool {
    #[cfg(windows)]
    unsafe {
        let fg = GetForegroundWindow();
        fg != 0 && own_window_accepts_show_input(fg)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Главное окно действительно свёрнуто по данным Windows (`IsIconic`).
/// HWND 0 — окна ещё нет, ждать нечего.
pub fn main_window_minimized(hwnd: isize) -> bool {
    #[cfg(windows)]
    unsafe {
        hwnd == 0 || IsIconic(hwnd) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        true
    }
}

/// HWND существует и принадлежит живому окну.
pub fn slideshow_window_valid(hwnd: isize) -> bool {
    #[cfg(windows)]
    unsafe {
        hwnd != 0 && IsWindow(hwnd) != 0
    }
    #[cfg(not(windows))]
    {
        hwnd != 0
    }
}

/// Только чтение фактической видимости. Не меняет окно, фокус или Z-order;
/// используется ограниченной сверкой желаемой политики Hidden.
pub fn slideshow_window_visible(hwnd: isize) -> bool {
    #[cfg(windows)]
    unsafe {
        hwnd != 0 && IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        false
    }
}

/// Ограниченная диагностика клавиатурной цели: foreground != фокус ввода.
#[cfg(windows)]
pub fn focus_diagnostics(hwnd: isize) -> String {
    unsafe {
        let foreground = GetForegroundWindow();
        let mut fg_class = [0u16; 64];
        let n = GetClassNameW(foreground, fg_class.as_mut_ptr(), fg_class.len() as i32);
        let fg_class = String::from_utf16_lossy(&fg_class[..n.max(0) as usize]);
        let mut fg_pid = 0u32;
        let fg_tid = GetWindowThreadProcessId(foreground, &mut fg_pid);
        let target_tid = if hwnd != 0 { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) } else { 0 };
        let mut focus = 0isize;
        let mut active = 0isize;
        let mut info = GuiThreadInfo {
            cb_size: std::mem::size_of::<GuiThreadInfo>() as u32,
            flags: 0,
            hwnd_active: 0,
            hwnd_focus: 0,
            hwnd_capture: 0,
            hwnd_menu_owner: 0,
            hwnd_move_size: 0,
            hwnd_caret: 0,
            rc_caret: [0; 4],
        };
        let gti_ok = target_tid != 0 && GetGUIThreadInfo(target_tid, &mut info) != 0;
        if gti_ok {
            focus = info.hwnd_focus;
            active = info.hwnd_active;
        }
        const GA_ROOT: u32 = 2;
        let target_root = if hwnd != 0 { GetAncestor(hwnd, GA_ROOT) } else { 0 };
        let focus_root = if focus != 0 { GetAncestor(focus, GA_ROOT) } else { 0 };
        format!(
            "target={hwnd:#x} target_tid={target_tid} fg={foreground:#x} fg_tid={fg_tid} fg_pid={fg_pid} fg_class={fg_class:?} gti={gti_ok} focus={focus:#x} focus_root={focus_root:#x} active={active:#x} target_root={target_root:#x} keyboard_ok={}",
            focus != 0 && focus_root == target_root
        )
    }
}

#[cfg(not(windows))]
pub fn focus_diagnostics(_hwnd: isize) -> String {
    "focus diagnostics unavailable".into()
}

// COM не всегда отдаёт HWND показа через IDispatch. Для показа «в окне» подходит
// PPTFrameClass — но он же у редактора, поэтому требуем явный заголовок слайд-шоу
// с именем открытой презентации.
#[cfg(any(windows, test))]
fn windowed_slideshow_title(title: &str, filename: &str) -> bool {
    if filename.is_empty() { return false; }
    let title = title.to_lowercase();
    let filename = filename.to_lowercase();
    // Разные версии и языки Office добавляют суффиксы [Только чтение],
    // уточнения и сокращают длинные заголовки. Достаточно маркера показа и
    // имени документа в скобках; редактор PowerPoint такого маркера не имеет.
    let slideshow_marker = [
        "демонстрация powerpoint",
        "powerpoint slide show",
        "показ слайдов powerpoint",
    ]
    .iter()
    .any(|marker| title.contains(marker));
    if !slideshow_marker {
        return false;
    }
    let needle = format!("[{filename}");
    let Some(pos) = title.find(&needle) else {
        return false;
    };
    let rest = &title[pos + needle.len()..];
    // После имени документа допустим закрывающий `]` или пометка Office
    // (`[Только чтение]`, `[Нередактируемый]`). Это не даёт `deck.ppt`
    // совпасть с `deck.pptx` и не требует перечисления всех суффиксов Office.
    rest.is_empty() || rest.starts_with(']') || rest.starts_with(" [")
}

#[cfg(any(windows, test))]
#[cfg(test)]
fn unique_slideshow_window(pid: u32, filename: &str, windows: &[(isize, u32, String, String)]) -> isize {
    if pid == 0 { return 0; }
    let matches = |hwnd: isize, owner: u32, class: &String, title: &String| {
        hwnd != 0
            && owner == pid
            && (class == "screenClass"
                || (class == "PPTFrameClass" && windowed_slideshow_title(title, filename)))
    };
    let mut matching = windows
        .iter()
        .filter(|(hwnd, owner, class, title)| matches(*hwnd, *owner, class, title));
    let first = matching.next().map_or(0, |w| w.0);
    if matching.next().is_some() { 0 } else { first }
}

/// Уникальное окно показа, появившееся после запуска конкретного показа.
/// Окна, существовавшие до `Run`, исключаются: так единственное чужое окно
/// другого документа того же процесса PowerPoint не принимается за наше.
#[cfg(test)]
fn unique_new_slideshow_window(
    pid: u32,
    filename: &str,
    windows: &[(isize, u32, String, String)],
    preexisting: &[isize],
) -> isize {
    if pid == 0 { return 0; }
    let mut matching = windows.iter().filter(|(hwnd, owner, class, title)| {
        *hwnd != 0
            && *owner == pid
            && !preexisting.contains(hwnd)
            && (class == "screenClass"
                || (class == "PPTFrameClass" && windowed_slideshow_title(title, filename)))
    });
    let first = matching.next().map_or(0, |w| w.0);
    if matching.next().is_some() { 0 } else { first }
}

/// Состояние конкретного окна показа после Close. Повторно использованный
/// HWND (другой PID/класс/заголовок) не доказывает, что старое слайд-шоу живо.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlideshowCloseState {
    Gone,
    Reused,
    Hidden,
    Showing,
}

#[cfg(any(windows, test))]
fn classify_slideshow_close(
    alive: bool,
    same_pid: bool,
    same_class: bool,
    title_matches: bool,
    visible: bool,
) -> SlideshowCloseState {
    if !alive {
        SlideshowCloseState::Gone
    } else if !same_pid || !same_class || !title_matches {
        SlideshowCloseState::Reused
    } else if !visible {
        SlideshowCloseState::Hidden
    } else {
        SlideshowCloseState::Showing
    }
}

/// Источник HWND. Только COM-свойство управляемого SlideShowWindow считается
/// достаточным доказательством для `screenClass`: одноимённый класс у другого
/// показа того же процесса не должен приниматься за управляемый.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HwndEvidence {
    Com,
    /// Поиск по процессу/классу/заголовку. Не доказывает принадлежность
    /// управляемому документу сам по себе: используется только для уникального
    /// окна, появившегося после Run, и требует совпадения имени документа.
    #[allow(dead_code)] // используется детерминированными тестами политики
    ProcessFallback,
}

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct SlideshowIdentity {
    hwnd: isize,
    pid: u32,
    class: String,
    title: String,
}

#[cfg(windows)]
impl SlideshowIdentity {
    fn capture(hwnd: isize) -> Option<Self> {
        if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
            return None;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        if pid == 0 {
            return None;
        }
        let mut class = [0u16; 128];
        let n = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
        if n <= 0 {
            return None;
        }
        let mut title = [0u16; 1024];
        let title_len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
        Some(Self {
            hwnd,
            pid,
            class: String::from_utf16_lossy(&class[..n as usize]),
            title: String::from_utf16_lossy(&title[..title_len.max(0) as usize]),
        })
    }

    /// Окно принадлежит именно управляемому документу. Для `screenClass` и
    /// оконного `PPTFrameClass` доказательством служит HWND, полученный от
    /// текущего управляемого COM SlideShowWindow: PID и класс окна сами по себе
    /// допускают чужой показ того же процесса, но COM-источник уже привязан к
    /// Presentation. Заголовок — дополнительный диагностический признак; он
    /// обязателен только для повторного Win32-fallback, где COM-источника нет.
    fn matches_document(&self, pid: u32, doc_name: &str, evidence: HwndEvidence) -> bool {
        if pid == 0 || self.pid != pid {
            return false;
        }
        match self.class.as_str() {
            "screenClass" => evidence == HwndEvidence::Com,
            "PPTFrameClass" => match evidence {
                HwndEvidence::Com => true,
                HwndEvidence::ProcessFallback => {
                    !doc_name.is_empty() && windowed_slideshow_title(&self.title, doc_name)
                }
            },
            _ => false,
        }
    }

    fn close_state(&self, doc_name: &str) -> SlideshowCloseState {
        let alive = unsafe { IsWindow(self.hwnd) } != 0;
        let mut pid = 0u32;
        if alive {
            unsafe {
                GetWindowThreadProcessId(self.hwnd, &mut pid);
            }
        }
        let class = if alive {
            let mut class = [0u16; 128];
            let n = unsafe { GetClassNameW(self.hwnd, class.as_mut_ptr(), class.len() as i32) };
            if n > 0 {
                Some(String::from_utf16_lossy(&class[..n as usize]))
            } else {
                None
            }
        } else {
            None
        };
        let title_matches = if class.as_deref() == Some("PPTFrameClass") && !doc_name.is_empty() {
            let mut title = [0u16; 1024];
            let n = unsafe {
                GetWindowTextW(self.hwnd, title.as_mut_ptr(), title.len() as i32).max(0) as usize
            };
            windowed_slideshow_title(&String::from_utf16_lossy(&title[..n]), doc_name)
        } else {
            true
        };
        classify_slideshow_close(
            alive,
            pid == self.pid,
            class.as_deref() == Some(self.class.as_str()),
            title_matches,
            alive && unsafe { IsWindowVisible(self.hwnd) } != 0,
        )
    }
}

/// Снимок окна процесса PowerPoint для диагностики и повторного обнаружения.
/// Хранит не только HWND: переиспользованный редактор может изменить заголовок
/// или видимость уже после Run.
#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct WindowSnapshot {
    hwnd: isize,
    pid: u32,
    tid: u32,
    class: String,
    title: String,
    visible: bool,
    parent: isize,
    owner: isize,
    root: isize,
    style: u32,
    exstyle: u32,
    rect: (i32, i32, i32, i32),
}

#[cfg(any(windows, test))]
fn utf16_buffer_string(buffer: &[u16], len: usize) -> String {
    // len уже относится именно к этому буферу. Дополнительно отбрасываем
    // возможный завершающий NUL, но не используем trim вместо правильной длины.
    let mut len = len.min(buffer.len());
    while len > 0 && buffer[len - 1] == 0 {
        len -= 1;
    }
    String::from_utf16_lossy(&buffer[..len])
}

#[cfg(windows)]
fn snapshot_window(hwnd: isize) -> Option<WindowSnapshot> {
    if hwnd == 0 || unsafe { IsWindow(hwnd) } == 0 {
        return None;
    }
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        return None;
    }
    let mut class = [0u16; 128];
    let class_len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    if class_len <= 0 {
        return None;
    }
    let class_len = class_len as usize;
    let mut title = [0u16; 1024];
    let title_len = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
    // 0 — корректный пустой заголовок; отрицательное значение — ошибка API.
    if title_len < 0 {
        return None;
    }
    let title_len = title_len as usize;
    let mut rect = [0i32; 4];
    unsafe {
        let _ = GetWindowRect(hwnd, rect.as_mut_ptr());
    }
    let (parent, owner, root, style, exstyle) = unsafe {
        (
            GetParent(hwnd),
            GetWindow(hwnd, 4), // GW_OWNER
            GetAncestor(hwnd, 2), // GA_ROOT
            GetWindowLongW(hwnd, -16) as u32, // GWL_STYLE
            GetWindowLongW(hwnd, -20) as u32, // GWL_EXSTYLE
        )
    };
    Some(WindowSnapshot {
        hwnd,
        pid,
        tid,
        class: utf16_buffer_string(&class, class_len),
        title: utf16_buffer_string(&title, title_len),
        visible: unsafe { IsWindowVisible(hwnd) } != 0,
        parent,
        owner,
        root,
        style,
        exstyle,
        rect: (rect[0], rect[1], rect[2], rect[3]),
    })
}

/// Все top-level и дочерние окна одного процесса PowerPoint. Полная
/// инвентаризация выполняется только по явному запросу обнаружения, не каждый
/// кадр, и никогда не сканирует чужие процессы.
#[cfg(windows)]
fn process_window_snapshots(pid: u32) -> Vec<WindowSnapshot> {
    if pid == 0 {
        return Vec::new();
    }
    struct Search {
        pid: u32,
        windows: Vec<WindowSnapshot>,
        seen: std::collections::HashSet<isize>,
    }
    unsafe extern "system" fn collect(hwnd: isize, data: isize) -> i32 {
        let search = &mut *(data as *mut Search);
        if let Some(snapshot) = snapshot_window(hwnd) {
            if snapshot.pid == search.pid && search.seen.insert(hwnd) {
                search.windows.push(snapshot);
            }
        }
        1
    }
    let mut search = Search {
        pid,
        windows: Vec::new(),
        seen: std::collections::HashSet::new(),
    };
    unsafe {
        let data = &mut search as *mut Search as isize;
        if EnumWindows(collect, data) != 0 {
            let roots: Vec<isize> = search.windows.iter().map(|window| window.hwnd).collect();
            for root in roots {
                let _ = EnumChildWindows(root, collect, data);
            }
        }
    }
    search.windows
}

#[cfg(windows)]
fn snapshot_changed(before: &WindowSnapshot, now: &WindowSnapshot) -> bool {
    before.class != now.class
        || before.title != now.title
        || before.visible != now.visible
        || before.parent != now.parent
        || before.owner != now.owner
        || before.root != now.root
        || before.style != now.style
        || before.exstyle != now.exstyle
        || before.rect != now.rect
}

#[cfg(windows)]
fn snapshot_diag(snapshot: &WindowSnapshot, before: Option<&WindowSnapshot>) -> String {
    let changed = before.is_some_and(|before| snapshot_changed(before, snapshot));
    format!(
        "hwnd={:#x} pid={} tid={} class={:?} title={:?} visible={} parent={:#x} owner={:#x} root={:#x} style={:#x} exstyle={:#x} rect={:?} preexisting={} changed={changed}",
        snapshot.hwnd,
        snapshot.pid,
        snapshot.tid,
        snapshot.class,
        snapshot.title,
        snapshot.visible,
        snapshot.parent,
        snapshot.owner,
        snapshot.root,
        snapshot.style,
        snapshot.exstyle,
        snapshot.rect,
        before.is_some()
    )
}

/// Классификация окна процесса PowerPoint без обращения к Win32. Отдельная
/// функция позволяет детерминированно проверить переиспользованный редактор,
/// новый screenClass и preexisting-окно.
#[cfg(windows)]
fn slideshow_candidate_flags(
    window: &WindowSnapshot,
    before: Option<&WindowSnapshot>,
    filename: &str,
) -> (bool, bool) {
    let changed = before.is_some_and(|before| snapshot_changed(before, window));
    let title_match =
        window.class == "PPTFrameClass" && windowed_slideshow_title(&window.title, filename);
    let top_level = window.root == window.hwnd;
    let frame = title_match && top_level;
    let screen = window.class == "screenClass"
        && top_level
        && (before.is_none() || changed);
    (frame, screen)
}

/// Выбрать одно фактическое окно показа из кандидатов. При равенстве
/// приоритетов не угадываем: возвращаем 0 и оставляем подробный журнал.
#[cfg(windows)]
fn pick_unique_candidate(
    candidates: &[&WindowSnapshot],
    prefer_visible: bool,
) -> Option<isize> {
    // Площадь окна не является доказательством принадлежности документу.
    // При нескольких кандидатах допускается только однозначный признак:
    // единственное видимое окно. Иначе сохраняется неопределённость.
    match candidates {
        [] => None,
        [only] => Some(only.hwnd),
        _ if prefer_visible => {
            let visible: Vec<&&WindowSnapshot> =
                candidates.iter().filter(|candidate| candidate.visible).collect();
            match visible.as_slice() {
                [only] => Some(only.hwnd),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Обнаружить управляемое окно оконного показа. Возвращает 0, если окно не
/// подтверждено; решение и причины отклонения пишутся в журнал.
#[cfg(all(test, windows))]
fn discover_slideshow_window(
    pid: u32,
    filename: &str,
    pre_run: &[WindowSnapshot],
    generation: u64,
    verbose: bool,
) -> isize {
    discover_slideshow_window_target(pid, filename, pre_run, generation, verbose, None)
}

#[cfg(windows)]
fn discover_slideshow_window_target(
    pid: u32,
    filename: &str,
    pre_run: &[WindowSnapshot],
    generation: u64,
    verbose: bool,
    target: Option<(i32, i32, i32, i32)>,
) -> isize {
    if pid == 0 {
        return 0;
    }
    let windows = process_window_snapshots(pid);
    let before_by_hwnd: std::collections::HashMap<isize, &WindowSnapshot> =
        pre_run.iter().map(|window| (window.hwnd, window)).collect();
    if verbose {
        crate::jlog!(
            "[PptRuntime] PPT_HWND_DISCOVERY_STARTED gen={generation} pid={pid} file={filename} process_windows={} preexisting={}",
            windows.len(),
            pre_run.len()
        );
    }
    let mut frame: Vec<&WindowSnapshot> = Vec::new();
    let mut screen: Vec<&WindowSnapshot> = Vec::new();
    for window in &windows {
        let before = before_by_hwnd.get(&window.hwnd).copied();
        let (frame_candidate, screen_candidate) =
            slideshow_candidate_flags(window, before, filename);
        let title_match = window.class == "PPTFrameClass"
            && windowed_slideshow_title(&window.title, filename);
        let top_level = window.root == window.hwnd;
        if verbose
            && (window.class == "screenClass"
                || window.class == "PPTFrameClass"
                || window.title.to_lowercase().contains("powerpoint"))
        {
            crate::jlog!(
                "[PptRuntime] PPT_HWND_CANDIDATE gen={generation} {} frame={} screen={} top_level={top_level} title_match={title_match}",
                snapshot_diag(window, before),
                frame_candidate,
                screen_candidate
            );
        }
        if frame_candidate {
            frame.push(window);
        }
        if screen_candidate {
            screen.push(window);
        }
    }
    if let Some((x, y, width, height)) = target {
        let inside = |window: &&WindowSnapshot| {
            let (left, top, right, bottom) = window.rect;
            let center_x = left + (right - left) / 2;
            let center_y = top + (bottom - top) / 2;
            center_x >= x && center_x < x + width && center_y >= y && center_y < y + height
        };
        frame.retain(|window| inside(window));
        screen.retain(|window| inside(window));
    }
    // Оконный PPTFrameClass с точным заголовком показа — самый сильный
    // Win32-признак; screenClass используется только при его отсутствии.
    let selection = pick_unique_candidate(&frame, true)
        .or_else(|| pick_unique_candidate(&screen, true));
    match selection {
        Some(hwnd) => {
            let candidate = windows.iter().find(|window| window.hwnd == hwnd);
            crate::jlog!(
                "[PptRuntime] PPT_HWND_DISCOVERY_CONFIRMED gen={generation} hwnd={hwnd:#x} source={} candidates_frame={} candidates_screen={}",
                if frame.iter().any(|window| window.hwnd == hwnd) { "frame" } else { "screen" },
                frame.len(),
                screen.len()
            );
            if let Some(candidate) = candidate {
                crate::jlog!(
                    "[PptRuntime] PPT_HWND_CANDIDATE_ACCEPTED gen={generation} {}",
                    snapshot_diag(candidate, before_by_hwnd.get(&hwnd).copied())
                );
            }
            hwnd
        }
        None => {
            if verbose {
                for window in &windows {
                    if window.class == "screenClass" || window.class == "PPTFrameClass" {
                        let before = before_by_hwnd.get(&window.hwnd).copied();
                        crate::jlog!(
                            "[PptRuntime] PPT_HWND_CANDIDATE_REJECTED gen={generation} {} reason={}",
                            snapshot_diag(window, before),
                            if window.class == "screenClass" && window.root != window.hwnd {
                                "child_window"
                            } else if window.class == "PPTFrameClass"
                                && !windowed_slideshow_title(&window.title, filename)
                            {
                                "title_not_slideshow"
                            } else if before.is_some()
                                && !before.is_some_and(|before| snapshot_changed(before, window))
                            {
                                "preexisting_unchanged"
                            } else {
                                "ambiguous_or_unconfirmed"
                            }
                        );
                    }
                }
                crate::jlog!(
                    "[PptRuntime] PPT_HWND_DISCOVERY_EXHAUSTED gen={generation} pid={pid} file={filename} frame_candidates={} screen_candidates={}",
                    frame.len(),
                    screen.len()
                );
            }
            0
        }
    }
}



// Только для явных нативных тестов, когда дескриптор показа не нашёлся.
#[cfg(all(test, windows))]
fn slideshow_window_for_process(pid: u32, filename: &str) -> isize {
    discover_slideshow_window(pid, filename, &[], 0, true)
}

#[cfg(all(test, windows))]
fn diagnose_slideshow_windows(expected_pid: u32) {
    struct Dump { expected_pid: u32, lines: Vec<String> }
    unsafe extern "system" fn collect(hwnd: isize, data: isize) -> i32 {
        let dump = &mut *(data as *mut Dump);
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 { return 1; }
        let mut buf = [0u16; 256];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if n <= 0 { return 1; }
        let class = String::from_utf16_lossy(&buf[..n as usize]);
        // Показываем записанный процесс и окна PowerPoint других PID:
        // так видно, ошибка в PID или не совпал класс окна.
        if pid == dump.expected_pid || class == "screenClass" || class == "PPTFrameClass" {
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            let title = if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() };
            dump.lines.push(format!("HWND={hwnd} PID={pid} CLASS={class:?} TITLE={title:?}"));
        }
        1
    }
    let mut dump = Dump { expected_pid, lines: Vec::new() };
    let ok = unsafe { EnumWindows(collect, &mut dump as *mut Dump as isize) };
    eprintln!("PPT HWND DIAGNOSTICS: recorded PID={expected_pid}, EnumWindows={ok}, matching windows={}", dump.lines.len());
    for line in dump.lines { eprintln!("PPT WINDOW: {line}"); }
}

#[cfg(test)]
mod slideshow_handle_tests {
    use super::{own_window_class_accepts_show_input, unique_new_slideshow_window, unique_slideshow_window, unique_stage_window, STAGE_TITLE};

    #[test]
    fn console_and_native_video_are_not_keyboard_targets_for_stage() {
        assert!(!own_window_class_accepts_show_input("ConsoleWindowClass"));
        assert!(!own_window_class_accepts_show_input("PresentatorVideo"));
        assert!(own_window_class_accepts_show_input("Window Class"));
        assert!(own_window_class_accepts_show_input("#32770"));
    }

    fn window(hwnd: isize, pid: u32, class: &str, title: &str) -> (isize, u32, String, String) {
        (hwnd, pid, class.into(), title.into())
    }

    #[test]
    fn hwnd_fallback_excludes_editor_and_other_processes() {
        let windows = vec![
            window(10, 42, "PPTFrameClass", "deck.pptx - PowerPoint"),
            window(20, 99, "screenClass", ""),
            window(30, 42, "screenClass", ""),
        ];
        assert_eq!(unique_slideshow_window(42, "deck.pptx", &windows), 30);
        assert_eq!(unique_slideshow_window(0, "deck.pptx", &windows), 0);
        assert_eq!(unique_slideshow_window(123, "deck.pptx", &windows), 0);
    }

    #[test]
    fn hwnd_fallback_rejects_ambiguous_or_invalid_windows() {
        assert_eq!(unique_slideshow_window(42, "deck.pptx", &[
            window(30, 42, "screenClass", ""), window(31, 42, "screenClass", "")
        ]), 0);
        assert_eq!(unique_slideshow_window(42, "deck.pptx", &[window(0, 42, "screenClass", "")]), 0);
        assert_eq!(unique_slideshow_window(42, "deck.pptx", &[]), 0);
    }

    #[test]
    fn new_window_fallback_excludes_preexisting_screen_class() {
        let windows = vec![
            window(30, 42, "screenClass", ""),
            window(31, 42, "screenClass", ""),
        ];
        assert_eq!(
            unique_new_slideshow_window(42, "deck.pptx", &windows, &[30]),
            31,
            "чужое окно, существовавшее до Run, не принимается за наше"
        );
        assert_eq!(
            unique_new_slideshow_window(42, "deck.pptx", &windows[..1], &[30]),
            0,
            "единственное чужое screenClass без нового окна отклоняется"
        );
        assert_eq!(
            unique_new_slideshow_window(42, "deck.pptx", &windows, &[]),
            0,
            "несколько новых окон неоднозначны"
        );
    }

    #[test]
    fn operator_hide_show_requires_current_generation_and_managed_hwnd() {
        use super::{operator_window_identity_error, OperatorWindowIdentity};
        let stale = OperatorWindowIdentity {
            hwnd: 10,
            generation: 9,
            pid: 42,
            created: 7,
            managed_hwnd: 10,
        };
        assert!(operator_window_identity_error(&stale, 10, "deck.pptx")
            .is_some_and(|error| error.contains("поколение")));
        let no_managed = OperatorWindowIdentity {
            hwnd: 10,
            generation: 10,
            pid: 42,
            created: 7,
            managed_hwnd: 0,
        };
        assert!(operator_window_identity_error(&no_managed, 10, "deck.pptx")
            .is_some_and(|error| error.contains("managed") || error.contains("HWND")));
        let foreign = OperatorWindowIdentity {
            hwnd: 10,
            generation: 10,
            pid: 42,
            created: 7,
            managed_hwnd: 11,
        };
        assert!(operator_window_identity_error(&foreign, 10, "deck.pptx")
            .is_some_and(|error| error.contains("managed_hwnd")));
    }

    #[test]
    fn process_fallback_requires_title_and_never_confirms_screen_class() {
        use super::{HwndEvidence, SlideshowIdentity};
        let screen = SlideshowIdentity {
            hwnd: 10,
            pid: 42,
            class: "screenClass".into(),
            title: String::new(),
        };
        assert!(
            !screen.matches_document(42, "deck.pptx", HwndEvidence::ProcessFallback),
            "PID и screenClass сами по себе не доказывают управляемый документ"
        );
        assert!(screen.matches_document(42, "deck.pptx", HwndEvidence::Com));
        let windowed = SlideshowIdentity {
            hwnd: 11,
            pid: 42,
            class: "PPTFrameClass".into(),
            title: "PowerPoint Slide Show - [deck.pptx] - PowerPoint".into(),
        };
        assert!(
            windowed.matches_document(42, "deck.pptx", HwndEvidence::ProcessFallback),
            "уникальное post-Run окно с маркером показа и именем документа допустимо"
        );
        assert!(
            !windowed.matches_document(42, "other.pptx", HwndEvidence::ProcessFallback),
            "чужой документ того же процесса отклоняется по заголовку"
        );
        assert!(windowed.matches_document(42, "deck.pptx", HwndEvidence::Com));
        assert!(
            !windowed.matches_document(7, "deck.pptx", HwndEvidence::Com),
            "чужой процесс отклоняется даже с совпадающим заголовком"
        );
    }

    #[test]
    #[cfg(windows)]
    fn slideshow_identity_binds_com_and_fallback_to_document() {
        use super::{HwndEvidence, SlideshowIdentity};
        let screen = SlideshowIdentity {
            hwnd: 10,
            pid: 42,
            class: "screenClass".into(),
            title: String::new(),
        };
        assert!(screen.matches_document(42, "deck.pptx", HwndEvidence::Com));
        assert!(!screen.matches_document(7, "deck.pptx", HwndEvidence::Com));
        assert!(!screen.matches_document(42, "deck.pptx", HwndEvidence::ProcessFallback));
        let windowed = SlideshowIdentity {
            hwnd: 11,
            pid: 42,
            class: "PPTFrameClass".into(),
            title: "PowerPoint Slide Show - [deck.pptx] - PowerPoint".into(),
        };
        // COM SlideShowWindow уже привязан к управляемому Presentation:
        // заголовок здесь диагностический и не может отменить идентичность.
        assert!(windowed.matches_document(42, "deck.pptx", HwndEvidence::Com));
        assert!(!windowed.matches_document(7, "deck.pptx", HwndEvidence::Com));
        assert!(windowed.matches_document(42, "deck.pptx", HwndEvidence::ProcessFallback));
        assert!(!windowed.matches_document(42, "other.pptx", HwndEvidence::ProcessFallback));
        let editor = SlideshowIdentity {
            hwnd: 12,
            pid: 42,
            class: "PPTFrameClass".into(),
            title: "deck.pptx - PowerPoint".into(),
        };
        assert!(
            !editor.matches_document(42, "deck.pptx", HwndEvidence::ProcessFallback),
            "окно редактора без маркера показа не принимается fallback-поиском"
        );
    }

    #[test]
    fn close_confirmation_distinguishes_gone_reused_hidden_and_showing() {
        use super::{classify_slideshow_close, SlideshowCloseState};
        assert_eq!(
            classify_slideshow_close(true, true, true, true, true),
            SlideshowCloseState::Showing
        );
        assert_eq!(
            classify_slideshow_close(true, true, true, true, false),
            SlideshowCloseState::Hidden
        );
        assert_eq!(
            classify_slideshow_close(true, false, true, true, true),
            SlideshowCloseState::Reused,
            "тот же HWND у другого процесса не доказывает живой показ"
        );
        assert_eq!(
            classify_slideshow_close(true, true, false, true, true),
            SlideshowCloseState::Reused
        );
        assert_eq!(
            classify_slideshow_close(true, true, true, false, true),
            SlideshowCloseState::Reused
        );
        assert_eq!(
            classify_slideshow_close(false, false, false, false, false),
            SlideshowCloseState::Gone
        );
    }

    #[test]
    fn hwnd_fallback_finds_russian_windowed_show_from_real_diagnostic() {
        let windows = vec![
            window(1640224, 16636, "HardwareMonitorWindowClass", "HardwareMonitorWindow"),
            window(2688882, 16636, "PPTFrameClass", "Демонстрация PowerPoint - [stage12_three_slides.pptx [Нередактируемый]] - PowerPoint"),
            window(5179106, 16636, "PPT16ProcessClass", ""),
            window(999, 16636, "PPTFrameClass", "stage12_three_slides.pptx - PowerPoint"),
        ];
        assert_eq!(unique_slideshow_window(16636, "stage12_three_slides.pptx", &windows), 2688882);
    }

    #[test]
    fn hwnd_fallback_checks_windowed_show_filename_and_ambiguity() {
        let show = window(30, 42, "PPTFrameClass", "PowerPoint Slide Show - [DECK.PPTX] - PowerPoint");
        assert_eq!(unique_slideshow_window(42, "deck.pptx", &[show.clone()]), 30);
        assert_eq!(unique_slideshow_window(42, "other.pptx", &[show.clone()]), 0);
        assert_eq!(unique_slideshow_window(42, "deck.ppt", &[show.clone()]), 0);
        assert_eq!(unique_slideshow_window(42, "", &[show.clone()]), 0);
        assert_eq!(unique_slideshow_window(42, "deck.pptx", &[
            show, window(31, 42, "PPTFrameClass", "Демонстрация PowerPoint - [deck.pptx] - PowerPoint")
        ]), 0);
    }

    #[test]
    fn operator_cursor_policy_does_not_hide_pointer() {
        use super::cursor_pointer_type;
        assert_eq!(cursor_pointer_type(true, false), 4, "оператор всегда видит курсор");
        assert_eq!(cursor_pointer_type(true, true), 4);
        assert_eq!(cursor_pointer_type(false, true), 4, "Classic настройка сохранена");
        assert_eq!(cursor_pointer_type(false, false), 3, "Agent/Classic скрывают по настройке");
    }

    #[test]
    fn preview_borrow_requires_matching_verified_sha_not_path() {
        use super::preview_can_borrow_active;
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        // Оригинал и проверенная временная копия: разные пути, одно содержимое.
        assert!(preview_can_borrow_active(Some(&a), &a));
        assert!(
            !preview_can_borrow_active(Some(&a), &b),
            "другой материал не заимствует активный COM-документ"
        );
        assert!(
            !preview_can_borrow_active(Some(&a), ""),
            "без подтверждённого SHA-256 путь не является доказательством"
        );
        assert!(!preview_can_borrow_active(None, &a));
        // Разные файлы с одним именем/путём различаются по SHA-256.
        assert!(!preview_can_borrow_active(Some(&b), &a));
    }

    #[test]
    fn auxiliary_hiding_accepts_only_blank_application_titles() {
        use super::is_auxiliary_frame_title;
        assert!(is_auxiliary_frame_title(""));
        assert!(is_auxiliary_frame_title("PowerPoint"));
        assert!(is_auxiliary_frame_title("Microsoft PowerPoint"));
        assert!(!is_auxiliary_frame_title("deck.pptx - PowerPoint"));
        assert!(!is_auxiliary_frame_title(
            "Демонстрация PowerPoint - [deck.pptx [Нередактируемый]] - PowerPoint"
        ));
    }

    #[test]
    fn auxiliary_powerpoint_hiding_never_touches_foreign_process() {
        assert_eq!(super::hide_owned_powerpoint_frames(0, true, 0), 0);
        assert_eq!(
            super::hide_owned_powerpoint_frames(12345, false, 0),
            0,
            "чужой PowerPoint не скрывается"
        );
    }

    #[test]
    fn window_buffers_use_independent_class_and_title_lengths() {
        use super::{utf16_buffer_string, windowed_slideshow_title};
        let mut class = [0u16; 128];
        let class_text: Vec<u16> = "PPTFrameClass".encode_utf16().collect();
        class[..class_text.len()].copy_from_slice(&class_text);
        let class_len = class_text.len();
        let title_text: Vec<u16> =
            "Демонстрация PowerPoint - [Доклад 2026.pptx [Нередактируемый]] - PowerPoint"
                .encode_utf16()
                .collect();
        let mut title = [0u16; 1024];
        title[..title_text.len()].copy_from_slice(&title_text);
        assert_eq!(
            utf16_buffer_string(&class, class_len),
            "PPTFrameClass",
            "длина заголовка не должна попадать в буфер класса"
        );
        assert_eq!(
            utf16_buffer_string(&title, title_text.len()),
            "Демонстрация PowerPoint - [Доклад 2026.pptx [Нередактируемый]] - PowerPoint"
        );
        assert_eq!(utf16_buffer_string(&title, 0), "", "пустой заголовок допустим");
        assert!(
            windowed_slideshow_title(
                "Демонстрация PowerPoint - [Доклад 2026.pptx [Нередактируемый]] - PowerPoint",
                "Доклад 2026.pptx"
            ),
            "реальный заголовок владельца с вложенной пометкой"
        );
        assert!(
            !windowed_slideshow_title("Доклад 2026.pptx - PowerPoint", "Доклад 2026.pptx"),
            "редактор не является оконным показом"
        );
    }

    #[cfg(windows)]
    #[test]
    fn hwnd_discovery_reused_frame_and_new_screen_are_classified() {
        use super::{pick_unique_candidate, slideshow_candidate_flags, WindowSnapshot};
        let snapshot = |hwnd: isize,
                        class: &str,
                        title: &str,
                        visible: bool,
                        root: isize,
                        rect: (i32, i32, i32, i32)| WindowSnapshot {
            hwnd,
            pid: 42,
            tid: 7,
            class: class.into(),
            title: title.into(),
            visible,
            parent: 0,
            owner: 0,
            root,
            style: 0,
            exstyle: 0,
            rect,
        };
        let before = snapshot(
            10,
            "PPTFrameClass",
            "deck.pptx - PowerPoint",
            true,
            10,
            (0, 0, 800, 600),
        );
        let reused = snapshot(
            10,
            "PPTFrameClass",
            "PowerPoint Slide Show - [deck.pptx]",
            true,
            10,
            (0, 0, 1280, 720),
        );
        assert_eq!(
            slideshow_candidate_flags(&reused, Some(&before), "deck.pptx"),
            (true, false),
            "переиспользованный редактор с новым заголовком показа принимается"
        );
        let new_screen = snapshot(20, "screenClass", "", true, 20, (0, 0, 1280, 720));
        assert_eq!(
            slideshow_candidate_flags(&new_screen, None, "deck.pptx"),
            (false, true),
            "новый top-level screenClass допустим как резервный кандидат"
        );
        assert_eq!(
            slideshow_candidate_flags(&new_screen, Some(&new_screen), "deck.pptx"),
            (false, false),
            "preexisting неизменившийся screenClass не принимается"
        );
        let child_screen = snapshot(21, "screenClass", "", true, 20, (0, 0, 100, 100));
        assert_eq!(
            slideshow_candidate_flags(&child_screen, None, "deck.pptx"),
            (false, false),
            "дочерний screenClass не скрывается как управляемое top-level окно"
        );
        let a = snapshot(30, "screenClass", "", true, 30, (0, 0, 640, 360));
        let b = snapshot(31, "screenClass", "", false, 31, (0, 0, 1920, 1080));
        let refs = vec![&a, &b];
        assert_eq!(
            pick_unique_candidate(&refs, true),
            Some(30),
            "единственный видимый кандидат предпочтителен"
        );
        let c = snapshot(32, "screenClass", "", true, 32, (0, 0, 640, 360));
        let tie = vec![&a, &c];
        assert_eq!(
            pick_unique_candidate(&tie, true),
            None,
            "равные видимые кандидаты не угадываются"
        );
        // Пустой список и список без видимых окон не должны индексироваться.
        assert_eq!(pick_unique_candidate(&[], true), None, "пустой список безопасен");
        let d = snapshot(33, "screenClass", "", false, 33, (0, 0, 320, 180));
        let hidden = vec![&b, &d];
        assert_eq!(
            pick_unique_candidate(&hidden, true),
            None,
            "несколько скрытых кандидатов недостаточны"
        );
        let duplicate_visible = vec![&a, &c, &b];
        assert_eq!(
            pick_unique_candidate(&duplicate_visible, true),
            None,
            "несколько видимых кандидатов остаются неоднозначными"
        );
        let one_visible = vec![&a, &b, &d];
        assert_eq!(
            pick_unique_candidate(&one_visible, true),
            Some(30),
            "единственное видимое окно среди проверенных кандидатов допустимо"
        );
    }

    #[test]
    fn stage_z_order_targets_only_the_current_process() {
        let windows = vec![
            (11, 100, STAGE_TITLE.into()),
            (22, 200, STAGE_TITLE.into()),
            (33, 100, "Presentator v2.5.1".into()),
        ];
        assert_eq!(unique_stage_window(200, &windows), 22);
        assert_eq!(unique_stage_window(100, &windows), 11);
        assert_eq!(unique_stage_window(300, &windows), 0);
        assert_eq!(unique_stage_window(0, &windows), 0);
    }

    #[test]
    fn stage_z_order_ignores_ambiguous_duplicate_windows() {
        let windows = vec![
            (11, 100, STAGE_TITLE.into()),
            (12, 100, STAGE_TITLE.into()),
        ];
        assert_eq!(unique_stage_window(100, &windows), 0);
        assert_eq!(unique_stage_window(100, &[(0, 100, STAGE_TITLE.into())]), 0);
    }
}

/// Запрос активации всё ещё относится к текущему показу. Проверяем и поколение моста
/// (`sid`), и актуальное поколение Host: в очереди мог ждать запрос уже закрываемой
/// презентации, пока `Req::Open` следующей ещё не обработан.
#[cfg(any(windows, test))]
fn activation_request_is_current(request_gen: u64, bridge_sid: u64, host_current: u64) -> bool {
    request_gen != 0 && request_gen == bridge_sid && request_gen == host_current
}

/// Клавиатурный фокус действительно на целевом окне. Ошибка GetGUIThreadInfo
/// и отсутствие hwndFocus — не успех (иначе координатор пропускал бы потерю ввода).
#[cfg(any(windows, test))]
fn focus_is_confirmed(gti_ok: bool, hwnd_focus: isize, focus_root: isize, target_root: isize) -> bool {
    gti_ok && hwnd_focus != 0 && target_root != 0 && focus_root == target_root
}

/// Снимок фокуса активной Windows-сессии (никаких действий с окнами).
pub enum FocusProbe {
    Focused,
    Away { hwnd: isize, title: String },
    Unknown,
}

/// Сравниваем корневые окна, чтобы дочерние HWND слайд-шоу не давали ложную тревогу.
/// Дескриптор показа берём из PowerPoint COM, не ищем случайное окно другого показа.
/// `allow_own_process` — для сцены/видео: свой GUI/диалог оператора тоже принимает клавиши.
pub fn probe_focus(slideshow: isize, allow_own_process: bool) -> FocusProbe {
    #[cfg(windows)]
    unsafe {
        if slideshow == 0 || IsWindow(slideshow) == 0 {
            return FocusProbe::Unknown;
        }
        let foreground = GetForegroundWindow();
        if foreground == 0 {
            return FocusProbe::Unknown;
        }
        const GA_ROOT: u32 = 2;
        let root = GetAncestor(slideshow, GA_ROOT);
        let front_root = GetAncestor(foreground, GA_ROOT);
        let target_tid = GetWindowThreadProcessId(root, std::ptr::null_mut());
        let mut info = GuiThreadInfo {
            cb_size: std::mem::size_of::<GuiThreadInfo>() as u32,
            flags: 0,
            hwnd_active: 0,
            hwnd_focus: 0,
            hwnd_capture: 0,
            hwnd_menu_owner: 0,
            hwnd_move_size: 0,
            hwnd_caret: 0,
            rc_caret: [0; 4],
        };
        let gti_ok = target_tid != 0 && GetGUIThreadInfo(target_tid, &mut info) != 0;
        let focus_root = if gti_ok && info.hwnd_focus != 0 {
            GetAncestor(info.hwnd_focus, GA_ROOT)
        } else {
            0
        };
        // Foreground на slideshow ещё не означает клавиатурный ввод: у PowerPoint
        // может остаться фокус в обычном окне редактора. Ошибка GetGUIThreadInfo
        // или отсутствие hwndFocus — не успех, а неизвестность: координатор запуска
        // должен повторить активацию, а не считать фокус полученным.
        if root != 0 && root == front_root {
            if !gti_ok || info.hwnd_focus == 0 {
                return FocusProbe::Unknown;
            }
            if focus_is_confirmed(gti_ok, info.hwnd_focus, focus_root, root) {
                return FocusProbe::Focused;
            }
            return FocusProbe::Away {
                hwnd: foreground,
                title: "PowerPoint: фокус в другом окне".into(),
            };
        }
        // Переднее окно нашего процесса (например, главное окно программы на сервере
        // с двумя мониторами) — не потеря фокуса: показ по-прежнему управляется
        // (клавиши в окне программы при включённой ⌨). Иначе обычная работа оператора
        // на сервере давала ложное «фокус сменился» у клиента.
        if allow_own_process && own_window_accepts_show_input(front_root) {
            return FocusProbe::Focused;
        }
        let mut buf = [0u16; 160];
        let n = GetWindowTextW(front_root, buf.as_mut_ptr(), buf.len() as i32);
        let title = if n > 0 {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            let n = GetClassNameW(front_root, buf.as_mut_ptr(), buf.len() as i32);
            if n > 0 { format!("Окно ({})", String::from_utf16_lossy(&buf[..n as usize])) }
            else { "Другое окно Windows".into() }
        };
        return FocusProbe::Away { hwnd: foreground, title };
    }
    #[cfg(not(windows))]
    {
        let _ = slideshow;
        let _ = allow_own_process;
        FocusProbe::Unknown
    }
}

/// Единственная попытка активировать *существующее* окно показа.
/// Успех проверяется отдельным опросом: Windows вправе запретить SetForegroundWindow.
pub fn request_focus(slideshow: isize) {
    #[cfg(windows)]
    unsafe {
        crate::jlog!("[PptFocus] request {}", focus_diagnostics(slideshow));
        activate_existing_window(slideshow);
        crate::jlog!("[PptFocus] after {}", focus_diagnostics(slideshow));
    }
    #[cfg(not(windows))]
    let _ = slideshow;
}

/// Перед Reveal видимость нужно восстановить, если окно было скрыто.
fn reveal_needs_show(visible: bool) -> bool {
    !visible
}

/// Поколение 0 означает «проверка недоступна» для старых вызовов; иначе
/// показывать можно только HWND текущего управляемого показа.
fn reveal_generation_matches(current: u64, requested: u64) -> bool {
    requested == 0 || current == requested
}

pub fn hide_slideshow(slideshow: isize) {
    #[cfg(windows)]
    unsafe {
        if slideshow != 0 && IsWindow(slideshow) != 0 {
            let visible = IsWindowVisible(slideshow) != 0;
            const HWND_BOTTOM: isize = 1;
            const SWP_NOSIZE: u32 = 0x0001;
            const SWP_NOMOVE: u32 = 0x0002;
            const SWP_NOACTIVATE: u32 = 0x0010;
            SetWindowPos(slideshow, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE);
            crate::jlog!(
                "[PptRuntime] PPT_PREPARE_VISIBILITY hwnd={slideshow:#x} mode=native visible={visible} hidden=false"
            );
        }
    }
    #[cfg(not(windows))]
    let _ = slideshow;
}

/// Полная идентичность операторского окна PowerPoint. Недостаточно PID и
/// screenClass: HWND обязан совпасть с подтверждённым managed_hwnd текущего
/// поколения и процесса.
#[derive(Clone, Copy, Debug)]
pub struct OperatorWindowIdentity {
    pub hwnd: isize,
    pub generation: u64,
    pub pid: u32,
    pub created: u64,
    pub managed_hwnd: isize,
}

#[cfg(windows)]
fn operator_window_identity_error(
    identity: &OperatorWindowIdentity,
    current_generation: u64,
    doc_name: &str,
) -> Option<String> {
    if identity.generation == 0 || identity.generation != current_generation {
        return Some(format!(
            "устаревшее поколение {} (текущее {current_generation})",
            identity.generation
        ));
    }
    if identity.hwnd == 0 || identity.managed_hwnd == 0 {
        return Some("HWND управляемого показа неизвестен".into());
    }
    if identity.hwnd != identity.managed_hwnd {
        return Some(format!(
            "HWND {:#x} не совпадает с managed_hwnd {:#x}",
            identity.hwnd, identity.managed_hwnd
        ));
    }
    if identity.pid == 0 {
        return Some("PID PowerPoint неизвестен".into());
    }
    unsafe {
        if IsWindow(identity.hwnd) == 0 {
            return Some("окно управляемого показа уже не существует".into());
        }
        let mut owner = 0u32;
        GetWindowThreadProcessId(identity.hwnd, &mut owner);
        if owner != identity.pid {
            return Some(format!(
                "окно принадлежит другому процессу ({owner}, ожидался {})",
                identity.pid
            ));
        }
        let Some(created) = process_creation_time(identity.pid) else {
            return Some("время создания процесса PowerPoint неизвестно".into());
        };
        if identity.created != 0 && created != identity.created {
            return Some(format!(
                "PID переиспользован или время создания процесса изменилось ({created} вместо {})",
                identity.created
            ));
        }
        let mut class = [0u16; 128];
        let n = GetClassNameW(identity.hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if class != "screenClass" && class != "PPTFrameClass" {
            return Some(format!("неожиданный класс окна показа: {class}"));
        }
        // Заголовок не является единственным доказательством: для
        // управляемого COM SlideShowWindow решающими являются generation,
        // PID, время процесса, класс и сам COM-объект. Несовпадение заголовка
        // логируется вызывающей стороной как диагностика.
        if class == "PPTFrameClass"
            && !doc_name.is_empty()
            && !windowed_slideshow_title(&window_title(identity.hwnd), doc_name)
        {
            crate::jlog!(
                "[OperatorRuntime] OPERATOR_WINDOW_TITLE_DIAGNOSTIC hwnd={:#x} gen={} doc={} title_mismatch=true",
                identity.hwnd,
                identity.generation,
                doc_name
            );
        }
    }
    None
}

#[cfg(windows)]
unsafe fn window_title(hwnd: isize) -> String {
    let mut title = [0u16; 1024];
    let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&title[..n])
}

/// Скрыть именно операторское окно PowerPoint. Это не Close: документ и
/// слайд-шоу остаются открытыми, следующие GoTo продолжают применяться.
pub fn hide_operator_slideshow(
    identity: OperatorWindowIdentity,
    doc_name: &str,
    current_generation: u64,
) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        if let Some(error) = operator_window_identity_error(&identity, current_generation, doc_name) {
            crate::jlog!(
                "[OperatorRuntime] OPERATOR_WINDOW_IDENTITY_REJECTED action=hide hwnd={:#x} gen={} reason={error}",
                identity.hwnd,
                identity.generation
            );
            return Err(error);
        }
        const SW_HIDE: i32 = 0;
        let _ = ShowWindow(identity.hwnd, SW_HIDE);
        crate::jlog!(
            "[OperatorRuntime] OPERATOR_WINDOW_HIDDEN hwnd={:#x} visible={}",
            identity.hwnd,
            IsWindowVisible(identity.hwnd) != 0
        );
        if IsWindowVisible(identity.hwnd) != 0 {
            return Err("окно осталось видимым после Hide".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (identity, doc_name, current_generation);
        Err("Hide операторского окна доступен только в Windows".into())
    }
}

/// Показать ранее скрытое окно PowerPoint без перезапуска показа.
/// `foreground` используется только для явного открытия/кнопки «Показать».
pub fn show_operator_slideshow(
    identity: OperatorWindowIdentity,
    doc_name: &str,
    foreground: bool,
    current_generation: u64,
) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        if let Some(error) = operator_window_identity_error(&identity, current_generation, doc_name) {
            crate::jlog!(
                "[OperatorRuntime] OPERATOR_WINDOW_IDENTITY_REJECTED action=show hwnd={:#x} gen={} reason={error}",
                identity.hwnd,
                identity.generation
            );
            return Err(error);
        }
        const SW_SHOW: i32 = 5;
        const SW_RESTORE: i32 = 9;
        const SW_SHOWNOACTIVATE: i32 = 4;
        let was_minimized = IsIconic(identity.hwnd) != 0;
        if foreground {
            crate::jlog!(
                "[OperatorRuntime] OPERATOR_FOREGROUND_REQUESTED hwnd={:#x} minimized={was_minimized} visible={}",
                identity.hwnd,
                IsWindowVisible(identity.hwnd) != 0
            );
        }
        let show_cmd = if foreground {
            if was_minimized {
                SW_RESTORE
            } else {
                SW_SHOW
            }
        } else {
            SW_SHOWNOACTIVATE
        };
        let _ = ShowWindow(identity.hwnd, show_cmd);
        let visible_after_show = IsWindowVisible(identity.hwnd) != 0;
        let mut set_foreground = None;
        let mut foreground_after = GetForegroundWindow();
        let mut retried = false;
        if foreground && visible_after_show {
            set_foreground = Some(SetForegroundWindow(identity.hwnd) != 0);
            foreground_after = GetForegroundWindow();
            if foreground_after != identity.hwnd {
                // Одна ограниченная попытка. Windows может запретить смену
                // foreground; системные ограничения агрессивно не обходим.
                retried = true;
                let _ = BringWindowToTop(identity.hwnd);
                let flags = 0x0001 | 0x0002 | 0x0010; // NOSIZE | NOMOVE | NOACTIVATE
                let _ = SetWindowPos(identity.hwnd, 0, 0, 0, 0, 0, flags);
                let _ = SetForegroundWindow(identity.hwnd);
                foreground_after = GetForegroundWindow();
            }
        }
        let foreground_confirmed = foreground_after == identity.hwnd;
        crate::jlog!(
            "[OperatorRuntime] OPERATOR_WINDOW_SHOWN hwnd={:#x} foreground_requested={foreground} set_foreground={set_foreground:?} actual_foreground={:#x} foreground_confirmed={foreground_confirmed} retried={retried} minimized={was_minimized} visible={visible_after_show}",
            identity.hwnd,
            foreground_after,
        );
        if foreground && !foreground_confirmed {
            crate::jlog!(
                "[OperatorRuntime] OPERATOR_FOREGROUND_DENIED hwnd={:#x} visible={visible_after_show} retried={retried} reason=windows_activation_policy",
                identity.hwnd
            );
        } else if foreground {
            crate::jlog!(
                "[OperatorRuntime] OPERATOR_FOREGROUND_CONFIRMED hwnd={:#x}",
                identity.hwnd
            );
        }
        if !visible_after_show {
            return Err("окно не стало видимым после Show".into());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (identity, doc_name, foreground, current_generation);
        Err("Show операторского окна доступен только в Windows".into())
    }
}


/// Заголовок окна сцены — по нему мост находит её, чтобы положить прямо под слайд-шоу.
pub const STAGE_TITLE: &str = "Presentator — сцена";

#[cfg(any(windows, test))]
fn unique_stage_window(pid: u32, windows: &[(isize, u32, String)]) -> isize {
    if pid == 0 { return 0; }
    let mut matching = windows.iter().filter(|(hwnd, owner, title)|
        *hwnd != 0 && *owner == pid && title == STAGE_TITLE
    );
    let first = matching.next().map_or(0, |window| window.0);
    if matching.next().is_some() { 0 } else { first }
}

/// Решение по относительному Z-order пары «сцена — окно показа». Показ
/// должен быть выше сцены, фон никогда не поднимается поверх показа.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ZOrderFix {
    None,
    RaiseShow,
    LowerStage,
}

fn z_order_fix(show_topmost: bool, stage_above_show: bool) -> ZOrderFix {
    if !show_topmost {
        ZOrderFix::RaiseShow
    } else if stage_above_show {
        ZOrderFix::LowerStage
    } else {
        ZOrderFix::None
    }
}

/// Итоговая проверка пары «фон — показ»: видимая сцена этого процесса не
/// должна оставаться выше PowerPoint. Невидимая/отсутствующая сцена не мешает.
fn confirm_zorder_pair(stage_relevant: bool, stage_above: bool) -> Result<(), &'static str> {
    if stage_relevant && stage_above {
        Err("фоновая сцена осталась выше окна показа")
    } else {
        Ok(())
    }
}

/// Класс и процесс окна показа должны принадлежать управляемому PowerPoint.
/// Проверка выполняется до ShowWindow/SetWindowPos, чтобы не показать чужое
/// или устаревшее окно.
fn slideshow_identity_ok(class: &str, owner_pid: u32, expected_pid: u32) -> Result<(), String> {
    if class != "screenClass" && class != "PPTFrameClass" {
        return Err(format!("неожиданный класс окна показа: {class}"));
    }
    if expected_pid != 0 && owner_pid != expected_pid {
        return Err(format!(
            "HWND окна показа принадлежит другому процессу ({owner_pid}, ожидался {expected_pid})"
        ));
    }
    Ok(())
}



/// Сцена участвует в проверке порядка, только если она существует, видима и
/// принадлежит этому процессу. Невидимая/чужая сцена не может перекрывать показ.
#[cfg(windows)]
fn stage_relevant(stage: isize) -> bool {
    if stage == 0 || unsafe { IsWindow(stage) } == 0 || unsafe { IsWindowVisible(stage) } == 0 {
        return false;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(stage, &mut pid) };
    pid == std::process::id()
}

/// `candidate` находится выше `target` в фактическом Z-order. Обход ограничен:
/// важен только порядок пары, а не все окна рабочего стола.
#[cfg(windows)]
unsafe fn window_above(target: isize, candidate: isize) -> bool {
    const GW_HWNDPREV: u32 = 3;
    if target == 0 || candidate == 0 || target == candidate {
        return false;
    }
    let mut current = GetWindow(target, GW_HWNDPREV);
    let mut guard = 0;
    while current != 0 && guard < 128 {
        if current == candidate {
            return true;
        }
        current = GetWindow(current, GW_HWNDPREV);
        guard += 1;
    }
    false
}

/// Удержать актуальное окно слайд-шоу поверх обычных окон. Проверяет
/// принадлежность процесса и класс окна, поэтому чужие PowerPoint-окна не
/// затрагиваются. `SetWindowPos` отправляется только при фактическом нарушении;
/// функция не активирует клавиатурный фокус.
pub fn hold_slideshow_topmost(hwnd: isize, pid: u32) -> bool {
    #[cfg(windows)]
    unsafe {
        if hwnd == 0 || IsWindow(hwnd) == 0 || IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner);
        if pid == 0 || owner != pid {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if class != "screenClass" && class != "PPTFrameClass" {
            return false;
        }
        // Пару «сцена — показ» держим по фактическому порядку окон, а не
        // только по WS_EX_TOPMOST: два TopMost-окна могут поменяться местами,
        // и тогда фон закроет готовую презентацию.
        let stage = own_stage_window();
        let stage_above = stage != 0 && window_above(hwnd, stage);
        let topmost = GetWindowLongW(hwnd, -20) & 0x8 != 0
            || presentator_visual_lab::is_active();
        match z_order_fix(topmost, stage_above) {
            ZOrderFix::None => {}
            ZOrderFix::RaiseShow => {
                // HWND_TOPMOST = -1; без изменения размера, позиции и активации.
                SetWindowPos(hwnd, -1, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010 | 0x0200);
                crate::jlog!(
                    "[AgentShow] STAGE_PAIR_ZORDER action=show_topmost hwnd={hwnd:#x} stage={stage:#x} stage_above={stage_above}"
                );
            }
            ZOrderFix::LowerStage => {
                // Сцену — непосредственно под показ; ShowWindow не трогаем.
                SetWindowPos(stage, hwnd, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
                crate::jlog!(
                    "[AgentShow] STAGE_PAIR_ZORDER action=stage_below_show hwnd={hwnd:#x} stage={stage:#x} stage_above={stage_above}"
                );
            }
        }
        true
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, pid);
        false
    }
}

/// Сцена «поверх всех окон» или обычное окно — напрямую через Windows. Команда уровня окна
/// через egui/winit после первого показа PowerPoint повторно не срабатывала, и следующее
/// слайд-шоу появлялось поверх фона ещё во время загрузки.
pub fn stage_topmost(on: bool) {
    #[cfg(windows)]
    unsafe {
        let stage = own_stage_window();
        // Уже в нужном состоянии — ничего не делаем (вызывается на каждой перерисовке сцены).
        let topmost = stage != 0 && GetWindowLongW(stage, -20) & 0x8 != 0; // GWL_EXSTYLE, WS_EX_TOPMOST
        if stage != 0 && topmost != on {
            // HWND_TOPMOST = -1, HWND_NOTOPMOST = -2; NOSIZE | NOMOVE | NOACTIVATE.
            SetWindowPos(stage, if on { -1 } else { -2 }, 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010);
        }
    }
    #[cfg(not(windows))]
    let _ = on;
}

/// Перехват Esc в слайд-шоу PowerPoint. Сам PowerPoint закрывает показ по одиночному Esc,
/// а у нас показ закрывается только кнопкой или двойным Esc. Поэтому, пока идёт наш показ
/// (`grab_esc(true)`) и на переднем плане окно слайд-шоу, Esc до PowerPoint не доходит,
/// а каждое нажатие передаётся в приложение.
///
/// Сделано «горячей клавишей» Windows (`RegisterHotKey`): она занята только пока слайд-шоу на
/// переднем плане (проверка раз в 50 мс), в остальное время Esc работает как обычно. До 18.10.2026
/// здесь был низкоуровневый перехват всей клавиатуры (`WH_KEYBOARD_LL`) — так делают и кейлоггеры,
/// антивирусы такое не любят.
#[cfg(windows)]
mod esc_hook {
    use super::NavAction;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};

    type Callback = Arc<dyn Fn() + Send + Sync>;
    type NavigationCallback = Arc<dyn Fn(NavAction) + Send + Sync>;
    static CALLBACK: OnceLock<Mutex<Option<Callback>>> = OnceLock::new();
    static NAVIGATION_CALLBACK: OnceLock<Mutex<Option<NavigationCallback>>> = OnceLock::new();
    static NAVIGATION_GRAB: AtomicBool = AtomicBool::new(false);
    static NAVIGATION_REGISTERED: AtomicU32 = AtomicU32::new(0);
    static STARTED: OnceLock<()> = OnceLock::new();
    static ESC_DOWN: AtomicBool = AtomicBool::new(false);
    pub static GRAB: AtomicBool = AtomicBool::new(false);
    /// HWND текущего показа PowerPoint (0 — показа нет). Нужен, чтобы не путать
    /// своё слайд-шоу с чужим окном PowerPoint и не перехватывать Esc в редакторе.
    static SHOW: AtomicIsize = AtomicIsize::new(0);
    /// Фокус в окне оператора: Esc там закрывает только это окно и не должен
    /// через глобальный перехват завершать локальный показ PowerPoint/видео.
    static OPERATOR_FOCUSED: AtomicBool = AtomicBool::new(false);

    const VK_ESCAPE: u32 = 0x1B;
    const GA_ROOT: u32 = 2;
    const MOD_NOREPEAT: u32 = 0x4000; // автоповтор зажатой клавиши — не новое нажатие
    const WM_HOTKEY: u32 = 0x0312;
    const PM_REMOVE: u32 = 1;
    const QS_ALLINPUT: u32 = 0x04FF;
    const HOTKEY_ID: i32 = 1;
    const NAVIGATION_HOTKEYS: [(i32, u32, NavAction); 4] = [
        (2, 0x27, NavAction::Next),     // Right
        (3, 0x25, NavAction::Previous), // Left
        (4, 0x22, NavAction::Next),     // PageDown
        (5, 0x21, NavAction::Previous), // PageUp
    ];
    const NAVIGATION_ALL: u32 = 0b1111;

    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt: [i32; 2],
        reserved: [u32; 4],
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: isize, id: i32, mods: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: isize, id: i32) -> i32;
        fn PeekMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32, remove: u32) -> i32;
        fn MsgWaitForMultipleObjects(count: u32, handles: *const isize, wait_all: i32, ms: u32, mask: u32) -> u32;
        fn GetForegroundWindow() -> isize;
        fn GetClassNameW(hwnd: isize, buf: *mut u16, len: i32) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn GetAsyncKeyState(vkey: i32) -> i16;
        fn GetAncestor(hwnd: isize, flags: u32) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLastError() -> u32;
    }

    /// Кому принадлежит передний план: нашему показу или постороннему окну.
    /// Полноэкранное слайд-шоу — класс `screenClass`, оконное — `PPTFrameClass`.
    /// Поэтому решаем по HWND текущего показа, а не по одному классу окна.
    fn esc_belongs_to_show(
        own_process: bool,
        show: isize,
        show_pid: u32,
        fg_owner: u32,
        fg_root: isize,
        fg_is_screen_class: bool,
        operator_focused: bool,
    ) -> bool {
        if operator_focused {
            return false;
        }
        if own_process {
            return true;
        }
        if show != 0 {
            return show_pid != 0 && fg_owner == show_pid && (fg_root == show || fg_root == 0);
        }
        // HWND показа ещё неизвестен (запуск): узнаём полноэкранное окно по классу.
        fg_is_screen_class
    }

    /// Переднее окно принадлежит текущему показу (в т.ч. его дочернему окну ввода).
    unsafe fn active_show_in_front() -> bool {
        let fg = GetForegroundWindow();
        if fg == 0 {
            return false;
        }
        let mut owner = 0u32;
        GetWindowThreadProcessId(fg, &mut owner);
        let show = SHOW.load(Ordering::SeqCst);
        let mut show_pid = 0u32;
        let root = if show != 0 {
            GetWindowThreadProcessId(show, &mut show_pid);
            GetAncestor(fg, GA_ROOT)
        } else {
            0
        };
        let mut buf = [0u16; 32];
        let n = GetClassNameW(fg, buf.as_mut_ptr(), buf.len() as i32);
        let screen_class =
            n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == "screenClass";
        esc_belongs_to_show(
            owner == std::process::id(),
            show,
            show_pid,
            owner,
            root,
            screen_class,
            OPERATOR_FOCUSED.load(Ordering::SeqCst),
        )
    }

    fn navigation_hotkey_is_current(
        grab: bool,
        registered_mask: u32,
        foreground_belongs_to_show: bool,
    ) -> bool {
        grab && registered_mask == NAVIGATION_ALL && foreground_belongs_to_show
    }

    fn navigation_belongs_to_show(
        show: isize,
        show_pid: u32,
        foreground: isize,
        foreground_pid: u32,
        foreground_root: isize,
    ) -> bool {
        show != 0
            && show_pid != 0
            && foreground_pid == show_pid
            && (foreground == show || foreground_root == show)
    }

    unsafe fn navigation_show_in_front() -> bool {
        let foreground = GetForegroundWindow();
        if foreground == 0 {
            return false;
        }
        let show = SHOW.load(Ordering::SeqCst);
        let mut foreground_pid = 0;
        let mut show_pid = 0;
        GetWindowThreadProcessId(foreground, &mut foreground_pid);
        GetWindowThreadProcessId(show, &mut show_pid);
        let foreground_root = GetAncestor(foreground, GA_ROOT);
        navigation_belongs_to_show(show, show_pid, foreground, foreground_pid, foreground_root)
    }

    pub fn set_show(hwnd: isize) {
        SHOW.store(hwnd, Ordering::SeqCst);
    }

    pub fn set_operator_focus(focused: bool) {
        OPERATOR_FOCUSED.store(focused, Ordering::SeqCst);
    }

    pub fn install_navigation(cb: NavigationCallback) {
        let slot = NAVIGATION_CALLBACK.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    pub fn grab_navigation(on: bool) {
        NAVIGATION_GRAB.store(on, Ordering::SeqCst);
    }

    pub fn navigation_foreground() -> bool {
        unsafe { navigation_show_in_front() }
    }

    pub fn navigation_ready() -> bool {
        NAVIGATION_GRAB.load(Ordering::SeqCst)
            && NAVIGATION_REGISTERED.load(Ordering::SeqCst) == NAVIGATION_ALL
    }

    pub fn install(cb: Callback) {
        let slot = CALLBACK.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(cb);
        if STARTED.set(()).is_err() {
            return; // поток уже запущен, новый callback просто заменил старый
        }
        // Горячая клавиша приходит сообщением в очередь потока, который её занял.
        std::thread::spawn(|| unsafe {
            let mut registered = false;
            let mut navigation_mask = 0u32;
            let mut navigation_partial = false;
            let mut navigation_error_mask = 0u32;
            let mut navigation_wait_logged = false;
            let mut navigation_previous_grab = false;
            let mut msg: Msg = std::mem::zeroed();
            loop {
                while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_HOTKEY && msg.wparam == HOTKEY_ID as usize {
                        let was_down = ESC_DOWN.swap(true, Ordering::SeqCst);
                        crate::jlog!("[PptEsc] WM_HOTKEY was_down={was_down}");
                        // Один физический keydown; автоповтор удерживаемой Esc
                        // не должен превращаться в двойное нажатие.
                        if !was_down {
                            let cb = CALLBACK
                                .get()
                                .and_then(|m| m.lock().unwrap_or_else(|e| e.into_inner()).clone());
                            if let Some(cb) = cb {
                                cb();
                            }
                        }
                    } else if msg.message == WM_HOTKEY && NAVIGATION_GRAB.load(Ordering::SeqCst) {
                        if let Some((_, _, action)) = NAVIGATION_HOTKEYS
                            .iter()
                            .find(|(id, _, _)| *id as usize == msg.wparam)
                        {
                            // PeekMessage может извлечь событие уже после Alt+Tab,
                            // revoke или потери одной из регистраций. Проверка при
                            // RegisterHotKey сама по себе не авторизует этот callback.
                            let current = navigation_hotkey_is_current(
                                true,
                                navigation_mask,
                                navigation_show_in_front(),
                            );
                            if current {
                                let cb = NAVIGATION_CALLBACK
                                    .get()
                                    .and_then(|m| m.lock().unwrap_or_else(|e| e.into_inner()).clone());
                                if let Some(cb) = cb {
                                    cb(*action);
                                }
                            } else {
                                crate::jlog!(
                                    "[PptChairmanInput] HOTKEY_REJECTED reason=stale_foreground_or_partial mask={navigation_mask}"
                                );
                            }
                        }
                    }
                }
                if (GetAsyncKeyState(VK_ESCAPE as i32) as u16 & 0x8000) == 0 {
                    ESC_DOWN.store(false, Ordering::SeqCst);
                }
                let grab = GRAB.load(Ordering::SeqCst);
                let want = grab && active_show_in_front();
                if want && !registered {
                    // Не удалось (Esc занят другой программой) — попробуем на следующем круге.
                    let ok = RegisterHotKey(0, HOTKEY_ID, MOD_NOREPEAT, VK_ESCAPE);
                    registered = ok != 0;
                    crate::jlog!(
                        "[PptEsc] RegisterHotKey ok={} error={}",
                        registered,
                        if registered { 0 } else { GetLastError() }
                    );
                } else if !want && registered {
                    let ok = UnregisterHotKey(0, HOTKEY_ID);
                    registered = false;
                    crate::jlog!("[PptEsc] UnregisterHotKey ok={} error={}", ok != 0, GetLastError());
                }
                let navigation_grab = NAVIGATION_GRAB.load(Ordering::SeqCst);
                let navigation_want = navigation_grab && navigation_show_in_front();
                if navigation_grab != navigation_previous_grab {
                    crate::jlog!(
                        "[PptChairmanInput] HOTKEY_CAPTURE grab={navigation_grab} active={navigation_want} registered={navigation_mask}"
                    );
                    navigation_previous_grab = navigation_grab;
                }
                if navigation_grab && !navigation_want && !navigation_wait_logged {
                    let foreground = GetForegroundWindow();
                    let show = SHOW.load(Ordering::SeqCst);
                    let mut foreground_pid = 0;
                    let mut show_pid = 0;
                    GetWindowThreadProcessId(foreground, &mut foreground_pid);
                    GetWindowThreadProcessId(show, &mut show_pid);
                    crate::jlog!(
                        "[PptChairmanInput] HOTKEY_WAIT foreground={foreground:#x} foreground_pid={foreground_pid} show={show:#x} show_pid={show_pid} root={:#x} registered={navigation_mask}",
                        GetAncestor(foreground, GA_ROOT)
                    );
                    navigation_wait_logged = true;
                } else if navigation_want || !navigation_grab {
                    navigation_wait_logged = false;
                }
                if !navigation_want {
                    navigation_partial = false;
                    navigation_error_mask = 0;
                }
                for (id, key, _) in NAVIGATION_HOTKEYS {
                    let bit = 1u32 << (id - 2);
                    if navigation_want && !navigation_partial && navigation_mask & bit == 0 {
                        if RegisterHotKey(0, id, MOD_NOREPEAT, key) != 0 {
                            navigation_mask |= bit;
                            navigation_error_mask &= !bit;
                        } else if navigation_error_mask & bit == 0 {
                            navigation_error_mask |= bit;
                            crate::jlog!(
                                "[PptChairmanInput] HOTKEY_REGISTER_FAILED id={id} key={key} error={} active={navigation_want}",
                                GetLastError()
                            );
                        }
                    } else if !navigation_want && navigation_mask & bit != 0 {
                        if UnregisterHotKey(0, id) != 0 {
                            navigation_mask &= !bit;
                        }
                    }
                }
                if navigation_want
                    && !navigation_partial
                    && navigation_mask != 0
                    && navigation_mask != NAVIGATION_ALL
                {
                    navigation_partial = true;
                    crate::jlog!(
                        "[PptChairmanInput] HOTKEY_PARTIAL_RELEASE mask={navigation_mask}; explicit input остаётся недоступен до observation fallback"
                    );
                    for (id, _, _) in NAVIGATION_HOTKEYS {
                        let bit = 1u32 << (id - 2);
                        if navigation_mask & bit != 0 && UnregisterHotKey(0, id) != 0 {
                            navigation_mask &= !bit;
                        }
                    }
                }
                if NAVIGATION_REGISTERED.swap(navigation_mask, Ordering::SeqCst) != navigation_mask {
                    crate::jlog!(
                        "[PptChairmanInput] HOTKEY_REGISTRATION mask={navigation_mask} grab={navigation_grab} active={navigation_want}"
                    );
                }
                // Ждём сообщения или следующей проверки: пока показа нет — реже.
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, if grab || navigation_grab { 50 } else { 250 }, QS_ALLINPUT);
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::{
            esc_belongs_to_show, navigation_belongs_to_show, navigation_hotkey_is_current,
            NAVIGATION_ALL,
        };
        use super::super::focus_is_confirmed;

        const SHOW: isize = 0x1000;
        const PPT_PID: u32 = 42;

        #[test]
        fn focus_confirmation_rejects_gti_error_and_missing_focus() {
            assert!(focus_is_confirmed(true, 0x20, 0x20, 0x20));
            assert!(!focus_is_confirmed(false, 0x20, 0x20, 0x20), "ошибка GetGUIThreadInfo — не успех");
            assert!(!focus_is_confirmed(true, 0, 0, 0x20), "нет hwndFocus — не успех");
            assert!(!focus_is_confirmed(true, 0x21, 0x21, 0x20), "фокус в другом окне");
            assert!(!focus_is_confirmed(true, 0x21, 0x21, 0), "нет целевого окна");
        }

        #[test]
        fn activation_request_must_match_bridge_and_host_generation() {
            use super::super::activation_request_is_current;
            assert!(activation_request_is_current(5, 5, 5));
            assert!(
                !activation_request_is_current(5, 5, 6),
                "Host уже переключился — запрос из очереди отклоняется"
            );
            assert!(!activation_request_is_current(5, 6, 6), "мост уже открыл новый показ");
            assert!(!activation_request_is_current(0, 0, 0));
        }

        #[test]
        fn hotkey_accepts_own_process_and_child_of_current_show() {
            // Передний план — окно Presentator (сцена).
            assert!(esc_belongs_to_show(true, 0, 0, 7, 0, false, false));
            // Полноэкранное слайд-шоу: корень совпадает с текущим показом.
            assert!(esc_belongs_to_show(false, SHOW, PPT_PID, PPT_PID, SHOW, true, false));
            // Оконный показ: foreground — дочернее окно, корень — окно показа.
            assert!(esc_belongs_to_show(false, SHOW, PPT_PID, PPT_PID, SHOW, false, false));
        }

        #[test]
        fn hotkey_rejects_editor_foreign_show_and_previous_generation() {
            // Окно редактора того же PowerPoint — Esc не перехватываем.
            assert!(!esc_belongs_to_show(false, SHOW, PPT_PID, PPT_PID, 0x2000, false, false));
            // Чужая презентация другого процесса.
            assert!(!esc_belongs_to_show(false, SHOW, PPT_PID, 99, SHOW, true, false));
            // Окно предыдущего показа (другой HWND) уже не наше.
            assert!(!esc_belongs_to_show(false, SHOW, PPT_PID, PPT_PID, 0x3000, true, false));
        }

        #[test]
        fn hotkey_without_known_show_falls_back_to_screen_class_only() {
            assert!(esc_belongs_to_show(false, 0, 0, 42, 0, true, false));
            assert!(!esc_belongs_to_show(false, 0, 0, 42, 0, false, false));
        }

        #[test]
        fn operator_escape_never_closes_local_show() {
            assert!(
                !esc_belongs_to_show(true, 0, 0, 7, 0, false, true),
                "Esc в окне оператора закрывает только окно"
            );
            assert!(!esc_belongs_to_show(false, SHOW, PPT_PID, PPT_PID, SHOW, true, true));
        }
        #[test]
        fn chairman_navigation_hotkey_requires_exact_managed_foreground_show() {
            assert!(navigation_belongs_to_show(SHOW, PPT_PID, SHOW, PPT_PID, SHOW));
            assert!(navigation_belongs_to_show(SHOW, PPT_PID, 0x2000, PPT_PID, SHOW));
            assert!(!navigation_belongs_to_show(0, 0, SHOW, PPT_PID, SHOW));
            assert!(!navigation_belongs_to_show(SHOW, PPT_PID, SHOW, 99, SHOW));
            assert!(!navigation_belongs_to_show(SHOW, PPT_PID, 0x2000, PPT_PID, 0x3000));
        }

        #[test]
        fn queued_hotkey_rechecks_focus_revoke_and_partial_registration() {
            assert!(navigation_hotkey_is_current(true, NAVIGATION_ALL, true));
            assert!(!navigation_hotkey_is_current(true, NAVIGATION_ALL, false));
            assert!(!navigation_hotkey_is_current(false, NAVIGATION_ALL, true));
            assert!(!navigation_hotkey_is_current(true, NAVIGATION_ALL - 1, true));
            assert!(!navigation_hotkey_is_current(true, 0, true));
        }
    }
}

/// Ставит перехват Esc (один раз за время работы программы); `on_esc` вызывается на каждое нажатие.
pub fn install_esc_hook(on_esc: impl Fn() + Send + Sync + 'static) {
    #[cfg(windows)]
    esc_hook::install(std::sync::Arc::new(on_esc));
    #[cfg(not(windows))]
    let _ = on_esc;
}

/// Включает и выключает перехват Esc: включён, пока идёт наш показ PowerPoint.
pub fn grab_esc(on: bool) {
    #[cfg(windows)]
    esc_hook::GRAB.store(on, std::sync::atomic::Ordering::SeqCst);
    #[cfg(not(windows))]
    let _ = on;
}

/// Включить явный Chairman input только для активного Native slideshow.
pub fn install_chairman_navigation_hook(
    on_navigation: impl Fn(NavAction) + Send + Sync + 'static,
) {
    #[cfg(windows)]
    esc_hook::install_navigation(std::sync::Arc::new(on_navigation));
    #[cfg(not(windows))]
    let _ = on_navigation;
}

pub fn grab_chairman_navigation(on: bool) {
    #[cfg(windows)]
    esc_hook::grab_navigation(on);
    #[cfg(not(windows))]
    let _ = on;
}

pub fn chairman_navigation_ready() -> bool {
    #[cfg(windows)]
    return esc_hook::navigation_ready();
    #[cfg(not(windows))]
    false
}

pub fn chairman_navigation_foreground() -> bool {
    #[cfg(windows)]
    return esc_hook::navigation_foreground();
    #[cfg(not(windows))]
    false
}

/// Запомнить HWND текущего слайд-шоу: по нему горячая клавиша отличает наш
/// показ (в т.ч. оконный `PPTFrameClass`) от чужой презентации и редактора.
pub fn set_show_hwnd(hwnd: isize) {
    #[cfg(windows)]
    esc_hook::set_show(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Esc в окне оператора не должен попадать в глобальный перехват локального
/// показа. Вызывается каждый кадр окна оператора по фактическому фокусу.
pub fn set_operator_focus(focused: bool) {
    #[cfg(windows)]
    esc_hook::set_operator_focus(focused);
    #[cfg(not(windows))]
    let _ = focused;
}

type Callback = Arc<dyn Fn(u64, PptEvent) + Send + Sync>;

/// Общее у `Host` и потока моста.
struct Ctx {
    on_event: Callback,
    /// С какого момента (мс от старта программы) ждём ответа PowerPoint; 0 — не ждём.
    waiting: Arc<AtomicU64>,
    /// Процесс PowerPoint — чтобы завершить его, если он завис.
    pid: Arc<AtomicU32>,
    /// Время создания процесса PowerPoint (FILETIME) для защиты от PID reuse.
    pid_created: Arc<AtomicU64>,
    /// Процесс запущен этой программой, а не был открыт пользователем заранее.
    pid_owned: Arc<AtomicBool>,
    /// Актуальное поколение показа: по нему мост проверяет запрос перед COM Activate,
    /// даже если Req::Open нового показа ещё не обработан.
    current: Arc<AtomicU64>,
    /// Документ предпросмотра освобождён (или его никогда не было).
    preview_released: Arc<AtomicBool>,
    /// Освобождение документов именно этого моста. Не зависят от `current`,
    /// который обнуляется при restart, и не переиспользуются новым мостом.
    local_show_released: Arc<AtomicBool>,
    local_preview_released: Arc<AtomicBool>,
    /// Поколение моста: старый поток не может менять флаги нового.
    bridge_token: u64,
    active_bridge: Arc<AtomicU64>,
    /// HWND именно управляемого SlideShowWindow. Поздний Reveal/Close не должен
    /// воздействовать на другое окно того же процесса PowerPoint.
    managed_hwnd: Arc<AtomicIsize>,
}

struct Worker {
    tx: SyncSender<Req>,
    /// Навигация и Close обходят очередь необязательного предпросмотра.
    priority_tx: SyncSender<Req>,
    /// Номер запуска потока — чтобы конец старого потока не путать с новым.
    epoch: u64,
    /// Закрывается, когда поток моста завершился (закрыл показ и, если можно, PowerPoint).
    done: Receiver<()>,
}

/// Мост к PowerPoint: один поток и один PowerPoint на всё время работы программы.
/// Открыть показ = открыть файл в уже запущенном PowerPoint (~0,2 с вместо ~1,5 с).
/// Переключение — закрыть файл и открыть другой в том же PowerPoint, без перезапуска.
///
/// Поток выполняет запросы по очереди, раз в 400 мс (пока идёт показ) спрашивает у PowerPoint
/// позицию и состояние видео на слайде, а в паузах сохраняет слайды картинками для превью — по
/// одному, поэтому запрос ждёт не дольше одного слайда. Отдельный поток или процесс для превью не
/// годится: PowerPoint отказывает второму клиенту («занят»), пока первый с ним работает.
pub struct Host {
    worker: Arc<Mutex<Option<Worker>>>,
    waiting: Arc<AtomicU64>,
    /// Номер текущего показа (0 — показа нет). События чужих показов отбрасываются в `App`.
    current: Arc<AtomicU64>,
    epoch: AtomicU64,
    on_event: Callback,
    /// Курсор в слайд-шоу виден при движении («Показать курсор»).
    cursor: AtomicBool,
    /// Активен операторский показ: его указатель всегда видим независимо от
    /// демонстрационной настройки Classic/Agent.
    operator_mode: Arc<AtomicBool>,
    pid: Arc<AtomicU32>,
    pid_created: Arc<AtomicU64>,
    pid_owned: Arc<AtomicBool>,
    preview_released: Arc<AtomicBool>,
    /// HWND управляемого SlideShowWindow, подтверждённый COM или однозначным
    /// Win32-поиском. Другие окна того же процесса не затрагиваются.
    managed_hwnd: Arc<AtomicIsize>,
    /// Поколение активного моста. Старый поток COM не имеет права менять
    /// общие флаги нового моста.
    active_bridge: Arc<AtomicU64>,
    /// Предыдущий мост, который ещё не подтвердил выход. Новый мост не
    /// запускается, пока этот приёмник не закроется.
    pending_exit: Mutex<Option<Receiver<()>>>,
    /// Понятная причина временной недоступности после неудачного restart.
    restart_blocked: Mutex<Option<String>>,
    #[cfg(test)]
    pub(crate) test_reveal_ok: AtomicBool,
    #[cfg(test)]
    pub(crate) test_next_checked_ok: AtomicBool,
    #[cfg(test)]
    pub(crate) test_native_action_ok: AtomicBool,
}

/// Состояние управляемого COM-документа. `Unknown` принципиально не считается
/// закрытием: при нём защита ресурсов и файл сохраняются.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DocumentState {
    Alive,
    Closed,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PostExitCloseAction {
    SkipClosed,
    CloseAlive,
    ReconcileUnknown,
}

fn post_exit_close_action(doc_after: DocumentState) -> PostExitCloseAction {
    match doc_after {
        DocumentState::Alive => PostExitCloseAction::CloseAlive,
        DocumentState::Closed => PostExitCloseAction::SkipClosed,
        DocumentState::Unknown => PostExitCloseAction::ReconcileUnknown,
    }
}

fn preferred_close_hwnd(com_hwnd: isize, managed_hwnd: isize) -> isize {
    if com_hwnd != 0 { com_hwnd } else { managed_hwnd }
}

fn slideshow_exit_allowed(state: SlideshowCloseState) -> bool {
    state != SlideshowCloseState::Reused
}

#[cfg(test)]
mod close_after_exit_tests {
    use super::*;

    #[test]
    fn r12_document_closed_by_exit_is_not_closed_again() {
        assert_eq!(post_exit_close_action(DocumentState::Closed), PostExitCloseAction::SkipClosed);
    }

    #[test]
    fn r13_document_alive_after_exit_is_closed_explicitly() {
        assert_eq!(post_exit_close_action(DocumentState::Alive), PostExitCloseAction::CloseAlive);
    }

    #[test]
    fn r14_unknown_document_is_reconciled_without_false_release() {
        assert_eq!(post_exit_close_action(DocumentState::Unknown), PostExitCloseAction::ReconcileUnknown);
        assert!(!poll_confirms_end(DocumentState::Unknown, ProcessState::Alive));
    }

    #[test]
    fn close_prefers_com_hwnd_then_confirmed_managed_hwnd() {
        assert_eq!(preferred_close_hwnd(0x20, 0x10), 0x20);
        assert_eq!(preferred_close_hwnd(0, 0x10), 0x10);
        assert_eq!(preferred_close_hwnd(0, 0), 0);
    }

    #[test]
    fn reused_slideshow_hwnd_is_not_sent_exit() {
        assert!(!slideshow_exit_allowed(SlideshowCloseState::Reused));
        assert!(slideshow_exit_allowed(SlideshowCloseState::Showing));
        assert!(slideshow_exit_allowed(SlideshowCloseState::Hidden));
        assert!(slideshow_exit_allowed(SlideshowCloseState::Gone));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(test)]
enum DocumentProbeError {
    Missing,
    Busy,
    Other,
}

/// Только подтверждённая потеря документа или процесса разрешает завершить
/// показ. Busy и Unknown сохраняют runtime и повторяются ограниченно.
fn poll_confirms_end(document: DocumentState, process: ProcessState) -> bool {
    document == DocumentState::Closed || process == ProcessState::Exited
}

#[cfg_attr(not(test), allow(dead_code))]
#[cfg(test)]
fn document_state_from_probe<T>(probe: Result<T, DocumentProbeError>) -> DocumentState {
    match probe {
        Ok(_) => DocumentState::Alive,
        Err(DocumentProbeError::Missing) => DocumentState::Closed,
        Err(DocumentProbeError::Busy | DocumentProbeError::Other) => DocumentState::Unknown,
    }
}

/// Busy и Unknown сильнее Missing: если хотя бы одно свойство временно
/// недоступно, документ нельзя объявлять закрытым.
fn document_state_from_flags(alive: bool, busy: bool, unknown: bool) -> DocumentState {
    if alive {
        DocumentState::Alive
    } else if busy || unknown {
        DocumentState::Unknown
    } else {
        DocumentState::Closed
    }
}

/// PowerPoint сообщает об исчезнувшем объекте через DISP_E_EXCEPTION с текстом,
/// а не отдельным стабильным HRESULT. Закрытием считаются только известные
/// формулировки; любая другая ошибка — неопределённое состояние.
fn missing_object_message(message: &str) -> bool {
    let m = message.to_lowercase();
    [
        "object does not exist",
        "does not exist",
        "object not found",
        "объект не существует",
        "не существует",
        "объект не найден",
    ]
    .iter()
    .any(|needle| m.contains(needle))
}

/// Поток может подтвердить завершение только когда оба принадлежащих ему
/// документа фактически освобождены. `current == 0` после restart не является
/// доказательством: документ мог остаться открытым в старом мосте.
fn end_guard_release_confirmed(show_released: bool, preview_released: bool) -> bool {
    show_released && preview_released
}

fn restart_may_kill(pid: u32, owned: bool, visible_user_documents: usize) -> bool {
    pid != 0 && owned && visible_user_documents == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProcessState {
    Alive,
    Exited,
    /// OpenProcess/GetExitCodeProcess не дали достоверного ответа (например,
    /// Access Denied). Это не завершение процесса.
    Unknown,
}

#[cfg(windows)]
fn process_creation_time(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut creation = Default::default();
        let mut exit = Default::default();
        let mut kernel = Default::default();
        let mut user = Default::default();
        let result = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).ok();
        let _ = CloseHandle(handle);
        result?;
        Some(((creation.dwHighDateTime as u64) << 32) | creation.dwLowDateTime as u64)
    }
}

#[cfg(not(windows))]
fn process_creation_time(_pid: u32) -> Option<u64> {
    None
}

/// Три состояния процесса. Ошибка доступа не превращается в «завершён».
/// Ожидаемое время создания защищает от повторного использования PID.
#[cfg(windows)]
fn process_state(pid: u32, expected_created: u64) -> ProcessState {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return ProcessState::Unknown;
    }
    unsafe {
        let handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(handle) => handle,
            Err(error) if error.code().0 == 0x8007_0057u32 as i32 => {
                // ERROR_INVALID_PARAMETER: процесса с таким PID нет.
                return ProcessState::Exited;
            }
            Err(_) => return ProcessState::Unknown,
        };
        let mut code = 0u32;
        let status = GetExitCodeProcess(handle, &mut code);
        let _ = CloseHandle(handle);
        if status.is_err() {
            return ProcessState::Unknown;
        }
        if code != 259 {
            return ProcessState::Exited;
        }
        if expected_created != 0 {
            match process_creation_time(pid) {
                Some(created) if created == expected_created => ProcessState::Alive,
                Some(_) => ProcessState::Exited,
                None => ProcessState::Unknown,
            }
        } else {
            ProcessState::Alive
        }
    }
}

#[cfg(not(windows))]
fn process_state(_pid: u32, _expected_created: u64) -> ProcessState {
    ProcessState::Unknown
}

#[cfg(windows)]
fn process_exit_code(pid: u32) -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut code = 0u32;
        let result = GetExitCodeProcess(handle, &mut code).is_ok() && code != 259;
        let _ = CloseHandle(handle);
        result.then_some(code)
    }
}

#[cfg(not(windows))]
fn process_exit_code(_pid: u32) -> Option<u32> {
    None
}

/// Итог ожидания старого моста. Закрытие канала/выход потока без сигнала
/// `Ok(())` не является подтверждением освобождения COM-документов.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestartExit {
    Confirmed,
    Unconfirmed,
    Running,
}

/// `PpSlideShowState`: 1 Running, 2 Paused, 3 BlackScreen, 4 WhiteScreen,
/// 5 Done. Нормальный показ — только Running/Paused.
fn slideshow_state_is_normal(state: i64) -> bool {
    matches!(state, 1 | 2)
}

fn restart_exit(result: Result<(), mpsc::RecvTimeoutError>) -> RestartExit {
    match result {
        Ok(()) => RestartExit::Confirmed,
        Err(mpsc::RecvTimeoutError::Disconnected) => RestartExit::Unconfirmed,
        Err(mpsc::RecvTimeoutError::Timeout) => RestartExit::Running,
    }
}

/// Объединить несколько подтверждений в одно. Сигнал отправляется только если
/// каждый канал прислал `Ok(())`; разрыв любого канала означает «не подтверждено»
/// и не должен выглядеть успешным завершением.
fn combine_confirmations(receivers: Vec<Receiver<()>>) -> Receiver<()> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("ppt-stop-wait".into())
        .spawn(move || {
            for done in receivers {
                match done.recv() {
                    Ok(()) => {}
                    Err(_) => return,
                }
            }
            let _ = tx.send(());
        });
    rx
}

/// Запись общего флага разрешена только активному поколению моста. Позднее
/// событие старого потока не должно подтверждать освобождение нового документа.
fn bridge_owns_flags(token: u64, active: u64) -> bool {
    token != 0 && token == active
}

/// Видимые окна редактора PowerPoint этого процесса. Скрытый документ
/// предпросмотра (`WithWindow=0`) и наше слайд-шоу сюда не входят.
#[cfg(windows)]
#[derive(Default)]
struct VisiblePowerPointDocuments {
    pid: u32,
    count: usize,
}

#[cfg(windows)]
fn visible_powerpoint_documents(pid: u32) -> usize {
    unsafe extern "system" fn count_window(hwnd: isize, data: isize) -> i32 {
        let state = unsafe { &mut *(data as *mut VisiblePowerPointDocuments) };
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        if owner == state.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut buf = [0u16; 32];
            let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if n > 0
                && String::from_utf16_lossy(&buf[..n as usize]) == "PPTFrameClass"
            {
                state.count = state.count.saturating_add(1);
            }
        }
        1
    }
    let mut state = VisiblePowerPointDocuments {
        pid,
        count: 0,
    };
    unsafe {
        EnumWindows(
            count_window,
            (&mut state as *mut VisiblePowerPointDocuments) as isize,
        );
    }
    state.count
}

#[cfg(not(windows))]
fn visible_powerpoint_documents(_pid: u32) -> usize {
    0
}

/// Скрыть служебные top-level окна PowerPoint, принадлежащие запущенному нами
/// процессу. Нужно оператору: пустая рамка/редактор после закрытия показа не
/// должна оставаться видимой подложкой. Показ (`exclude_hwnd`) не трогаем.
/// Чужой PowerPoint (`owned == false`) не затрагивается.
#[cfg(any(windows, test))]
fn is_auxiliary_frame_title(title: &str) -> bool {
    let lower = title.to_lowercase();
    if lower.is_empty() || lower == "powerpoint" || lower == "microsoft powerpoint" {
        return true;
    }
    false
}

#[cfg(windows)]
fn hide_owned_powerpoint_frames(pid: u32, owned: bool, exclude_hwnd: isize) -> usize {
    if !owned || pid == 0 {
        return 0;
    }
    struct Search {
        pid: u32,
        exclude: isize,
        hidden: usize,
    }
    unsafe extern "system" fn collect(hwnd: isize, data: isize) -> i32 {
        let search = &mut *(data as *mut Search);
        if hwnd == search.exclude || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        // Не скрывать родителя/владельца управляемого показа: COM в редких
        // версиях может вернуть дочерний screenClass.
        let mut ancestor = search.exclude;
        for _ in 0..16 {
            if ancestor == 0 {
                break;
            }
            if ancestor == hwnd {
                return 1;
            }
            ancestor = GetParent(ancestor);
        }
        let mut owner = 0u32;
        if GetWindowThreadProcessId(hwnd, &mut owner) == 0 || owner != search.pid {
            return 1;
        }
        let mut class = [0u16; 128];
        let class_len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if class_len <= 0
            || utf16_buffer_string(&class, class_len as usize) != "PPTFrameClass"
        {
            return 1;
        }
        let mut title = [0u16; 1024];
        let title_len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        let title = if title_len > 0 {
            utf16_buffer_string(&title, title_len as usize)
        } else {
            String::new()
        };
        // Скрываем только пустую/служебную рамку приложения. Окно с именем
        // документа (наш или пользовательский редактор) не трогаем.
        if !is_auxiliary_frame_title(&title) {
            crate::jlog!(
                "[PptRuntime] OPERATOR_PPT_AUXILIARY_WINDOW hwnd={hwnd:#x} pid={} action=skip reason=not_auxiliary title={title:?}",
                search.pid
            );
            return 1;
        }
        if ShowWindow(hwnd, 0) != 0 || IsWindowVisible(hwnd) == 0 {
            search.hidden += 1;
            crate::jlog!(
                "[PptRuntime] OPERATOR_PPT_AUXILIARY_WINDOW hwnd={hwnd:#x} pid={} action=hide",
                search.pid
            );
        }
        1
    }
    let mut search = Search {
        pid,
        exclude: exclude_hwnd,
        hidden: 0,
    };
    unsafe {
        let _ = EnumWindows(collect, (&mut search as *mut Search) as isize);
    }
    search.hidden
}

#[cfg(not(windows))]
fn hide_owned_powerpoint_frames(_pid: u32, _owned: bool, _exclude_hwnd: isize) -> usize {
    0
}

/// Закрытие предпросмотра подтверждает только запрос своего поколения.
/// Если документ уже отсутствует, подтверждение допустимо: закрывать нечего.
fn preview_close_matches_request(request_gen: u64, doc_gen: u64, has_doc: bool) -> bool {
    !has_doc || request_gen == doc_gen
}

/// Сравнение путей PowerPoint без учёта регистра и `\\?\`-префикса.
/// Предпросмотр может заимствовать активный COM-документ только если запрошен
/// тот же материал. Имя файла и число слайдов сами по себе не доказательство.
#[cfg(any(windows, test))]
/// Фактический PointerType: 4 — видимый указатель, 3 — всегда скрыт.
/// Операторское окно всегда использует видимый указатель и не наследует
/// демонстрационную настройку Classic/Agent.
fn cursor_pointer_type(operator_mode: bool, configured_visible: bool) -> i32 {
    if operator_mode || configured_visible { 4 } else { 3 }
}

fn preview_can_borrow_active(active_sha256: Option<&str>, requested_sha256: &str) -> bool {    // Путь оригинала и проверенной временной копии может различаться. Общая
    // идентичность содержимого — подтверждённый SHA-256, а не имя файла.
    // Без SHA-256 заимствование запрещено: путь сам по себе не доказывает,
    // что открыт именно запрошенный материал.
    !requested_sha256.is_empty()
        && active_sha256.is_some_and(|active| {
            active.len() == requested_sha256.len()
                && active.eq_ignore_ascii_case(requested_sha256)
        })
}

fn same_presentation_path(left: &str, right: &Path) -> bool {
    let normalize = |path: &Path| -> String {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        canonical
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .to_lowercase()
    };
    normalize(Path::new(left)) == normalize(right)
}

/// Проверка геометрии окна относительно целевого монитора. Чистая функция для
/// детерминированных тестов неудачного размещения.
pub fn placement_matches(
    window: (i32, i32, i32, i32),
    target: (i32, i32, i32, i32),
    tolerance: i32,
) -> bool {
    let (wx, wy, ww, wh) = window;
    let (tx, ty, tw, th) = target;
    (wx - tx).abs() <= tolerance
        && (wy - ty).abs() <= tolerance
        && (ww - tw).abs() <= tolerance
        && (wh - th).abs() <= tolerance
}

#[cfg(windows)]
fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    let mut r = [0i32; 4];
    if unsafe { GetWindowRect(hwnd, r.as_mut_ptr()) } == 0 {
        return None;
    }
    Some((r[0], r[1], r[2] - r[0], r[3] - r[1]))
}

#[cfg(windows)]
fn confirm_slideshow_window(
    hwnd: isize,
    expected_pid: u32,
    target: Option<(i32, i32, i32, i32)>,
) -> Result<(), String> {
    unsafe {
        if hwnd == 0 || IsWindow(hwnd) == 0 {
            return Err("HWND окна показа недействителен".into());
        }
        if IsWindowVisible(hwnd) == 0 {
            return Err("окно показа невидимо".into());
        }
        if IsIconic(hwnd) != 0 {
            return Err("окно показа свёрнуто".into());
        }
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, &mut owner);
        let mut class = [0u16; 128];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        slideshow_identity_ok(&class, owner, expected_pid)?;
        if let Some(target) = target {
            let rect = window_rect(hwnd).ok_or_else(|| "не удалось прочитать прямоугольник окна показа".to_string())?;
            if !placement_matches(rect, target, 4) {
                return Err(format!(
                    "окно показа не совпало с целевым монитором: {rect:?} вместо {target:?}"
                ));
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
fn confirm_slideshow_window(
    _hwnd: isize,
    _expected_pid: u32,
    _target: Option<(i32, i32, i32, i32)>,
) -> Result<(), String> {
    Err("подтверждение окна показа доступно только в Windows".into())
}

#[cfg(test)]
mod placement_tests {
    use super::placement_matches;

    #[test]
    fn last_slide_next_decision_keeps_exit_guard_and_temporary_zero() {
        use super::{next_step_decision, NextStepDecision};
        assert_eq!(
            next_step_decision(false, Some(0), Some(0), 0),
            NextStepDecision::Execute,
            "обычный слайд не ограничен"
        );
        assert_eq!(
            next_step_decision(true, Some(0), Some(1), 0),
            NextStepDecision::Execute,
            "незавершённая известная анимация"
        );
        assert_eq!(
            next_step_decision(true, Some(0), Some(0), 2),
            NextStepDecision::Execute,
            "временный ноль при известных ожидаемых шагах"
        );
        assert_eq!(
            next_step_decision(true, None, None, 2),
            NextStepDecision::Execute,
            "неизвестный ClickCount при ожидаемых шагах"
        );
        assert_eq!(
            next_step_decision(true, Some(0), Some(0), 0),
            NextStepDecision::Hold,
            "последний слайд без подтверждённых анимаций не закрывается"
        );
        assert_eq!(
            next_step_decision(true, Some(1), Some(1), 2),
            NextStepDecision::Hold,
            "завершённые анимации последнего слайда"
        );
        assert_eq!(
            next_step_decision(true, Some(2), Some(2), 2),
            NextStepDecision::Hold,
            "повторный Next после завершения"
        );
        assert_eq!(
            next_step_decision(true, Some(2), Some(1), 2),
            NextStepDecision::Hold,
            "недостоверное состояние не разрешает выход"
        );
    }

    #[test]
    fn animation_metadata_requires_complete_classification_for_steps() {
        use super::PptAnimationMetadata;
        let complete = PptAnimationMetadata {
            slide: 1,
            main_sequence_count: Some(0),
            on_page_click: Some(0),
            classification_complete: true,
            ..Default::default()
        };
        assert_eq!(complete.estimated_navigation_steps(), Some(0));
        let partial = PptAnimationMetadata {
            slide: 1,
            main_sequence_count: Some(3),
            effects_total: 3,
            effects_read: 1,
            effects_unread: 2,
            classification_complete: false,
            on_page_click: Some(1),
            ..Default::default()
        };
        assert_eq!(partial.estimated_navigation_steps(), None);
        let automatic = PptAnimationMetadata {
            slide: 1,
            main_sequence_count: Some(4),
            on_page_click: Some(1),
            with_previous: Some(2),
            after_previous: Some(1),
            shape_click: Some(4),
            classification_complete: true,
            effects_total: 4,
            effects_read: 4,
            ..Default::default()
        };
        assert_eq!(
            automatic.estimated_navigation_steps(),
            Some(1),
            "With/After Previous и триггеры фигур не добавляют шагов Next"
        );
        let interactive = PptAnimationMetadata {
            slide: 1,
            main_sequence_count: Some(0),
            on_page_click: Some(0),
            interactive_sequence_count: Some(3),
            classification_complete: true,
            ..Default::default()
        };
        assert_eq!(interactive.estimated_navigation_steps(), Some(0));
    }

    #[test]
    fn reveal_restores_hidden_native_window() {
        use super::reveal_needs_show;
        assert!(reveal_needs_show(false), "скрытое окно должно быть показано");
        assert!(!reveal_needs_show(true), "видимое окно не трогаем лишний раз");
    }

    #[test]
    fn reveal_accepts_only_current_generation_and_managed_window() {
        use super::{reveal_generation_matches, slideshow_identity_ok};
        assert!(reveal_generation_matches(7, 7));
        assert!(reveal_generation_matches(7, 0), "вызов без поколения сохраняет совместимость");
        assert!(!reveal_generation_matches(7, 6), "устаревшее поколение");
        assert!(!reveal_generation_matches(0, 7), "показ уже закрыт или мост перезапущен");
        assert!(slideshow_identity_ok("screenClass", 42, 42).is_ok());
        assert!(slideshow_identity_ok("PPTFrameClass", 42, 42).is_ok());
        assert!(slideshow_identity_ok("screenClass", 42, 0).is_ok(), "PID неизвестен — проверяем класс");
        assert!(slideshow_identity_ok("screenClass", 7, 42).is_err(), "чужой процесс");
        assert!(slideshow_identity_ok("NotPowerPoint", 42, 42).is_err(), "чужой класс");
    }

    #[test]
    fn z_order_fixes_only_actual_inversion() {
        use super::{confirm_zorder_pair, z_order_fix, ZOrderFix};
        assert_eq!(z_order_fix(true, false), ZOrderFix::None);
        assert_eq!(z_order_fix(true, true), ZOrderFix::LowerStage);
        assert_eq!(z_order_fix(false, false), ZOrderFix::RaiseShow);
        assert_eq!(z_order_fix(false, true), ZOrderFix::RaiseShow, "поднятие показа важнее");
        assert!(confirm_zorder_pair(false, true).is_ok(), "невидимая сцена не мешает");
        assert!(confirm_zorder_pair(false, false).is_ok());
        assert!(confirm_zorder_pair(true, false).is_ok());
        assert!(
            confirm_zorder_pair(true, true).is_err(),
            "видимая сцена выше показа не подтверждает Shown"
        );
    }

    #[test]
    fn placement_requires_matching_monitor_geometry() {
        let target = (1920, 0, 1920, 1080);
        assert!(placement_matches((1921, 1, 1919, 1079), target, 4));
        assert!(!placement_matches((0, 0, 1920, 1080), target, 4), "окно на другом мониторе");
        assert!(!placement_matches((1920, 0, 1280, 720), target, 4), "неверный размер окна");
    }

    #[cfg(windows)]
    #[test]
    fn invalid_slideshow_hwnd_is_not_confirmed() {
        let error = super::confirm_slideshow_window(0, 0, None).unwrap_err();
        assert!(error.contains("HWND"));
        let error = super::confirm_slideshow_window(0x7fff_ffff, 0, None).unwrap_err();
        assert!(error.contains("HWND"));
    }

    #[test]
    fn document_probe_separates_alive_closed_and_unknown() {
        use super::{document_state_from_probe, DocumentProbeError, DocumentState};
        assert_eq!(document_state_from_probe(Ok(())), DocumentState::Alive);
        assert_eq!(document_state_from_probe::<()>(Err(DocumentProbeError::Missing)), DocumentState::Closed);
        assert_eq!(document_state_from_probe::<()>(Err(DocumentProbeError::Busy)), DocumentState::Unknown);
        assert_eq!(document_state_from_probe::<()>(Err(DocumentProbeError::Other)), DocumentState::Unknown);
    }

    #[test]
    fn busy_document_properties_are_unknown_not_closed() {
        use super::{document_state_from_flags, DocumentState};
        assert_eq!(
            document_state_from_flags(false, true, false),
            DocumentState::Unknown,
            "Busy Name/FullName не доказывает закрытие"
        );
        assert_eq!(document_state_from_flags(false, false, true), DocumentState::Unknown);
        assert_eq!(document_state_from_flags(true, true, true), DocumentState::Alive);
        assert_eq!(document_state_from_flags(false, false, false), DocumentState::Closed);
    }

    #[test]
    fn only_confirmed_document_or_process_loss_ends_poll_runtime() {
        use super::{poll_confirms_end, DocumentState, ProcessState};
        assert!(poll_confirms_end(DocumentState::Closed, ProcessState::Alive));
        assert!(poll_confirms_end(DocumentState::Unknown, ProcessState::Exited));
        assert!(!poll_confirms_end(DocumentState::Unknown, ProcessState::Alive));
        assert!(!poll_confirms_end(DocumentState::Alive, ProcessState::Alive));
        assert!(
            !poll_confirms_end(DocumentState::Unknown, ProcessState::Unknown),
            "неизвестное состояние процесса не доказывает завершение"
        );
    }

    #[test]
    fn only_known_missing_object_messages_mean_closed() {
        use super::missing_object_message;
        assert!(missing_object_message("Object does not exist"));
        assert!(missing_object_message("Presentation.Close: Object does not exist"));
        assert!(missing_object_message("Объект не существует"));
        assert!(!missing_object_message("Call was rejected by callee"));
        assert!(!missing_object_message(""));
        assert!(!missing_object_message("The remote procedure call failed"));
    }

    #[test]
    fn slideshow_state_black_white_and_done_are_not_normal_display() {
        use super::slideshow_state_is_normal;
        assert!(slideshow_state_is_normal(1)); // Running
        assert!(slideshow_state_is_normal(2)); // Paused
        assert!(!slideshow_state_is_normal(3)); // BlackScreen
        assert!(!slideshow_state_is_normal(4)); // WhiteScreen
        assert!(!slideshow_state_is_normal(5)); // Done
        assert!(!slideshow_state_is_normal(0));
    }

    #[test]
    fn shutdown_barrier_requires_both_documents_released() {
        use super::end_guard_release_confirmed;
        assert!(end_guard_release_confirmed(true, true));
        assert!(
            !end_guard_release_confirmed(false, true),
            "открытый документ показа не подтверждает завершение"
        );
        assert!(
            !end_guard_release_confirmed(true, false),
            "открытый документ предпросмотра не подтверждает завершение"
        );
        assert!(
            !end_guard_release_confirmed(false, false),
            "ни один документ не освобождён"
        );
    }

    #[test]
    fn preview_release_requires_its_own_generation() {
        use super::preview_close_matches_request;
        assert!(preview_close_matches_request(7, 7, true));
        assert!(!preview_close_matches_request(7, 8, true), "A не подтверждает закрытие B");
        assert!(preview_close_matches_request(7, 8, false), "закрывать нечего — подтверждение допустимо");
    }

    #[test]
    fn preview_release_flag_starts_confirmed_and_paths_compare_case_insensitively() {
        use super::{same_presentation_path, Host};
        use std::sync::atomic::Ordering;
        let host = Host::new(|_, _| {});
        assert!(host.preview_release_flag().load(Ordering::SeqCst));
        assert!(same_presentation_path(r"C:\Data\Deck.PPTX", std::path::Path::new(r"c:\data\deck.pptx")));
        assert!(!same_presentation_path(r"C:\Data\Other.pptx", std::path::Path::new(r"c:\data\deck.pptx")));
    }

    #[test]
    fn stale_bridge_cannot_change_new_bridge_flags() {
        use super::bridge_owns_flags;
        assert!(bridge_owns_flags(2, 2), "активный мост обновляет флаги");
        assert!(!bridge_owns_flags(1, 2), "позднее событие A не подтверждает B");
        assert!(!bridge_owns_flags(0, 0), "нулевое поколение не является мостом");
    }

    #[test]
    fn restart_exit_distinguishes_release_from_channel_close() {
        use super::{restart_exit, RestartExit};
        use std::sync::mpsc;
        assert_eq!(restart_exit(Ok(())), RestartExit::Confirmed);
        assert_eq!(
            restart_exit(Err(mpsc::RecvTimeoutError::Disconnected)),
            RestartExit::Unconfirmed,
            "закрытие канала не подтверждает освобождение COM"
        );
        assert_eq!(
            restart_exit(Err(mpsc::RecvTimeoutError::Timeout)),
            RestartExit::Running
        );
    }

    #[test]
    fn stop_async_includes_pending_exit_and_requires_ok() {
        use super::Host;
        use std::sync::mpsc;
        use std::sync::mpsc::TryRecvError;
        let host = Host::new(|_, _| {});
        let (tx, rx) = mpsc::channel::<()>();
        *host.pending_exit.lock().unwrap() = Some(rx);
        let done = host
            .stop_async()
            .expect("pending_exit должен попасть в ожидание");
        assert!(matches!(done.try_recv(), Err(TryRecvError::Empty)));
        drop(tx);
        assert!(
            matches!(done.try_recv(), Err(TryRecvError::Disconnected)),
            "выход без Ok не выглядит подтверждённым"
        );
    }

    #[test]
    fn stop_async_waits_for_worker_and_pending_confirmation() {
        use super::{Host, Worker};
        use std::sync::mpsc;
        use std::sync::mpsc::TryRecvError;
        use std::time::Duration;
        let host = Host::new(|_, _| {});
        let (worker_tx, _worker_rx) = mpsc::sync_channel(64);
        let (worker_priority_tx, _worker_priority_rx) = mpsc::sync_channel(32);
        let (worker_done_tx, worker_done_rx) = mpsc::channel();
        *host.worker.lock().unwrap() = Some(Worker {
            tx: worker_tx,
            priority_tx: worker_priority_tx,
            epoch: 1,
            done: worker_done_rx,
        });
        let (pending_tx, pending_rx) = mpsc::channel();
        *host.pending_exit.lock().unwrap() = Some(pending_rx);
        let done = host.stop_async().expect("оба моста должны ждаться");
        assert!(matches!(done.try_recv(), Err(TryRecvError::Empty)));
        worker_done_tx.send(()).unwrap();
        assert!(
            matches!(done.try_recv(), Err(TryRecvError::Empty)),
            "одного подтверждения недостаточно"
        );
        pending_tx.send(()).unwrap();
        assert_eq!(done.recv_timeout(Duration::from_millis(100)), Ok(()));
    }

    #[test]
    fn unconfirmed_restart_keeps_new_bridge_blocked() {
        use super::Host;
        use std::sync::mpsc;
        let host = Host::new(|_, _| {});
        let (tx, rx) = mpsc::channel::<()>();
        *host.pending_exit.lock().unwrap() = Some(rx);
        drop(tx);
        let error = host.ensure().expect_err("неподтверждённое освобождение блокирует мост");
        assert!(error.contains("без подтверждения"), "{error}");
        assert!(host
            .restart_blocked
            .lock()
            .unwrap()
            .as_deref()
            .is_some_and(|reason| reason.contains("без подтверждения")));
        *host.pending_exit.lock().unwrap() = None;
        *host.restart_blocked.lock().unwrap() = None;
    }

    #[test]
    fn new_bridge_is_blocked_while_previous_thread_is_alive() {
        use super::Host;
        let host = Host::new(|_, _| {});
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        *host.pending_exit.lock().unwrap() = Some(rx);
        let error = host.ensure().expect_err("новый мост при живом старом запрещён");
        assert!(error.contains("ещё завершается"), "{error}");
        // Убираем искусственный приёмник, чтобы не влиять на последующие тесты.
        let _ = host.pending_exit.lock().unwrap().take();
        drop(tx);
    }

    #[test]
    fn restart_reason_keeps_preview_unavailable_until_acknowledged() {
        use super::Host;
        let host = Host::new(|_, _| {});
        *host.restart_blocked.lock().unwrap() =
            Some("предыдущий мост PowerPoint не завершился".into());
        let error = host.ensure().expect_err("причина блокировки должна быть видимой");
        assert!(error.contains("не завершился"), "{error}");
        *host.restart_blocked.lock().unwrap() = None;
    }

    #[test]
    fn restart_does_not_confirm_preview_release_and_never_kills_foreign_process() {
        use super::{restart_may_kill, Host};
        use std::sync::atomic::Ordering;
        assert!(!restart_may_kill(123, false, 0), "чужой процесс не завершается");
        assert!(restart_may_kill(123, true, 0));
        assert!(!restart_may_kill(0, true, 0));
        assert!(
            !restart_may_kill(123, true, 1),
            "видимый пользовательский документ защищает процесс"
        );
        let host = Host::new(|_, _| {});
        host.preview_released.store(false, Ordering::SeqCst);
        host.pid.store(0xFFFF_FFF0, Ordering::SeqCst);
        host.pid_owned.store(false, Ordering::SeqCst);
        host.restart();
        assert_eq!(host.pid.load(Ordering::SeqCst), 0);
        assert!(
            !host.preview_release_flag().load(Ordering::SeqCst),
            "restart не подтверждает освобождение предпросмотра"
        );
    }
}

impl Host {
    pub fn new(on_event: impl Fn(u64, PptEvent) + Send + Sync + 'static) -> Host {
        let current = Arc::new(AtomicU64::new(0));
        let current_events = current.clone();
        let user = Arc::new(on_event);
        let on_event: Callback = Arc::new(move |gen, event| {
            // `Ended` ещё не означает подтверждённое освобождение документа:
            // Agent запросит подтверждённое закрытие, а поколение сбросится
            // только по фактическому `Closed`.
            if matches!(event, PptEvent::Closed) {
                let _ = current_events.compare_exchange(gen, 0, Ordering::SeqCst, Ordering::SeqCst);
            }
            user(gen, event);
        });
        Host {
            worker: Arc::new(Mutex::new(None)),
            waiting: Arc::new(AtomicU64::new(0)),
            current,
            epoch: AtomicU64::new(0),
            on_event,
            cursor: AtomicBool::new(false),
            operator_mode: Arc::new(AtomicBool::new(false)),
            pid: Arc::new(AtomicU32::new(0)),
            pid_created: Arc::new(AtomicU64::new(0)),
            pid_owned: Arc::new(AtomicBool::new(false)),
            preview_released: Arc::new(AtomicBool::new(true)),
            managed_hwnd: Arc::new(AtomicIsize::new(0)),
            active_bridge: Arc::new(AtomicU64::new(0)),
            pending_exit: Mutex::new(None),
            restart_blocked: Mutex::new(None),
            #[cfg(test)]
            test_reveal_ok: AtomicBool::new(false),
            #[cfg(test)]
            test_next_checked_ok: AtomicBool::new(false),
            #[cfg(test)]
            test_native_action_ok: AtomicBool::new(false),
        }
    }

    /// PID процесса PowerPoint, которым управляет мост (0 — ещё неизвестен).
    pub fn powerpoint_pid(&self) -> u32 {
        self.pid.load(Ordering::SeqCst)
    }

    /// Ноль только после подтверждённого Closed, а не после команды закрытия из GUI.
    #[cfg(test)]
    pub fn current_generation(&self) -> u64 {
        self.current.load(Ordering::SeqCst)
    }

    /// Подтверждённый HWND управляемого SlideShowWindow (0 — неизвестен).
    pub fn managed_hwnd(&self) -> isize {
        self.managed_hwnd.load(Ordering::SeqCst)
    }

    /// Запустить мост (и с ним PowerPoint) заранее, чтобы первый показ открылся быстрее.
    pub fn prewarm(&self) {
        let _ = self.ensure();
    }

    fn ensure(&self) -> Result<(), String> {
        let mut g = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some() {
            return Ok(());
        }
        // Не запускаем новый мост, пока старый поток COM не завершился.
        {
            let mut pending = self.pending_exit.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(done) = pending.as_ref() {
                match done.try_recv() {
                    Ok(()) => {
                        *pending = None;
                        *self.restart_blocked.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        return Err(
                            "предыдущий мост PowerPoint ещё завершается; новый мост не запускается"
                                .into(),
                        );
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        // Поток закончился, но освобождение COM не подтверждено.
                        // Новый мост не запускаем: это могло бы открыть второй
                        // документ поверх неосвобождённого.
                        *pending = None;
                        let reason = "предыдущий мост PowerPoint завершился без подтверждения освобождения COM; предпросмотр временно недоступен";
                        *self
                            .restart_blocked
                            .lock()
                            .unwrap_or_else(|e| e.into_inner()) = Some(reason.into());
                        return Err(reason.into());
                    }
                }
            }
        }
        if let Some(reason) = self
            .restart_blocked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(reason);
        }
        let (tx, rx) = mpsc::sync_channel(64);
        let (priority_tx, priority_rx) = mpsc::sync_channel(32);
        let (done_tx, done) = mpsc::sync_channel::<()>(1);
        let epoch = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        self.active_bridge.store(epoch, Ordering::SeqCst);
        let local_show_released = Arc::new(AtomicBool::new(true));
        let local_preview_released = Arc::new(AtomicBool::new(true));
        let ctx = Ctx {
            on_event: self.on_event.clone(),
            waiting: self.waiting.clone(),
            pid: self.pid.clone(),
            pid_created: self.pid_created.clone(),
            pid_owned: self.pid_owned.clone(),
            current: self.current.clone(),
            preview_released: self.preview_released.clone(),
            local_show_released: local_show_released.clone(),
            local_preview_released: local_preview_released.clone(),
            bridge_token: epoch,
            active_bridge: self.active_bridge.clone(),
            managed_hwnd: self.managed_hwnd.clone(),
        };
        let guard = EndGuard {
            _done: done_tx,
            epoch,
            worker: Arc::downgrade(&self.worker),
            current: self.current.clone(),
            show_released: local_show_released,
            preview_released: local_preview_released,
            on_event: self.on_event.clone(),
        };
        std::thread::Builder::new()
            .name("powerpoint".into())
            .spawn(move || {
                let _guard = guard;
                bridge::run(rx, priority_rx, ctx);
            })
            .map_err(|e| format!("не удалось запустить мост к PowerPoint: {e}"))?;
        *g = Some(Worker {
            tx,
            priority_tx,
            epoch,
            done,
        });
        Ok(())
    }

    fn post(&self, req: Req) {
        let generation = self.current.load(Ordering::SeqCst);
        let failure = match &req {
            Req::Cursor(_) | Req::MediaPoll => None,
            Req::Zoom(_, _, _) => Some(PptEvent::ZoomFailed(
                "очередь команд PowerPoint заполнена или остановлена".into(),
            )),
            _ => Some(PptEvent::Error(
                "команда PowerPoint не принята: очередь заполнена или остановлена".into(),
            )),
        };
        let result = {
            let worker = self.worker.lock().unwrap_or_else(|e| e.into_inner());
            match worker.as_ref() {
                Some(worker) => worker.tx.try_send(req).map_err(|error| error.to_string()),
                None => Err("мост PowerPoint не запущен".into()),
            }
        };
        if let Err(error) = result {
            presentator_diagnostics::jlog_critical!(
                "[PowerPoint] NORMAL_QUEUE_REJECTED generation={generation} reason={error}"
            );
            if let Some(event) = failure {
                (self.on_event)(generation, event);
            }
        }
    }

    /// Отправка, успех которой важен: нет потока/канала — это ошибка, а не «запрос ушёл».
    fn post_checked(&self, req: Req) -> Result<(), String> {
        let g = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        let Some(w) = g.as_ref() else {
            return Err("мост PowerPoint не запущен".into());
        };
        w.tx.try_send(req).map_err(|_| "поток PowerPoint недоступен".to_string())
    }

    fn post_close(&self, request: CloseRequest) {
        let result = {
            let worker = self.worker.lock().unwrap_or_else(|e| e.into_inner());
            match worker.as_ref() {
                Some(worker) => worker
                    .priority_tx
                    .try_send(Req::Close(request))
                    .map_err(|error| error.to_string()),
                None => Err("мост PowerPoint не запущен".into()),
            }
        };
        if let Err(error) = result {
            let generation = request.generation;
            presentator_diagnostics::jlog_critical!(
                "[PowerPoint] CLOSE_REJECTED generation={generation} reason={error}"
            );
            (self.on_event)(
                generation,
                PptEvent::CloseFailed(format!("PowerPoint Close не принят: {error}")),
            );
        }
    }

    fn post_priority_checked(&self, req: Req) -> Result<(), String> {
        let g = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        let Some(w) = g.as_ref() else {
            return Err("мост PowerPoint не запущен".into());
        };
        w.priority_tx
            .try_send(req)
            .map_err(|_| "поток PowerPoint недоступен".to_string())
    }

    /// Открыть презентацию и запустить показ. Прежний показ (если был) мост закроет сам.
    /// `monitor` — системное имя монитора для показа (пусто — как настроено в PowerPoint).
    /// `slides` — папка, куда во время показа сохранить слайды картинками шириной `width` (превью).
    pub fn open(&self, sid: u64, src: &Path, windowed: bool, monitor: &str, slides: Option<&Path>, width: u32) -> Result<(), String> {
        self.open_identified(sid, src, windowed, monitor, slides, width, "")
    }

    /// Открыть показ с подтверждённой идентичностью содержимого. SHA-256
    /// используется только для проверки заимствования документа предпросмотром;
    /// пустое значение сохраняет совместимость старых вызовов.
    pub fn open_identified(&self, sid: u64, src: &Path, windowed: bool, monitor: &str, slides: Option<&Path>, width: u32, sha256: &str) -> Result<(), String> {
        self.ensure()?;
        self.operator_mode.store(false, Ordering::SeqCst);
        let previous = self.current.swap(sid, Ordering::SeqCst);
        // Мост мог перезапуститься — режим указателя напоминаем перед каждым показом.
        self.post(Req::Cursor(cursor_pointer_type(
            self.operator_mode.load(Ordering::SeqCst),
            self.cursor.load(Ordering::SeqCst),
        )));
        if let Err(error) = self.post_priority_checked(Req::Open {
            sid,
            path: src.to_path_buf(),
            windowed,
            monitor: monitor.to_string(),
            slides: slides.map(Path::to_path_buf),
            width,
            operator_auxiliary: false,
            operator_cursor: false,
            sha256: sha256.to_string(),
        }) {
            let _ = self.current.compare_exchange(
                sid,
                previous,
                Ordering::SeqCst,
                Ordering::SeqCst,
            );
            return Err(format!("PowerPoint Open не принят: {error}"));
        }
        Ok(())
    }

    /// Операторский показ: разрешает скрытие только подтверждённых служебных
    /// рамок PowerPoint, созданных/использованных для этого материала.
    pub fn open_operator(
        &self,
        sid: u64,
        src: &Path,
        windowed: bool,
        monitor: &str,
        slides: Option<&Path>,
        width: u32,
        sha256: &str,
    ) -> Result<(), String> {
        self.ensure()?;
        self.operator_mode.store(true, Ordering::SeqCst);
        let previous = self.current.swap(sid, Ordering::SeqCst);
        self.post(Req::Cursor(4));
        if let Err(error) = self.post_priority_checked(Req::Open {
            sid,
            path: src.to_path_buf(),
            windowed,
            monitor: monitor.to_string(),
            slides: slides.map(Path::to_path_buf),
            width,
            operator_auxiliary: true,
            operator_cursor: true,
            sha256: sha256.to_string(),
        }) {
            let _ = self.current.compare_exchange(
                sid,
                previous,
                Ordering::SeqCst,
                Ordering::SeqCst,
            );
            return Err(format!("PowerPoint Open не принят: {error}"));
        }
        Ok(())
    }

    pub fn next(&self) {
        self.post(Req::Next);
    }

    /// Последовательный Next с проверкой поколения. Используется только как
    /// безопасный резерв, когда метаданные анимаций противоречивы, но показ
    /// ещё активен. `Ok(())` здесь — только факт постановки в priority-канал;
    /// фактическое выполнение подтверждается событием `NextCompleted`.
    pub fn next_checked(&self, gen: u64, request_id: u64, expected_steps: u32) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже закрыт или заменён".into());
        }
        #[cfg(test)]
        if self.test_next_checked_ok.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.post_priority_checked(Req::NextChecked { gen, request_id, expected_steps })
    }

    #[cfg(test)]
    pub(crate) fn test_set_current_generation(&self, gen: u64) {
        self.current.store(gen, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub(crate) fn test_emit(&self, gen: u64, event: PptEvent) {
        (self.on_event)(gen, event);
    }

    #[cfg(test)]
    pub(crate) fn test_allow_next_checked(&self) {
        self.test_next_checked_ok.store(true, Ordering::SeqCst);
    }

    /// 6.6.4: направить одно последовательное действие конкретному показу.
    /// `Ok(())` — только постановка в priority-канал; результат придёт событием
    /// `NativeActionCompleted`.
    pub fn native_action(
        &self,
        gen: u64,
        request_id: u64,
        action: NavAction
    ) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже закрыт или заменён".into());
        }
        #[cfg(test)]
        if self.test_native_action_ok.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.post_priority_checked(Req::NativeAction {
            gen,
            request_id,
            action,
        })
    }

    pub fn native_trigger(
        &self,
        gen: u64,
        request_id: u64,
        trigger: presentator_core::interactive::InteractiveTrigger,
    ) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже закрыт или заменён".into());
        }
        self.post_priority_checked(Req::NativeTrigger {
            gen,
            request_id,
            trigger,
        })
    }

    #[cfg(test)]
    pub(crate) fn test_allow_native_action(&self) {
        self.test_native_action_ok.store(true, Ordering::SeqCst);
    }

    pub fn prev(&self) {
        self.post(Req::Prev);
    }

    /// Подтверждаемая активация существующего окна показа через COM `Activate`.
    /// Запрос привязан к поколению: устаревший не должен активировать новую презентацию.
    /// `Ok(())` здесь — только факт постановки в очередь; результат придёт
    /// событием `ActivateCompleted` с тем же `request_id`.
    pub fn activate(&self, gen: u64, request_id: u64) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже закрыт или заменён".into());
        }
        self.post_priority_checked(Req::Activate { gen, request_id })
    }

    /// FIX №6.5.1: подтверждаемая видимость операторского окна. Проверка
    /// SlideShowWindow/HWND и ShowWindow выполняются в COM worker без гонки с
    /// GUI-потоком.
    pub fn operator_visibility(
        &self,
        gen: u64,
        request_id: u64,
        visible: bool,
        foreground: bool,
    ) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже закрыт или заменён".into());
        }
        self.post_priority_checked(Req::OperatorVisibility {
            gen,
            request_id,
            visible,
            foreground,
        })
    }

    /// Перейти к слайду `n` (с единицы).
    pub fn goto(&self, n: usize) {
        self.post(Req::Goto(n));
    }

    /// Абсолютный переход только для текущего поколения; постановка не означает
    /// фактическую смену позиции, которая подтверждается отдельным `Pos`.
    pub fn goto_checked(&self, gen: u64, request_id: u64, n: usize) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже закрыт или заменён".into());
        }
        self.post_priority_checked(Req::GotoChecked { gen, request_id, slide: n })
    }

    /// 6.7.2: подтверждаемый абсолютный переход к тому же или другому слайду
    /// и шагу анимации. Отрицательное значение допустимо только -2.
    pub fn goto_click_checked(
        &self,
        gen: u64,
        request_id: u64,
        n: usize,
        click: i32,
        absolute: bool
    ) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже заменён или закрыт".into());
        }
        if click < -2 {
            return Err("недопустимый шаг анимации".into());
        }
        self.post_priority_checked(Req::GotoClickChecked {
            gen,
            request_id,
            slide: n,
            click,
            absolute
        })
    }

    /// Запросить метаданные анимаций слайда через существующий COM worker.
    /// Запрос не переходит на слайд, не показывает и не активирует PowerPoint.
    pub fn animation_metadata(&self, gen: u64, request_id: u64, slide: u32) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже заменён или закрыт".into());
        }
        self.post_checked(Req::AnimationMetadata { gen, request_id, slide })
            .map_err(|e| format!("{e} (request {request_id})"))
    }

    /// Курсор в слайд-шоу: `true` — стрелка при движении мыши (PowerPoint прячет её сам),
    /// `false` — всегда скрыт. Действует сразу и на следующие показы.
    pub fn set_cursor(&self, on: bool) {
        self.cursor.store(on, Ordering::SeqCst);
        // Операторский показ не скрывает указатель общей демонстрационной
        // настройкой: она остаётся сохранённой для Classic/Agent.
        let pointer = cursor_pointer_type(
            self.operator_mode.load(Ordering::SeqCst),
            on,
        );
        self.post(Req::Cursor(pointer));
    }

    /// Видео на слайде: `action` — `play`, `pause` или `stop`; `id` — номер фигуры (`Media::id`).
    pub fn media(&self, action: &str, id: i32) {
        self.post(Req::Media(action.to_string(), id));
    }

    /// 6.7.3: обновить фактическое состояние медиа без изменения показа.
    pub fn media_poll(&self) {
        self.post(Req::MediaPoll);
    }

    /// 6.7.3: подтверждаемое управление встроенным медиа текущего слайда.
    pub fn media_checked(
        &self,
        gen: u64,
        request_id: u64,
        slide: usize,
        shape_id: i32,
        control: crate::fleet::protocol::MediaControl,
        media: Option<presentator_core::interactive::MediaIdentity>
    ) -> Result<(), String> {
        if self.current.load(Ordering::SeqCst) != gen {
            return Err("показ уже заменён или закрыт".into());
        }
        self.post_priority_checked(Req::MediaChecked {
            gen,
            request_id,
            slide,
            shape_id,
            control,
            media
        })
    }

    /// Сохранить слайд `slide` (с единицы) картинкой шириной `width` в файл `path` — для увеличения.
    /// Готово — событие `Zoom(slide)`.
    pub fn export_zoom(&self, slide: usize, width: u32, path: &Path) {
        self.post(Req::Zoom(slide, width, path.to_path_buf()));
    }

    /// Открыть документ для предпросмотра оператора без запуска слайд-шоу.
    /// Документ открывается только для чтения и без окна; готовность —
    /// `PptEvent::PreviewOpened` с тем же `request_id` (его выдаёт движок).
    pub fn preview_open(&self, generation: u64, request_id: u64, path: &Path, sha256: &str) -> Result<(), String> {
        self.ensure()?;
        self.post_checked(Req::PreviewOpen {
            generation,
            request_id,
            path: path.to_path_buf(),
            sha256: sha256.to_string(),
        })
            .map_err(|e| format!("{e} (request {request_id})"))
    }

    /// Экспортировать слайд в готовый файл. Мост сам пишет временный
    /// `.part.<format>` и переименовывает его только после успеха.
    pub fn preview_export(
        &self,
        generation: u64,
        request_id: u64,
        slide: usize,
        width: u32,
        height: u32,
        format: crate::materials::preview::PreviewImageFormat,
        path: &Path,
    ) -> Result<(), String> {
        self.post_checked(Req::PreviewExport {
            generation,
            request_id,
            slide,
            width,
            height,
            format,
            path: path.to_path_buf(),
        })
    }

    /// Закрыть только документ предпросмотра. Поколение не даёт подтвердить
    /// закрытие чужого/более нового документа.
    pub fn preview_close(&self, generation: u64, request_id: u64) -> Result<(), String> {
        self.post_checked(Req::PreviewClose { generation, request_id })
    }

    /// Флаг для ShutdownBarrier: документ предпросмотра действительно
    /// освобождён (или никогда не открывался).
    pub fn preview_release_flag(&self) -> Arc<AtomicBool> {
        self.preview_released.clone()
    }

    /// Для показателей сервера: сколько мс PowerPoint не отвечает на запросы моста
    /// (None — показа PPTX сейчас нет). Функцию можно вызывать из другого потока.
    pub fn lag_probe(&self) -> impl Fn() -> Option<u64> + Send + 'static {
        let (current, waiting) = (self.current.clone(), self.waiting.clone());
        move || {
            if current.load(Ordering::SeqCst) == 0 {
                return None;
            }
            let w = waiting.load(Ordering::SeqCst);
            Some(if w == 0 { 0 } else { now_ms().saturating_sub(w) })
        }
    }

    /// Закрыть текущий показ; PowerPoint остаётся запущенным для следующего.
    pub fn close(&self) {
        // Не обнуляем current до подтверждения: при ошибке закрытия повторный
        // запрос должен оставаться возможным, а EndGuard не должен считать
        // ресурс уже освобождённым.
        let sid = self.current.load(Ordering::SeqCst);
        if sid != 0 {
            self.post_close(CloseRequest::new(sid));
        }
    }

    /// Закрыть конкретное поколение. Устаревший Close не должен закрывать
    /// новый документ, поэтому повтор после CloseFailed адресуется gen.
    pub fn close_generation(&self, gen: u64) {
        if gen != 0 {
            self.post_close(CloseRequest::new(gen));
        }
    }

    pub fn close_identified(&self, gen: u64, show_id: u64, operation_id: u64) {
        if gen != 0 {
            self.post_close(CloseRequest { generation: gen, show_id, operation_id });
        }
    }

    /// Ограниченное восстановление после CloseFailed/Unknown. При отсутствии
    /// живого моста запускает новый и поручает ему найти управляемый документ
    /// по полному пути, не трогая другие документы пользователя.
    pub fn recover_generation(&self, gen: u64, path: &Path) -> Result<(), String> {
        if gen == 0 {
            return Err("не задано поколение PowerPoint для восстановления".into());
        }
        let no_worker = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none();
        let no_pending_exit = self
            .pending_exit
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none();
        if no_worker && no_pending_exit {
            // Старый поток уже завершился. Для явного восстановления
            // разрешаем новый мост: он сначала найдёт только управляемый
            // документ по полному пути и безопасно его отпустит.
            let mut blocked = self
                .restart_blocked
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if blocked.take().is_some() {
                crate::jlog!(
                    "PowerPoint: явное восстановление снимает прежнюю блокировку нового моста"
                );
            }
        }
        self.ensure()?;
        self.post_priority_checked(Req::Recover {
            gen,
            path: path.to_path_buf(),
        })
    }

    /// PowerPoint завис: бросаем поток моста и завершаем процесс PowerPoint (иначе и новый мост
    /// подключился бы к тому же зависшему PowerPoint). Следующий показ запустит всё заново.
    pub fn restart(&self) {
        self.current.store(0, Ordering::SeqCst);
        self.waiting.store(0, Ordering::SeqCst);
        // Старый мост теряет право менять флаги нового ещё до возможного
        // запуска: поколение моста сдвигается.
        self.active_bridge.fetch_add(1, Ordering::SeqCst);
        // Процесс завершается вместе с документами, но освобождение
        // предпросмотра не подтверждается фактом restart/выхода процесса.
        // Без канала поток моста завершится сам, как только PowerPoint ответит или умрёт.
        let worker = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let pid = self.pid.swap(0, Ordering::SeqCst);
        self.pid_created.store(0, Ordering::SeqCst);
        let owned = self.pid_owned.swap(false, Ordering::SeqCst);
        let user_documents = visible_powerpoint_documents(pid);
        if restart_may_kill(pid, owned, user_documents) {
            crate::jlog!("PowerPoint не отвечает — процесс {pid} завершён");
            kill(pid);
        } else if pid != 0 {
            crate::jlog!(
                "PowerPoint не отвечает; процесс {pid} не завершаем (наш: {owned}, видимых пользовательских документов: {user_documents})"
            );
        }
        if let Some(worker) = worker {
            let Worker { tx, priority_tx, done, .. } = worker;
            drop(tx);
            drop(priority_tx);
            match restart_exit(done.recv_timeout(Duration::from_millis(750))) {
                RestartExit::Confirmed => {
                    *self.restart_blocked.lock().unwrap_or_else(|e| e.into_inner()) = None;
                }
                RestartExit::Unconfirmed => {
                    // Поток завершился, но COM-документы не подтвердили
                    // освобождение. Новый мост не запускаем.
                    *self
                        .restart_blocked
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(
                        "предыдущий мост PowerPoint завершился без подтверждения освобождения COM; предпросмотр временно недоступен"
                            .into(),
                    );
                    crate::jlog!(
                        "PowerPoint: старый мост завершился без подтверждения освобождения COM; новый мост заблокирован"
                    );
                }
                RestartExit::Running => {
                    // Мост ещё жив (например, COM-вызов завис, а процесс нельзя
                    // завершать). Новый мост не запускаем: предпросмотр честно
                    // недоступен, удалённое управление группой не зависит от него.
                    *self.pending_exit.lock().unwrap_or_else(|e| e.into_inner()) = Some(done);
                    *self
                        .restart_blocked
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(
                        "предыдущий мост PowerPoint не завершился; предпросмотр временно недоступен"
                            .into(),
                    );
                    crate::jlog!(
                        "PowerPoint: старый мост не завершился за 750 мс; новый мост заблокирован"
                    );
                }
            }
        }
    }

    /// Этап 5 координатора: поставить окна в финальный порядок — слайд-шоу наверх,
    /// сцену прямо под него. Не активирует клавиатуру и не шлёт COM Activate:
    /// это делает только координатор на следующем этапе, один раз.
    /// `target` — монитор для показа: если PowerPoint открыл слайд-шоу не там, переставляем окно.
    pub fn reveal_windows(
        &self,
        gen: u64,
        slideshow: isize,
        target: Option<(i32, i32, i32, i32)>,
    ) -> Result<(), String> {
        #[cfg(test)]
        if self.test_reveal_ok.load(Ordering::SeqCst) {
            let _ = (gen, slideshow, target);
            return Ok(());
        }
        if !reveal_generation_matches(self.current.load(Ordering::SeqCst), gen) {
            crate::jlog!("[PptRuntime] PPT_REVEAL_FAILED gen={gen} reason=stale_generation");
            return Err("окно показа относится к устаревшему поколению".into());
        }
        #[cfg(windows)]
        unsafe {
            const SWP: u32 = 0x0001 | 0x0002 | 0x0010 | 0x0040; // NOSIZE | NOMOVE | NOACTIVATE | SHOWWINDOW
            // Никакого поиска «по классу вообще»: без подтверждённого HWND
            // нельзя отличить управляемый показ от другого окна того же
            // процесса PowerPoint. Fallback уже выполнен в COM worker с
            // проверкой уникальности и имени документа.
            let managed = self.managed_hwnd.load(Ordering::SeqCst);
            let slideshow = if slideshow != 0 { slideshow } else { managed };
            if slideshow == 0 {
                crate::jlog!(
                    "[PptRuntime] PPT_WINDOW_IDENTITY_AMBIGUOUS gen={gen} reason=no_managed_hwnd"
                );
                return Err("окно управляемого показа не подтверждено".into());
            }
            if managed != 0 && slideshow != managed {
                crate::jlog!(
                    "[PptRuntime] PPT_WINDOW_IDENTITY_REJECTED gen={gen} hwnd={slideshow:#x} managed={managed:#x}"
                );
                return Err("HWND не совпадает с управляемым SlideShowWindow".into());
            }
            // Принадлежность проверяем до ShowWindow/SetWindowPos: устаревший
            // HWND не должен на миг показать предыдущую презентацию.
            let mut owner = 0u32;
            GetWindowThreadProcessId(slideshow, &mut owner);
            let mut class_buf = [0u16; 128];
            let n = GetClassNameW(slideshow, class_buf.as_mut_ptr(), class_buf.len() as i32);
            let class = String::from_utf16_lossy(&class_buf[..n.max(0) as usize]);
            if let Err(error) = slideshow_identity_ok(&class, owner, self.powerpoint_pid()) {
                crate::jlog!(
                    "[PptRuntime] PPT_WINDOW_IDENTITY_REJECTED gen={gen} hwnd={slideshow:#x} reason={error}"
                );
                return Err(error);
            }
            crate::jlog!(
                "[PptRuntime] PPT_REVEAL_BEGIN gen={gen} hwnd={slideshow:#x} visible_before={} topmost={} target={target:?}",
                IsWindowVisible(slideshow) != 0,
                GetWindowLongW(slideshow, -20) & 0x8 != 0
            );
            if let Some(r) = target {
                crate::platform::windows::display::fit_hwnd(slideshow, r, 0);
            }
            // Видимость восстанавливается явно и без активации клавиатуры.
            if reveal_needs_show(IsWindowVisible(slideshow) != 0) {
                let _ = ShowWindow(slideshow, 4); // SW_SHOWNOACTIVATE
                crate::jlog!(
                    "[PptRuntime] PPT_VISIBILITY_RESTORED gen={gen} hwnd={slideshow:#x} visible={}",
                    IsWindowVisible(slideshow) != 0
                );
            }
            // Относительный порядок пары проверяем по фактическому Z-order.
            // SetWindowPos — только при нарушении, без попеременного поднятия.
            let stage = own_stage_window();
            let stage_above = stage_relevant(stage) && window_above(slideshow, stage);
            if presentator_visual_lab::is_active() {
                if stage_relevant(stage)
                    && SetWindowPos(stage, slideshow, 0, 0, 0, 0, SWP & !0x0040) == 0
                {
                    return Err("не удалось опустить Lab StageHost под slideshow".into());
                }
                if SetWindowPos(slideshow, -1, 0, 0, 0, 0, SWP) == 0 {
                    crate::jlog!(
                        "[PptRuntime] PPT_REVEAL_FAILED gen={gen} hwnd={slideshow:#x} reason=lab_set_window_pos"
                    );
                    return Err("не удалось разместить Lab slideshow над StageHost".into());
                }
                crate::jlog!(
                    "[PptRuntime] PPT_REVEAL_ZORDER gen={gen} hwnd={slideshow:#x} action=lab_show_above_stage stage={stage:#x}"
                );
            } else {
                let topmost = GetWindowLongW(slideshow, -20) & 0x8 != 0;
                match z_order_fix(topmost, stage_above) {
                    ZOrderFix::None => {}
                    ZOrderFix::RaiseShow => {
                        if SetWindowPos(slideshow, -1, 0, 0, 0, 0, SWP) == 0 {
                            crate::jlog!(
                                "[PptRuntime] PPT_REVEAL_FAILED gen={gen} hwnd={slideshow:#x} reason=set_window_pos"
                            );
                            return Err("не удалось поднять окно показа (SetWindowPos)".into());
                        }
                        if stage_relevant(stage)
                            && SetWindowPos(stage, slideshow, 0, 0, 0, 0, SWP & !0x0040) == 0
                        {
                            crate::jlog!(
                                "[PptRuntime] PPT_REVEAL_ZORDER_UNCONFIRMED gen={gen} hwnd={slideshow:#x} stage={stage:#x} reason=set_window_pos"
                            );
                            return Err("не удалось опустить фоновую сцену под окно показа".into());
                        }
                        crate::jlog!(
                            "[PptRuntime] PPT_REVEAL_ZORDER gen={gen} hwnd={slideshow:#x} action=show_topmost stage={stage:#x}"
                        );
                    }
                    ZOrderFix::LowerStage => {
                        if SetWindowPos(stage, slideshow, 0, 0, 0, 0, SWP & !0x0040) == 0 {
                            crate::jlog!(
                                "[PptRuntime] PPT_REVEAL_ZORDER_UNCONFIRMED gen={gen} hwnd={slideshow:#x} stage={stage:#x} reason=set_window_pos"
                            );
                            return Err("не удалось опустить фоновую сцену под окно показа".into());
                        }
                        crate::jlog!(
                            "[PptRuntime] PPT_REVEAL_ZORDER gen={gen} hwnd={slideshow:#x} action=stage_below_show stage={stage:#x}"
                        );
                    }
                }
            }
            // Повторная фактическая проверка: успешный вызов SetWindowPos сам
            // по себе не доказывает достигнутый порядок. Фон не должен
            // перекрывать готовый показ; иначе Shown не подтверждается.
            let stage_after = own_stage_window();
            let stage_after_above =
                stage_relevant(stage_after) && window_above(slideshow, stage_after);
            if let Err(error) = confirm_zorder_pair(stage_relevant(stage_after), stage_after_above) {
                crate::jlog!(
                    "[PptRuntime] PPT_REVEAL_ZORDER_UNCONFIRMED gen={gen} hwnd={slideshow:#x} stage={stage_after:#x} visible={} topmost={}",
                    IsWindowVisible(stage_after) != 0,
                    GetWindowLongW(slideshow, -20) & 0x8 != 0
                );
                return Err(error.into());
            }
            match confirm_slideshow_window(slideshow, self.powerpoint_pid(), target) {
                Ok(()) => {
                    crate::jlog!(
                        "[PptRuntime] PPT_REVEAL_CONFIRMED gen={gen} hwnd={slideshow:#x} visible=true stage_relevant={}",
                        stage_relevant(stage_after)
                    );
                    Ok(())
                }
                Err(error) => {
                    crate::jlog!(
                        "[PptRuntime] PPT_REVEAL_FAILED gen={gen} hwnd={slideshow:#x} reason={error}"
                    );
                    Err(error)
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (gen, slideshow, target);
            Err("подтверждение окна показа доступно только в Windows".into())
        }
    }

    /// Начать остановку моста, не дожидаясь COM-потока: возвращает сигнал завершения.
    /// Нужно для неблокирующего переключения режимов и закрытия окна.
    pub fn stop_async(&self) -> Option<Receiver<()>> {
        let mut confirmations = Vec::new();
        if let Some(worker) = self
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            if let Err(priority_error) = worker.priority_tx.try_send(Req::Quit) {
                presentator_diagnostics::jlog_critical!(
                    "[PowerPoint] QUIT_PRIORITY_REJECTED reason={priority_error}"
                );
                if let Err(normal_error) = worker.tx.try_send(Req::Quit) {
                    presentator_diagnostics::jlog_critical!(
                        "[PowerPoint] QUIT_UNCONFIRMED reason={normal_error}"
                    );
                }
            }
            confirmations.push(worker.done);
        }
        // Старый мост из restart тоже должен быть дождаться, иначе барьер
        // подтвердит завершение только нового/отсутствующего worker.
        if let Some(done) = self
            .pending_exit
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            confirmations.push(done);
        }
        match confirmations.len() {
            0 if self.current.load(Ordering::SeqCst) != 0
                || !self.preview_released.load(Ordering::SeqCst) =>
            {
                let (done, unconfirmed) = mpsc::sync_channel(1);
                drop(done);
                Some(unconfirmed)
            }
            0 => None,
            1 => confirmations.pop(),
            _ => Some(combine_confirmations(confirmations)),
        }
    }

    /// Выход из программы: мост закрывает показ и PowerPoint (если в нём нет чужих файлов).
    /// Ждём его не дольше 4 с — иначе процесс завершится раньше, и скрытый PowerPoint
    /// останется висеть с открытым файлом.
    pub fn shutdown(&self) {
        if let Some(done) = self.stop_async() {
            match done.recv_timeout(Duration::from_secs(4)) {
                Ok(()) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    crate::jlog!("PowerPoint: завершение моста не подтверждено за 4 с");
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    crate::jlog!(
                        "PowerPoint: мост завершился без подтверждения освобождения COM-документов"
                    );
                }
            }
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Конец потока моста (в том числе при панике): если поток не убирали сами (`restart`,
/// `shutdown`), а показ шёл — сообщаем об обрыве.
struct EndGuard {
    _done: SyncSender<()>,
    epoch: u64,
    worker: Weak<Mutex<Option<Worker>>>,
    current: Arc<AtomicU64>,
    show_released: Arc<AtomicBool>,
    preview_released: Arc<AtomicBool>,
    on_event: Callback,
}

impl Drop for EndGuard {
    fn drop(&mut self) {
        // Подтверждаем штатное завершение только при обычном выходе потока и
        // фактическом освобождении обоих документов этого моста. `current == 0`
        // после restart, закрытие канала и завершение потока сами по себе не
        // являются доказательством освобождения COM.
        let show_released = self.show_released.load(Ordering::SeqCst);
        let preview_released = self.preview_released.load(Ordering::SeqCst);
        if !std::thread::panicking() && end_guard_release_confirmed(show_released, preview_released)
        {
            let _ = self._done.try_send(());
        }
        let sid = self.current.load(Ordering::SeqCst);
        let Some(worker) = self.worker.upgrade() else { return };
        let mine = {
            let mut g = worker.lock().unwrap_or_else(|e| e.into_inner());
            let mine = g.as_ref().is_some_and(|w| w.epoch == self.epoch);
            if mine {
                *g = None;
            }
            mine
        };
        if mine && sid != 0 {
            (self.on_event)(sid, PptEvent::Error("мост к PowerPoint завершился".into()));
        }
    }
}

/// Завершить зависший процесс PowerPoint.
fn kill(pid: u32) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
        }
    }
    #[cfg(not(windows))]
    let _ = pid;
}

/// Миллисекунды от первого вызова (монотонно; 0 зарезервирован под «не ждём»).
fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

/// Вызовы объектов COM по имени (позднее связывание через `IDispatch`) — как в VBA и PowerShell:
/// у PowerPoint нет удобной библиотеки типов для Rust, а имена свойств и методов — документированные.
#[cfg(windows)]
mod com {
    use std::mem::ManuallyDrop;
    use std::time::{Duration, Instant};
    use windows::core::{Error, Interface, BSTR, GUID, HRESULT, IUnknown, PCWSTR, VARIANT};
    use windows::Win32::System::Com::{CLSIDFromProgID, CoCreateInstance, IDispatch, CLSCTX_LOCAL_SERVER, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS, EXCEPINFO};

    pub type R<T> = windows::core::Result<T>;

    const RPC_E_CALL_REJECTED: HRESULT = HRESULT(0x8001_0001u32 as i32);
    const RPC_E_SERVERCALL_RETRYLATER: HRESULT = HRESULT(0x8001_010Au32 as i32);
    const DISP_E_EXCEPTION: HRESULT = HRESULT(0x8002_0009u32 as i32);
    const E_POINTER: HRESULT = HRESULT(0x8000_4003u32 as i32);
    const E_FAIL: HRESULT = HRESULT(0x8000_4005u32 as i32);
    const DISPID_PROPERTYPUT: i32 = -3;
    const LCID: u32 = 0x0400; // LOCALE_USER_DEFAULT
    const VT_DISPATCH: u16 = 9;
    const VT_UNKNOWN: u16 = 13;

    /// PowerPoint занят (открывает файл, меняет слайд) и просит повторить позже.
    pub fn is_busy(e: &Error) -> bool {
        e.code() == RPC_E_CALL_REJECTED || e.code() == RPC_E_SERVERCALL_RETRYLATER
    }

    pub fn is_missing_object(e: &Error) -> bool {
        super::missing_object_message(&e.message())
    }

    /// Ошибка файловой операции — в тот же тип, что ошибки COM.
    pub fn io(e: std::io::Error) -> Error {
        Error::new(E_FAIL, e.to_string())
    }

    /// Повторяем вызов, пока PowerPoint «занят», но не дольше 5 с.
    fn retry<T>(mut f: impl FnMut() -> R<T>) -> R<T> {
        let start = Instant::now();
        loop {
            match f() {
                Err(e) if is_busy(&e) && start.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(30)),
                r => return r,
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn i(n: i32) -> VARIANT {
        VARIANT::from(n)
    }

    pub fn s(t: &str) -> VARIANT {
        VARIANT::from(t)
    }

    #[derive(Clone)]
    pub struct Disp(IDispatch);

    impl Disp {
        /// Запустить сервер COM (или подключиться к уже запущенному — PowerPoint один на всех).
        pub fn create(progid: &str) -> R<Disp> {
            let w = wide(progid);
            unsafe {
                let clsid = CLSIDFromProgID(PCWSTR(w.as_ptr()))?;
                Ok(Disp(CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER)?))
            }
        }

        fn invoke(&self, name: &str, flags: DISPATCH_FLAGS, args: &[VARIANT]) -> R<VARIANT> {
            let w = wide(name);
            let names = [PCWSTR(w.as_ptr())];
            let mut id = 0i32;
            retry(|| unsafe { self.0.GetIDsOfNames(&GUID::zeroed(), names.as_ptr(), 1, LCID, &mut id) }).map_err(|e| Error::new(e.code(), format!("{name}: {}", e.message())))?;
            // Аргументы в DISPPARAMS — в обратном порядке; у записи свойства — именованный аргумент.
            let mut rev: Vec<VARIANT> = args.iter().rev().cloned().collect();
            let mut named = DISPID_PROPERTYPUT;
            let put = flags == DISPATCH_PROPERTYPUT;
            let params = DISPPARAMS {
                rgvarg: if rev.is_empty() { std::ptr::null_mut() } else { rev.as_mut_ptr() },
                rgdispidNamedArgs: if put { &mut named } else { std::ptr::null_mut() },
                cArgs: rev.len() as u32,
                cNamedArgs: put as u32,
            };
            retry(|| unsafe {
                let mut res = VARIANT::new();
                let mut exc = EXCEPINFO::default();
                let r = self.0.Invoke(id, &GUID::zeroed(), LCID, flags, &params, Some(&mut res), Some(&mut exc), None);
                match r {
                    Ok(()) => Ok(res),
                    Err(e) => {
                        let mut code = e.code();
                        let mut text = e.message();
                        if code == DISP_E_EXCEPTION {
                            // Ошибка самого PowerPoint — её текст в EXCEPINFO.
                            if let Some(fill) = exc.pfnDeferredFillIn {
                                let _ = fill(&mut exc);
                            }
                            if exc.scode != 0 {
                                code = HRESULT(exc.scode);
                            }
                            let d = exc.bstrDescription.to_string();
                            if !d.is_empty() {
                                text = d;
                            }
                        }
                        ManuallyDrop::drop(&mut exc.bstrSource);
                        ManuallyDrop::drop(&mut exc.bstrDescription);
                        ManuallyDrop::drop(&mut exc.bstrHelpFile);
                        Err(Error::new(code, format!("{name}: {}", text.split_whitespace().collect::<Vec<_>>().join(" "))))
                    }
                }
            })
        }

        /// Свойство или метод без аргументов.
        pub fn get(&self, name: &str) -> R<VARIANT> {
            self.call(name, &[])
        }

        /// Метод (или свойство с аргументами, например `Item(3)`).
        pub fn call(&self, name: &str, args: &[VARIANT]) -> R<VARIANT> {
            self.invoke(name, DISPATCH_FLAGS(DISPATCH_METHOD.0 | DISPATCH_PROPERTYGET.0), args)
        }

        pub fn put(&self, name: &str, v: VARIANT) -> R<()> {
            self.invoke(name, DISPATCH_PROPERTYPUT, &[v]).map(|_| ())
        }

        pub fn obj(&self, name: &str) -> R<Disp> {
            to_disp(&self.get(name)?)
        }

        pub fn obj_at(&self, name: &str, args: &[VARIANT]) -> R<Disp> {
            to_disp(&self.call(name, args)?)
        }

        pub fn int(&self, name: &str) -> R<i64> {
            i64::try_from(&self.get(name)?)
        }

        pub fn bool(&self, name: &str) -> R<bool> {
            bool::try_from(&self.get(name)?)
        }

        pub fn num(&self, name: &str) -> R<f64> {
            f64::try_from(&self.get(name)?)
        }

        pub fn text(&self, name: &str) -> R<String> {
            Ok(BSTR::try_from(&self.get(name)?)?.to_string())
        }
    }

    /// Объект из результата; пустой (`Nothing`) — ошибка.
    pub fn to_disp(v: &VARIANT) -> R<Disp> {
        unsafe {
            let raw = v.as_raw();
            let vt = raw.Anonymous.Anonymous.vt;
            let p = raw.Anonymous.Anonymous.Anonymous.pdispVal;
            if (vt == VT_DISPATCH || vt == VT_UNKNOWN) && !p.is_null() {
                if let Some(unk) = IUnknown::from_raw_borrowed(&p) {
                    return Ok(Disp(unk.cast::<IDispatch>()?));
                }
            }
        }
        Err(Error::new(E_POINTER, "пустой объект"))
    }

    // Stage 12: actual COM utility behavior, without opening PowerPoint.
    // These tests run automatically on Windows and exercise production code.
    #[cfg(test)]
    mod stage12_tests {
        use super::*;
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[test]
        fn com_retries_rejected_calls_and_preserves_result() {
            let calls = AtomicUsize::new(0);
            let result: R<usize> = retry(|| {
                let attempt = calls.fetch_add(1, Ordering::SeqCst);
                if attempt < 2 { Err(Error::new(RPC_E_CALL_REJECTED, "temporary busy")) }
                else { Ok(0xBEEF) }
            });
            assert_eq!(result.unwrap(), 0xBEEF);
            assert_eq!(calls.load(Ordering::SeqCst), 3);
        }

        #[test]
        fn com_retries_server_call_later() {
            let mut calls = 0;
            let result: R<i32> = retry(|| {
                calls += 1;
                if calls == 1 { Err(Error::new(RPC_E_SERVERCALL_RETRYLATER, "retry later")) }
                else { Ok(42) }
            });
            assert_eq!(result.unwrap(), 42);
            assert_eq!(calls, 2);
        }

        #[test]
        fn com_nonretryable_error_fails_immediately() {
            let mut calls = 0;
            let result: R<()> = retry(|| {
                calls += 1;
                Err(Error::new(E_FAIL, "permanent failure"))
            });
            assert_eq!(result.unwrap_err().code(), E_FAIL);
            assert_eq!(calls, 1);
        }

        #[test]
        fn com_busy_retry_stops_at_time_limit_and_returns_last_error() {
            use std::sync::atomic::{AtomicUsize, Ordering};
            let calls = AtomicUsize::new(0);
            let started = Instant::now();
            let result: R<()> = retry(|| {
                let attempt = calls.fetch_add(1, Ordering::SeqCst);
                Err(Error::new(RPC_E_CALL_REJECTED, format!("still busy {attempt}")))
            });
            let elapsed = started.elapsed();
            let error = result.expect_err("a permanently busy server must return an error");
            assert!(is_busy(&error));
            assert!(error.message().to_string().contains("still busy"));
            assert!(elapsed >= Duration::from_secs(5), "retry ended too early: {elapsed:?}");
            assert!(elapsed < Duration::from_secs(7), "retry exceeded its five-second budget: {elapsed:?}");
            assert!(calls.load(Ordering::SeqCst) > 1);
        }

        #[test]
        fn com_rejects_null_or_scalar_as_dispatch() {
            assert_eq!(to_disp(&VARIANT::new()).err().unwrap().code(), E_POINTER);
            assert_eq!(to_disp(&i(17)).err().unwrap().code(), E_POINTER);
        }

        #[test]
        fn com_unicode_names_and_variant_values_roundtrip() {
            let text = "Слайд — тест 🦊";
            let encoded = wide(text);
            assert_eq!(encoded.last().copied(), Some(0));
            assert_eq!(String::from_utf16(&encoded[..encoded.len() - 1]).unwrap(), text);
            assert_eq!(i64::try_from(&i(-17)).unwrap(), -17);
            assert_eq!(BSTR::try_from(&s(text)).unwrap().to_string(), text);
            assert!(bool::try_from(&VARIANT::from(true)).unwrap());
            assert!(!bool::try_from(&VARIANT::from(false)).unwrap());
        }

        #[test]
        fn com_io_error_keeps_message_and_hresult() {
            let e = io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied-for-test"));
            assert_eq!(e.code(), E_FAIL);
            assert!(e.message().to_string().contains("denied-for-test"));
            assert!(!is_busy(&e));
        }
    }
}

/// Поток моста: владеет объектами PowerPoint, выполняет запросы, опрашивает показ.
#[cfg(windows)]
mod bridge {
    use super::com::{self, i, s, Disp, R};
    use super::{native_trigger, now_ms, poll_confirms_end, process_creation_time, process_exit_code, process_state, document_state_from_flags, Ctx, DocumentState, HwndEvidence, IsWindow, Media, PptEvent, ProcessState, Req, SlideshowCloseState, SlideshowIdentity, WindowSnapshot};
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    /// Как часто спрашивать у PowerPoint позицию и состояние видео, пока идёт показ.
    const POLL: Duration = Duration::from_millis(400);

    /// Видео или звук на текущем слайде; проигрыватель берём один раз на слайд.
    struct MShape {
        id: i32,
        name: String,
        video: bool,
        len: u32,
        len_known: bool,
        left: f64,
        top: f64,
        w: f64,
        h: f64,
        muted: Option<bool>,
        player: Option<Disp>,
    }

    /// Сохранение слайдов картинками для превью: папка, размер и какие слайды ещё не сохранены.
    struct Export {
        dir: PathBuf,
        w: i32,
        h: i32,
        todo: Vec<usize>,
    }

    /// Сколько ждать тишины после навигации, прежде чем выполнять
    /// необязательные Saved/media_report и отложенные экспорты.
    const NAV_DIAGNOSTICS_IDLE: Duration = Duration::from_millis(120);

    /// После скольких подряд неудачных опросов сообщать PPT_RUNTIME_LOST.
    /// Само по себе это число не завершает показ без подтверждения документа.
    const RUNTIME_LOST_AFTER_FAILURES: u8 = 5;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum PollState {
        Healthy,
        Busy,
        DocumentUnknown,
        WindowMissing,
        RuntimeLost,
    }

    #[derive(Clone)]
    enum DocumentLookup {
        Found(Disp),
        Absent,
        Unknown(String),
    }

    trait CloseTraceResult {
        fn close_trace_result(&self) -> String;
    }

    impl CloseTraceResult for DocumentState {
        fn close_trace_result(&self) -> String { format!("{self:?}") }
    }

    impl CloseTraceResult for SlideshowCloseState {
        fn close_trace_result(&self) -> String { format!("{self:?}") }
    }

    impl CloseTraceResult for Option<SlideshowIdentity> {
        fn close_trace_result(&self) -> String { format!("identity={}", self.is_some()) }
    }

    impl CloseTraceResult for isize {
        fn close_trace_result(&self) -> String { format!("hwnd={self:#x}") }
    }

    impl CloseTraceResult for String {
        fn close_trace_result(&self) -> String { "ok".into() }
    }

    impl CloseTraceResult for () {
        fn close_trace_result(&self) -> String { "ok".into() }
    }

    impl<T> CloseTraceResult for windows::core::Result<T> {
        fn close_trace_result(&self) -> String {
            match self {
                Ok(_) => "ok".into(),
                Err(error) => format!("error code={:#x} message={:?}", error.code().0 as u32, error.message()),
            }
        }
    }

    struct CloseTrace {
        agent: &'static str,
        show_id: u64,
        generation: u64,
        operation_id: u64,
        pid: u32,
        worker: u64,
        document_name: String,
        document_sha: String,
    }

    impl CloseTrace {
        fn new(bridge: &Bridge<'_>, show_id: u64, operation_id: u64) -> Self {
            Self {
                agent: crate::storage::profile::name().unwrap_or("unknown"),
                show_id,
                generation: bridge.sid,
                operation_id,
                pid: bridge.ctx.pid.load(Ordering::SeqCst),
                worker: bridge.ctx.bridge_token,
                document_name: bridge.doc_name.clone(),
                document_sha: bridge.doc_sha256.as_deref().unwrap_or("").chars().take(12).collect(),
            }
        }

        fn call<T: CloseTraceResult>(&self, op: &str, hwnd: isize, call: impl FnOnce() -> T) -> T {
            self.log("BEGIN", op, hwnd, 0, "");
            let started = Instant::now();
            let result = call();
            let elapsed = started.elapsed().as_millis();
            self.log("END", op, hwnd, elapsed, &result.close_trace_result());
            result
        }

        fn log(&self, phase: &str, op: &str, hwnd: isize, duration_ms: u128, result: &str) {
            crate::jlog!(
                "[PptRuntime] PPT_CLOSE_TRACE phase={phase} op={op} agent={} show={} generation={} operation={} pid={} hwnd={hwnd:#x} document={:?} document_sha={} worker={} duration_ms={duration_ms} result={result}",
                self.agent,
                self.show_id,
                self.generation,
                self.operation_id,
                self.pid,
                self.document_name,
                self.document_sha,
                self.worker,
            );
        }
    }

    struct Bridge<'a> {
        ctx: &'a Ctx,
        sid: u64,
        close_show_id: u64,
        close_operation_id: u64,
        app: Option<Disp>,
        app_version: String,
        pres: Option<Disp>,
        win: Option<Disp>,
        /// Полный путь управляемого документа: по нему документ ищется заново
        /// после потери COM-ссылки, без захвата чужих презентаций.
        doc_path: Option<PathBuf>,
        /// Подтверждённый SHA-256 содержимого управляемого документа.
        doc_sha256: Option<String>,
        doc_name: String,
        poll_failures: u8,
        poll_state: PollState,
        last_poll_code: Option<i32>,
        runtime_lost_reported: bool,
        end_confirmed: bool,
        total: usize,
        /// Размер слайда в пунктах.
        size: (f64, f64),
        /// Указатель мыши в показе: 3 — всегда скрыт, 4 — стрелка при движении.
        cursor: i32,
        exp: Option<Export>,
        /// Видео и звук: для какого слайда собран список, сам список, что последним сообщили.
        mslide: i64,
        mlist: Vec<MShape>,
        mlast: Option<(usize, Vec<Media>)>,
        merror: Option<(usize, String)>,
        /// Папка слайдов презентации — туда же перечень фигур слайда (для разбора, если видео не нашлось).
        sdir: Option<PathBuf>,
        last_pos: Option<(usize, usize)>,
        last_click: Option<(usize, Option<i32>, Option<i32>)>,
        telemetry_seq: u64,
        /// Снимки окон процесса, существовавших до `Run` текущего документа.
        /// Нужны, чтобы fallback отличал новое окно от переиспользованного и
        /// не принимал чужое окно того же процесса PowerPoint.
        pre_run_windows: Vec<WindowSnapshot>,
        /// Разрешение скрывать служебные рамки PowerPoint только для текущего
        /// операторского показа, а не для Agent/Classic.
        operator_auxiliary: bool,
        /// Операторский показ всегда использует видимый указатель.
        operator_cursor: bool,
        /// Документ предпросмотра оператора: отдельно от показа (`pres`/`win`).
        preview: Option<Disp>,
        preview_generation: u64,
        preview_total: usize,
        preview_size: (f64, f64),
        /// Документ открыт этой программой; чужой документ только читается.
        preview_owned: bool,
        /// Предпросмотр одолжил Presentation активного встроенного показа.
        /// Экспорт разрешён без второй копии и без закрытия показа.
        preview_active_show: bool,
        /// После навигации отложены Saved и media_report, чтобы не
        /// задерживать следующую priority-команду.
        nav_diagnostics_due: bool,
        nav_diagnostics_since: Instant,
        /// Необязательные экспорты, отложенные на время интенсивной навигации.
        deferred_preview: VecDeque<Req>,
        /// `Some(true)` — последовательный Next реально вызвал COM;
        /// `Some(false)` — шаг намеренно удержан защитой последнего слайда.
        last_next_executed: Option<bool>,
    }

    pub fn run(rx: Receiver<Req>, priority_rx: Receiver<Req>, ctx: Ctx) {
        // Многопоточный «апартамент»: этому потоку не нужен цикл сообщений Windows.
        let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        {
            let mut b = Bridge {
                ctx: &ctx,
                sid: 0,
                close_show_id: 0,
                close_operation_id: 0,
                app: None,
                app_version: String::new(),
                pres: None,
                win: None,
                doc_path: None,
                doc_sha256: None,
                doc_name: String::new(),
                poll_failures: 0,
                poll_state: PollState::Healthy,
                last_poll_code: None,
                runtime_lost_reported: false,
                end_confirmed: false,
                total: 0,
                size: (4.0, 3.0),
                cursor: 3,
                exp: None,
                mslide: -1,
                mlist: Vec::new(),
                mlast: None,
                merror: None,
                sdir: None,
                last_pos: None,
                last_click: None,
                telemetry_seq: 0,
                pre_run_windows: Vec::new(),
                operator_auxiliary: false,
                operator_cursor: false,
                preview: None,
                preview_generation: 0,
                preview_total: 0,
                preview_size: (4.0, 3.0),
                preview_owned: false,
                preview_active_show: false,
                nav_diagnostics_due: false,
                nav_diagnostics_since: Instant::now(),
                deferred_preview: VecDeque::new(),
                last_next_executed: None,
            };
            // PowerPoint запускаем сразу (скрыто) — к первому показу он уже готов.
            b.busy(|b| {
                let _ = b.app();
            });
            let mut next_poll = Instant::now();
            loop {
                // Навигация/Close имеют отдельную очередь и проверяются раньше
                // накопленных экспортов предпросмотра.
                if let Ok(req) = priority_rx.try_recv() {
                    if matches!(req, Req::Quit) {
                        break;
                    }
                    b.busy(|b| b.handle(req));
                    continue;
                }
                // Навигация уже отправлена. Не запускаем Saved/media_report,
                // пока не закончится короткая серия priority-команд.
                if b.nav_diagnostics_due
                    && b.nav_diagnostics_since.elapsed() >= NAV_DIAGNOSTICS_IDLE
                {
                    match priority_rx.try_recv() {
                        Ok(req) => {
                            if matches!(req, Req::Quit) {
                                break;
                            }
                            b.busy(|b| b.handle(req));
                            continue;
                        }
                        Err(_) => b.busy(|b| b.flush_nav_diagnostics()),
                    }
                }
                if !b.nav_diagnostics_due {
                    if let Some(req) = b.deferred_preview.pop_front() {
                        b.busy(|b| b.handle(req));
                        continue;
                    }
                }
                // Ждём запрос; пока идёт показ — не дольше, чем до следующего опроса; пока есть
                // несохранённые слайды — не ждём совсем. Короткий timeout нужен,
                // чтобы заметить запрос в priority-очереди.
                let wait = if b.exp.is_some() {
                    Some(Duration::ZERO)
                } else if b.win.is_some() {
                    Some(next_poll.saturating_duration_since(Instant::now()).min(Duration::from_millis(50)))
                } else {
                    Some(Duration::from_millis(50))
                };
                let got = match wait {
                    Some(d) => rx.recv_timeout(d).map_err(|e| e == RecvTimeoutError::Disconnected),
                    None => rx.recv().map_err(|_| true),
                };
                match got {
                    Ok(Req::Quit) | Err(true) => break,
                    Ok(req)
                        if b.nav_diagnostics_due
                            && matches!(req, Req::PreviewExport { .. } | Req::MediaPoll) =>
                    {
                        // Экспорт превью и опрос медиа не должны задерживать
                        // следующую навигацию; вернём их после серии команд.
                        b.defer_preview_req(req);
                    }
                    Ok(req) => b.busy(|b| b.handle(req)),
                    Err(false) => {
                        if b.win.is_some() && Instant::now() >= next_poll {
                            b.busy(|b| b.command(None));
                            next_poll = Instant::now() + POLL;
                        } else if b.exp.is_some() {
                            b.busy(Bridge::slide_step);
                        }
                    }
                }
            }
            let worker_shutdown_started = Instant::now();
            crate::jlog!(
                "[PptRuntime] PPT_WORKER_SHUTDOWN phase=BEGIN agent={} worker={} generation={} pid={} duration_ms=0",
                crate::storage::profile::name().unwrap_or("unknown"),
                ctx.bridge_token,
                b.sid,
                ctx.pid.load(Ordering::SeqCst),
            );
            let mut release_ok = false;
            let mut release_error = None;
            let mut preview_error = None;
            b.busy(|b| {
                match b.close_show_confirmed() {
                    Ok(()) => release_ok = true,
                    Err(e) => release_error = Some(e),
                }
                crate::jlog!(
                    "[PptRuntime] PPT_CLOSE_TRACE phase=BEGIN op=preview_close agent={} show={} generation={} operation={} pid={} hwnd=0x0 document={:?} document_sha={} worker={} duration_ms=0 result=",
                    crate::storage::profile::name().unwrap_or("unknown"),
                    b.close_show_id,
                    b.sid,
                    b.close_operation_id,
                    ctx.pid.load(Ordering::SeqCst),
                    b.doc_name,
                    b.doc_sha256.as_deref().unwrap_or("").chars().take(12).collect::<String>(),
                    ctx.bridge_token,
                );
                let preview_started = Instant::now();
                let preview_result = b.close_preview_confirmed();
                crate::jlog!(
                    "[PptRuntime] PPT_CLOSE_TRACE phase=END op=preview_close agent={} show={} generation={} operation={} pid={} hwnd=0x0 document={:?} document_sha={} worker={} duration_ms={} result={:?}",
                    crate::storage::profile::name().unwrap_or("unknown"),
                    b.close_show_id,
                    b.sid,
                    b.close_operation_id,
                    ctx.pid.load(Ordering::SeqCst),
                    b.doc_name,
                    b.doc_sha256.as_deref().unwrap_or("").chars().take(12).collect::<String>(),
                    ctx.bridge_token,
                    preview_started.elapsed().as_millis(),
                    preview_result.as_ref().map(|_| ()).map_err(|error| error.as_str()),
                );
                if let Err(e) = preview_result {
                    preview_error = Some(e);
                }
                // PowerPoint закрываем, только если в нём не открыто ничего
                // чужого и оба принадлежащих программе документа освобождены.
                if release_ok && preview_error.is_none() {
                    if let Some(a) = &b.app {
                        if a.obj("Presentations").and_then(|p| p.int("Count")).is_ok_and(|n| n == 0) {
                            let _ = a.call("Quit", &[]);
                        }
                    }
                }
            });
            b.set_local_show_released(release_ok);
            if !release_ok {
                if let Some(e) = release_error {
                    crate::jlog!("PowerPoint: завершение моста без подтверждённого закрытия: {e}");
                    if b.owns_flags() {
                        b.emit(PptEvent::CloseFailed(e));
                    }
                }
            }
            b.set_local_preview_released(preview_error.is_none());
            if let Some(e) = preview_error {
                crate::jlog!("PowerPoint: документ предпросмотра не освобождён при завершении: {e}");
                if b.owns_flags() {
                    b.emit(PptEvent::PreviewClosed { request_id: 0, result: Err(e) });
                }
            }
            let worker_generation = b.sid;
            drop(b);
            crate::jlog!(
                "[PptRuntime] PPT_WORKER_SHUTDOWN phase=END agent={} worker={} generation={worker_generation} pid={} duration_ms={} result=released",
                crate::storage::profile::name().unwrap_or("unknown"),
                ctx.bridge_token,
                ctx.pid.load(Ordering::SeqCst),
                worker_shutdown_started.elapsed().as_millis(),
            );
        }
        if inited {
            unsafe { CoUninitialize() };
        }
    }

    impl Bridge<'_> {
        fn emit(&self, ev: PptEvent) {
            (self.ctx.on_event)(self.sid, ev);
        }

        /// Ответ на запрос конкретного поколения: даже если показ уже заменён,
        /// подтверждение должно нести исходный `gen`, чтобы координатор его отбросил.
        fn emit_for(&self, gen: u64, ev: PptEvent) {
            (self.ctx.on_event)(gen, ev);
        }

        /// Атомарный снимок позиции/шага. seq связан с самим снимком.
        fn emit_telemetry(
            &mut self,
            slide: usize,
            total: usize,
            click_index: Option<i32>,
            click_count: Option<i32>,
        ) {
            self.telemetry_seq = self.telemetry_seq.wrapping_add(1).max(1);
            let seq = self.telemetry_seq;
            self.emit_for(
                self.sid,
                PptEvent::Telemetry {
                    seq,
                    slide,
                    total,
                    click_index,
                    click_count,
                },
            );
        }

        /// Только активное поколение моста имеет право менять общие флаги.
        fn owns_flags(&self) -> bool {
            super::bridge_owns_flags(
                self.ctx.bridge_token,
                self.ctx.active_bridge.load(Ordering::SeqCst),
            )
        }

        fn set_preview_released(&self, value: bool) {
            if self.owns_flags() {
                self.ctx.preview_released.store(value, Ordering::SeqCst);
            }
        }

        fn set_local_show_released(&self, value: bool) {
            self.ctx.local_show_released.store(value, Ordering::SeqCst);
            if value {
                self.ctx.managed_hwnd.store(0, Ordering::SeqCst);
            }
        }

        fn set_local_preview_released(&self, value: bool) {
            self.ctx
                .local_preview_released
                .store(value, Ordering::SeqCst);
        }

        /// Предпросмотр одалживал Presentation показа. После подтверждённой
        /// потери runtime ссылку и флаг освобождения нельзя оставлять старыми.
        fn release_borrowed_preview(&mut self) {
            if self.preview_active_show {
                self.preview = None;
                self.preview_generation = 0;
                self.preview_total = 0;
                self.preview_size = (4.0, 3.0);
                self.preview_owned = false;
                self.preview_active_show = false;
                self.set_preview_released(true);
                self.set_local_preview_released(true);
            }
        }

        /// Выполнить COM Activate и сообщить о фактическом завершении вызова.
        fn activate(&mut self, gen: u64, request_id: u64) {
            let host_current = self.ctx.current.load(Ordering::SeqCst);
            if !super::activation_request_is_current(gen, self.sid, host_current) {
                self.emit_for(
                    gen,
                    PptEvent::ActivateCompleted {
                        request_id,
                        result: Err("устаревший запрос активации".into()),
                    },
                );
                return;
            }
            let result = match self.win.as_ref() {
                Some(win) => win.call("Activate", &[]).map(|_| ()).map_err(|e| e.message()),
                None => Err("окно показа не открыто".into()),
            };
            self.emit_for(gen, PptEvent::ActivateCompleted { request_id, result });
        }

        /// FIX №6.5.1: единая операция проверки и изменения видимости. Работает
        /// только с текущим `sid` и текущим COM SlideShowWindow; сохранённый
        /// GUI-потоком HWND не используется как доказательство.
        fn operator_visibility(
            &mut self,
            gen: u64,
            request_id: u64,
            visible: bool,
            foreground: bool,
        ) {
            let now = Instant::now();
            if gen == 0 || self.sid != gen || self.ctx.current.load(Ordering::SeqCst) != gen {
                self.emit_for(
                    gen,
                    PptEvent::VisibilityConfirmed {
                        request_id,
                        generation: gen,
                        visible,
                        result: Err("устаревшее поколение операторского окна".into()),
                    },
                );
                return;
            }
            let pid = self.ctx.pid.load(Ordering::SeqCst);
            let managed = self.ctx.managed_hwnd.load(Ordering::SeqCst);
            let com_hwnd = self
                .win
                .as_ref()
                .and_then(|win| win.int("HWND").ok())
                .map_or(0, |hwnd| hwnd as isize);
            let mut hwnd = com_hwnd;
            let mut source = "com";
            // Текущий COM SlideShowWindow — основной источник идентичности.
            // Сохранённый managed_hwnd — только диагностический ориентир и не
            // подставляется автоматически, если COM не подтвердил окно.
            if hwnd != 0 {
                let valid = SlideshowIdentity::capture(hwnd).is_some_and(|identity| {
                    identity.matches_document(pid, &self.doc_name, HwndEvidence::Com)
                });
                if !valid {
                    crate::jlog!(
                        "[OperatorRuntime] OPERATOR_WINDOW_IDENTITY_REJECTED gen={gen} source=com hwnd={hwnd:#x} managed={managed:#x} pid={pid} doc={} reason=com_window_invalid",
                        self.doc_name
                    );
                    hwnd = 0;
                }
            }
            if hwnd == 0 {
                // Ограниченная повторная проверка: только уникальное окно
                // показа, появившееся после Run, с PID/классом/заголовком.
                // Это не делает managed_hwnd доказательством.
                let fallback = super::discover_slideshow_window_target(
                    pid,
                    &self.doc_name,
                    &self.pre_run_windows,
                    gen,
                    true,
                    presentator_visual_lab::viewport_rect(),
                );
                if fallback != 0 {
                    // discover_slideshow_window уже применил более строгий
                    // отбор: новое/изменённое top-level окно либо уникальный
                    // PPTFrameClass с заголовком показа и именем документа.
                    // Здесь повторно проверяем PID/класс/жизнь окна, но не
                    // требуем COM-доказательства, которого в fallback нет.
                    let valid = SlideshowIdentity::capture(fallback).is_some_and(|identity| {
                        identity.matches_document(pid, &self.doc_name, HwndEvidence::Com)
                    });
                    if valid {
                        hwnd = fallback;
                        source = "fallback";
                    } else {
                        crate::jlog!(
                            "[OperatorRuntime] OPERATOR_WINDOW_IDENTITY_REJECTED gen={gen} source=fallback hwnd={fallback:#x} managed={managed:#x} pid={pid} doc={} reason=fallback_invalid",
                            self.doc_name
                        );
                    }
                }
            }
            if hwnd == 0 {
                let detail = self
                    .win
                    .as_ref()
                    .and_then(|win| win.int("HWND").ok())
                    .map_or(0, |hwnd| hwnd as isize);
                let result = Err(format!(
                    "актуальный HWND не подтверждён: com={com_hwnd:#x} com_now={detail:#x} managed={managed:#x} pid={pid} doc={}",
                    self.doc_name
                ));
                crate::jlog!(
                    "[OperatorRuntime] OPERATOR_WINDOW_IDENTITY_REJECTED gen={gen} request={request_id} source=none com={com_hwnd:#x} managed={managed:#x} pid={pid} doc={} reason={}",
                    self.doc_name,
                    result.as_ref().err().map(String::as_str).unwrap_or("")
                );
                self.emit_for(
                    gen,
                    PptEvent::VisibilityConfirmed {
                        request_id,
                        generation: gen,
                        visible,
                        result,
                    },
                );
                return;
            }
            let title_diag = SlideshowIdentity::capture(hwnd).map(|identity| {
                (
                    identity.class.clone(),
                    identity.title.clone(),
                    super::windowed_slideshow_title(&identity.title, &self.doc_name),
                )
            });
            if managed != hwnd {
                self.ctx.managed_hwnd.store(hwnd, Ordering::SeqCst);
                self.emit_for(
                    self.sid,
                    PptEvent::WindowChanged {
                        old: managed,
                        hwnd,
                    },
                );
                crate::jlog!(
                    "[PptRuntime] PPT_HWND_REPLACED gen={} old_hwnd={managed:#x} hwnd={hwnd:#x} source={source}",
                    self.sid
                );
            }
            if let Some((class, title, title_ok)) = title_diag {
                if class == "PPTFrameClass" && !title_ok {
                    crate::jlog!(
                        "[OperatorRuntime] OPERATOR_WINDOW_TITLE_DIAGNOSTIC gen={gen} hwnd={hwnd:#x} source={source} doc={} title={title:?}",
                        self.doc_name
                    );
                }
            }
            crate::jlog!(
                "[OperatorRuntime] OPERATOR_WINDOW_IDENTITY_SOURCE gen={gen} hwnd={hwnd:#x} source={source} com={com_hwnd:#x} managed={managed:#x} pid={pid}"
            );
            let created = self.ctx.pid_created.load(Ordering::SeqCst);
            let identity = super::OperatorWindowIdentity {
                hwnd,
                generation: gen,
                pid,
                created,
                managed_hwnd: hwnd,
            };
            let result = if visible {
                super::show_operator_slideshow(identity, &self.doc_name, foreground, gen)
            } else {
                super::hide_operator_slideshow(identity, &self.doc_name, gen)
            };
            let ok = result.is_ok();
            crate::jlog!(
                "[OperatorRuntime] OPERATOR_VISIBILITY_CONFIRMED gen={gen} request={request_id} visible={visible} ok={ok} hwnd={hwnd:#x} elapsed_ms={}",
                now.elapsed().as_millis()
            );
            self.emit_for(
                gen,
                PptEvent::VisibilityConfirmed {
                    request_id,
                    generation: gen,
                    visible,
                    result,
                },
            );
        }

        fn goto_checked(&mut self, gen: u64, request_id: u64, slide: usize) {
            let received = Instant::now();
            let host_current = self.ctx.current.load(Ordering::SeqCst);
            let result = if !super::activation_request_is_current(gen, self.sid, host_current) {
                Err("устаревший запрос перехода".into())
            } else if let Some(win) = self.win.clone() {
                self.command_inner(&win, Some(Req::Goto(slide))).map_err(|error| error.message())
            } else {
                Err("окно показа не открыто".into())
            };
            let apply_ms = received.elapsed().as_millis() as u64;
            let emit_started = Instant::now();
            let ok = result.is_ok();
            self.emit_for(gen, PptEvent::GotoCompleted { request_id, result });
            crate::jlog!(
                "[ComTiming] request kind=goto gen={gen} request={request_id} slide={slide} apply_ms={apply_ms} emit_ms={} total_ms={} ok={ok}",
                emit_started.elapsed().as_millis(),
                received.elapsed().as_millis()
            );
        }

        /// Резервный Next: фактическое выполнение подтверждается только после
        /// возврата `command_inner` событием `NextCompleted`. Успешная отправка
        /// в канал не считается навигацией.
        fn next_checked_command(&mut self, gen: u64, request_id: u64, expected_steps: u32) {
            let received = Instant::now();
            let host_current = self.ctx.current.load(Ordering::SeqCst);
            self.last_next_executed = None;
            let result = if !super::activation_request_is_current(gen, self.sid, host_current) {
                crate::jlog!(
                    "[PptRuntime] PPT_NAV_NEXT_STALE gen={gen} request={request_id} sid={} current={host_current}",
                    self.sid
                );
                Err("устаревший запрос последовательного Next".to_string())
            } else if let Some(win) = self.win.clone() {
                self.command_inner(
                    &win,
                    Some(Req::NextChecked { gen, request_id, expected_steps }),
                )
                .map_err(|error| error.message())
            } else {
                Err("показ PowerPoint не активен".to_string())
            };
            let executed = self.last_next_executed.unwrap_or(false);
            self.last_next_executed = None;
            let ok = result.is_ok();
            self.emit_for(
                gen,
                PptEvent::NextCompleted {
                    request_id,
                    executed,
                    result,
                },
            );
            crate::jlog!(
                "[PptRuntime] PPT_NAV_NEXT_COMPLETED gen={gen} request={request_id} expected={expected_steps} executed={executed} ok={ok} elapsed_ms={}",
                received.elapsed().as_millis()
            );
        }

        /// 6.6.4: одно прямое действие Native PowerPoint. Для Next используется
        /// существующая защита последнего слайда; ClickIndex не требуется.
        fn native_action_command(
            &mut self,
            gen: u64,
            request_id: u64,
            action: super::NavAction
        ) {
            let received = Instant::now();
            let host_current = self.ctx.current.load(Ordering::SeqCst);
            self.last_next_executed = None;
            let result = if !super::activation_request_is_current(gen, self.sid, host_current) {
                crate::jlog!(
                    "[PptRuntime] PPT_NATIVE_ACTION_STALE gen={gen} request={request_id} sid={} current={host_current}",
                    self.sid
                );
                Err("устаревший запрос Native-действия".to_string())
            } else if let Some(win) = self.win.clone() {
                self.command_inner(
                    &win,
                    Some(Req::NativeAction {
                        gen,
                        request_id,
                        action,
                    }),
                )
                .map_err(|error| error.message())
            } else {
                Err("показ PowerPoint не активен".to_string())
            };
            let executed = match action {
                super::NavAction::Next => self.last_next_executed.unwrap_or(false),
                super::NavAction::Previous => result.is_ok(),
            };
            self.last_next_executed = None;
            let ok = result.is_ok();
            self.emit_for(
                gen,
                PptEvent::NativeActionCompleted {
                    request_id,
                    action,
                    executed,
                    result,
                },
            );
            crate::jlog!(
                "[PptRuntime] PPT_NATIVE_ACTION_COMPLETED gen={gen} request={request_id} action={action:?} executed={executed} ok={ok} elapsed_ms={}",
                received.elapsed().as_millis()
            );
        }

        fn native_trigger_command(
            &mut self,
            gen: u64,
            request_id: u64,
            trigger: presentator_core::interactive::InteractiveTrigger,
        ) {
            let received = Instant::now();
            let host_current = self.ctx.current.load(Ordering::SeqCst);
            let outcome = if !super::activation_request_is_current(gen, self.sid, host_current) {
                native_trigger::NativeTriggerOutcome {
                    attempted: false,
                    visual_change: false,
                    result: Err("устаревший запрос Native trigger".to_string()),
                }
            } else if let (Some(win), Some(pres)) = (self.win.clone(), self.pres.clone()) {
                let evidence = std::env::var_os("PRESENTATOR_NATIVE_TRIGGER_EVIDENCE_DIR")
                    .map(std::path::PathBuf::from);
                native_trigger::execute(
                    &win,
                    &pres,
                    self.doc_sha256.as_deref(),
                    self.ctx.pid.load(Ordering::SeqCst),
                    self.ctx.managed_hwnd.load(Ordering::SeqCst),
                    &trigger,
                    evidence.as_deref(),
                )
            } else {
                native_trigger::NativeTriggerOutcome {
                    attempted: false,
                    visual_change: false,
                    result: Err("показ PowerPoint не активен".to_string()),
                }
            };
            let ok = outcome.result.is_ok();
            let attempted = outcome.attempted;
            let visual_change = outcome.visual_change;
            self.emit_for(
                gen,
                PptEvent::NativeTriggerCompleted {
                    request_id,
                    trigger: trigger.id.clone(),
                    attempted,
                    visual_change,
                    result: outcome.result,
                },
            );
            crate::jlog!(
                "[PptRuntime] NATIVE_TRIGGER_COMPLETED gen={gen} request={request_id} shape={} sequence={} group={} attempted={attempted} visual_change={visual_change} ok={ok} elapsed_ms={}",
                trigger.id.shape_id,
                trigger.id.sequence_id,
                trigger.id.group_index,
                received.elapsed().as_millis()
            );
            if ok && visual_change {
                crate::jlog!(
                    "[PptRuntime] NATIVE_TRIGGER_EXECUTED gen={gen} request={request_id} shape={} visual_change=true",
                    trigger.id.shape_id
                );
            }
        }

        /// Чтение метаданных анимаций соседнего слайда через объектную модель
        /// уже открытого документа. Никаких `GotoSlide`, `Run`, `Activate` или
        /// изменения видимости; используется существующий COM worker.
        fn animation_metadata(&mut self, gen: u64, request_id: u64, slide: u32) {
            let received = Instant::now();
            let host_current = self.ctx.current.load(Ordering::SeqCst);
            let result = if !super::activation_request_is_current(gen, self.sid, host_current) {
                Err("устаревший запрос метаданных анимаций".to_string())
            } else if self.win.is_none() {
                Err("показ PowerPoint не активен".to_string())
            } else {
                self.read_animation_metadata(slide)
            };
            let source = match &result {
                Ok(metadata) if metadata.classification_complete => "com_metadata",
                Ok(_) => "com_metadata_incomplete",
                Err(_) => "unavailable",
            };
            if let Ok(metadata) = &result {
                crate::jlog!(
                    "[PptRuntime] PPT_ANIMATION_PREFETCH_COMPLETED gen={gen} slide={slide} source={source} request={request_id} elapsed_ms={} read={}/{} unread={} complete={}",
                    received.elapsed().as_millis(),
                    metadata.effects_read,
                    metadata.effects_total,
                    metadata.effects_unread,
                    metadata.classification_complete
                );
            } else {
                crate::jlog!(
                    "[PptRuntime] PPT_ANIMATION_PREFETCH_UNAVAILABLE gen={gen} slide={slide} source={source} request={request_id} elapsed_ms={}",
                    received.elapsed().as_millis()
                );
            }
            self.emit_for(
                gen,
                PptEvent::AnimationMetadata { request_id, slide, result }
            );
        }

        fn read_animation_metadata(&self, slide: u32) -> Result<super::PptAnimationMetadata, String> {
            let pres = self
                .pres
                .as_ref()
                .ok_or_else(|| "управляемый документ PowerPoint не найден".to_string())?;
            if slide == 0 {
                return Err("номер слайда для метаданных не задан".to_string());
            }
            let slide_obj = pres
                .obj("Slides")
                .and_then(|slides| slides.obj_at("Item", &[i(slide as i32)]))
                .map_err(|e| format!("слайд {slide}: {e}"))?;
            let timeline = slide_obj
                .obj("TimeLine")
                .map_err(|e| format!("TimeLine слайда {slide}: {e}"))?;
            let mut metadata = super::PptAnimationMetadata {
                slide,
                ..super::PptAnimationMetadata::default()
            };
            let main = timeline.obj("MainSequence").ok();
            if let Some(main) = main.as_ref() {
                if let Ok(raw_count) = main.int("Count") {
                    if let Ok(count) = u32::try_from(raw_count) {
                        metadata.main_sequence_count = Some(count);
                        metadata.effects_total = count;
                        let mut on_page = 0u32;
                        let mut with_previous = 0u32;
                        let mut after_previous = 0u32;
                        let mut shape_click = 0u32;
                        let mut duration_ms = 0u64;
                        let mut effects_read = 0u32;
                        let mut effects_unread = 0u32;
                        let mut duration_read = false;
                        for index in 1..=count {
                            let Ok(effect) = main.obj_at("Item", &[i(index as i32)]) else {
                                effects_unread = effects_unread.saturating_add(1);
                                continue;
                            };
                            let Ok(timing) = effect.obj("Timing") else {
                                effects_unread = effects_unread.saturating_add(1);
                                continue;
                            };
                            let Ok(trigger) = timing.int("TriggerType") else {
                                effects_unread = effects_unread.saturating_add(1);
                                continue;
                            };
                            effects_read = effects_read.saturating_add(1);
                            match trigger {
                                1 => on_page = on_page.saturating_add(1),
                                2 => with_previous = with_previous.saturating_add(1),
                                3 => after_previous = after_previous.saturating_add(1),
                                4 => shape_click = shape_click.saturating_add(1),
                                _ => {}
                            }
                            if let Ok(duration) = timing.num("Duration") {
                                if duration.is_finite() && duration > 0.0 {
                                    duration_read = true;
                                    duration_ms = duration_ms
                                        .saturating_add((duration * 1000.0).round() as u64);
                                }
                            }
                        }
                        metadata.effects_read = effects_read;
                        metadata.effects_unread = effects_unread;
                        // Ошибки Duration не влияют на классификацию шагов.
                        // Ошибки Item/Timing/TriggerType делают результат частичным.
                        metadata.classification_complete = effects_unread == 0;
                        if metadata.classification_complete {
                            metadata.on_page_click = Some(on_page);
                            metadata.with_previous = Some(with_previous);
                            metadata.after_previous = Some(after_previous);
                            metadata.shape_click = Some(shape_click);
                        }
                        if duration_read {
                            metadata.duration_ms = Some(duration_ms);
                        }
                    } else {
                        // Отрицательное/некорректное Count не превращается в
                        // подтверждённый ноль.
                        crate::jlog!(
                            "[PptRuntime] PPT_ANIMATION_COM_METADATA_INVALID slide={slide} main_count={raw_count} action=keep_previous"
                        );
                        metadata.classification_complete = false;
                    }
                }
            }
            if let Ok(interactive) = timeline.obj("InteractiveSequences") {
                if let Ok(count) = interactive.int("Count") {
                    metadata.interactive_sequence_count = Some(count.max(0) as u32);
                }
            }
            if metadata.main_sequence_count.is_none()
                && metadata.interactive_sequence_count.is_none()
            {
                return Err(format!(
                    "PowerPoint не предоставил метаданные анимаций слайда {slide}"
                ));
            }
            crate::jlog!(
                "[PptRuntime] PPT_ANIMATION_COM_METADATA slide={slide} main={:?} on_page={:?} with_prev={:?} after_prev={:?} shape_click={:?} interactive={:?} read={}/{} unread={} complete={}",
                metadata.main_sequence_count,
                metadata.on_page_click,
                metadata.with_previous,
                metadata.after_previous,
                metadata.shape_click,
                metadata.interactive_sequence_count,
                metadata.effects_read,
                metadata.effects_total,
                metadata.effects_unread,
                metadata.classification_complete
            );
            Ok(metadata)
        }

        fn media_checked(
            &mut self,
            gen: u64,
            request_id: u64,
            slide: usize,
            shape_id: i32,
            control: crate::fleet::protocol::MediaControl,
            media: Option<presentator_core::interactive::MediaIdentity>
        ) {
            use crate::fleet::protocol::MediaControl;
            let host_current = self.ctx.current.load(Ordering::SeqCst);
            let result = if !super::activation_request_is_current(gen, self.sid, host_current) {
                Err("устаревшая команда медиа".to_string())
            } else if let Some(win) = self.win.clone() {
                (|| -> R<()> {
                    let view = win.obj("View")?;
                    let current = view.obj("Slide")?.int("SlideIndex")?.max(0) as usize;
                    if current != slide {
                        return Err(com::io(std::io::Error::other(format!(
                            "слайд медиа изменился: {current} вместо {slide}"
                        ))));
                    }
                    let shapes = view.obj("Slide")?.obj("Shapes")?;
                    let count = shapes.int("Count").unwrap_or(0);
                    let mut found = false;
                    let mut media_format = None;
                    for k in 1..=count {
                        let Ok(shape) = shapes.obj_at("Item", &[i(k as i32)]) else { continue };
                        if shape.int("Id").ok() != Some(shape_id as i64) {
                            continue;
                        }
                        let format = shape.obj("MediaFormat").ok();
                        let media = format.is_some()
                            || shape
                                .obj("PlaceholderFormat")
                                .and_then(|p| p.int("ContainedType"))
                                .is_ok_and(|c| c == 16);
                        if !media {
                            break;
                        }
                        found = true;
                        media_format = format;
                        break;
                    }
                    if !found {
                        return Err(com::io(std::io::Error::other(format!(
                            "медиаобъект {shape_id} не найден на слайде {slide}"
                        ))));
                    }
                    if matches!(control, MediaControl::Mute | MediaControl::Unmute) {
                        let desired = control == MediaControl::Mute;
                        let format = media_format.ok_or_else(|| {
                            com::io(std::io::Error::other("MediaFormat для scoped Mute недоступен"))
                        })?;
                        format.put("Muted", windows::core::VARIANT::from(desired))?;
                        let actual = format.bool("Muted")?;
                        if actual != desired {
                            return Err(com::io(std::io::Error::other(format!(
                                "MediaFormat.Muted readback не совпал: expected={desired} actual={actual}"
                            ))));
                        }
                        if let Some(item) = self.mlist.iter_mut().find(|item| item.id == shape_id) {
                            item.muted = Some(actual);
                        }
                        crate::jlog!(
                            "[PptRuntime] MEDIA_MUTE_READBACK gen={gen} request={request_id} slide={slide} shape={shape_id} muted={actual}"
                        );
                        return Ok(());
                    }
                    let player = view.obj_at("Player", &[i(shape_id)])?;
                    let expected = match control {
                        MediaControl::Play | MediaControl::Resume | MediaControl::Restart => 0,
                        MediaControl::Pause => 1,
                        MediaControl::Stop => 2,
                        MediaControl::Mute | MediaControl::Unmute => {
                            return Err(com::io(std::io::Error::other("scoped Mute не использует Player.State")));
                        }
                    };
                    let force_api_failure = cfg!(debug_assertions)
                        && control == MediaControl::Play
                        && std::env::var_os("PRESENTATOR_MEDIA_FORCE_API_FAIL").is_some();
                    if !force_api_failure {
                        match control {
                            MediaControl::Play | MediaControl::Resume => {
                                player.call("Play", &[])?;
                            }
                            MediaControl::Pause => {
                                player.call("Pause", &[])?;
                            }
                            MediaControl::Stop => {
                                player.call("Stop", &[])?;
                            }
                            MediaControl::Restart => {
                                player.call("Stop", &[])?;
                                player.call("Play", &[])?;
                            }
                            MediaControl::Mute | MediaControl::Unmute => {
                                return Err(com::io(std::io::Error::other("scoped Mute не использует Player.Play/Stop")));
                            }
                        }
                    }
                    let mut actual = None;
                    let mut attempts = 0u32;
                    while attempts < 40 {
                        attempts += 1;
                        actual = player.int("State").ok();
                        if actual == Some(expected) {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(25));
                    }
                    crate::jlog!(
                        "[PptRuntime] MEDIA_EXECUTOR_STATE gen={gen} request={request_id} slide={slide} shape={shape_id} control={control:?} expected={expected} actual={actual:?} attempts={attempts}"
                    );
                    if actual != Some(expected) {
                        if !matches!(control, MediaControl::Play | MediaControl::Resume | MediaControl::Restart) {
                            return Err(com::io(std::io::Error::other(format!(
                                "PowerPoint media state не подтверждён: expected={expected} actual={actual:?}"
                            ))));
                        }
                        let identity = media.as_ref().filter(|identity| identity.is_valid()).ok_or_else(|| {
                            com::io(std::io::Error::other("Native media click без полной identity запрещён"))
                        })?;
                        let pres = self.pres.clone().ok_or_else(|| {
                            com::io(std::io::Error::other("управляемый PowerPoint document недоступен"))
                        })?;
                        crate::jlog!(
                            "[PptRuntime] PPT_MEDIA_API_FALLBACK gen={gen} request={request_id} slide={slide} shape={shape_id} control={control:?} route=managed_click"
                        );
                        let outcome = super::native_trigger::execute_media(
                            &win,
                            &pres,
                            self.doc_sha256.as_deref(),
                            self.ctx.pid.load(Ordering::SeqCst),
                            self.ctx.managed_hwnd.load(Ordering::SeqCst),
                            identity,
                            control,
                        );
                        crate::jlog!(
                            "[PptRuntime] PPT_MEDIA_FALLBACK_OUTCOME gen={gen} request={request_id} attempted={} playing={}",
                            outcome.attempted,
                            outcome.playing
                        );
                        if let Err(error) = outcome.result {
                            return Err(com::io(std::io::Error::other(error)));
                        }
                    }
                    Ok(())
                })()
                .map_err(|error| error.message())
            } else {
                Err("окно показа не открыто".into())
            };
            if result.is_ok() {
                if let Some(win) = self.win.clone() {
                    if let Ok(view) = win.obj("View") {
                        self.media_report(&view);
                    }
                }
            }
            self.emit_for(gen, PptEvent::MediaCompleted { request_id, result });
        }

        fn goto_click_checked(&mut self, gen: u64, request_id: u64, slide: usize, click: i32, absolute: bool) {
            let received = Instant::now();
            let host_current = self.ctx.current.load(Ordering::SeqCst);
            let request = if absolute {
                Req::GotoClickAbsolute { gen, slide, click }
            } else {
                Req::GotoClick { gen, slide, click }
            };
            let result = if !super::activation_request_is_current(gen, self.sid, host_current) {
                Err("устаревший запрос анимации".into())
            } else if click < -2 {
                Err("недопустимый шаг анимации".into())
            } else if let Some(win) = self.win.clone() {
                self.command_inner(&win, Some(request))
                    .map_err(|error| error.message())
            } else {
                Err("окно показа не открыто".into())
            };
            let apply_ms = received.elapsed().as_millis() as u64;
            let emit_started = Instant::now();
            let ok = result.is_ok();
            self.emit_for(gen, PptEvent::GotoCompleted { request_id, result });
            crate::jlog!(
                "[ComTiming] request kind=goto_click gen={gen} request={request_id} slide={slide} click={click} absolute={absolute} apply_ms={apply_ms} emit_ms={} total_ms={} ok={ok}",
                emit_started.elapsed().as_millis(),
                received.elapsed().as_millis()
            );
        }

        /// Пока PowerPoint выполняет запрос — для показателя «PowerPoint не отвечает».
        fn busy(&mut self, f: impl FnOnce(&mut Self)) {
            if self.owns_flags() {
                self.ctx.waiting.store(now_ms(), Ordering::SeqCst);
            }
            f(self);
            if self.owns_flags() {
                self.ctx.waiting.store(0, Ordering::SeqCst);
            }
        }

        /// Живой PowerPoint; если его закрыли или он упал — запускаем заново.
        fn app(&mut self) -> R<Disp> {
            if let Some(a) = &self.app {
                if a.get("Version").is_ok() {
                    return Ok(a.clone());
                }
                self.app = None;
            }
            // Если PowerPoint уже работал до нас, процесс не наш: его нельзя
            // завершать, даже если мост решит перезапуститься.
            let existing_pid = crate::diagnostics::health::powerpoint_pid().unwrap_or(0);
            let a = Disp::create("PowerPoint.Application")?;
            self.app_version = a.text("Version").unwrap_or_default();
            // Номер процесса — чтобы завершить PowerPoint, если он зависнет. PowerPoint один на
            // пользователя, поэтому ищем его по имени: Application.HWND через IDispatch недоступен.
            let pid = crate::diagnostics::health::powerpoint_pid().unwrap_or(0);
            if self.owns_flags() {
                self.ctx.pid_owned.store(existing_pid == 0, Ordering::SeqCst);
            }
            crate::jlog!("PowerPoint запущен (процесс {pid})");
            if self.owns_flags() {
                self.ctx.pid.store(pid, Ordering::SeqCst);
                self.ctx
                    .pid_created
                    .store(process_creation_time(pid).unwrap_or(0), Ordering::SeqCst);
            }
            self.app = Some(a.clone());
            Ok(a)
        }

        /// «Мягкие» настройки показа: неудача не должна ломать показ, но оставляем след
        /// в журнале — иначе «курсор виден» или «PowerPoint спрашивает о сохранении»
        /// оказываются без объяснений. Текст ошибки уже содержит имя свойства.
        fn soft(what: &str, r: R<()>) {
            if let Err(e) = r {
                crate::jlog!("PowerPoint: {what}: {e}");
            }
        }

        /// Ограниченное восстановление застрявшего поколения. Ищет только
        /// управляемый документ по полному пути; чужие презентации не
        /// закрываются, процесс PowerPoint не завершается.
        fn recover_generation(&mut self, gen: u64, path: &Path) {
            if gen == 0 {
                self.emit_for(gen, PptEvent::CloseFailed(
                    "не задано поколение PowerPoint для восстановления".into()
                ));
                return;
            }
            if self.sid != 0 && self.sid != gen {
                crate::jlog!(
                    "[PptRuntime] PPT_RECOVER_STALE gen={gen} current={}",
                    self.sid
                );
                // Устаревший запрос не трогает новый документ; для старого
                // поколения подтверждаем только отсутствие его runtime.
                self.emit_for(gen, PptEvent::Closed);
                return;
            }
            self.sid = gen;
            self.doc_path = Some(path.to_path_buf());
            self.doc_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string();
            crate::jlog!(
                "[PptRuntime] PPT_RECOVER_START gen={gen} pid={} file={}",
                self.ctx.pid.load(Ordering::SeqCst),
                self.doc_name
            );
            let result = if self.pres.is_none() && self.win.is_none() {
                match self.locate_managed_document() {
                    DocumentLookup::Found(pres) => {
                        self.pres = Some(pres);
                        self.close_show_confirmed()
                    }
                    DocumentLookup::Absent => Ok(()),
                    DocumentLookup::Unknown(reason) => Err(reason),
                }
            } else {
                self.close_show_confirmed()
            };
            match result {
                Ok(()) => {
                    self.pres = None;
                    self.win = None;
                    self.doc_path = None;
                    self.doc_sha256 = None;
                    self.doc_name.clear();
                    self.sid = 0;
                    self.release_borrowed_preview();
                    self.set_local_show_released(true);
                    crate::jlog!("[PptRuntime] PPT_RECOVER_CONFIRMED gen={gen}");
                    self.emit_for(gen, PptEvent::Closed);
                }
                Err(error) => {
                    crate::jlog!(
                        "[PptRuntime] PPT_RECOVER_FAILED gen={gen} reason={error}"
                    );
                    self.emit_for(gen, PptEvent::CloseFailed(error));
                }
            }
        }

        fn handle(&mut self, req: Req) {
            match req {
                Req::Open {
                    sid,
                    path,
                    windowed,
                    monitor,
                    slides,
                    width,
                    operator_auxiliary,
                    operator_cursor,
                    sha256,
                } => {
                    if self.ctx.current.load(Ordering::SeqCst) != sid {
                        self.emit_for(sid, PptEvent::Error("показ уже заменён другой операцией".into()));
                        return;
                    }
                    self.operator_auxiliary = operator_auxiliary;
                    self.operator_cursor = operator_cursor;
                    // Локальный показ главнее предпросмотра: освобождаем только
                    // собственный документ предпросмотра, не трогая `pres`.
                    // Если освобождение не подтверждено, локальный показ не
                    // начинаем — иначе два документа конфликтуют в COM.
                    if self.preview.is_some() {
                        if let Err(e) = self.close_preview_confirmed() {
                            crate::jlog!(
                                "PowerPoint: локальный показ не начат — предпросмотр не освобождён: {e}"
                            );
                            self.emit_for(
                                sid,
                                PptEvent::Error(format!(
                                    "предпросмотр не освобождён; локальный показ не начат: {e}"
                                )),
                            );
                            return;
                        }
                    }
                    let had_previous = self.pres.is_some() || self.win.is_some();
                    let previous_sid = self.sid;
                    if had_previous {
                        match self.close_show_confirmed() {
                            Ok(()) => {
                                // Закрытие старого документа при замене тоже
                                // подтверждается явно, иначе Controller не узнает
                                // об освобождении прежнего поколения.
                                if previous_sid != 0 && previous_sid != sid {
                                    self.emit_for(previous_sid, PptEvent::Closed);
                                }
                            }
                            Err(e) => {
                                crate::jlog!(
                                    "PowerPoint: новый Open отклонён — предыдущий документ не освобождён: {e}"
                                );
                                self.emit_for(self.sid, PptEvent::CloseFailed(e.clone()));
                                self.emit_for(
                                    sid,
                                    PptEvent::Error(
                                        "предыдущий показ не подтвердил освобождение; новый Open не начат".into(),
                                    ),
                                );
                                return;
                            }
                        }
                    }
                    self.sid = sid;
                    self.last_pos = None;
                    self.last_click = None;
                    self.doc_path = Some(path.clone());
                    self.doc_sha256 = (!sha256.is_empty()).then(|| sha256.to_ascii_lowercase());
                    self.doc_name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default()
                        .to_string();
                    self.poll_failures = 0;
                    self.poll_state = PollState::Healthy;
                    self.last_poll_code = None;
                    self.runtime_lost_reported = false;
                    self.end_confirmed = false;
                    // Новый документ пока не освобождён. Если Open не удался и
                    // закрытие подтверждено, флаг вернётся в true ниже.
                    self.set_local_show_released(false);
                    if let Err(e) = self.open(&path, windowed, &monitor, slides, width) {
                        self.emit(PptEvent::Error(e.message()));
                        if let Err(close) = self.close_show_confirmed() {
                            self.emit_for(sid, PptEvent::CloseFailed(close));
                        } else {
                            self.set_local_show_released(true);
                        }
                    }
                }
                Req::Close(request) => {
                    let sid = request.generation;
                    self.close_show_id = request.show_id;
                    self.close_operation_id = request.operation_id;
                    if self.sid == sid {
                        match self.close_show_confirmed() {
                            Ok(()) => {
                                self.sid = 0;
                                self.set_local_show_released(true);
                                self.emit_for(sid, PptEvent::Closed);
                            }
                            Err(e) => {
                                crate::jlog!("PowerPoint: закрытие не подтверждено: {e}");
                                self.emit_for(sid, PptEvent::CloseFailed(e));
                            }
                        }
                    } else if sid != 0 {
                        // Запрошенное поколение уже не является текущим
                        // документом. Подтверждаем его отсутствие, не трогая
                        // текущий B и не выдавая общий release за B.
                        crate::jlog!(
                            "PowerPoint: Close отсутствующего поколения {sid}; текущее {}",
                            self.sid
                        );
                        self.emit_for(sid, PptEvent::Closed);
                    }
                }
                Req::Recover { gen, path } => self.recover_generation(gen, &path),
                Req::AnimationMetadata { gen, request_id, slide } => {
                    self.animation_metadata(gen, request_id, slide)
                }
                Req::Activate { gen, request_id } => self.activate(gen, request_id),
                Req::OperatorVisibility {
                    gen,
                    request_id,
                    visible,
                    foreground,
                } => self.operator_visibility(gen, request_id, visible, foreground),
                Req::NextChecked { gen, request_id, expected_steps } => {
                    self.next_checked_command(gen, request_id, expected_steps)
                }
                Req::NativeAction {
                    gen,
                    request_id,
                    action,
                } => self.native_action_command(gen, request_id, action),
                Req::NativeTrigger {
                    gen,
                    request_id,
                    trigger,
                } => self.native_trigger_command(gen, request_id, trigger),
                Req::GotoChecked { gen, request_id, slide } => self.goto_checked(gen, request_id, slide),
                Req::GotoClickChecked { gen, request_id, slide, click, absolute } => {
                    self.goto_click_checked(gen, request_id, slide, click, absolute)
                }
                Req::MediaChecked {
                    gen,
                    request_id,
                    slide,
                    shape_id,
                    control,
                    media
                } => self.media_checked(gen, request_id, slide, shape_id, control, media),
                Req::MediaPoll => {
                    if let Some(view) = self.win.as_ref().and_then(|win| win.obj("View").ok()) {
                        self.media_report(&view);
                    }
                }
                Req::Cursor(c) => {
                    self.cursor = c;
                    // Операторский показ сохраняет указатель видимым даже при
                    // общей демонстрационной настройке «скрыть курсор».
                    let c = if self.operator_cursor { 4 } else { c };
                    // Показа ещё нет (напоминание перед открытием) — применится при открытии.
                    if let Some(v) = self.win.as_ref().and_then(|w| w.obj("View").ok()) {
                        Self::soft("не удалось поменять видимость курсора — курсор на показе может быть виден", v.put("PointerType", i(c)));
                    }
                }
                Req::Zoom(n, width, file) => match self.zoom(n, width, &file) {
                    Ok(()) => self.emit(PptEvent::Zoom(n)),
                    Err(e) => self.emit(PptEvent::ZoomFailed(e.message())),
                },
                Req::PreviewOpen {
                    generation,
                    request_id,
                    path,
                    sha256,
                } => self.preview_open(generation, request_id, &path, &sha256),
                Req::PreviewExport {
                    generation,
                    request_id,
                    slide,
                    width,
                    height,
                    format,
                    path,
                } => {
                    self.preview_export(generation, request_id, slide, width, height, format, &path)
                }
                Req::PreviewClose {
                    generation,
                    request_id,
                } => self.preview_close(generation, request_id),
                Req::Quit => {}
                other => self.command(Some(other)),
            }
        }

        fn open(&mut self, path: &Path, windowed: bool, monitor: &str, slides: Option<PathBuf>, width: u32) -> R<()> {
            if self.open_show(path, windowed, monitor).is_err() {
                // Повторный Open допустим только после подтверждённого
                // освобождения частично созданного документа.
                if let Err(close) = self.close_show_confirmed() {
                    return Err(com::io(std::io::Error::other(
                        format!("частично открытый документ не освобождён: {close}"),
                    )));
                }
                self.app = None;
                self.open_show(path, windowed, monitor)?;
            }
            let mut hwnd = match self.win.as_ref().map(|w| w.int("HWND")) {
                Some(Ok(hwnd)) => hwnd as isize,
                Some(Err(e)) => {
                    crate::jlog!(
                        "[PptRuntime] PPT_HWND_COM_UNAVAILABLE gen={} code={:#x} message={}",
                        self.sid,
                        e.code().0,
                        e.message()
                    );
                    crate::jlog!("PowerPoint HWND через COM недоступен: {}", e.message());
                    #[cfg(test)]
                    eprintln!("PPT HWND COM ERROR: {}", e.message());
                    0
                }
                None => 0,
            };
            if hwnd != 0 {
                // COM может вернуть чужой/устаревший HWND, если процесс
                // PowerPoint обслуживает несколько документов. Принимаем
                // только окно своего процесса ожидаемого класса, иначе
                // используем однозначный Win32-fallback или честно отказываем.
                let mut owner = 0u32;
                unsafe {
                    super::GetWindowThreadProcessId(hwnd, &mut owner);
                }
                let mut class_buf = [0u16; 128];
                let n = unsafe {
                    super::GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32)
                };
                let class = String::from_utf16_lossy(&class_buf[..n.max(0) as usize]);
                let expected_pid = self.ctx.pid.load(Ordering::SeqCst);
                if let Err(error) = super::slideshow_identity_ok(&class, owner, expected_pid) {
                    crate::jlog!(
                        "[PptRuntime] PPT_WINDOW_IDENTITY_REJECTED gen={} hwnd={hwnd:#x} owner={owner} expected={expected_pid} class={class} reason={error}",
                        self.sid
                    );
                    hwnd = 0;
                }
            }
            if hwnd != 0 && unsafe { IsWindow(hwnd) } == 0 { hwnd = 0; }
            if hwnd == 0 {
                let pid = self.ctx.pid.load(Ordering::SeqCst);
                // Run может вернуться раньше, чем Windows создаст окно слайд-шоу.
                for attempt in 0..20 {
                    hwnd = super::discover_slideshow_window_target(
                        pid,
                        path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                        &self.pre_run_windows,
                        self.sid,
                        attempt == 0,
                        presentator_visual_lab::viewport_rect(),
                    );
                    if hwnd != 0 { break; }
                    if attempt < 19 { std::thread::sleep(Duration::from_millis(50)); }
                }
                crate::jlog!("PowerPoint HWND через Windows: PID={pid}, HWND={hwnd}");
                #[cfg(test)]
                {
                    eprintln!("PPT HWND FALLBACK: recorded PID={pid}, HWND={hwnd}");
                    if hwnd == 0 { super::diagnose_slideshow_windows(pid); }
                }
            }
            if hwnd != 0 {
                self.ctx.managed_hwnd.store(hwnd, Ordering::SeqCst);
                crate::jlog!(
                    "[PptRuntime] PPT_WINDOW_IDENTITY_CONFIRMED gen={} hwnd={hwnd:#x} pid={} file={}",
                    self.sid,
                    self.ctx.pid.load(Ordering::SeqCst),
                    self.doc_name
                );
            } else {
                crate::jlog!(
                    "[PptRuntime] PPT_WINDOW_IDENTITY_AMBIGUOUS gen={} pid={} file={}",
                    self.sid,
                    self.ctx.pid.load(Ordering::SeqCst),
                    self.doc_name
                );
            }
            if let Some(rect) = presentator_visual_lab::viewport_rect() {
                crate::platform::windows::display::fit_hwnd(hwnd, rect, 0);
            }
            // Native/оконный показ не скрывается: он только опускается за
            // фоновую сцену до подтверждённого Reveal.
            super::hide_slideshow(hwnd);
            if self.operator_auxiliary && hwnd != 0 {
                let app_pid = self.ctx.pid.load(Ordering::SeqCst);
                let owned = self.ctx.pid_owned.load(Ordering::SeqCst);
                super::hide_owned_powerpoint_frames(app_pid, owned, hwnd);
            }
            self.emit(PptEvent::Ready(self.total, hwnd));
            if let Some(view) = self.win.as_ref().and_then(|win| win.obj("View").ok()) {
                let slide = view
                    .obj("Slide")
                    .and_then(|slide| slide.int("SlideIndex"))
                    .ok()
                    .and_then(|value| usize::try_from(value).ok())
                    .unwrap_or(0);
                let (click_index, click_count) = Self::click_state(&view);
                if slide > 0 {
                    self.last_click = Some((slide, click_index, click_count));
                    self.emit_telemetry(slide, self.total, click_index, click_count);
                    self.emit(PptEvent::Click {
                        slide,
                        click_index,
                        click_count
                    });
                }
                self.media_report(&view);
            }
            self.sdir = slides;
            if let Some(dir) = self.sdir.clone() {
                let _ = self.plan_slides(&dir, width);
            }
            Ok(())
        }

        fn open_show(&mut self, path: &Path, windowed: bool, monitor: &str) -> R<()> {
            let app = self.app()?;
            set_monitor(&app, monitor);
            // Только для чтения, без заголовка «Без имени», без окна.
            let pres = app.obj("Presentations")?.obj_at("Open", &[s(&path.to_string_lossy()), i(-1), i(0), i(0)])?;
            self.pres = Some(pres.clone());
            self.total = pres.obj("Slides")?.int("Count")?.max(0) as usize;
            let ps = pres.obj("PageSetup")?;
            self.size = (ps.num("SlideWidth")?.max(1.0), ps.num("SlideHeight")?.max(1.0));
            let ss = pres.obj("SlideShowSettings")?;
            // 1 — докладчиком (на весь экран), 2 — в окне.
            ss.put("ShowType", i(if windowed { 2 } else { 1 }))?;
            // 6.7.6: не отключать авторские анимации при запуске показа.
            Self::soft(
                "PowerPoint не подтвердил ShowWithAnimation; анимации остаются на усмотрение PowerPoint",
                ss.put("ShowWithAnimation", i(-1))
            );
            Self::soft("не удалось выключить режим докладчика — на экране показа может появиться панель докладчика", ss.put("ShowPresenterView", i(0)));
            let run_started = Instant::now();
            let pid = self.ctx.pid.load(Ordering::SeqCst);
            self.pre_run_windows = super::process_window_snapshots(pid);
            let win = ss.obj("Run")?;
            crate::jlog!(
                "[PptRuntime] PPT_SHOW_CONFIGURATION gen={} windowed={windowed} show_type={:?} slides={}",
                self.sid,
                ss.int("ShowType").ok(),
                self.total,
            );
            if let Some((x, y, width, height)) = presentator_visual_lab::viewport_rect() {
                let dpi = presentator_visual_lab::viewport().map_or(96, |viewport| viewport.dpi);
                let points = |value: i32| (value as f64 * 72.0 / dpi as f64).round() as i32;
                Self::soft("Visual Lab SlideShowWindow.Left недоступен", win.put("Left", i(points(x))));
                Self::soft("Visual Lab SlideShowWindow.Top недоступен", win.put("Top", i(points(y))));
                Self::soft("Visual Lab SlideShowWindow.Width недоступен", win.put("Width", i(points(width))));
                Self::soft("Visual Lab SlideShowWindow.Height недоступен", win.put("Height", i(points(height))));
            }
            let mut run_hwnd = 0isize;
            // Run создаёт окно slideshow сразу; до готовности сцены Native
            // опускаем его за фон.
            if let Ok(hwnd) = win.int("HWND") {
                run_hwnd = hwnd as isize;
                super::hide_slideshow(run_hwnd);
            }
            crate::jlog!(
                "[PptRuntime] PPT_RUN gen={} hwnd={run_hwnd:#x} run_ms={} windowed={windowed}",
                self.sid,
                run_started.elapsed().as_millis()
            );
            self.win = Some(win.clone());
            // Настройки показа выше меняют презентацию. Помечаем её сохранённой: иначе при закрытии
            // PowerPoint спросит о сохранении файла, открытого только для чтения.
            Self::soft("не удалось пометить презентацию сохранённой — при закрытии PowerPoint может спросить о сохранении", pres.put("Saved", i(-1)));
            // Указатель мыши: операторский показ всегда оставляет видимый
            // указатель, Classic/Agent сохраняют выбранную настройку.
            let pointer = if self.operator_cursor { 4 } else { self.cursor };
            match win.obj("View") {
                Ok(v) => Self::soft("не удалось настроить курсор слайд-шоу — курсор на показе может быть виден", v.put("PointerType", i(pointer))),
                Err(e) => crate::jlog!("PowerPoint: нет вида показа для настройки курсора — курсор на показе может быть виден: {e}"),
            }
            Ok(())
        }

        /// Состояние конкретного управляемого документа. `Name`/`FullName` —
        /// строковые свойства; `obj("Name")` здесь неприменим (ожидает
        /// IDispatch). Если оба свойства ответили «объекта нет», документ
        /// действительно закрыт. Любая иная ошибка — только Unknown.
        fn probe_document(pres: Option<&Disp>) -> DocumentState {
            let Some(p) = pres else { return DocumentState::Closed };
            let mut alive = false;
            let mut busy = false;
            let mut unknown = false;
            for property in ["Name", "FullName"] {
                match p.text(property) {
                    Ok(_) => alive = true,
                    Err(e) if com::is_busy(&e) => busy = true,
                    Err(e) if com::is_missing_object(&e) => {}
                    Err(_) => unknown = true,
                }
            }
            document_state_from_flags(alive, busy, unknown)
        }

        /// Найти только управляемый документ по сохранённому полному пути.
        /// `Absent` означает, что коллекция Presentations была прочитана
        /// успешно и нашего документа в ней нет; это основание считать его
        /// закрытым. Ошибка коллекции — `Unknown`, а не ложное освобождение.
        fn locate_managed_document(&mut self) -> DocumentLookup {
            let Some(path) = self.doc_path.clone() else {
                return DocumentLookup::Unknown(
                    "полный путь управляемого документа неизвестен".into(),
                );
            };
            let app = match self.app() {
                Ok(app) => app,
                Err(error) => {
                    return DocumentLookup::Unknown(format!(
                        "PowerPoint Application недоступен: {error}"
                    ));
                }
            };
            let presentations = match app.obj("Presentations") {
                Ok(presentations) => presentations,
                Err(error) => {
                    return DocumentLookup::Unknown(format!(
                        "коллекция Presentations недоступна: {error}"
                    ));
                }
            };
            let count = match presentations.int("Count") {
                Ok(count) => count.max(0),
                Err(error) => {
                    return DocumentLookup::Unknown(format!(
                        "не удалось прочитать Presentations.Count: {error}"
                    ));
                }
            };
            for index in 1..=count {
                let pres = match presentations.obj_at("Item", &[i(index as i32)]) {
                    Ok(pres) => pres,
                    Err(error) if com::is_missing_object(&error) => continue,
                    Err(error) => {
                        return DocumentLookup::Unknown(format!(
                            "не удалось прочитать Presentations.Item({index}): {error}"
                        ));
                    }
                };
                match pres.text("FullName") {
                    Ok(full_name) => {
                        if !full_name.is_empty()
                            && super::same_presentation_path(&full_name, &path)
                        {
                            return DocumentLookup::Found(pres);
                        }
                    }
                    Err(error) if com::is_missing_object(&error) => continue,
                    Err(error) => {
                        return DocumentLookup::Unknown(format!(
                            "не удалось прочитать FullName презентации {index}: {error}"
                        ));
                    }
                }
            }
            DocumentLookup::Absent
        }

        /// Проверить документ заново, не полагаясь только на старую COM-ссылку.
        /// Возвращает Closed только при подтверждённой потере процесса или
        /// успешно прочитанной коллекции без управляемого документа.
        fn reconcile_document_state(&mut self) -> DocumentState {
            let pid = self.ctx.pid.load(Ordering::SeqCst);
            let created = self.ctx.pid_created.load(Ordering::SeqCst);
            let process = process_state(pid, created);
            if process == ProcessState::Exited {
                crate::jlog!(
                    "[PptRuntime] PPT_DOC_LOOKUP gen={} pid={pid} created={created} result=process_gone",
                    self.sid
                );
                return DocumentState::Closed;
            }
            let direct = Self::probe_document(self.pres.as_ref());
            if direct != DocumentState::Unknown {
                return direct;
            }
            let lookup = self.locate_managed_document();
            match lookup {
                DocumentLookup::Found(pres) => {
                    let state = Self::probe_document(Some(&pres));
                    crate::jlog!(
                        "[PptRuntime] PPT_DOC_LOOKUP gen={} pid={pid} result=found state={state:?}",
                        self.sid
                    );
                    if state == DocumentState::Alive {
                        self.pres = Some(pres);
                    }
                    state
                }
                DocumentLookup::Absent => {
                    crate::jlog!(
                        "[PptRuntime] PPT_DOC_LOOKUP gen={} pid={pid} result=absent",
                        self.sid
                    );
                    DocumentState::Closed
                }
                DocumentLookup::Unknown(reason) => {
                    crate::jlog!(
                        "[PptRuntime] PPT_DOC_LOOKUP gen={} pid={pid} result=unknown reason={reason}",
                        self.sid
                    );
                    DocumentState::Unknown
                }
            }
        }

        /// Попытка закрытия не считается успешной по одному факту вызова COM.
        /// Проверяются конкретное окно показа и конкретный управляемый документ;
        /// при ошибке или неопределённом ответе ресурсы остаются учтёнными.
        fn close_show_confirmed(&mut self) -> Result<(), String> {
            let win = self.win.clone();
            let mut pres = self.pres.clone();
            let mut errors = Vec::new();
            let trace = CloseTrace::new(self, self.close_show_id, self.close_operation_id);
            trace.log("BEGIN", "close_show_confirmed", 0, 0, "");

            let mut doc_before = trace.call("probe_document", 0, || Self::probe_document(pres.as_ref()));
            if doc_before == DocumentState::Unknown {
                // Старая ссылка могла стать недействительной, хотя документ
                // уже закрыт или доступен через новый Application. Ищем только
                // управляемый файл по полному пути.
                doc_before = trace.call("reconcile_document_state", 0, || self.reconcile_document_state());
                pres = self.pres.clone();
            }
            if doc_before == DocumentState::Closed {
                trace.call("release_borrowed_preview", 0, || self.release_borrowed_preview());
                trace.call("release_com_references_already_closed", 0, || {
                    self.pres = None;
                    self.win = None;
                    self.doc_path = None;
                    self.doc_sha256 = None;
                    self.doc_name.clear();
                    drop(pres);
                    drop(win);
                });
                self.set_local_show_released(true);
                if self.operator_auxiliary {
                    let app_pid = self.ctx.pid.load(Ordering::SeqCst);
                    let owned = self.ctx.pid_owned.load(Ordering::SeqCst);
                    let _ = super::hide_owned_powerpoint_frames(app_pid, owned, 0);
                }
                trace.log("END", "close_show_confirmed", 0, 0, "ok_already_closed");
                return Ok(());
            }
            let doc_name = pres
                .as_ref()
                .and_then(|p| trace.call("Name", 0, || p.text("Name")).ok())
                .unwrap_or_else(|| self.doc_name.clone());
            let com_hwnd = win
                .as_ref()
                .and_then(|w| trace.call("HWND", 0, || w.int("HWND")).ok())
                .map_or(0, |h| h as isize);
            let managed_hwnd = self.ctx.managed_hwnd.load(Ordering::SeqCst);
            let mut hwnd = trace.call("preferred_close_hwnd", com_hwnd, || {
                super::preferred_close_hwnd(com_hwnd, managed_hwnd)
            });
            if hwnd == 0 && self.sid != 0 {
                // Повторный enumeration нужен только без подтверждённого COM/Ready HWND.
                let pid = self.ctx.pid.load(Ordering::SeqCst);
                hwnd = trace.call("slideshow_window_discovery", 0, || super::discover_slideshow_window_target(
                    pid,
                    &doc_name,
                    &self.pre_run_windows,
                    self.sid,
                    true,
                    presentator_visual_lab::viewport_rect(),
                ));
            }
            let identity = trace.call("SlideshowIdentity", hwnd, || SlideshowIdentity::capture(hwnd));
            let mut window_state = identity
                .as_ref()
                .map_or(SlideshowCloseState::Gone, |identity| {
                    trace.call("visual_close_state_before", hwnd, || identity.close_state(&doc_name))
                });
            crate::jlog!(
                "PowerPoint: Close hwnd={hwnd:#x} identity={} state={window_state:?}",
                identity.is_some()
            );

            if let Some(w) = &win {
                // Если окно уже исчезло, View.Exit не нужен и его ошибка не значима.
                if !super::slideshow_exit_allowed(window_state) {
                    crate::jlog!("PowerPoint: View.Exit пропущен — HWND принадлежит другому окну");
                } else if hwnd != 0 && unsafe { IsWindow(hwnd) } == 0 {
                    crate::jlog!("PowerPoint: окно показа уже закрыто до Close");
                } else {
                    match trace.call("View", hwnd, || w.obj("View")) {
                        Ok(v) => {
                            if let Err(e) = trace.call("View.Exit", hwnd, || v.call("Exit", &[]).map(|_| ())) {
                                if !com::is_missing_object(&e) {
                                    errors.push(format!("Exit: {}", e.message()));
                                }
                            }
                        }
                        Err(e) => {
                            if !com::is_missing_object(&e) {
                                errors.push(format!("View: {}", e.message()));
                            }
                        }
                    }
                }
            }

            let mut doc_state = trace.call("post_exit_probe", hwnd, || Self::probe_document(pres.as_ref()));
            if super::post_exit_close_action(doc_state) == super::PostExitCloseAction::ReconcileUnknown {
                doc_state = trace.call("reconcile_document_state_after_exit", hwnd, || self.reconcile_document_state());
                if doc_state == DocumentState::Alive {
                    pres = self.pres.clone();
                }
            }
            if let Some(p) = &pres {
                // View.Exit у показа файла, открытого без окна, часто закрывает
                // и сам документ. Решение принимается по новому состоянию, а не
                // по снимку до Exit; подтверждённо закрытый объект не вызывается.
                if super::post_exit_close_action(doc_state) == super::PostExitCloseAction::CloseAlive {
                    let saved = trace.call("Saved", hwnd, || p.put("Saved", i(-1)));
                    if let Err(error) = saved {
                        crate::jlog!("PowerPoint: Saved при Close не подтверждён: {}", error.message());
                    }
                    let close = trace.call("Presentation.Close", hwnd, || p.call("Close", &[]));
                    let after = trace.call("post_close_probe", hwnd, || Self::probe_document(Some(p)));
                    doc_state = after;
                    if let Err(e) = close {
                        if after == DocumentState::Alive {
                            errors.push(format!("Close: {}", e.message()));
                        } else if after == DocumentState::Unknown {
                            errors.push(format!("Close: {} (состояние документа не определено)", e.message()));
                        }
                    }
                }
            }

            // PowerPoint закрывает окно и документ асинхронно. Ждём ограниченно,
            // но успехом считаем только конкретную идентичность окна: голый
            // IsWindow(hwnd) мог бы подтвердить уже переиспользованный HWND.
            let deadline = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < deadline
                && (window_state == SlideshowCloseState::Showing
                    || doc_state == DocumentState::Unknown)
            {
                std::thread::sleep(Duration::from_millis(25));
                window_state = identity
                    .as_ref()
                    .map_or(SlideshowCloseState::Gone, |identity| {
                        trace.call("visual_close_state_after", hwnd, || identity.close_state(&doc_name))
                    });
                if doc_state != DocumentState::Closed {
                    doc_state = trace.call("post_close_probe", hwnd, || Self::probe_document(self.pres.as_ref()));
                }
            }
            // Неизвестное состояние после первой попытки не оставляем навсегда:
            // проверяем процесс, заново находим только свой документ по пути и
            // при подтверждённом наличии делаем ещё одну ограниченную попытку.
            if doc_state == DocumentState::Unknown {
                doc_state = trace.call("reconcile_document_state_after", hwnd, || self.reconcile_document_state());
            }
            if doc_state == DocumentState::Alive {
                if let Some(p) = self.pres.clone() {
                    let saved = trace.call("Saved_retry", hwnd, || p.put("Saved", i(-1)));
                    if let Err(error) = saved {
                        crate::jlog!("PowerPoint: Saved при повторном Close не подтверждён: {}", error.message());
                    }
                    let second_close = trace.call("Presentation.Close_retry", hwnd, || p.call("Close", &[]));
                    let second_deadline = Instant::now() + Duration::from_millis(750);
                    doc_state = trace.call("post_close_probe_retry", hwnd, || Self::probe_document(Some(&p)));
                    while Instant::now() < second_deadline && doc_state == DocumentState::Unknown {
                        std::thread::sleep(Duration::from_millis(25));
                        doc_state = trace.call("post_close_probe_retry", hwnd, || Self::probe_document(Some(&p)));
                    }
                    if doc_state == DocumentState::Unknown {
                        doc_state = trace.call("reconcile_document_state_retry", hwnd, || self.reconcile_document_state());
                    }
                    if let Err(error) = second_close {
                        if doc_state == DocumentState::Alive {
                            errors.push(format!("Close (повтор): {}", error.message()));
                        }
                    }
                }
            }
            let window_gone = matches!(
                window_state,
                SlideshowCloseState::Gone
                    | SlideshowCloseState::Reused
                    | SlideshowCloseState::Hidden
            );
            if window_state == SlideshowCloseState::Showing {
                errors.push("окно показа ещё существует".into());
            } else if window_state == SlideshowCloseState::Hidden {
                crate::jlog!(
                    "PowerPoint: окно показа скрыто после Close (окно сохранено приложением)"
                );
            } else if window_state == SlideshowCloseState::Reused {
                crate::jlog!(
                    "PowerPoint: HWND показа переиспользован другим окном; закрытие не считается утечкой"
                );
            }
            if doc_state == DocumentState::Closed {
                // Предпросмотр одалживал этот Presentation; после закрытия
                // показа ссылку на него не сохраняем.
                trace.call("release_borrowed_preview", hwnd, || self.release_borrowed_preview());
            }
            match doc_state {
                DocumentState::Closed => {
                    trace.call("release_closed_document_references", hwnd, || {
                        self.pres = None;
                        self.doc_path = None;
                        self.doc_sha256 = None;
                        self.doc_name.clear();
                    });
                    if self.operator_auxiliary {
                        let app_pid = self.ctx.pid.load(Ordering::SeqCst);
                        let owned = self.ctx.pid_owned.load(Ordering::SeqCst);
                        let hidden = super::hide_owned_powerpoint_frames(app_pid, owned, 0);
                        crate::jlog!(
                            "[PptRuntime] PPT_AUXILIARY_WINDOWS_HIDDEN gen={} pid={app_pid} owned={owned} hidden={hidden}",
                            self.sid
                        );
                    }
                }
                DocumentState::Alive => errors.push("управляемый документ PowerPoint ещё открыт".into()),
                DocumentState::Unknown => errors.push(
                    "состояние управляемого документа не определено; ресурсы и файл сохранены".into(),
                ),
            }
            if window_gone {
                trace.call("release_closed_window_reference", hwnd, || self.win = None);
            }
            let result = if errors.is_empty() && window_gone && doc_state == DocumentState::Closed {
                self.exp = None;
                self.mslide = -1;
                self.mlist.clear();
                self.mlast = None;
                self.merror = None;
                Ok(())
            } else {
                Err(errors.join("; "))
            };
            trace.call("release_close_local_com_references", hwnd, || {
                drop(pres);
                drop(win);
            });
            trace.log(
                "END",
                "close_show_confirmed",
                hwnd,
                0,
                if result.is_ok() { "ok" } else { "unconfirmed" },
            );
            result
        }

        fn reset_poll_state(&mut self) {
            if self.poll_state != PollState::Healthy {
                crate::jlog!(
                    "[PptRuntime] PPT_STATE_RECOVERED gen={} pid={} hwnd={:#x}",
                    self.sid,
                    self.ctx.pid.load(Ordering::SeqCst),
                    self.win
                        .as_ref()
                        .and_then(|win| win.int("HWND").ok())
                        .map_or(0, |hwnd| hwnd as isize)
                );
            }
            self.poll_failures = 0;
            self.poll_state = PollState::Healthy;
            self.last_poll_code = None;
            self.runtime_lost_reported = false;
        }

        /// Подтверждённое завершение: документ закрыт, процесс завершён или
        /// управляемый документ отсутствует в успешно прочитанной коллекции.
        /// Только этот путь имеет право выдать PptEvent::Ended.
        fn confirm_end(&mut self, reason: &str) {
            if self.end_confirmed {
                return;
            }
            self.end_confirmed = true;
            let gen = self.sid;
            let pid = self.ctx.pid.load(Ordering::SeqCst);
            let hwnd = self
                .win
                .as_ref()
                .and_then(|win| win.int("HWND").ok())
                .map_or(0, |hwnd| hwnd as isize);
            let name = self.doc_name.clone();
            let created = self.ctx.pid_created.load(Ordering::SeqCst);
            let exit_code = if process_state(pid, created) == ProcessState::Exited {
                process_exit_code(pid)
            } else {
                None
            };
            crate::jlog!(
                "[PptRuntime] PPT_END_CONFIRMED gen={gen} pid={pid} created={created} hwnd={hwnd:#x} exit_code={exit_code:?} file={name} reason={reason}"
            );
            // Освобождаем только ссылки этого runtime. Чужие документы
            // PowerPoint и процесс не трогаем.
            self.emit_for(gen, PptEvent::Ended);
            self.pres = None;
            self.win = None;
            self.doc_path = None;
            self.doc_sha256 = None;
            self.doc_name.clear();
            self.sid = 0;
            self.exp = None;
            self.mslide = -1;
            self.mlist.clear();
            self.mlast = None;
            self.merror = None;
            self.release_borrowed_preview();
            self.set_local_show_released(true);
        }

        /// Ошибка COM-опроса. Временная ошибка, busy, неизвестное состояние
        /// документа или пропавшее окно не являются завершением показа.
        fn handle_command_error(&mut self, poll: bool, kind: &str, error: &windows::core::Error) {
            let pid = self.ctx.pid.load(Ordering::SeqCst);
            let mut hwnd = self
                .win
                .as_ref()
                .and_then(|win| win.int("HWND").ok())
                .map_or(0, |hwnd| hwnd as isize);
            let managed = self.ctx.managed_hwnd.load(Ordering::SeqCst);
            if hwnd == 0 {
                hwnd = managed;
            } else if managed != 0 && hwnd != managed {
                // COM уже вернул новое окно управляемого SlideShowWindow.
                // Принимаем его только после проверки принадлежности процессу.
                let valid = SlideshowIdentity::capture(hwnd).is_some_and(|identity| {
                    identity.matches_document(pid, &self.doc_name, HwndEvidence::Com)
                });
                if valid {
                    self.ctx.managed_hwnd.store(hwnd, Ordering::SeqCst);
                    crate::jlog!(
                        "[PptRuntime] PPT_HWND_REPLACED gen={} old_hwnd={managed:#x} hwnd={hwnd:#x} source=com",
                        self.sid
                    );
                    self.emit_for(self.sid, PptEvent::WindowChanged { old: managed, hwnd });
                } else {
                    crate::jlog!(
                        "[PptRuntime] PPT_WINDOW_IDENTITY_REJECTED gen={} hwnd={hwnd:#x} managed={managed:#x} source=com",
                        self.sid
                    );
                    hwnd = managed;
                }
            }
            let doc_state = Self::probe_document(self.pres.as_ref());
            let mut created = self.ctx.pid_created.load(Ordering::SeqCst);
            if created == 0 && pid != 0 {
                if let Some(value) = process_creation_time(pid) {
                    created = value;
                    self.ctx.pid_created.store(value, Ordering::SeqCst);
                }
            }
            let process = process_state(pid, created);
            let identity = SlideshowIdentity::capture(hwnd);
            let window_state = identity
                .as_ref()
                .map_or(SlideshowCloseState::Gone, |identity| {
                    identity.close_state(&self.doc_name)
                });
            let window_missing = matches!(
                window_state,
                SlideshowCloseState::Gone | SlideshowCloseState::Reused
            );
            if window_missing && pid != 0 && !self.doc_name.is_empty() {
                crate::jlog!(
                    "[PptRuntime] PPT_HWND_REDISCOVERY_STARTED gen={} pid={pid} old_hwnd={hwnd:#x} doc={}",
                    self.sid,
                    self.doc_name
                );
            }
            // Повторный поиск по PID/классу/заголовку не доказывает, что
            // найденное окно принадлежит управляемому документу: у того же
            // процесса может быть открыт другой показ. Новый HWND принимается
            // только из COM SlideShowWindow (ветка выше). Иначе сохраняем
            // WindowMissing/Unknown и не воздействуем на найденное окно.
            if window_missing && doc_state == DocumentState::Alive {
                crate::jlog!(
                    "[PptRuntime] PPT_HWND_REDISCOVERY_REJECTED gen={} pid={pid} old_hwnd={hwnd:#x} reason=no_com_identity doc={}",
                    self.sid,
                    self.doc_name
                );
            }
            let rediscovered = 0isize;
            let code = error.code().0;
            let state = if com::is_busy(error) {
                PollState::Busy
            } else if doc_state == DocumentState::Closed {
                PollState::Healthy
            } else if process == ProcessState::Exited {
                PollState::Healthy
            } else if window_missing {
                PollState::WindowMissing
            } else {
                PollState::DocumentUnknown
            };
            if self.last_poll_code != Some(code) || self.poll_state != state {
                crate::jlog!(
                    "[PptRuntime] PPT_POLL_FAILED gen={} pid={pid} created={created} hwnd={hwnd:#x} kind={kind} hresult=0x{code:08X} method={} doc={doc_state:?} window={window_state:?} process={process:?} file={} error={}",
                    self.sid,
                    error
                        .message()
                        .split(':')
                        .next()
                        .unwrap_or("COM")
                        .trim(),
                    self.doc_name,
                    error.message()
                );
                let exit_code = if process == ProcessState::Exited {
                    process_exit_code(pid)
                } else {
                    None
                };
                crate::jlog!(
                    "[PptRuntime] PPT_RUNTIME_CONTEXT gen={} version={} arch={} pid={pid} created={created} hwnd={hwnd:#x} doc={doc_state:?} window={window_state:?} process={process:?} exit_code={exit_code:?} last_com={kind} deferred={}",
                    self.sid,
                    self.app_version,
                    std::env::consts::ARCH,
                    self.deferred_preview.len()
                );
            }
            self.last_poll_code = Some(code);
            if state == PollState::Busy {
                self.poll_state = PollState::Busy;
                self.poll_failures = 0;
                return;
            }

            // Ошибка навигационной команды не доказывает завершение: даже
            // окончательное решение принимает следующий опрос.
            if !poll {
                return;
            }

            // Подтверждённые основания завершения.
            if poll_confirms_end(doc_state, process) {
                let reason = if doc_state == DocumentState::Closed {
                    "document_closed"
                } else {
                    "process_gone"
                };
                self.confirm_end(reason);
                return;
            }

            self.poll_failures = self.poll_failures.saturating_add(1);
            let mut next_state = state;
            if self.poll_failures >= RUNTIME_LOST_AFTER_FAILURES {
                next_state = PollState::RuntimeLost;
            }
            if next_state != self.poll_state {
                if rediscovered != 0 {
                    crate::jlog!(
                        "[PptRuntime] PPT_WINDOW_REDISCOVERED gen={} pid={pid} old_hwnd={hwnd:#x} hwnd={rediscovered:#x}",
                        self.sid
                    );
                }
                match next_state {
                    PollState::DocumentUnknown => crate::jlog!(
                        "[PptRuntime] PPT_STATE_UNKNOWN gen={} pid={pid} hwnd={hwnd:#x} failures={} doc={doc_state:?} file={}",
                        self.sid,
                        self.poll_failures,
                        self.doc_name
                    ),
                    PollState::WindowMissing => crate::jlog!(
                        "[PptRuntime] PPT_WINDOW_MISSING gen={} pid={pid} hwnd={hwnd:#x} failures={} doc={doc_state:?} rediscovered={rediscovered:#x} file={}",
                        self.sid,
                        self.poll_failures,
                        self.doc_name
                    ),
                    PollState::RuntimeLost if !self.runtime_lost_reported => {
                        self.runtime_lost_reported = true;
                        crate::jlog!(
                            "[PptRuntime] PPT_RUNTIME_LOST gen={} pid={pid} created={created} hwnd={hwnd:#x} failures={} doc={doc_state:?} process={process:?} file={}",
                            self.sid,
                            self.poll_failures,
                            self.doc_name
                        );
                    }
                    _ => {}
                }
                self.poll_state = next_state;
            }
        }

        /// Команда показу (`None` — опрос). После неё — позиция и видео на слайде.
        fn command(&mut self, req: Option<Req>) {
            let Some(win) = self.win.clone() else { return };
            let poll = req.is_none();
            let kind = match &req {
                None => "poll",
                Some(Req::Next) => "next",
                Some(Req::NextChecked { .. }) => "next_checked",
                Some(Req::Prev) => "prev",
                Some(Req::Goto(_)) => "goto",
                Some(Req::GotoClick { .. }) => "goto_click",
                Some(Req::GotoClickAbsolute { .. }) => "goto_click_absolute",
                Some(Req::Media(..)) => "media",
                Some(Req::MediaPoll) => "media_poll",
                Some(Req::Cursor(_)) => "cursor",
                _ => "other",
            };
            match self.command_inner(&win, req) {
                Ok(()) => self.reset_poll_state(),
                Err(error) => self.handle_command_error(poll, kind, &error),
            }
        }

        /// Принудительный переход с восстановлением нормального состояния.
        /// В состоянии `Done`/`BlackScreen`/`WhiteScreen` номер слайда может
        /// оставаться прежним, поэтому одного `GotoSlide` недостаточно без
        /// предварительного выхода из экранного состояния. Итог проверяется по
        /// `State` и фактическому `SlideIndex`, а не по последней позиции.
        /// Фактический ClickIndex/ClickCount. Служебные отрицательные
        /// MsoClickState не публикуются как шаг и не превращаются в ноль.
        fn click_state(view: &Disp) -> (Option<i32>, Option<i32>) {
            let index = view
                .int("GetClickIndex")
                .ok()
                .and_then(|value| i32::try_from(value).ok())
                .filter(|value| *value >= 0);
            let count = view
                .int("GetClickCount")
                .ok()
                .and_then(|value| i32::try_from(value).ok())
                .filter(|value| *value >= 0);
            (index, count)
        }

        fn ensure_generation(&self, gen: u64) -> R<()> {
            if self.ctx.current.load(Ordering::SeqCst) != gen {
                return Err(com::io(std::io::Error::other(
                    "поколение PowerPoint сменилось во время шага"
                )));
            }
            Ok(())
        }

        fn view_state(view: &Disp) -> R<(usize, Option<i32>, Option<i32>)> {
            let slide = view
                .obj("Slide")?
                .int("SlideIndex")?
                .max(0) as usize;
            if slide == 0 {
                return Err(com::io(std::io::Error::other(
                    "фактический слайд PowerPoint неизвестен"
                )));
            }
            let (click, count) = Self::click_state(view);
            Ok((slide, click, count))
        }

        fn run_step_plan(
            &self,
            gen: u64,
            view: &Disp,
            target_slide: usize,
            target_click: i32,
            plan: super::StepPlan
        ) -> R<()> {
            use super::{ClickRange, SequentialGuard, StepPlan};
            match plan {
                StepPlan::Noop => {}
                StepPlan::Next(_) => {
                    self.ensure_generation(gen)?;
                    let (slide, click, count) = Self::view_state(view)?;
                    match super::sequential_step_guard(
                        target_slide,
                        target_click,
                        slide,
                        click,
                        count,
                        true
                    )
                    .map_err(|error| com::io(std::io::Error::other(error)))?
                    {
                        SequentialGuard::Proceed => {
                            // Ровно один видимый шаг за COM-вызов. Следующий
                            // шаг придёт только после подтверждения позиции и
                            // не оборвёт текущий эффект.
                            view.call("Next", &[])?;
                        }
                        SequentialGuard::Reached => {}
                    }
                }
                StepPlan::Previous(_) => {
                    self.ensure_generation(gen)?;
                    let (slide, click, count) = Self::view_state(view)?;
                    match super::sequential_step_guard(
                        target_slide,
                        target_click,
                        slide,
                        click,
                        count,
                        false
                    )
                    .map_err(|error| com::io(std::io::Error::other(error)))?
                    {
                        SequentialGuard::Proceed => {
                            view.call("Previous", &[])?;
                        }
                        SequentialGuard::Reached => {}
                    }
                }
                StepPlan::GotoSlide { slide } => {
                    self.ensure_generation(gen)?;
                    self.goto_normalized(view, slide)?;
                }
                StepPlan::GotoSlideClick { slide, click } => {
                    self.ensure_generation(gen)?;
                    self.goto_normalized(view, slide)?;
                    let (actual, _, count) = Self::view_state(view)?;
                    if actual != slide {
                        return Err(com::io(std::io::Error::other(format!(
                            "GotoSlide привёл на слайд {actual} вместо {slide}"
                        ))));
                    }
                    match super::absolute_click_range(click, count) {
                        ClickRange::Ok => {}
                        ClickRange::Unknown => {
                            return Err(com::io(std::io::Error::other(
                                "ClickCount нового слайда неизвестен; абсолютный шаг запрещён"
                            )));
                        }
                        ClickRange::OutOfRange => {
                            return Err(com::io(std::io::Error::other(format!(
                                "шаг {click} вне диапазона нового слайда"
                            ))));
                        }
                    }
                    self.ensure_generation(gen)?;
                    view.call("GotoClick", &[i(click)])?;
                }
                StepPlan::GotoClick(click) => {
                    self.ensure_generation(gen)?;
                    view.call("GotoClick", &[i(click)])?;
                }
                StepPlan::Invalid => {
                    return Err(com::io(std::io::Error::other(format!(
                        "запрошенный шаг {target_click} вне подтверждённого диапазона слайда"
                    ))));
                }
            }
            Ok(())
        }

        fn goto_normalized(&self, view: &Disp, number: usize) -> R<()> {
            let state = view.int("State").unwrap_or(1);
            if matches!(state, 3 | 4 | 5) {
                // Для BlackScreen/WhiteScreen PowerPoint принимает Running;
                // для Done свойство может быть недоступно — тогда восстановит
                // GotoSlide ниже.
                let _ = view.put("State", i(1));
            }
            view.call("GotoSlide", &[i(number as i32)])?;
            let state = view.int("State").unwrap_or(0);
            let actual = view
                .obj("Slide")
                .and_then(|slide| slide.int("SlideIndex"))
                .unwrap_or(0);
            if !super::slideshow_state_is_normal(state) {
                return Err(com::io(std::io::Error::other(format!(
                    "PowerPoint не вернулся в нормальный показ (State={state})"
                ))));
            }
            if actual != number as i64 {
                return Err(com::io(std::io::Error::other(format!(
                    "PowerPoint показал слайд {actual} вместо {number}"
                ))));
            }
            Ok(())
        }

        /// Отложить необязательные запросы на время навигации. MediaPoll
        /// схлопывается, а принятый PreviewExport не теряется: при
        /// переполнении он завершается явной ошибкой, чтобы PreviewEngine не
        /// остался навсегда в состоянии Generating.
        fn defer_preview_req(&mut self, req: Req) {
            const MAX_DEFERRED_EXPORTS: usize = 8;
            match req {
                Req::MediaPoll => {
                    if !self
                        .deferred_preview
                        .iter()
                        .any(|queued| matches!(queued, Req::MediaPoll))
                    {
                        self.deferred_preview.push_back(Req::MediaPoll);
                    }
                }
                Req::PreviewExport {
                    generation,
                    request_id,
                    slide,
                    ..
                } => {
                    let exports = self
                        .deferred_preview
                        .iter()
                        .filter(|queued| matches!(queued, Req::PreviewExport { .. }))
                        .count();
                    if exports < MAX_DEFERRED_EXPORTS {
                        self.deferred_preview.push_back(req);
                    } else {
                        crate::jlog!(
                            "[Preview] DEFERRED_QUEUE_FULL generation={generation} request={request_id} slide={slide}"
                        );
                        self.emit_for(
                            generation,
                            PptEvent::PreviewExported {
                                request_id,
                                slide,
                                result: Err(
                                    "очередь отложенного экспорта предпросмотра переполнена"
                                        .into(),
                                ),
                            },
                        );
                    }
                }
                other => self.deferred_preview.push_back(other),
            }
        }

        /// Необязательная диагностика после серии навигаций. Выполняется
        /// только когда priority-очередь молчит, и не задерживает переходы.
        fn flush_nav_diagnostics(&mut self) {
            let started = Instant::now();
            let saved_started = Instant::now();
            if let Some(p) = &self.pres {
                Self::soft(
                    "не удалось пометить презентацию сохранённой",
                    p.put("Saved", i(-1))
                );
            }
            let saved_ms = saved_started.elapsed().as_millis() as u64;
            let media_started = Instant::now();
            let view = self
                .win
                .clone()
                .and_then(|win| win.obj("View").ok());
            if let Some(view) = &view {
                self.media_report(view);
            }
            let media_ms = media_started.elapsed().as_millis() as u64;
            self.nav_diagnostics_due = false;
            crate::jlog!(
                "[ComTiming] nav_diagnostics saved_ms={saved_ms} media_ms={media_ms} total_ms={} slide={:?} click={:?}/{:?}",
                started.elapsed().as_millis(),
                self.last_pos,
                self.last_click.as_ref().map(|(_, index, _)| *index),
                self.last_click.as_ref().and_then(|(_, _, count)| *count)
            );
        }

        /// Один последовательный Next. На последнем слайде защита от выхода
        /// сохраняется; известные ожидаемые шаги разрешают только временный
        /// `ClickCount=0`, а не завершённую последовательность.
        fn next_sequential(&mut self, view: &Disp, expected_steps: u32) -> R<()> {
            let cur = view.int("CurrentShowPosition")?.max(0) as usize;
            let last_slide = cur >= self.total;
            let click_index = view
                .int("GetClickIndex")
                .ok()
                .and_then(|value| i32::try_from(value).ok());
            let click_count = view
                .int("GetClickCount")
                .ok()
                .and_then(|value| i32::try_from(value).ok());
            let decision = super::next_step_decision(
                last_slide,
                click_index,
                click_count,
                expected_steps,
            );
            let executed = decision == super::NextStepDecision::Execute;
            self.last_next_executed = Some(executed);
            if last_slide {
                crate::jlog!(
                    "[PptRuntime] PPT_NAV_LAST_SLIDE_NEXT slide={cur} total={} click={click_index:?}/{click_count:?} expected={expected_steps} executed={executed} action={}",
                    self.total,
                    if executed { "execute" } else { "hold" }
                );
            }
            if executed {
                view.call("Next", &[])?;
            }
            Ok(())
        }

        fn command_inner(&mut self, win: &Disp, req: Option<Req>) -> R<()> {
            let view = win.obj("View")?;
            let kind = match &req {
                Some(Req::Next) => "next",
                Some(Req::NextChecked { .. }) => "next_checked",
                Some(Req::NativeAction { .. }) => "native_action",
                Some(Req::Prev) => "prev",
                Some(Req::Goto(_)) => "goto",
                Some(Req::GotoClick { .. }) => "goto_click",
                Some(Req::GotoClickAbsolute { .. }) => "goto_click_absolute",
                Some(Req::Media(..)) => "media",
                _ => "other",
            };
            let navigation = matches!(
                kind,
                "next"
                    | "next_checked"
                    | "native_action"
                    | "prev"
                    | "goto"
                    | "goto_click"
                    | "goto_click_absolute"
            );
            let transition_started = Instant::now();
            match &req {
                Some(Req::Next) => {
                    self.next_sequential(&view, 0)?;
                }
                Some(Req::NextChecked { expected_steps, .. }) => {
                    self.next_sequential(&view, *expected_steps)?;
                }
                Some(Req::NativeAction { action, .. }) => match action {
                    super::NavAction::Next => self.next_sequential(&view, 0)?,
                    super::NavAction::Previous => {
                        view.call("Previous", &[])?;
                    }
                },
                Some(Req::Prev) => {
                    view.call("Previous", &[])?;
                }
                Some(Req::Goto(n)) => {
                    self.goto_normalized(&view, *n)?;
                }
                Some(Req::GotoClick { gen, slide, click }) => {
                    let current = view.obj("Slide")?.int("SlideIndex")?.max(0) as usize;
                    let (current_click, current_count) = Self::click_state(&view);
                    self.run_step_plan(
                        *gen,
                        &view,
                        *slide,
                        *click,
                        super::step_plan(
                            current,
                            current_click,
                            current_count,
                            *slide,
                            *click
                        )
                    )?;
                }
                Some(Req::GotoClickAbsolute { gen, slide, click }) => {
                    self.ensure_generation(*gen)?;
                    let current = view.obj("Slide")?.int("SlideIndex")?.max(0) as usize;
                    if current != *slide {
                        self.goto_normalized(&view, *slide)?;
                    }
                    let (actual, _, count) = Self::view_state(&view)?;
                    if actual != *slide {
                        return Err(com::io(std::io::Error::other(format!(
                            "GotoSlide привёл на слайд {actual} вместо {slide}"
                        ))));
                    }
                    match super::absolute_click_range(*click, count) {
                        super::ClickRange::Ok => {}
                        super::ClickRange::Unknown => {
                            return Err(com::io(std::io::Error::other(
                                "ClickCount нового слайда неизвестен; абсолютный шаг запрещён"
                            )));
                        }
                        super::ClickRange::OutOfRange => {
                            return Err(com::io(std::io::Error::other(
                                "абсолютный шаг вне диапазона слайда"
                            )));
                        }
                    }
                    self.ensure_generation(*gen)?;
                    view.call("GotoClick", &[i(*click)])?;
                }
                Some(Req::Media(action, id)) => {
                    // Видео на слайде — без мыши: через проигрыватель слайд-шоу.
                    let player = view.obj_at("Player", &[i(*id)])?;
                    match action.as_str() {
                        "play" | "resume" => {
                            player.call("Play", &[])?;
                        }
                        "pause" => {
                            player.call("Pause", &[])?;
                        }
                        "restart" => {
                            player.call("Stop", &[])?;
                            player.call("Play", &[])?;
                        }
                        _ => {
                            player.call("Stop", &[])?;
                        }
                    }
                }
                _ => {}
            }
            let transition_ms = transition_started.elapsed().as_millis() as u64;
            let position_started = Instant::now();
            // GotoSlide адресуется SlideIndex, а не позицией в пользовательском показе.
            let cur = view.obj("Slide")?.int("SlideIndex")?.max(0) as usize;
            // Ответ на опрос обычно тот же — без изменений GUI не будим.
            let (click_index, click_count) = Self::click_state(&view);
            if self.last_pos != Some((cur, self.total)) {
                self.last_pos = Some((cur, self.total));
                self.emit_telemetry(cur, self.total, click_index, click_count);
                self.emit(PptEvent::Pos(cur, self.total));
            }
            if self.last_click != Some((cur, click_index, click_count)) {
                self.last_click = Some((cur, click_index, click_count));
                self.emit_telemetry(cur, self.total, click_index, click_count);
                self.emit(PptEvent::Click {
                    slide: cur,
                    click_index,
                    click_count
                });
            }
            let position_ms = position_started.elapsed().as_millis() as u64;
            if navigation {
                // Saved и media_report не должны задерживать GotoCompleted и
                // следующую priority-команду. Они будут выполнены в тишине.
                self.nav_diagnostics_due = true;
                self.nav_diagnostics_since = Instant::now();
                crate::jlog!(
                    "[ComTiming] command kind={kind} transition_ms={transition_ms} position_ms={position_ms} total_ms={} slide={cur} click={click_index:?}/{click_count:?}",
                    transition_started.elapsed().as_millis()
                );
                return Ok(());
            }
            // Опрос PowerPoint лишний раз не трогаем — он может как раз менять слайд.
            if req.is_some() {
                if let Some(p) = &self.pres {
                    Self::soft("не удалось пометить презентацию сохранённой", p.put("Saved", i(-1)));
                }
            }
            self.media_report(&view);
            Ok(())
        }

        /// Видео и звук на текущем слайде, их состояние и позиция — программе, только если что-то
        /// изменилось. Фигуры перебираем только при смене слайда, на опросе — лишь проигрыватели.
        fn media_report(&mut self, view: &Disp) {
            match self.media_list(view) {
                Ok(report) => {
                    self.merror = None;
                    if self.mlast.as_ref() != Some(&report) {
                        self.mlast = Some(report.clone());
                        self.emit(PptEvent::Media(report.0, report.1));
                    }
                }
                Err(error) => {
                    let slide = view
                        .obj("Slide")
                        .and_then(|slide| slide.int("SlideIndex"))
                        .ok()
                        .and_then(|value| usize::try_from(value).ok())
                        .unwrap_or(0);
                    let report = (slide, error.message());
                    if self.merror.as_ref() != Some(&report) {
                        self.merror = Some(report.clone());
                        self.emit(PptEvent::MediaError(report.0, report.1));
                    }
                }
            }
        }

        fn media_list(&mut self, view: &Disp) -> R<(usize, Vec<Media>)> {
            let slide = view.obj("Slide")?;
            let idx = slide.int("SlideIndex")?;
            if idx != self.mslide {
                self.mslide = idx;
                let shapes = slide.obj("Shapes")?;
                let mut list = Vec::new();
                media_shapes(&shapes, &mut list);
                // «Видео 1, 2, 3» — в порядке чтения слайда: по строкам сверху вниз, в строке слева направо.
                list.sort_by(|a, b| ((a.top / 60.0).round_ties_even(), a.left).partial_cmp(&((b.top / 60.0).round_ties_even(), b.left)).unwrap_or(std::cmp::Ordering::Equal));
                self.mlist = list;
                if let Some(dir) = &self.sdir {
                    let mut lines = vec![format!("Слайд {idx}, найдено медиа: {}", self.mlist.len())];
                    inventory(&shapes, &mut lines, 0);
                    let _ = std::fs::write(dir.join(format!("shapes_{idx}.txt")), format!("\u{feff}{}\r\n", lines.join("\r\n")));
                }
            }
            let (sw, sh) = self.size;
            let mut out = Vec::with_capacity(self.mlist.len());
            for m in &mut self.mlist {
                let (mut state, mut pos) = (3u8, 0u32);
                let mut state_known = false;
                let mut pos_known = false;
                if m.player.is_none() {
                    m.player = view.obj_at("Player", &[i(m.id)]).ok();
                }
                if let Some(p) = &m.player {
                    if let Ok(st) = p.int("State") {
                        state = st.clamp(0, 3) as u8;
                        state_known = true;
                    }
                    if let Ok(c) = p.num("CurrentPosition") {
                        pos = (c / 1000.0).floor().max(0.0) as u32;
                        pos_known = true;
                    }
                    if !state_known && !pos_known {
                        m.player = None;
                    }
                }
                out.push(Media {
                    id: m.id,
                    name: m.name.clone(),
                    video: m.video,
                    state,
                    state_known,
                    pos,
                    pos_known,
                    dur: m.len,
                    dur_known: m.len_known,
                    muted: m.muted,
                    rect: [(m.left / sw) as f32, (m.top / sh) as f32, ((m.left + m.w) / sw) as f32, ((m.top + m.h) / sh) as f32],
                });
            }
            Ok((idx.max(0) as usize, out))
        }

        /// Какие слайды сохранить картинками (уже сохранённые — пропускаем; все готовы — отметка done).
        fn plan_slides(&mut self, dir: &Path, width: u32) -> R<()> {
            if dir.join("done").exists() {
                return Ok(());
            }
            std::fs::create_dir_all(dir).map_err(com::io)?;
            let w = width as i32;
            let h = (w as f64 * self.size.1 / self.size.0).round() as i32;
            let todo = (1..=self.total).filter(|n| !dir.join(format!("{n}.jpg")).exists()).collect();
            self.exp = Some(Export { dir: dir.to_path_buf(), w, h, todo });
            Ok(())
        }

        /// Сохранить один слайд — сначала текущий и следующие за ним: они нужны превью раньше остальных.
        /// Пишем во временный файл и переименовываем: программа не прочитает недописанную картинку.
        fn slide_step(&mut self) {
            let cur = self.win.as_ref().and_then(|w| w.obj("View").ok()).and_then(|v| v.int("CurrentShowPosition").ok()).unwrap_or(1).max(1) as usize;
            let Some(e) = self.exp.as_mut() else { return };
            if e.todo.is_empty() {
                let _ = std::fs::write(e.dir.join("done"), "");
                self.exp = None;
                return;
            }
            let k = e.todo.iter().position(|&n| n >= cur).unwrap_or(0);
            let n = e.todo.remove(k);
            let (f, tmp, w, h) = (e.dir.join(format!("{n}.jpg")), e.dir.join(format!("{n}.part.jpg")), e.w, e.h);
            match self.export(n, &tmp, w, h).and_then(|_| replace(&tmp, &f)) {
                Ok(()) => self.emit(PptEvent::Slide(n)),
                Err(_) => self.exp = None,
            }
        }

        /// Слайд крупной картинкой — для увеличения: сцена покажет её поверх слайд-шоу.
        fn zoom(&mut self, n: usize, width: u32, file: &Path) -> R<()> {
            let w = width as i32;
            let h = (w as f64 * self.size.1 / self.size.0).round() as i32;
            let mut tmp = file.as_os_str().to_owned();
            tmp.push(".part.jpg");
            let tmp = PathBuf::from(tmp);
            self.export(n, &tmp, w, h)?;
            replace(&tmp, file)
        }

        /// Открыть документ предпросмотра без `SlideShowSettings.Run()`. Окно
        /// PowerPoint не создаётся (`WithWindow=0`), файл открывается только
        /// для чтения. Показ (`pres`/`win`) не затрагивается.
        fn preview_open(&mut self, generation: u64, request_id: u64, path: &Path, sha256: &str) {
            let started = Instant::now();
            let failed = |error: String| PptEvent::PreviewOpened {
                request_id,
                result: Err(error),
            };
            // Пока идёт локальный показ, второй документ не открываем. Вместо
            // этого предпросмотр одалживает активный Presentation того же
            // COM-моста: экспорт конкретного Slide не меняет показ.
            if self.win.is_some() {
                if self.preview_generation == generation && self.preview_active_show {
                    if let Some(pres) = &self.preview {
                        if Self::probe_document(Some(pres)) == DocumentState::Alive {
                            self.emit_for(
                                generation,
                                PptEvent::PreviewOpened {
                                    request_id,
                                    result: Ok((
                                        self.preview_total,
                                        self.preview_size.0,
                                        self.preview_size.1,
                                    )),
                                },
                            );
                            return;
                        }
                    }
                }
                if self.preview.is_some() {
                    if let Err(error) = self.close_preview_confirmed() {
                        self.emit_for(
                            generation,
                            failed(format!("прежний документ предпросмотра не освобождён: {error}")),
                        );
                        return;
                    }
                }
                let requested_matches_active =
                    super::preview_can_borrow_active(self.doc_sha256.as_deref(), sha256);
                if !requested_matches_active {
                    crate::jlog!(
                        "[Preview] PREVIEW_BORROW_IDENTITY_REJECTED gen={generation} active={:?} active_sha={:?} requested={} requested_sha={} reason=sha256_mismatch",
                        self.doc_path,
                        self.doc_sha256,
                        path.display(),
                        sha256
                    );
                    self.emit_for(
                        generation,
                        failed(
                            "активный PowerPoint показывает другой материал; предпросмотр отложен до освобождения показа"
                                .into(),
                        ),
                    );
                    return;
                }
                let Some(active) = self.pres.clone() else {
                    self.emit_for(generation, failed("локальный показ PowerPoint активен".into()));
                    return;
                };
                if self.total == 0 {
                    self.emit_for(generation, failed("количество слайдов показа неизвестно".into()));
                    return;
                }
                crate::jlog!(
                    "[Preview] PREVIEW_BORROW_ACCEPTED gen={generation} path={} slides={}",
                    path.display(),
                    self.total
                );
                self.preview = Some(active);
                self.preview_generation = generation;
                self.preview_total = self.total;
                self.preview_size = self.size;
                self.preview_owned = false;
                self.preview_active_show = true;
                self.set_preview_released(false);
                self.set_local_preview_released(false);
                crate::jlog!(
                    "[Preview] borrow active show gen={generation} slides={} elapsed={}ms",
                    self.total,
                    started.elapsed().as_millis()
                );
                self.emit_for(
                    generation,
                    PptEvent::PreviewOpened {
                        request_id,
                        result: Ok((self.total, self.size.0, self.size.1)),
                    },
                );
                return;
            }
            if self.pres.is_some() {
                self.emit_for(generation, failed("локальный показ PowerPoint активен".into()));
                return;
            }
            if self.preview_generation == generation {
                if let Some(pres) = &self.preview {
                    if Self::probe_document(Some(pres)) == DocumentState::Alive {
                        self.emit_for(
                            generation,
                            PptEvent::PreviewOpened {
                                request_id,
                                result: Ok((self.preview_total, self.preview_size.0, self.preview_size.1)),
                            },
                        );
                        return;
                    }
                }
            }
            if self.preview.is_some() {
                if let Err(error) = self.close_preview_confirmed() {
                    self.emit_for(generation, failed(format!("прежний документ предпросмотра не освобождён: {error}")));
                    return;
                }
            }
            let app = match self.app() {
                Ok(app) => app,
                Err(error) => {
                    self.emit_for(generation, failed(error.message()));
                    return;
                }
            };

            // Исходник уже открыт пользователем в обычном PowerPoint: читаем
            // его как чужой документ и никогда не закрываем.
            if let Some(existing) = find_open_presentation(&app, path) {
                let result = (|| -> R<((usize, f64, f64),)> {
                    let total = existing.obj("Slides")?.int("Count")?.max(0) as usize;
                    let ps = existing.obj("PageSetup")?;
                    let size = (ps.num("SlideWidth")?.max(1.0), ps.num("SlideHeight")?.max(1.0));
                    Ok(((total, size.0, size.1),))
                })();
                match result {
                    Ok(((total, width, height),)) => {
                        self.preview = Some(existing);
                        self.preview_generation = generation;
                        self.preview_total = total;
                        self.preview_size = (width, height);
                        self.preview_owned = false;
                        self.preview_active_show = false;
                        self.set_preview_released(false);
                        self.set_local_preview_released(false);
                        crate::jlog!(
                            "[Preview] attach existing user presentation gen={generation} slides={total} elapsed={}ms",
                            started.elapsed().as_millis()
                        );
                        self.emit_for(
                            generation,
                            PptEvent::PreviewOpened {
                                request_id,
                                result: Ok((total, width, height)),
                            },
                        );
                    }
                    Err(error) => {
                        self.emit_for(generation, failed(error.message()));
                    }
                }
                return;
            }

            let result = (|| -> R<()> {
                // ReadOnly=-1, Untitled=0, WithWindow=0: без отдельного окна и без изменений файла.
                let pres = app
                    .obj("Presentations")?
                    .obj_at("Open", &[s(&path.to_string_lossy()), i(-1), i(0), i(0)])?;
                self.preview = Some(pres.clone());
                self.preview_owned = true;
                self.preview_active_show = false;
                self.preview_generation = generation;
                self.preview_total = pres.obj("Slides")?.int("Count")?.max(0) as usize;
                let ps = pres.obj("PageSetup")?;
                self.preview_size = (ps.num("SlideWidth")?.max(1.0), ps.num("SlideHeight")?.max(1.0));
                self.set_preview_released(false);
                self.set_local_preview_released(false);
                // Открытый только для чтения документ не должен давать запрос
                // о сохранении при закрытии.
                Self::soft(
                    "не удалось пометить документ предпросмотра сохранённым",
                    pres.put("Saved", i(-1)),
                );
                Ok(())
            })();
            match result {
                Ok(()) => {
                    crate::jlog!(
                        "[Preview] open gen={generation} slides={} aspect={:.3} elapsed={}ms",
                        self.preview_total,
                        self.preview_size.0 / self.preview_size.1.max(1.0),
                        started.elapsed().as_millis()
                    );
                    self.emit_for(
                        generation,
                        PptEvent::PreviewOpened {
                            request_id,
                            result: Ok((self.preview_total, self.preview_size.0, self.preview_size.1)),
                        },
                    );
                }
                Err(error) => {
                    let error = error.message();
                    crate::jlog!(
                        "[Preview] open failed gen={generation} elapsed={}ms reason={error}",
                        started.elapsed().as_millis()
                    );
                    if self.preview.is_some() {
                        let _ = self.close_preview_confirmed();
                    }
                    self.emit_for(generation, failed(error));
                }
            }
        }

        fn preview_export(
            &mut self,
            generation: u64,
            request_id: u64,
            slide: usize,
            width: u32,
            height: u32,
            format: crate::materials::preview::PreviewImageFormat,
            path: &Path,
        ) {
            let started = Instant::now();
            let source = if self.preview_active_show {
                "active-show"
            } else {
                "preview-doc"
            };
            let result = self.preview_export_inner(generation, slide, width, height, format, path);
            match &result {
                Ok(()) => crate::jlog!(
                    "[Preview] export slide={slide} {width}x{height} {} source={source} elapsed={}ms",
                    format.extension(),
                    started.elapsed().as_millis()
                ),
                Err(error) => crate::jlog!(
                    "[Preview] export failed slide={slide} elapsed={}ms reason={}",
                    started.elapsed().as_millis(),
                    error.message()
                ),
            }
            self.emit_for(
                generation,
                PptEvent::PreviewExported {
                    request_id,
                    slide,
                    result: result.map_err(|e| e.message()),
                },
            );
        }

        fn preview_export_inner(
            &self,
            generation: u64,
            slide: usize,
            width: u32,
            height: u32,
            format: crate::materials::preview::PreviewImageFormat,
            path: &Path,
        ) -> R<()> {
            if generation != self.preview_generation || self.preview.is_none() {
                return Err(com::io(std::io::Error::other("документ предпросмотра не открыт или устарел")));
            }
            if self.win.is_some() && !self.preview_active_show {
                return Err(com::io(std::io::Error::other("локальный показ PowerPoint активен")));
            }
            if slide == 0 || slide > self.preview_total {
                return Err(com::io(std::io::Error::other("номер слайда вне диапазона")));
            }
            let pres = self
                .preview
                .as_ref()
                .ok_or_else(|| com::io(std::io::Error::other("документ предпросмотра не открыт")))?;
            let mut tmp = path.as_os_str().to_owned();
            tmp.push(format!(".part.{}", format.extension()));
            let tmp = PathBuf::from(tmp);
            pres.obj("Slides")?
                .obj_at("Item", &[i(slide as i32)])?
                .call(
                    "Export",
                    &[
                        s(&tmp.to_string_lossy()),
                        s(format.com_filter()),
                        i(width.max(1) as i32),
                        i(height.max(1) as i32),
                    ],
                )?;
            match replace(&tmp, path) {
                Ok(()) => Ok(()),
                Err(error) => {
                    let _ = std::fs::remove_file(&tmp);
                    Err(error)
                }
            }
        }

        fn preview_close(&mut self, generation: u64, request_id: u64) {
            let result = if !super::preview_close_matches_request(
                generation,
                self.preview_generation,
                self.preview.is_some(),
            ) {
                Err("поколение документа предпросмотра уже заменено; закрытие не подтверждено".to_string())
            } else {
                self.close_preview_confirmed()
            };
            self.emit_for(generation, PptEvent::PreviewClosed { request_id, result });
        }

        /// Закрытие подтверждается только фактическим отсутствием собственного
        /// документа предпросмотра. При неопределённом COM-ответе ресурсы
        /// сохраняются, а вызывающий получает ошибку.
        fn close_preview_confirmed(&mut self) -> Result<(), String> {
            let Some(pres) = self.preview.clone() else {
                self.preview_generation = 0;
                self.preview_total = 0;
                self.preview_owned = false;
                self.preview_active_show = false;
                self.set_preview_released(true);
                self.set_local_preview_released(true);
                return Ok(());
            };
            if !self.preview_owned {
                // Чужой (уже открытый пользователем) документ не закрываем:
                // достаточно перестать на него ссылаться.
                self.preview = None;
                self.preview_generation = 0;
                self.preview_total = 0;
                self.preview_size = (4.0, 3.0);
                self.preview_owned = false;
                self.preview_active_show = false;
                self.set_preview_released(true);
                self.set_local_preview_released(true);
                return Ok(());
            }
            let doc_before = Self::probe_document(Some(&pres));
            if doc_before == DocumentState::Alive {
                let _ = pres.put("Saved", i(-1));
                if let Err(error) = pres.call("Close", &[]) {
                    let after = Self::probe_document(Some(&pres));
                    if after == DocumentState::Alive {
                        self.set_preview_released(false);
                        return Err(format!("Close: {}", error.message()));
                    }
                    if after == DocumentState::Unknown {
                        self.set_preview_released(false);
                        return Err(format!(
                            "Close: {} (состояние документа предпросмотра не определено)",
                            error.message()
                        ));
                    }
                }
            }
            let deadline = Instant::now() + Duration::from_millis(800);
            let mut state = Self::probe_document(Some(&pres));
            while Instant::now() < deadline && state == DocumentState::Unknown {
                std::thread::sleep(Duration::from_millis(20));
                state = Self::probe_document(Some(&pres));
            }
            match state {
                DocumentState::Closed => {
                    self.preview = None;
                    self.preview_generation = 0;
                    self.preview_total = 0;
                    self.preview_size = (4.0, 3.0);
                    self.preview_owned = false;
                    self.preview_active_show = false;
                    self.set_preview_released(true);
                    self.set_local_preview_released(true);
                    Ok(())
                }
                DocumentState::Alive => {
                    self.set_preview_released(false);
                    Err("документ предпросмотра ещё открыт".into())
                }
                DocumentState::Unknown => {
                    self.set_preview_released(false);
                    Err("состояние документа предпросмотра не определено; ресурсы сохранены".into())
                }
            }
        }

        fn export(&self, n: usize, file: &Path, w: i32, h: i32) -> R<()> {
            let pres = self.pres.as_ref().ok_or_else(|| com::io(std::io::Error::other("показ закрыт")))?;
            pres.obj("Slides")?.obj_at("Item", &[i(n as i32)])?.call("Export", &[s(&file.to_string_lossy()), s("JPG"), i(w), i(h)])?;
            Ok(())
        }
    }

    fn replace(tmp: &Path, file: &Path) -> R<()> {
        let _ = std::fs::remove_file(file);
        std::fs::rename(tmp, file).map_err(com::io)
    }

    /// Найти уже открытую пользователем презентацию по полному пути.
    fn find_open_presentation(app: &Disp, path: &Path) -> Option<Disp> {
        let presentations = app.obj("Presentations").ok()?;
        let count = presentations.int("Count").ok()?.max(0);
        for index in 1..=count {
            let Ok(pres) = presentations.obj_at("Item", &[i(index as i32)]) else { continue };
            let Ok(full_name) = pres.text("FullName") else { continue };
            if !full_name.is_empty() && super::same_presentation_path(&full_name, path) {
                return Some(pres);
            }
        }
        None
    }

    /// Монитор для показа (\\.\DISPLAY2) — в собственную настройку PowerPoint «Показ на мониторе».
    fn set_monitor(app: &Disp, dev: &str) {
        if dev.is_empty() {
            return;
        }
        if let Ok(ver) = app.text("Version") {
            let _ = crate::platform::windows::registry::set(&format!(r"Software\Microsoft\Office\{ver}\PowerPoint\Options"), "DisplayMonitor", dev);
        }
    }

    /// Видео и звук среди фигур — и внутри групп на любой глубине. Медиа — фигура с типом «медиа» (16),
    /// заполнитель с медиа внутри или любая фигура с параметрами медиа (MediaFormat): по одному типу
    /// находилось не всё (замечание пользователя 16.10.2026).
    fn media_shapes(shapes: &Disp, list: &mut Vec<MShape>) {
        let count = shapes.int("Count").unwrap_or(0);
        for k in 1..=count {
            let Ok(sh) = shapes.obj_at("Item", &[i(k as i32)]) else { continue };
            let t = sh.int("Type").unwrap_or(0);
            if t == 6 {
                if let Ok(g) = sh.obj("GroupItems") {
                    media_shapes(&g, list);
                }
                continue;
            }
            let mut media = t == 16;
            if !media && t == 14 {
                media = sh.obj("PlaceholderFormat").and_then(|p| p.int("ContainedType")).is_ok_and(|c| c == 16);
            }
            // У обычных фигур MediaFormat пустой (без ошибки) — медиа только там, где он есть.
            let format = sh.obj("MediaFormat").ok();
            media |= format.is_some();
            if !media {
                continue;
            }
            // MediaType: 2 — звук, 3 — видео.
            let kind = sh.int("MediaType").unwrap_or(3);
            let muted = format.as_ref().and_then(|format| format.bool("Muted").ok());
            // Длительность — у самой фигуры: Player.Duration у PowerPoint пустой (проверено 18.10.2026).
            let length = format.and_then(|f| f.num("Length").ok());
            let len = length.map_or(0, |l| (l / 1000.0).round().max(0.0) as u32);
            list.push(MShape {
                id: sh.int("Id").unwrap_or(0) as i32,
                name: sh.text("Name").unwrap_or_default(),
                video: kind != 2,
                len,
                len_known: length.is_some(),
                left: sh.num("Left").unwrap_or(0.0),
                top: sh.num("Top").unwrap_or(0.0),
                w: sh.num("Width").unwrap_or(0.0),
                h: sh.num("Height").unwrap_or(0.0),
                muted,
                player: None,
            });
        }
    }

    /// Перечень всех фигур слайда (с группами) — в файл shapes_N.txt папки слайдов: если видео не
    /// нашлось, по нему видно, как оно вставлено.
    fn inventory(shapes: &Disp, lines: &mut Vec<String>, depth: usize) {
        let opt = |r: R<i64>| r.map(|x| x.to_string()).unwrap_or_default();
        let count = shapes.int("Count").unwrap_or(0);
        for k in 1..=count {
            let Ok(sh) = shapes.obj_at("Item", &[i(k as i32)]) else { continue };
            let t = sh.int("Type");
            let mf = match sh.get("MediaFormat") {
                Ok(v) => com::to_disp(&v).is_ok().to_string(),
                Err(_) => "ошибка".into(),
            };
            let link = sh.obj("LinkFormat").and_then(|l| l.text("SourceFullName")).unwrap_or_default();
            lines.push(format!(
                "{}{} | id {} | тип {} | в заполнителе {} | медиа {} | MediaFormat {} | {:.0},{:.0} {:.0}x{:.0} | {}",
                "  ".repeat(depth),
                sh.text("Name").unwrap_or_default(),
                opt(sh.int("Id")),
                t.as_ref().map(|x| x.to_string()).unwrap_or_default(),
                opt(sh.obj("PlaceholderFormat").and_then(|p| p.int("ContainedType"))),
                opt(sh.int("MediaType")),
                mf,
                sh.num("Left").unwrap_or(0.0),
                sh.num("Top").unwrap_or(0.0),
                sh.num("Width").unwrap_or(0.0),
                sh.num("Height").unwrap_or(0.0),
                link
            ));
            if t.is_ok_and(|t| t == 6) {
                if let Ok(g) = sh.obj("GroupItems") {
                    inventory(&g, lines, depth + 1);
                }
            }
        }
    }
}

/// Без Windows PowerPoint нет: на каждое открытие — ошибка.
#[cfg(not(windows))]
mod bridge {
    use super::{Ctx, PptEvent, Req};
    use std::sync::mpsc::Receiver;

    pub fn run(rx: Receiver<Req>, priority_rx: Receiver<Req>, ctx: Ctx) {
        loop {
            let req = match priority_rx.try_recv() {
                Ok(req) => req,
                Err(std::sync::mpsc::TryRecvError::Empty) => match rx.recv() {
                    Ok(req) => req,
                    Err(_) => break,
                },
                Err(std::sync::mpsc::TryRecvError::Disconnected) => match rx.recv() {
                    Ok(req) => req,
                    Err(_) => break,
                },
            };
            match req {
                Req::Open { sid, .. } if ctx.current.load(Ordering::SeqCst) == sid => {
                    (ctx.on_event)(sid, PptEvent::Error("PowerPoint есть только в Windows".into()));
                }
                Req::Open { sid, .. } => (ctx.on_event)(sid, PptEvent::Closed),
                Req::Close(request) => (ctx.on_event)(request.generation, PptEvent::Closed),
                Req::GotoChecked { gen, request_id, .. } => {
                    (ctx.on_event)(gen, PptEvent::GotoCompleted {
                        request_id,
                        result: Err("PowerPoint есть только в Windows".into()),
                    });
                }
                Req::AnimationMetadata { gen, request_id, slide } => {
                    (ctx.on_event)(gen, PptEvent::AnimationMetadata {
                        request_id,
                        slide,
                        result: Err("PowerPoint есть только в Windows".into()),
                    });
                }
                Req::Quit => break,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod flow_tests;

#[cfg(all(test, windows))]
mod stage12_native_tests;

/// HWND сцены только текущего экземпляра приложения.
#[cfg(windows)]
pub(crate) fn own_stage_window() -> isize {
    unsafe {
        // Несколько экземпляров Presentator на одном ПК создают окна с одинаковым заголовком.
        // FindWindowW может вернуть сцену другой копии и оставить нашу поверх видео.
        struct Search { pid: u32, windows: Vec<(isize, u32, String)> }
        unsafe extern "system" fn collect(hwnd: isize, data: isize) -> i32 {
            let search = &mut *(data as *mut Search);
            let mut owner = 0;
            if GetWindowThreadProcessId(hwnd, &mut owner) != 0 && owner == search.pid {
                let mut title = [0u16; 256];
                let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
                if n > 0 {
                    search.windows.push((hwnd, owner, String::from_utf16_lossy(&title[..n as usize])));
                }
            }
            1
        }
        let mut search = Search { pid: std::process::id(), windows: Vec::new() };
        if EnumWindows(collect, &mut search as *mut Search as isize) == 0 { return 0; }
        unique_stage_window(search.pid, &search.windows)

    }
}

#[cfg(not(windows))]
pub(crate) fn own_stage_window() -> isize { 0 }


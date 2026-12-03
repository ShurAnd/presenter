//! 8.10: настоящее Win32-встраивание окна слайд-шоу PowerPoint в окно
//! оператора через дочерний host и `SetParent`.
//!
//! Модуль намеренно не меняет DPI Awareness процессов и не создаёт второй
//! COM-движок. Он сохраняет исходные parent/styles/owner/rect и восстанавливает
//! их при отключении. Встроенный HWND исключается из глобальной TopMost-политики
//! точечно, по идентичности окна.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::OnceLock;

pub(crate) const HOST_CLASS: &str = "PresentatorPptHost";

static EMBEDDED_HWND: AtomicIsize = AtomicIsize::new(0);

/// Встроенный HWND участвует в отдельной политике: его нельзя поднимать
/// глобальным TopMost, перемещать на монитор и повторно активировать.
pub(crate) fn is_embedded(hwnd: isize) -> bool {
    hwnd != 0 && EMBEDDED_HWND.load(Ordering::SeqCst) == hwnd
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClientRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Логические egui-координаты -> физические координаты клиентской области.
/// Ограничение по клиентскому размеру не позволяет host выйти за границы окна.
pub(crate) fn physical_rect(
    origin: (f32, f32),
    size: (f32, f32),
    pixels_per_point: f32,
    client: (i32, i32),
) -> ClientRect {
    let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 {
        pixels_per_point
    } else {
        1.0
    };
    let mut x = (origin.0 * ppp).round() as i32;
    let mut y = (origin.1 * ppp).round() as i32;
    let mut w = (size.0 * ppp).round() as i32;
    let mut h = (size.1 * ppp).round() as i32;
    if x < 0 {
        w = w.saturating_add(x);
        x = 0;
    }
    if y < 0 {
        h = h.saturating_add(y);
        y = 0;
    }
    x = x.clamp(0, client.0.max(0));
    y = y.clamp(0, client.1.max(0));
    w = w.min(client.0.saturating_sub(x)).max(0);
    h = h.min(client.1.saturating_sub(y)).max(0);
    ClientRect { x, y, w, h }
}

#[cfg(not(windows))]
pub(crate) struct PptEmbedder;

#[cfg(not(windows))]
impl PptEmbedder {
    pub(crate) fn attach(
        _hwnd: isize,
        _pid: u32,
        _generation: u64,
        _parent: isize,
        _rect: ClientRect,
    ) -> Result<Self, String> {
        Err("встраивание PowerPoint поддерживается только в Windows".into())
    }
    pub(crate) fn update_rect(&mut self, _rect: ClientRect) -> Result<(), String> {
        Err("встраивание PowerPoint поддерживается только в Windows".into())
    }
    pub(crate) fn set_enabled(&mut self, _enabled: bool) {}
    pub(crate) fn prepare_close(&mut self) {}
    pub(crate) fn set_visible(&mut self, _visible: bool) {}
    pub(crate) fn is_alive(&self) -> bool {
        false
    }
    pub(crate) fn detach(&mut self) -> Result<(), String> {
        Ok(())
    }    pub(crate) fn parent(&self) -> isize {
        0
    }
    pub(crate) fn hwnd(&self) -> isize {
        0
    }
    pub(crate) fn generation(&self) -> u64 {
        0
    }
}

#[cfg(not(windows))]
pub(crate) fn find_operator_window(_pid: u32, _title: &str) -> isize {
    0
}

#[cfg(not(windows))]
pub(crate) fn embedded_hwnd() -> isize {
    0
}

#[cfg(not(windows))]
pub(crate) fn client_size_of(_hwnd: isize) -> Option<(i32, i32)> {
    None
}

#[cfg(windows)]
mod win {
    use super::*;

    type HWND = isize;
    type HINSTANCE = isize;

    const WS_CHILD: u32 = 0x4000_0000;
    const WS_VISIBLE: u32 = 0x1000_0000;
    const WS_CLIPCHILDREN: u32 = 0x0200_0000;
    const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_CAPTION: u32 = 0x00C0_0000;
    const WS_THICKFRAME: u32 = 0x0004_0000;
    const WS_SYSMENU: u32 = 0x0008_0000;
    const WS_MINIMIZEBOX: u32 = 0x0002_0000;
    const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_APPWINDOW: u32 = 0x0004_0000;
    const WS_EX_WINDOWEDGE: u32 = 0x0000_0100;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
    const GWL_STYLE: i32 = -16;
    const GWL_EXSTYLE: i32 = -20;
    const GWLP_HWNDPARENT: i32 = -8;
    const GW_OWNER: u32 = 4;
    const GA_PARENT: u32 = 1;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const SWP_SHOWWINDOW: u32 = 0x0040;
    const SW_SHOW: i32 = 5;
    const SW_HIDE: i32 = 0;
    const GWL_EXSTYLE_MASK: u32 = WS_EX_TOPMOST
        | WS_EX_APPWINDOW
        | WS_EX_WINDOWEDGE
        | WS_EX_NOACTIVATE
        | WS_EX_TRANSPARENT;

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(HWND, u32, usize, isize) -> isize>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: HINSTANCE,
        h_icon: isize,
        h_cursor: isize,
        hbr_background: isize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: HWND,
            menu: isize,
            instance: HINSTANCE,
            param: isize,
        ) -> HWND;
        fn DestroyWindow(hwnd: HWND) -> i32;
        fn DefWindowProcW(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn LoadCursorW(instance: isize, name: *const u16) -> isize;
        fn SetParent(hwnd: HWND, parent: HWND) -> HWND;
        fn GetParent(hwnd: HWND) -> HWND;
        fn GetAncestor(hwnd: HWND, flags: u32) -> HWND;
        fn GetDesktopWindow() -> HWND;
        fn GetWindow(hwnd: HWND, command: u32) -> HWND;
        fn GetWindowLongW(hwnd: HWND, index: i32) -> i32;
        fn SetWindowLongW(hwnd: HWND, index: i32, value: i32) -> i32;
        fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
        fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
        fn ShowWindow(hwnd: HWND, command: i32) -> i32;
        fn IsWindow(hwnd: HWND) -> i32;
        fn IsWindowVisible(hwnd: HWND) -> i32;
        fn GetWindowRect(hwnd: HWND, rect: *mut i32) -> i32;
        fn GetClientRect(hwnd: HWND, rect: *mut Rect) -> i32;
        fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut u32) -> u32;
        fn GetClassNameW(hwnd: HWND, buf: *mut u16, len: i32) -> i32;
        fn GetWindowTextW(hwnd: HWND, buf: *mut u16, len: i32) -> i32;
        fn EnumWindows(callback: unsafe extern "system" fn(HWND, isize) -> i32, data: isize) -> i32;
        fn GetDpiForWindow(hwnd: HWND) -> u32;
        fn EnableWindow(hwnd: HWND, enable: i32) -> i32;
        fn IsWindowEnabled(hwnd: HWND) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
        fn GetProcAddress(module: HINSTANCE, name: *const u8) -> Option<unsafe extern "system" fn() -> isize>;
        fn GetLastError() -> u32;
        fn SetLastError(error: u32);
    }

    #[link(name = "shcore")]
    extern "system" {
        fn GetProcessDpiAwareness(process: isize, awareness: *mut i32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn CloseHandle(handle: isize) -> i32;
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }

    unsafe extern "system" fn host_proc(
        hwnd: HWND,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        const WM_ERASEBKGND: u32 = 0x0014;
        if msg == WM_ERASEBKGND {
            return 1;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    fn register_class() -> Result<(), String> {
        static CLASS: OnceLock<bool> = OnceLock::new();
        let ok = *CLASS.get_or_init(|| unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide(HOST_CLASS);
            let cursor = LoadCursorW(0, 32512usize as *const u16);
            let wc = WndClassW {
                style: 0,
                lpfn_wnd_proc: Some(host_proc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: instance,
                h_icon: 0,
                h_cursor: cursor,
                hbr_background: 0,
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class.as_ptr(),
            };
            RegisterClassW(&wc) != 0 || GetLastError() == 1410
        });
        if ok {
            Ok(())
        } else {
            Err("не удалось зарегистрировать host-класс PowerPoint".into())
        }
    }

    fn class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    fn pid_of(hwnd: HWND) -> u32 {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        pid
    }

    /// Фактический parent без owner-семантики `GetParent`.
    fn ancestor_parent(hwnd: HWND) -> HWND {
        unsafe { GetAncestor(hwnd, GA_PARENT) }
    }

    fn owner_of(hwnd: HWND) -> HWND {
        unsafe { GetWindow(hwnd, GW_OWNER) }
    }

    /// `SetParent(hwnd, NULL)` уходит на рабочий стол, и `GetAncestor`
    /// возвращает HWND рабочего стола, а не NULL. Оба варианта корректны.
    pub(super) fn parent_restored(requested: HWND, actual: HWND, desktop: HWND) -> bool {
        if requested == 0 {
            actual == 0 || actual == desktop
        } else {
            actual == requested
        }
    }

    fn window_rect(hwnd: HWND) -> Option<Rect> {
        let mut values = [0i32; 4];
        if unsafe { GetWindowRect(hwnd, values.as_mut_ptr()) } == 0 {
            None
        } else {
            Some(Rect {
                left: values[0],
                top: values[1],
                right: values[2],
                bottom: values[3],
            })
        }
    }

    fn client_size(hwnd: HWND) -> Option<(i32, i32)> {
        let mut rect = Rect::default();
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            None
        } else {
            Some((rect.right - rect.left, rect.bottom - rect.top))
        }
    }

    fn dpi_awareness(pid: u32) -> Option<i32> {
        unsafe {
            let process = OpenProcess(0x1000, 0, pid);
            if process == 0 {
                return None;
            }
            let mut awareness = 0i32;
            let hr = GetProcessDpiAwareness(process, &mut awareness);
            let _ = CloseHandle(process);
            (hr >= 0).then_some(awareness)
        }
    }

    pub(super) fn validate_ppt_pid(pid: u32) -> Result<(), String> {
        if pid == 0 {
            Err("PID PowerPoint неизвестен".into())
        } else if pid == std::process::id() {
            Err("передан PID Presentator вместо PID PowerPoint".into())
        } else {
            Ok(())
        }
    }

    const DPI_HOSTING_BEHAVIOR_INVALID: i32 = -1;
    const DPI_HOSTING_BEHAVIOR_MIXED: i32 = 1;

    type SetHostingFn = unsafe extern "system" fn(i32) -> i32;
    type GetHostingFn = unsafe extern "system" fn(HWND) -> i32;
    type GetWindowContextFn = unsafe extern "system" fn(HWND) -> isize;
    type GetAwarenessFn = unsafe extern "system" fn(isize) -> i32;
    type ContextsEqualFn = unsafe extern "system" fn(isize, isize) -> i32;
    type GetThreadContextFn = unsafe extern "system" fn() -> isize;

    /// DPI API загружается динамически: mixed hosting появился только в
    /// Windows 10 1803, а приложение должно запускаться и на более старых
    /// сборках Windows 10 без изменения глобального DPI Awareness.
    #[derive(Clone, Copy)]
    struct DpiApi {
        set_thread_hosting: Option<SetHostingFn>,
        get_window_hosting: Option<GetHostingFn>,
        get_window_context: Option<GetWindowContextFn>,
        get_awareness: Option<GetAwarenessFn>,
        contexts_equal: Option<ContextsEqualFn>,
        get_thread_context: Option<GetThreadContextFn>,
    }

    impl DpiApi {
        fn load() -> Self {
            unsafe fn load_fn<T: Copy>(module: HINSTANCE, name: &[u8]) -> Option<T> {
                let address = unsafe { GetProcAddress(module, name.as_ptr())? };
                let function = address as usize;
                // Все загружаемые функции — обычные Win32-указатели того же
                // размера, что и GetProcAddress-результат.
                Some(unsafe { std::mem::transmute_copy::<usize, T>(&function) })
            }
            unsafe {
                let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
                if user32 == 0 {
                    return Self {
                        set_thread_hosting: None,
                        get_window_hosting: None,
                        get_window_context: None,
                        get_awareness: None,
                        contexts_equal: None,
                        get_thread_context: None,
                    };
                }
                Self {
                    set_thread_hosting: load_fn(user32, b"SetThreadDpiHostingBehavior\0"),
                    get_window_hosting: load_fn(user32, b"GetWindowDpiHostingBehavior\0"),
                    get_window_context: load_fn(user32, b"GetWindowDpiAwarenessContext\0"),
                    get_awareness: load_fn(user32, b"GetAwarenessFromDpiAwarenessContext\0"),
                    contexts_equal: load_fn(user32, b"AreDpiAwarenessContextsEqual\0"),
                    get_thread_context: load_fn(user32, b"GetThreadDpiAwarenessContext\0"),
                }
            }
        }

        fn mixed_available(self) -> bool {
            self.set_thread_hosting.is_some() && self.get_window_hosting.is_some()
        }
    }

    fn dpi_api() -> &'static DpiApi {
        static API: OnceLock<DpiApi> = OnceLock::new();
        API.get_or_init(DpiApi::load)
    }

    fn last_error() -> u32 {
        unsafe { GetLastError() }
    }

    /// Временное включение mixed hosting на потоке создания host. Guard
    /// восстанавливает ровно прежнее значение и при ошибке, и при panic.
    struct HostingGuard {
        api: &'static DpiApi,
        previous: i32,
        active: bool,
    }

    impl HostingGuard {
        fn mixed() -> Result<Self, String> {
            let api = dpi_api();
            let set = api.set_thread_hosting.ok_or_else(|| {
                "mixed DPI hosting недоступен: SetThreadDpiHostingBehavior отсутствует (нужна Windows 10 1803+)"
                    .to_string()
            })?;
            unsafe {
                SetLastError(0);
            }
            let previous = unsafe { set(DPI_HOSTING_BEHAVIOR_MIXED) };
            if previous == DPI_HOSTING_BEHAVIOR_INVALID {
                return Err(format!(
                    "SetThreadDpiHostingBehavior(MIXED) отклонён; error={}",
                    last_error()
                ));
            }
            Ok(Self {
                api,
                previous,
                active: true,
            })
        }

        fn restore(&mut self) {
            if !self.active {
                return;
            }
            if let Some(set) = self.api.set_thread_hosting {
                unsafe {
                    let _ = set(self.previous);
                }
            }
            self.active = false;
        }
    }

    impl Drop for HostingGuard {
        fn drop(&mut self) {
            self.restore();
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum DpiAttachMode {
        Direct,
        Mixed,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct DpiFacts {
        pub own_process: Option<i32>,
        pub ppt_process: Option<i32>,
        pub own_window: Option<i32>,
        pub ppt_window: Option<i32>,
        pub contexts_equal: Option<bool>,
        pub mixed_available: bool,
    }

    /// Проверка фактической совместимости HWND, а не только равенства
    /// PROCESS_DPI_AWARENESS. Presentator = Per-Monitor, PowerPoint = System
    /// допускается только через mixed hosting промежуточного host-окна.
    pub(super) fn dpi_plan(facts: DpiFacts) -> Result<DpiAttachMode, String> {
        let host = facts.own_window.or(facts.own_process);
        let child = facts.ppt_window.or(facts.ppt_process);
        if facts.contexts_equal == Some(true) {
            return Ok(DpiAttachMode::Direct);
        }
        match (host, child) {
            (Some(host), Some(child)) if host == child && facts.contexts_equal != Some(false) => {
                Ok(DpiAttachMode::Direct)
            }
            (Some(host), Some(child)) => {
                if !facts.mixed_available {
                    return Err(format!(
                        "несовместимый DPI Awareness: Presentator={host}, PowerPoint={child}; mixed DPI hosting недоступен"
                    ));
                }
                // Документация mixed hosting: per-monitor host может содержать
                // system/unaware дочернее окно; обратное направление запрещено.
                if host < 2 && child == 2 {
                    return Err(format!(
                        "mixed DPI hosting не поддерживает per-monitor дочернее окно под system/unaware host: Presentator={host}, PowerPoint={child}"
                    ));
                }
                Ok(DpiAttachMode::Mixed)
            }
            _ => Err(
                "не удалось определить DPI Awareness Presentator/PowerPoint".into(),
            ),
        }
    }

    fn window_context(hwnd: HWND) -> Option<isize> {
        let api = dpi_api();
        let context = unsafe { (api.get_window_context?)(hwnd) };
        (context != 0).then_some(context)
    }

    fn context_awareness(context: Option<isize>) -> Option<i32> {
        let context = context?;
        let api = dpi_api();
        let awareness = unsafe { (api.get_awareness?)(context) };
        (awareness >= 0).then_some(awareness)
    }

    fn host_behavior(hwnd: HWND) -> Option<i32> {
        let api = dpi_api();
        Some(unsafe { (api.get_window_hosting?)(hwnd) })
    }

    fn find_window(pid: u32, title: &str) -> HWND {
        struct Search<'a> {
            pid: u32,
            title: &'a str,
            found: Vec<HWND>,
        }
        unsafe extern "system" fn collect(hwnd: HWND, data: isize) -> i32 {
            let search = &mut *(data as *mut Search<'_>);
            if pid_of(hwnd) != search.pid {
                return 1;
            }
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == search.title {
                search.found.push(hwnd);
            }
            1
        }
        let mut search = Search { pid, title, found: Vec::new() };
        unsafe {
            let _ = EnumWindows(collect, &mut search as *mut Search<'_> as isize);
        }
        if search.found.len() == 1 {
            search.found[0]
        } else {
            0
        }
    }

    pub(crate) struct PptEmbedder {
        hwnd: HWND,
        pid: u32,
        generation: u64,
        parent: HWND,
        host: HWND,
        original_parent: HWND,
        original_owner: HWND,
        original_style: i32,
        original_exstyle: i32,
        original_rect: Rect,
        original_visible: bool,
        original_enabled: bool,
        last_rect: Option<ClientRect>,
        enabled: bool,
        visible: bool,
        dpi_mode: DpiAttachMode,
        ppt_context: Option<isize>,
        /// При штатном закрытии не показывать самостоятельное окно даже на
        /// мгновение между detach и COM Close.
        restore_visible_on_detach: bool,
    }

    fn restore_window_state(
        hwnd: HWND,
        original_style: i32,
        original_exstyle: i32,
        original_rect: Rect,
        original_visible: bool,
        original_enabled: bool,
    ) -> Result<(), String> {
        let mut first_error = None;
        unsafe {
            SetWindowLongW(hwnd, GWL_STYLE, original_style);
            SetWindowLongW(hwnd, GWL_EXSTYLE, original_exstyle);
            if GetWindowLongW(hwnd, GWL_STYLE) != original_style
                || GetWindowLongW(hwnd, GWL_EXSTYLE) != original_exstyle
            {
                first_error = Some("не удалось восстановить window styles".to_string());
            }
            if SetWindowPos(
                hwnd,
                0,
                original_rect.left,
                original_rect.top,
                (original_rect.right - original_rect.left).max(1),
                (original_rect.bottom - original_rect.top).max(1),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            ) == 0
            {
                first_error.get_or_insert_with(|| "не удалось восстановить геометрию".to_string());
            }
            ShowWindow(hwnd, if original_visible { SW_SHOW } else { SW_HIDE });
            let _ = EnableWindow(hwnd, i32::from(original_enabled));
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Безопасный откат после неудачного attach. Host уничтожается только
    /// после подтверждённого возврата живого PowerPoint к исходному parent.
    #[allow(clippy::too_many_arguments)]
    fn rollback_embedded(
        hwnd: HWND,
        host: HWND,
        original_parent: HWND,
        original_owner: HWND,
        original_style: i32,
        original_exstyle: i32,
        original_rect: Rect,
        original_visible: bool,
        original_enabled: bool,
        reason: String,
    ) -> String {
        unsafe {
            SetLastError(0);
        }
        let _ = unsafe { SetParent(hwnd, original_parent) };
        let parent_now = ancestor_parent(hwnd);
        if parent_now == host && unsafe { IsWindow(hwnd) } != 0 {
            crate::jlog!(
                "[PptHost] ROLLBACK_FAILED hwnd={hwnd:#x} host={host:#x} parent_now={parent_now:#x} reason={reason}"
            );
            return format!("{reason}; безопасный rollback не подтверждён, host сохранён");
        }
        let restore = restore_window_state(
            hwnd,
            original_style,
            original_exstyle,
            original_rect,
            original_visible,
            original_enabled,
        );
        unsafe {
            if original_parent == 0 {
                let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, original_owner);
            }
            let _ = DestroyWindow(host);
        }
        crate::jlog!(
            "[PptHost] ROLLBACK hwnd={hwnd:#x} host={host:#x} parent={original_parent:#x} reason={reason} restore={restore:?}"
        );
        match restore {
            Ok(()) => reason,
            Err(error) => format!("{reason}; {error}"),
        }
    }

    impl PptEmbedder {
        pub(crate) fn attach(
            hwnd: HWND,
            pid: u32,
            generation: u64,
            parent: HWND,
            rect: ClientRect,
        ) -> Result<Self, String> {
            if hwnd == 0 || pid == 0 || parent == 0 {
                return Err("некорректный HWND/pid/родитель для встраивания".into());
            }
            validate_ppt_pid(pid)?;
            if pid_of(parent) != std::process::id() {
                return Err("родитель host не принадлежит Presentator".into());
            }
            if !unsafe { IsWindow(hwnd) != 0 } {
                return Err("окно PowerPoint уже закрыто".into());
            }
            if pid_of(hwnd) != pid {
                return Err("HWND PowerPoint принадлежит другому процессу".into());
            }
            let class = class_name(hwnd);
            if class != "PPTFrameClass" {
                return Err(format!("окно PowerPoint не является оконным показом: {class}"));
            }
            let own_awareness = dpi_awareness(std::process::id());
            let ppt_awareness = dpi_awareness(pid);
            let own_context = window_context(parent);
            let ppt_context = window_context(hwnd);
            let api = dpi_api();
            let contexts_equal = match (own_context, ppt_context) {
                (Some(own), Some(ppt)) => {
                    api.contexts_equal.map(|equal| unsafe { equal(own, ppt) != 0 })
                }
                _ => None
            };
            let facts = DpiFacts {
                own_process: own_awareness,
                ppt_process: ppt_awareness,
                own_window: context_awareness(own_context),
                ppt_window: context_awareness(ppt_context),
                contexts_equal,
                mixed_available: api.mixed_available(),
            };
            let mode = match dpi_plan(facts) {
                Ok(mode) => mode,
                Err(reason) => {
                    crate::jlog!(
                        "[PptHost] ATTACH_REJECTED hwnd={hwnd:#x} pid={pid} gen={generation} class={class} parent={parent:#x} own_process={own_awareness:?} ppt_process={ppt_awareness:?} own_window={:?} ppt_window={:?} contexts_equal={contexts_equal:?} mixed={} reason={reason}",
                        facts.own_window,
                        facts.ppt_window,
                        facts.mixed_available
                    );
                    return Err(reason);
                }
            };
            let own_dpi = unsafe { GetDpiForWindow(parent) };
            let ppt_dpi = unsafe { GetDpiForWindow(hwnd) };
            if own_dpi == 0 || ppt_dpi == 0 {
                return Err("не удалось определить DPI окон Presentator/PowerPoint".into());
            }
            let thread_context = api
                .get_thread_context
                .map(|get| unsafe { get() })
                .unwrap_or(0);
            crate::jlog!(
                "[PptHost] PREFLIGHT hwnd={hwnd:#x} pid={pid} gen={generation} class={class} parent={parent:#x} own_process={own_awareness:?} ppt_process={ppt_awareness:?} own_window={:?} ppt_window={:?} contexts_equal={contexts_equal:?} thread_context={thread_context:#x} own_dpi={own_dpi} ppt_dpi={ppt_dpi} mode={mode:?}",
                facts.own_window,
                facts.ppt_window
            );
            let original_style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
            let original_exstyle = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) };
            // Owner и parent — разные сущности. Для top-level окон SetParent
            // восстанавливает рабочий стол, а owner возвращается отдельно.
            let original_parent = if original_style as u32 & WS_CHILD != 0 {
                ancestor_parent(hwnd)
            } else {
                0
            };
            let original_owner = owner_of(hwnd);
            let original_rect = window_rect(hwnd)
                .ok_or_else(|| "не удалось получить геометрию PowerPoint".to_string())?;
            let original_visible = unsafe { IsWindowVisible(hwnd) } != 0;
            let original_enabled = unsafe { IsWindowEnabled(hwnd) } != 0;
            register_class()?;
            let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
            let class_name_wide = wide(HOST_CLASS);
            let empty = wide("");
            // Host создаётся при mixed hosting, чтобы его hosting behavior
            // сохранился на всё время жизни окна. После CreateWindow поведение
            // потока немедленно восстанавливается guard-объектом.
            let host = {
                let _guard = if mode == DpiAttachMode::Mixed {
                    Some(HostingGuard::mixed()?)
                } else {
                    None
                };
                unsafe {
                    CreateWindowExW(
                        0,
                        class_name_wide.as_ptr(),
                        empty.as_ptr(),
                        WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                        rect.x,
                        rect.y,
                        rect.w.max(1),
                        rect.h.max(1),
                        parent,
                        0,
                        instance,
                        0,
                    )
                }
            };
            if host == 0 {
                let error = last_error();
                crate::jlog!(
                    "[PptHost] HOST_CREATED hwnd=0 parent={parent:#x} gen={generation} mode={mode:?} error={error}"
                );
                return Err(format!(
                    "не удалось создать host-окно PowerPoint; error={error}"
                ));
            }
            let hosting = host_behavior(host);
            if mode == DpiAttachMode::Mixed && hosting != Some(DPI_HOSTING_BEHAVIOR_MIXED) {
                unsafe {
                    let _ = DestroyWindow(host);
                }
                return Err(format!(
                    "host создан без mixed DPI hosting behavior: {hosting:?}"
                ));
            }
            crate::jlog!(
                "[PptHost] HOST_CREATED hwnd={host:#x} parent={parent:#x} gen={generation} mode={mode:?} hosting={hosting:?}"
            );
            // Не показываем самостоятельное окно в момент встраивания.
            if original_visible {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
            let style = (original_style as u32
                & !(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX))
                | WS_CHILD
                | WS_VISIBLE
                | WS_CLIPCHILDREN
                | WS_CLIPSIBLINGS;
            let exstyle = (original_exstyle as u32) & !GWL_EXSTYLE_MASK;
            unsafe {
                SetWindowLongW(hwnd, GWL_STYLE, style as i32);
                SetWindowLongW(hwnd, GWL_EXSTYLE, exstyle as i32);
            }
            let style_ok = unsafe {
                GetWindowLongW(hwnd, GWL_STYLE) as u32 == style
                    && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 == exstyle
            };
            if !style_ok {
                let restore = restore_window_state(
                    hwnd,
                    original_style,
                    original_exstyle,
                    original_rect,
                    original_visible,
                    original_enabled,
                );
                unsafe {
                    let _ = DestroyWindow(host);
                }
                return Err(match restore {
                    Ok(()) => "не удалось изменить window styles PowerPoint".into(),
                    Err(error) => format!("не удалось изменить window styles PowerPoint; {error}"),
                });
            }
            crate::jlog!(
                "[PptHost] ATTACH_BEGIN hwnd={hwnd:#x} host={host:#x} pid={pid} gen={generation} mode={mode:?}"
            );
            unsafe {
                SetLastError(0);
            }
            let previous_parent = unsafe { SetParent(hwnd, host) };
            let set_parent_error = last_error();
            let actual_parent = ancestor_parent(hwnd);
            if actual_parent != host {
                let reason = format!(
                    "SetParent не подтвердил родителя PowerPoint (previous={previous_parent:#x}, error={set_parent_error})"
                );
                let reason = rollback_embedded(
                    hwnd,
                    host,
                    original_parent,
                    original_owner,
                    original_style,
                    original_exstyle,
                    original_rect,
                    original_visible,
                    original_enabled,
                    reason,
                );
                crate::jlog!(
                    "[PptHost] ATTACH_REJECTED hwnd={hwnd:#x} gen={generation} reason={reason}"
                );
                return Err(reason);
            }
            unsafe {
                let _ = SetWindowPos(
                    host,
                    0,
                    rect.x,
                    rect.y,
                    rect.w.max(1),
                    rect.h.max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = SetWindowPos(
                    hwnd,
                    0,
                    0,
                    0,
                    rect.w.max(1),
                    rect.h.max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
            }
            // Проверка результата после SetParent: parent, стили, TopMost,
            // DPI-контексты, принадлежность процесса, видимость и геометрия.
            let parent_now = ancestor_parent(hwnd);
            let style_now = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
            let ex_now = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
            let visible_now = unsafe { IsWindowVisible(hwnd) } != 0;
            let pid_now = pid_of(hwnd);
            let ppt_context_now = window_context(hwnd);
            let ppt_awareness_now = dpi_awareness(pid);
            let hosting_now = host_behavior(host);
            let geometry_ok = match (window_rect(host), window_rect(hwnd)) {
                (Some(outer), Some(inner)) => {
                    inner.right > inner.left
                        && inner.bottom > inner.top
                        && inner.left < outer.right
                        && inner.right > outer.left
                        && inner.top < outer.bottom
                        && inner.bottom > outer.top
                }
                _ => false
            };
            let mut problems = Vec::new();
            if parent_now != host {
                problems.push(format!("фактический parent={parent_now:#x}"));
            }
            if style_now & WS_CHILD == 0 || style_now & WS_POPUP != 0 {
                problems.push(format!("window styles не стали дочерними: {style_now:#x}"));
            }
            if ex_now & WS_EX_TOPMOST != 0 {
                problems.push("у встроенного окна остался WS_EX_TOPMOST".into());
            }
            if pid_now != pid {
                problems.push(format!("PID окна изменился: {pid_now}"));
            }
            if mode == DpiAttachMode::Mixed && hosting_now != Some(DPI_HOSTING_BEHAVIOR_MIXED) {
                problems.push(format!("hosting behavior host={hosting_now:?}"));
            }
            if let Some(before) = ppt_context {
                if ppt_context_now != Some(before) {
                    problems.push(format!(
                        "DPI context PowerPoint изменился: {before:#x} -> {ppt_context_now:?}"
                    ));
                }
            }
            if let (Some(before), Some(after)) = (ppt_awareness, ppt_awareness_now) {
                if before != after {
                    problems.push(format!(
                        "DPI Awareness процесса PowerPoint изменился: {before} -> {after}"
                    ));
                }
            }
            if !visible_now {
                problems.push("встроенное окно не видимо".into());
            }
            if !geometry_ok {
                problems.push("геометрия PowerPoint вне host".into());
            }
            if !problems.is_empty() {
                let reason = format!("проверка после SetParent не пройдена: {}", problems.join("; "));
                let reason = rollback_embedded(
                    hwnd,
                    host,
                    original_parent,
                    original_owner,
                    original_style,
                    original_exstyle,
                    original_rect,
                    original_visible,
                    original_enabled,
                    reason,
                );
                crate::jlog!(
                    "[PptHost] ATTACH_REJECTED hwnd={hwnd:#x} gen={generation} reason={reason}"
                );
                return Err(reason);
            }
            EMBEDDED_HWND.store(hwnd, Ordering::SeqCst);
            crate::jlog!(
                "[PptHost] ATTACH_SUCCESS hwnd={hwnd:#x} host={host:#x} pid={pid} gen={generation} class={class} parent={parent:#x} own_dpi={own_dpi} ppt_dpi={ppt_dpi} own_process={own_awareness:?} ppt_process={ppt_awareness_now:?} own_window={:?} ppt_window={:?} mode={mode:?} hosting={hosting_now:?}",
                facts.own_window,
                context_awareness(ppt_context_now)
            );
            Ok(Self {
                hwnd,
                pid,
                generation,
                parent,
                host,
                original_parent,
                original_owner,
                original_style,
                original_exstyle,
                original_rect,
                original_visible,
                original_enabled,
                last_rect: Some(rect),
                enabled: original_enabled,
                visible: true,
                dpi_mode: mode,
                ppt_context,
                restore_visible_on_detach: true,
            })
        }

        pub(crate) fn update_rect(&mut self, rect: ClientRect) -> Result<(), String> {
            if !self.is_alive() {
                return Err("встроенное окно PowerPoint больше не принадлежит host".into());
            }
            // PowerPoint может попытаться вернуть себе popup/topmost-стиль при
            // смене слайда. Возвращаем только дочерние биты, не меняя DPI/показ.
            let current_style = unsafe { GetWindowLongW(self.hwnd, GWL_STYLE) };
            let desired_style = (current_style as u32
                | WS_CHILD
                | WS_CLIPCHILDREN
                | WS_CLIPSIBLINGS)
                & !(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX);
            let current_ex = unsafe { GetWindowLongW(self.hwnd, GWL_EXSTYLE) };
            let desired_ex = (current_ex as u32) & !GWL_EXSTYLE_MASK;
            if current_style != desired_style as i32 {
                unsafe {
                    SetWindowLongW(self.hwnd, GWL_STYLE, desired_style as i32);
                }
            }
            if current_ex != desired_ex as i32 {
                unsafe {
                    SetWindowLongW(self.hwnd, GWL_EXSTYLE, desired_ex as i32);
                }
            }
            if rect.w < 1 || rect.h < 1 {
                return Ok(());
            }
            if self.last_rect == Some(rect) {
                return Ok(());
            }
            let host = unsafe {
                SetWindowPos(
                    self.host,
                    0,
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            if host == 0 {
                return Err("не удалось переместить host PowerPoint".into());
            }
            let child = unsafe {
                SetWindowPos(
                    self.hwnd,
                    0,
                    0,
                    0,
                    rect.w,
                    rect.h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            if child == 0 {
                return Err("не удалось изменить размер встроенного PowerPoint".into());
            }
            self.last_rect = Some(rect);
            Ok(())
        }

        pub(crate) fn set_enabled(&mut self, enabled: bool) {
            if self.enabled == enabled || !self.is_alive() {
                return;
            }
            unsafe {
                let _ = EnableWindow(self.hwnd, i32::from(enabled));
            }
            self.enabled = enabled;
        }

        pub(crate) fn prepare_close(&mut self) {
            self.restore_visible_on_detach = false;
            self.set_visible(false);
        }

        pub(crate) fn set_visible(&mut self, visible: bool) {
            if self.visible == visible || self.host == 0 {
                return;
            }
            unsafe {
                let _ = ShowWindow(self.host, if visible { SW_SHOW } else { SW_HIDE });
            }
            self.visible = visible;
        }

        pub(crate) fn is_alive(&self) -> bool {
            if self.hwnd == 0 || self.host == 0 {
                return false;
            }
            unsafe {
                IsWindow(self.hwnd) != 0
                    && IsWindow(self.host) != 0
                    && ancestor_parent(self.hwnd) == self.host
                    && pid_of(self.hwnd) == self.pid
            }
        }

        pub(crate) fn detach(&mut self) -> Result<(), String> {
            if self.hwnd == 0 {
                return Ok(());
            }
            let alive = unsafe { IsWindow(self.hwnd) != 0 };
            if !alive {
                if self.host != 0 {
                    unsafe {
                        let _ = DestroyWindow(self.host);
                    }
                    self.host = 0;
                }
                if EMBEDDED_HWND.load(Ordering::SeqCst) == self.hwnd {
                    EMBEDDED_HWND.store(0, Ordering::SeqCst);
                }
                self.hwnd = 0;
                return Ok(());
            }
            let same_pid = pid_of(self.hwnd) == self.pid;
            let parent_before = ancestor_parent(self.hwnd);
            let owner_before = owner_of(self.hwnd);
            if !same_pid {
                if parent_before == self.host {
                    // Чужой переиспользованный HWND всё ещё внутри нашего host:
                    // не трогаем его и не уничтожаем host.
                    let reason = "detach не выполнен: HWND переиспользован внутри host, host сохранён";
                    crate::jlog!(
                        "[PptHost] DETACH_FAILED hwnd={:#x} host={:#x} gen={} parent={parent_before:#x} reason={reason}",
                        self.hwnd,
                        self.host,
                        self.generation
                    );
                    return Err(reason.into());
                }
                if self.host != 0 {
                    unsafe {
                        let _ = DestroyWindow(self.host);
                    }
                    self.host = 0;
                }
                if EMBEDDED_HWND.load(Ordering::SeqCst) == self.hwnd {
                    EMBEDDED_HWND.store(0, Ordering::SeqCst);
                }
                crate::jlog!(
                    "[PptHost] DETACH hwnd={:#x} gen={} result=reused parent={parent_before:#x}",
                    self.hwnd,
                    self.generation
                );
                self.hwnd = 0;
                return Ok(());
            }
            // GetParent смешивает parent и owner. Для решения «окно ещё внутри
            // host?» используется только GetAncestor(GA_PARENT).
            let hosted = parent_before == self.host;
            let restore_parent = self.original_parent;
            let mut previous = parent_before;
            let mut set_parent_error = 0;
            if hosted && same_pid {
                unsafe {
                    SetLastError(0);
                }
                previous = unsafe { SetParent(self.hwnd, restore_parent) };
                set_parent_error = last_error();
            }
            let actual = ancestor_parent(self.hwnd);
            let actual_owner = owner_of(self.hwnd);
            let getparent = unsafe { GetParent(self.hwnd) };
            let desktop = unsafe { GetDesktopWindow() };
            if actual == self.host {
                let reason = format!(
                    "detach не подтверждён: окно осталось дочерним host; requested={restore_parent:#x}, previous={previous:#x}, error={set_parent_error}, GetParent={:#x}, owner={:#x}",
                    unsafe { GetParent(self.hwnd) },
                    owner_of(self.hwnd)
                );
                crate::jlog!(
                    "[PptHost] DETACH_FAILED hwnd={:#x} host={:#x} gen={} original_parent={:#x} original_owner={:#x} parent={parent_before:#x} previous={previous:#x} error={set_parent_error} reason={reason}",
                    self.hwnd,
                    self.host,
                    self.generation,
                    restore_parent,
                    self.original_owner
                );
                return Err(reason);
            }
            let restore = restore_window_state(
                self.hwnd,
                self.original_style,
                self.original_exstyle,
                self.original_rect,
                self.original_visible && self.restore_visible_on_detach,
                self.original_enabled,
            );
            unsafe {
                if self.original_parent == 0 {
                    let _ = SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, self.original_owner);
                }
            }
            let context_now = window_context(self.hwnd);
            let awareness_now = dpi_awareness(self.pid);
            let expected_parent = parent_restored(restore_parent, actual, unsafe {
                GetDesktopWindow()
            });
            if self.host != 0 {
                unsafe {
                    let _ = DestroyWindow(self.host);
                }
                self.host = 0;
            }
            if EMBEDDED_HWND.load(Ordering::SeqCst) == self.hwnd {
                EMBEDDED_HWND.store(0, Ordering::SeqCst);
            }
            crate::jlog!(
                "[PptHost] DETACH hwnd={:#x} gen={} hwnd_parent={parent_before:#x} requested={restore_parent:#x} actual={actual:#x} getparent={getparent:#x} actual_owner={actual_owner:#x} owner_before={owner_before:#x} original_owner={:#x} desktop={desktop:#x} parent_ok={expected_parent} restore={restore:?} mode={:?} ppt_awareness={awareness_now:?}",
                self.hwnd,
                self.generation,
                self.original_owner,
                self.dpi_mode
            );
            if !expected_parent {
                crate::jlog!(
                    "[PptHost] DETACH_UNEXPECTED_PARENT hwnd={:#x} gen={} requested={restore_parent:#x} actual={actual:#x}",
                    self.hwnd,
                    self.generation
                );
            }
            if let Err(error) = &restore {
                crate::jlog!(
                    "[PptHost] DETACH_PARTIAL hwnd={:#x} gen={} parent_ok={expected_parent} reason={error}",
                    self.hwnd,
                    self.generation
                );
            }
            if let Some(before) = self.ppt_context {
                if context_now != Some(before) {
                    crate::jlog!(
                        "[PptHost] DETACH_PARTIAL hwnd={:#x} gen={} reason=DPI context PowerPoint изменился: {before:#x} -> {context_now:?}",
                        self.hwnd,
                        self.generation
                    );
                }
            }
            self.hwnd = 0;
            // Ошибка восстановления косметических параметров не доказывает,
            // что окно осталось внутри host. Host уже физически свободен.
            Ok(())
        }

        pub(crate) fn parent(&self) -> HWND {
            self.parent
        }

        pub(crate) fn hwnd(&self) -> HWND {
            self.hwnd
        }

        pub(crate) fn generation(&self) -> u64 {
            self.generation
        }
    }

    impl Drop for PptEmbedder {
        fn drop(&mut self) {
            if let Err(error) = self.detach() {
                crate::jlog!("[PptHost] DETACH_FAILED reason={error}");
            }
        }
    }

    /// Встроенный HWND текущего операторского runtime. Нужен закрытию
    /// PowerPoint: `EnumWindows` видит только top-level окна и не находит
    /// дочерний host.
    pub(crate) fn embedded_hwnd() -> HWND {
        EMBEDDED_HWND.load(Ordering::SeqCst)
    }

    pub(crate) fn find_operator_window(pid: u32, title: &str) -> HWND {
        find_window(pid, title)
    }

    pub(crate) fn client_size_of(hwnd: HWND) -> Option<(i32, i32)> {
        client_size(hwnd)
    }
}

#[cfg(windows)]
pub(crate) use win::{
    client_size_of, embedded_hwnd, find_operator_window, PptEmbedder,
};

#[cfg(test)]
mod tests {
    use super::physical_rect;

    #[test]
    fn physical_rect_scales_clips_and_keeps_positive_size() {
        let rect = physical_rect((10.0, 20.0), (300.0, 200.0), 1.5, (640, 480));
        assert_eq!(rect, super::ClientRect { x: 15, y: 30, w: 450, h: 300 });
        let clipped = physical_rect((300.0, 300.0), (500.0, 500.0), 2.0, (500, 400));
        assert_eq!(clipped, super::ClientRect { x: 500, y: 400, w: 0, h: 0 });
        let huge = physical_rect((0.0, 0.0), (1000.0, 1000.0), 1.0, (320, 240));
        assert_eq!(huge, super::ClientRect { x: 0, y: 0, w: 320, h: 240 });
        assert_eq!(
            physical_rect((-10.0, -10.0), (100.0, 100.0), 1.0, (320, 240)),
            super::ClientRect { x: 0, y: 0, w: 90, h: 90 }
        );
    }

    #[test]
    fn invalid_attach_is_rejected_without_touching_a_window() {
        let rect = super::ClientRect { x: 0, y: 0, w: 10, h: 10 };
        assert!(super::PptEmbedder::attach(0, 0, 1, 0, rect).is_err());
        assert!(super::PptEmbedder::attach(0x7fff_ffff, 0xffff_ffff, 1, 0, rect).is_err());
        assert!(!super::is_embedded(0));
        assert!(!super::is_embedded(0x7fff_ffff));
    }

    #[cfg(windows)]
    #[test]
    fn dpi_preflight_accepts_equal_and_mixed_presentator_powerpoint() {
        use super::win::{dpi_plan, DpiAttachMode, DpiFacts};
        let direct = DpiFacts {
            own_process: Some(2),
            ppt_process: Some(2),
            own_window: Some(2),
            ppt_window: Some(2),
            contexts_equal: Some(true),
            mixed_available: false,
        };
        assert_eq!(dpi_plan(direct).unwrap(), DpiAttachMode::Direct);
        let mixed = DpiFacts {
            own_process: Some(2),
            ppt_process: Some(1),
            own_window: Some(2),
            ppt_window: Some(1),
            contexts_equal: Some(false),
            mixed_available: true,
        };
        assert_eq!(dpi_plan(mixed).unwrap(), DpiAttachMode::Mixed);
        let no_api = DpiFacts {
            mixed_available: false,
            ..mixed
        };
        assert!(dpi_plan(no_api).is_err(), "без mixed API встраивание запрещено");
        let reverse = DpiFacts {
            own_process: Some(1),
            ppt_process: Some(2),
            own_window: Some(1),
            ppt_window: Some(2),
            contexts_equal: Some(false),
            mixed_available: true,
        };
        assert!(
            dpi_plan(reverse).is_err(),
            "system host не может содержать per-monitor ребёнка"
        );
        let unknown = DpiFacts {
            own_process: None,
            ppt_process: None,
            own_window: None,
            ppt_window: None,
            contexts_equal: None,
            mixed_available: true,
        };
        assert!(dpi_plan(unknown).is_err());
        let process_equal = DpiFacts {
            own_process: Some(2),
            ppt_process: Some(2),
            own_window: None,
            ppt_window: None,
            contexts_equal: None,
            mixed_available: false,
        };
        assert_eq!(dpi_plan(process_equal).unwrap(), DpiAttachMode::Direct);
        let context_differs = DpiFacts {
            own_process: Some(2),
            ppt_process: Some(1),
            own_window: Some(2),
            ppt_window: Some(1),
            contexts_equal: Some(false),
            mixed_available: false,
        };
        assert!(dpi_plan(context_differs).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn dpi_preflight_allows_system_and_unaware_child_under_per_monitor_host() {
        use super::win::{dpi_plan, DpiAttachMode, DpiFacts};
        for child in [0, 1] {
            let facts = DpiFacts {
                own_process: Some(2),
                ppt_process: Some(child),
                own_window: Some(2),
                ppt_window: Some(child),
                contexts_equal: Some(false),
                mixed_available: true,
            };
            assert_eq!(dpi_plan(facts).unwrap(), DpiAttachMode::Mixed);
        }
    }

    #[cfg(windows)]
    #[test]
    fn detach_accepts_desktop_as_restored_parent_for_top_level_window() {
        let desktop = 0x10010isize;
        assert!(super::win::parent_restored(0, desktop, desktop));
        assert!(super::win::parent_restored(0, 0, desktop));
        assert!(!super::win::parent_restored(0, 0x50764, desktop));
        assert!(super::win::parent_restored(0x1234, 0x1234, desktop));
        assert!(!super::win::parent_restored(0x1234, 0, desktop));
    }

    #[cfg(windows)]
    #[test]
    fn pid_regression_rejects_presentator_pid_as_powerpoint_runtime() {
        assert!(super::win::validate_ppt_pid(0).is_err());
        assert!(
            super::win::validate_ppt_pid(std::process::id()).is_err(),
            "PID Presentator не должен приниматься за PowerPoint"
        );
        assert!(super::win::validate_ppt_pid(std::process::id().saturating_add(1)).is_ok());
    }
}

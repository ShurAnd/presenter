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

    pub(super) fn dpi_compatible(own: Option<i32>, ppt: Option<i32>) -> Result<(), String> {
        match (own, ppt) {
            (Some(0), Some(0))
            | (Some(1), Some(1))
            | (Some(2), Some(2)) => Ok(()),
            (Some(own), Some(ppt)) => Err(format!(
                "несовместимый DPI Awareness: Presentator={own}, PowerPoint={ppt}"
            )),
            (None, _) | (_, None) => Err(
                "не удалось определить DPI Awareness Presentator/PowerPoint".into(),
            ),
        }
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
            if unsafe { IsWindowVisible(hwnd) } == 0 {
                return Err("окно PowerPoint ещё не видимо".into());
            }
            let own_awareness = dpi_awareness(std::process::id());
            let ppt_awareness = dpi_awareness(pid);
            dpi_compatible(own_awareness, ppt_awareness)?;
            let own_dpi = unsafe { GetDpiForWindow(parent) };
            let ppt_dpi = unsafe { GetDpiForWindow(hwnd) };
            if own_dpi == 0 || ppt_dpi == 0 {
                return Err("не удалось определить DPI окон Presentator/PowerPoint".into());
            }
            let original_parent = unsafe { GetParent(hwnd) };
            let original_owner = unsafe { GetWindow(hwnd, GW_OWNER) };
            let original_style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
            let original_exstyle = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) };
            let original_rect = window_rect(hwnd)
                .ok_or_else(|| "не удалось получить геометрию PowerPoint".to_string())?;
            let original_visible = unsafe { IsWindowVisible(hwnd) } != 0;
            let original_enabled = unsafe { IsWindowEnabled(hwnd) } != 0;
            register_class()?;
            let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
            let class_name_wide = wide(HOST_CLASS);
            let empty = wide("");
            let host = unsafe {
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
            };
            if host == 0 {
                return Err("не удалось создать host-окно PowerPoint".into());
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
                unsafe {
                    SetWindowLongW(hwnd, GWL_STYLE, original_style);
                    SetWindowLongW(hwnd, GWL_EXSTYLE, original_exstyle);
                    DestroyWindow(host);
                }
                return Err("не удалось изменить window styles PowerPoint".into());
            }
            let previous_parent = unsafe { SetParent(hwnd, host) };
            let set_parent_error = unsafe { GetLastError() };
            let actual_parent = unsafe { GetParent(hwnd) };
            if actual_parent != host {
                unsafe {
                    let _ = SetParent(hwnd, original_parent);
                    SetWindowLongW(hwnd, GWL_STYLE, original_style);
                    SetWindowLongW(hwnd, GWL_EXSTYLE, original_exstyle);
                    DestroyWindow(host);
                }
                return Err(format!(
                    "SetParent не подтвердил родителя PowerPoint (previous={previous_parent:#x}, error={set_parent_error})"
                ));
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
            EMBEDDED_HWND.store(hwnd, Ordering::SeqCst);
            crate::jlog!(
                "[PptHost] ATTACH hwnd={hwnd:#x} pid={pid} gen={generation} class={class} parent={parent:#x} own_dpi={own_dpi} ppt_dpi={ppt_dpi} own_awareness={own_awareness:?} ppt_awareness={ppt_awareness:?}"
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
                    && GetParent(self.hwnd) == self.host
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
            if !same_pid {
                let parent = unsafe { GetParent(self.hwnd) };
                if parent == self.host {
                    return Err(
                        "detach не выполнен: HWND переиспользован, host сохранён".into(),
                    );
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
                self.hwnd = 0;
                return Err("detach отклонён: HWND принадлежит другому процессу".into());
            }
            let restore_parent = if self.original_parent != 0
                && unsafe { IsWindow(self.original_parent) } != 0
            {
                self.original_parent
            } else {
                0
            };
            unsafe {
                SetLastError(0);
            }
            let previous = unsafe { SetParent(self.hwnd, restore_parent) };
            let error = unsafe { GetLastError() };
            let actual = unsafe { GetParent(self.hwnd) };
            if actual != restore_parent {
                return Err(format!(
                    "detach не подтверждён: parent={actual:#x}, previous={previous:#x}, error={error}"
                ));
            }
            let mut first_error = None;
            unsafe {
                SetWindowLongW(self.hwnd, GWL_STYLE, self.original_style);
                SetWindowLongW(self.hwnd, GWL_EXSTYLE, self.original_exstyle);
                if GetWindowLongW(self.hwnd, GWL_STYLE) != self.original_style
                    || GetWindowLongW(self.hwnd, GWL_EXSTYLE) != self.original_exstyle
                {
                    first_error = Some("не удалось восстановить window styles");
                }
                if self.original_parent == 0 {
                    let _ = SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, self.original_owner);
                }
                if SetWindowPos(
                    self.hwnd,
                    0,
                    self.original_rect.left,
                    self.original_rect.top,
                    (self.original_rect.right - self.original_rect.left).max(1),
                    (self.original_rect.bottom - self.original_rect.top).max(1),
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                ) == 0
                {
                    first_error.get_or_insert("не удалось восстановить геометрию PowerPoint");
                }
                ShowWindow(
                    self.hwnd,
                    if self.original_visible { SW_SHOW } else { SW_HIDE },
                );
                let _ = EnableWindow(self.hwnd, i32::from(self.original_enabled));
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
                "[PptHost] DETACH hwnd={:#x} gen={} restored_parent={:#x}",
                self.hwnd,
                self.generation,
                self.original_parent
            );
            self.hwnd = 0;
            if let Some(error) = first_error {
                Err(error.into())
            } else {
                Ok(())
            }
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
                crate::jlog!("[PptHost] DETACH_FAIL reason={error}");
            }
        }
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
    client_size_of, find_operator_window, PptEmbedder,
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
    fn dpi_preflight_rejects_mismatch_and_unknown_awareness() {
        assert!(super::win::dpi_compatible(Some(1), Some(1)).is_ok());
        assert!(super::win::dpi_compatible(Some(2), Some(2)).is_ok());
        assert!(super::win::dpi_compatible(Some(1), Some(0)).is_err());
        assert!(super::win::dpi_compatible(None, Some(1)).is_err());
        assert!(super::win::dpi_compatible(Some(2), None).is_err());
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

use crate::engines::image::frame::AgentFrame;

fn stage_z_order_update_needed(current_topmost: bool, requested_topmost: bool, lab_present: bool) -> bool {
    current_topmost != requested_topmost || (requested_topmost && lab_present)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NativeStageInput {
    Close,
    Escape,
    DoubleClick,
    Key(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SceneOverlay {
    Clock {
        time: String,
        date: String,
    },
    Timer {
        text: String,
        phase: presentator_core::Phase,
    },
}

#[cfg(windows)]
mod imp {
    use super::{stage_z_order_update_needed, NativeStageInput, SceneOverlay};
    use crate::engines::image::frame::AgentFrame;
    use std::collections::{HashMap, VecDeque};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
        CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
        SelectObject, SetBkMode, SetTextColor, StretchDIBits, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FW_BOLD, HDC, HFONT, PAINTSTRUCT,
        SRCCOPY, TRANSPARENT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetAncestor, GetClassNameW, GetClientRect,
        GetWindowRect, IsIconic, IsWindowVisible, PeekMessageW, RegisterClassW, SetCursor,
        SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage, WindowFromPoint,
        CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, MSG, PM_REMOVE, SW_HIDE, SW_MINIMIZE, SW_RESTORE,
        SW_SHOW, GA_ROOT, GWL_EXSTYLE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_PAINT, WM_SETCURSOR,
        WNDCLASSW,
        WS_EX_TOPMOST, WS_POPUP,
    };

    const CLASS_NAME: &str = "PresentatorAgentNativeStage";

    struct Surface {
        frame_id: u64,
        width: u32,
        height: u32,
        bgra: Vec<u8>,
        cover: bool,
        overlay: Option<SceneOverlay>,
    }

    fn surfaces() -> &'static Mutex<HashMap<isize, Surface>> {
        static SURFACES: OnceLock<Mutex<HashMap<isize, Surface>>> = OnceLock::new();
        SURFACES.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn inputs() -> &'static Mutex<VecDeque<(isize, NativeStageInput)>> {
        static INPUTS: OnceLock<Mutex<VecDeque<(isize, NativeStageInput)>>> = OnceLock::new();
        INPUTS.get_or_init(|| Mutex::new(VecDeque::new()))
    }

    fn push_input(hwnd: HWND, input: NativeStageInput) {
        let mut queue = inputs().lock().unwrap_or_else(|error| error.into_inner());
        if queue.len() >= 64 {
            queue.pop_front();
        }
        queue.push_back((hwnd.0 as isize, input));
    }

    fn painted_frames() -> &'static Mutex<HashMap<isize, u64>> {
        static FRAMES: OnceLock<Mutex<HashMap<isize, u64>>> = OnceLock::new();
        FRAMES.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn close_requested() -> &'static AtomicBool {
        static CLOSE: AtomicBool = AtomicBool::new(false);
        &CLOSE
    }

    pub(crate) struct NativeStage {
        hwnd: HWND,
        source: usize,
        frame_id: u64,
        painted_id: u64,
        queued: Vec<NativeStageInput>,
        visible: bool,
    }

    impl NativeStage {
        pub(crate) fn new() -> Self {
            Self {
                hwnd: HWND(std::ptr::null_mut()),
                source: 0,
                frame_id: 0,
                painted_id: 0,
                queued: Vec::new(),
                visible: false,
            }
        }

        pub(crate) fn hwnd(&self) -> isize {
            self.hwnd.0 as isize
        }

        pub(crate) fn ensure(&mut self) -> Result<(), String> {
            if self.hwnd.0 as isize != 0 {
                return Ok(());
            }
            static REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();
            let registered = REGISTERED.get_or_init(|| {
                let instance =
                    unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
                let class_name = wide(CLASS_NAME);
                let class = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                    lpfnWndProc: Some(wndproc),
                    hInstance: HINSTANCE(instance.0),
                    lpszClassName: windows::core::PCWSTR(class_name.as_ptr()),
                    ..Default::default()
                };
                if unsafe { RegisterClassW(&class) } == 0 {
                    return Err("RegisterClassW(PresentatorAgentNativeStage) failed".into());
                }
                Ok(())
            });
            registered.clone()?;
            let instance = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
            let class_name = wide(CLASS_NAME);
            let title = wide(crate::ppt::STAGE_TITLE);
            self.hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOPMOST,
                    windows::core::PCWSTR(class_name.as_ptr()),
                    windows::core::PCWSTR(title.as_ptr()),
                    WS_POPUP,
                    0,
                    0,
                    1920,
                    1081,
                    None,
                    None,
                    HINSTANCE(instance.0),
                    None,
                )
            }
            .map_err(|error| format!("CreateWindowExW(Agent stage): {error}"))?;
            Ok(())
        }

        pub(crate) fn present(
            &mut self,
            frame: Option<&AgentFrame>,
            cover: bool,
            overlay: Option<SceneOverlay>,
        ) -> Result<bool, String> {
            self.ensure()?;
            let identity = frame.map_or(0, AgentFrame::identity);
            let overlay_changed = surfaces()
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .get(&(self.hwnd.0 as isize))
                .is_some_and(|surface| surface.overlay != overlay || surface.cover != cover);
            let source_changed = identity != self.source || self.frame_id == 0;
            if source_changed || overlay_changed {
                self.source = identity;
                self.frame_id = self.frame_id.wrapping_add(1).max(1);
                painted_frames()
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .remove(&(self.hwnd.0 as isize));
                let mut surfaces = surfaces().lock().unwrap_or_else(|error| error.into_inner());
                if let Some(surface) = surfaces.get_mut(&(self.hwnd.0 as isize)) {
                    surface.frame_id = self.frame_id;
                    surface.cover = cover;
                    surface.overlay = overlay.clone();
                }
                if source_changed {
                    let (width, height, bgra) = frame.map_or((0, 0, Vec::new()), |frame| {
                        let mut bgra = Vec::with_capacity(frame.rgba.len());
                        for pixel in frame.rgba.chunks_exact(4) {
                            bgra.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
                        }
                        (frame.size[0] as u32, frame.size[1] as u32, bgra)
                    });
                    surfaces.insert(
                        self.hwnd.0 as isize,
                        Surface {
                            frame_id: self.frame_id,
                            width,
                            height,
                            bgra,
                            cover,
                            overlay,
                        },
                    );
                }
                unsafe {
                    let _ = InvalidateRect(self.hwnd, None, false);
                }
            }
            if !self.visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                    let after = if presentator_visual_lab::is_active() { -2isize } else { -1isize };
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND(after as *mut _),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                self.visible = true;
                unsafe {
                    let _ = InvalidateRect(self.hwnd, None, false);
                    let _ = UpdateWindow(self.hwnd);
                }
            }
            Ok(self.painted_id == self.frame_id && self.frame_id != 0)
        }

        pub(crate) fn is_painted(&self) -> bool {
            self.visible && self.painted_id == self.frame_id && self.frame_id != 0
        }

        pub(crate) fn has_visibility_evidence(&self) -> bool {
            if !self.is_painted() || self.hwnd.0 as isize == 0 {
                return false;
            }
            unsafe {
                if !IsWindowVisible(self.hwnd).as_bool() || IsIconic(self.hwnd).as_bool() {
                    return false;
                }
                let mut rect = RECT::default();
                if GetWindowRect(self.hwnd, &mut rect).is_err()
                    || rect.right <= rect.left
                    || rect.bottom <= rect.top
                {
                    return false;
                }
                let expected = presentator_visual_lab::Rect {
                    x: rect.left,
                    y: rect.top,
                    width: rect.right - rect.left,
                    height: rect.bottom - rect.top,
                };
                presentator_visual_lab::window::coverage(
                    "agent",
                    "stage",
                    self.hwnd.0 as isize,
                    expected,
                )
                .fully_visible
            }
        }

        pub(crate) fn occluded_by_peer_stage(&self) -> bool {
            if !self.is_painted() || self.hwnd.0 as isize == 0 {
                return false;
            }
            unsafe {
                let mut rect = RECT::default();
                if GetWindowRect(self.hwnd, &mut rect).is_err() {
                    return false;
                }
                let center = POINT {
                    x: rect.left + (rect.right - rect.left) / 2,
                    y: rect.top + (rect.bottom - rect.top) / 2,
                };
                let hit = WindowFromPoint(center);
                let root = GetAncestor(hit, GA_ROOT);
                if root == self.hwnd {
                    return false;
                }
                let mut class = [0u16; 64];
                let length = GetClassNameW(root, &mut class);
                length > 0 && String::from_utf16_lossy(&class[..length as usize]) == CLASS_NAME
            }
        }

        #[cfg(test)]
        pub(crate) fn test_mark_painted_without_window(&mut self) {
            self.visible = true;
            self.frame_id = 1;
            self.painted_id = 1;
        }

        pub(crate) fn focus(&self) {
            if presentator_visual_lab::is_active() {
                return;
            }
            if self.hwnd.0 as isize != 0 {
                unsafe {
                    let _ = SetForegroundWindow(self.hwnd);
                }
            }
        }

        pub(crate) fn set_topmost(&self, on: bool) {
            if self.hwnd.0 as isize == 0 {
                return;
            }
            unsafe {
                let topmost = windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(self.hwnd, GWL_EXSTYLE) & 0x8 != 0;
                if stage_z_order_update_needed(
                    topmost,
                    on,
                    presentator_visual_lab::is_active(),
                ) {
                    let after = HWND((if on { -1isize } else { -2isize }) as *mut _);
                    let _ = SetWindowPos(self.hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }

        pub(crate) fn rect(&self) -> Option<(i32, i32, i32, i32)> {
            if self.hwnd.0 as isize == 0 {
                return None;
            }
            let mut rect = RECT::default();
            unsafe { GetWindowRect(self.hwnd, &mut rect) }.ok()?;
            Some((rect.left, rect.top, rect.right, rect.bottom))
        }

        pub(crate) fn dpi(&self) -> Option<u32> {
            (self.hwnd.0 as isize != 0).then(|| unsafe {
                windows::Win32::UI::HiDpi::GetDpiForWindow(self.hwnd)
            }).filter(|dpi| *dpi != 0)
        }

        pub(crate) fn hide(&mut self) {
            if self.hwnd.0 as isize != 0 && self.visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            self.visible = false;
            self.source = 0;
            self.frame_id = 0;
            self.painted_id = 0;
            painted_frames()
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&(self.hwnd.0 as isize));
            surfaces()
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&(self.hwnd.0 as isize));
        }

        pub(crate) fn pump(&mut self) -> Vec<NativeStageInput> {
            self.queued.clear();
            if close_requested().swap(false, Ordering::SeqCst) {
                self.queued.push(NativeStageInput::Close);
            }
            let mut message = MSG::default();
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            let mut queue = inputs().lock().unwrap_or_else(|error| error.into_inner());
            let mut remaining = VecDeque::new();
            while let Some((hwnd, input)) = queue.pop_front() {
                if hwnd == self.hwnd.0 as isize {
                    if let NativeStageInput::Key(_) = input {
                        self.queued.push(input);
                    } else {
                        self.queued.push(input);
                    }
                } else {
                    remaining.push_back((hwnd, input));
                }
            }
            *queue = remaining;
            drop(queue);
            self.queued.clone()
        }

        pub(crate) fn destroy(&mut self) {
            if self.hwnd.0 as isize != 0 {
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            painted_frames()
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&(self.hwnd.0 as isize));
            surfaces()
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&(self.hwnd.0 as isize));
            self.hwnd = HWND(std::ptr::null_mut());
            self.visible = false;
        }
    }

    impl Drop for NativeStage {
        fn drop(&mut self) {
            self.destroy();
        }
    }

    fn draw_image(hdc: HDC, rect: &RECT, surface: &Surface) -> bool {
        if surface.width == 0 || surface.height == 0 || surface.bgra.is_empty() {
            return true;
        }
        let client_width = (rect.right - rect.left).max(1);
        let client_height = (rect.bottom - rect.top).max(1);
        let source_width = surface.width as i32;
        let source_height = surface.height as i32;
        let scale = if surface.cover {
            (client_width as f64 / source_width as f64)
                .max(client_height as f64 / source_height as f64)
        } else {
            (client_width as f64 / source_width as f64)
                .min(client_height as f64 / source_height as f64)
        };
        let width = ((source_width as f64 * scale).round() as i32).max(1);
        let height = ((source_height as f64 * scale).round() as i32).max(1);
        let x = rect.left + (client_width - width) / 2;
        let y = rect.top + (client_height - height) / 2;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: source_width,
                biHeight: -source_height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            StretchDIBits(
                hdc,
                x,
                y,
                width,
                height,
                0,
                0,
                source_width,
                source_height,
                Some(surface.bgra.as_ptr() as *const _),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            ) > 0
        }
    }

    fn text(hdc: HDC, rect: &mut RECT, value: &str, height: i32, color: COLORREF) {
        let mut wide_value = wide(value);
        let family = wide("Segoe UI");
        unsafe {
            let font: HFONT = CreateFontW(
                height,
                0,
                0,
                0,
                FW_BOLD.0 as i32,
                0,
                0,
                0,
                u32::from(windows::Win32::Graphics::Gdi::DEFAULT_CHARSET.0),
                u32::from(windows::Win32::Graphics::Gdi::OUT_DEFAULT_PRECIS.0),
                u32::from(windows::Win32::Graphics::Gdi::CLIP_DEFAULT_PRECIS.0),
                u32::from(windows::Win32::Graphics::Gdi::CLEARTYPE_QUALITY.0),
                u32::from(windows::Win32::Graphics::Gdi::DEFAULT_PITCH.0),
                windows::core::PCWSTR(family.as_ptr()),
            );
            let old = SelectObject(hdc, font);
            let _ = SetBkMode(hdc, TRANSPARENT);
            let _ = SetTextColor(hdc, color);
            let _ = DrawTextW(
                hdc,
                &mut wide_value,
                rect,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
            );
            let _ = SelectObject(hdc, old);
            let _ = DeleteObject(font);
        }
    }

    fn draw_overlay(hdc: HDC, rect: &RECT, overlay: &SceneOverlay) {
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        match overlay {
            SceneOverlay::Clock { time, date } => {
                let size = (height as f32 * 0.24).min(width as f32 * 0.12).max(24.0) as i32;
                let mut time_rect = RECT {
                    left: rect.left,
                    top: rect.top + height / 2 - size,
                    right: rect.right,
                    bottom: rect.top + height / 2 + size / 3,
                };
                text(hdc, &mut time_rect, time, size, COLORREF(0x00ff_ffff));
                let mut date_rect = RECT {
                    left: rect.left,
                    top: time_rect.bottom + size / 8,
                    right: rect.right,
                    bottom: time_rect.bottom + size,
                };
                text(
                    hdc,
                    &mut date_rect,
                    date,
                    (size / 5).max(18),
                    COLORREF(0x00e6e6e6),
                );
            }
            SceneOverlay::Timer { text: value, phase } => {
                let size = (height as f32 * 0.32).min(width as f32 * 0.13).max(24.0) as i32;
                let mut timer_rect = RECT {
                    left: rect.left,
                    top: rect.top + height / 2 - size / 2,
                    right: rect.right,
                    bottom: rect.top + height / 2 + size / 2,
                };
                let color = match phase {
                    presentator_core::Phase::Normal => COLORREF(0x00ff_ffff),
                    presentator_core::Phase::Warn => COLORREF(0x0007_c1ff),
                    presentator_core::Phase::Over => COLORREF(0x004d_4dff),
                };
                text(hdc, &mut timer_rect, value, size, color);
            }
        }
    }

    extern "system" fn wndproc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            WM_SETCURSOR => {
                // Это окно всегда неинтерактивная демонстрационная поверхность.
                // SetCursor действует только на курсор над этим HWND и не меняет
                // системный ShowCursor counter или интерактивные окна настроек.
                unsafe { SetCursor(None) };
                LRESULT(1)
            }
            WM_CLOSE => {
                push_input(hwnd, NativeStageInput::Close);
                close_requested().store(true, Ordering::SeqCst);
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if lparam.0 & (1 << 30) == 0 {
                    match wparam.0 {
                        0x1b => push_input(hwnd, NativeStageInput::Escape),
                        key => push_input(hwnd, NativeStageInput::Key(key)),
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                push_input(hwnd, NativeStageInput::DoubleClick);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut painted = 0;
                unsafe {
                    let mut paint = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut paint);
                    let mut rect = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rect);
                    let width = rect.right - rect.left;
                    let height = rect.bottom - rect.top;
                    let buffer = if width > 0 && height > 0 {
                        let dc = CreateCompatibleDC(hdc);
                        let bitmap = CreateCompatibleBitmap(hdc, width, height);
                        if dc.0.is_null() || bitmap.0.is_null() {
                            if !bitmap.0.is_null() { let _ = DeleteObject(bitmap); }
                            if !dc.0.is_null() { let _ = DeleteDC(dc); }
                            None
                        } else {
                            let old = SelectObject(dc, bitmap);
                            Some((dc, bitmap, old))
                        }
                    } else {
                        None
                    };
                    let target = buffer.as_ref().map_or(hdc, |(dc, _, _)| *dc);
                    let brush = CreateSolidBrush(COLORREF(0x00c8_6f1f));
                    let _ = FillRect(target, &rect, brush);
                    let _ = DeleteObject(brush);
                    if let Ok(surfaces) = surfaces().lock() {
                        if let Some(surface) = surfaces.get(&(hwnd.0 as isize)) {
                            let image_drawn = draw_image(target, &rect, surface);
                            if let Some(overlay) = &surface.overlay {
                                draw_overlay(target, &rect, overlay);
                            }
                            if image_drawn {
                                painted = surface.frame_id;
                            }
                        }
                    }
                    if let Some((dc, bitmap, old)) = buffer {
                        let _ = BitBlt(hdc, 0, 0, width, height, dc, 0, 0, SRCCOPY);
                        let _ = SelectObject(dc, old);
                        let _ = DeleteObject(bitmap);
                        let _ = DeleteDC(dc);
                    }
                    let _ = EndPaint(hwnd, &paint);
                }
                if painted != 0 {
                    painted_frames()
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .insert(hwnd.0 as isize, painted);
                    push_input(hwnd, NativeStageInput::Key(0));
                }
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        }
    }

    pub(crate) fn take_painted(stage: &mut NativeStage) {
        let frame = painted_frames()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&(stage.hwnd.0 as isize))
            .copied()
            .unwrap_or(0);
        if frame == stage.frame_id && frame != 0 {
            stage.painted_id = frame;
        }
    }

    pub(crate) fn minimize_main(hwnd: isize) {
        if hwnd != 0 {
            unsafe {
                let _ = ShowWindow(HWND(hwnd as *mut _), SW_MINIMIZE);
            }
        }
    }

    pub(crate) fn restore_main(hwnd: isize) {
        if hwnd != 0 {
            unsafe {
                let _ = ShowWindow(HWND(hwnd as *mut _), SW_RESTORE);
                let _ = SetForegroundWindow(HWND(hwnd as *mut _));
            }
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

#[cfg(windows)]
pub(crate) use imp::*;

#[cfg(not(windows))]
pub(crate) struct NativeStage;

#[cfg(not(windows))]
impl NativeStage {
    pub(crate) fn new() -> Self {
        Self
    }
    pub(crate) fn ensure(&mut self) -> Result<(), String> {
        Ok(())
    }
    pub(crate) fn present(
        &mut self,
        _frame: Option<&AgentFrame>,
        _cover: bool,
        _overlay: Option<SceneOverlay>,
    ) -> Result<bool, String> {
        Ok(true)
    }
    pub(crate) fn is_painted(&self) -> bool { true }
    pub(crate) fn has_visibility_evidence(&self) -> bool { false }
    #[cfg(test)]
    pub(crate) fn test_mark_painted_without_window(&mut self) {}
    pub(crate) fn focus(&self) {}
    pub(crate) fn set_topmost(&self, _on: bool) {}
    pub(crate) fn rect(&self) -> Option<(i32, i32, i32, i32)> { None }
    pub(crate) fn dpi(&self) -> Option<u32> { None }
    pub(crate) fn occluded_by_peer_stage(&self) -> bool { false }
    pub(crate) fn hide(&mut self) {}
    pub(crate) fn pump(&mut self) -> Vec<NativeStageInput> {
        Vec::new()
    }
    pub(crate) fn destroy(&mut self) {}
}

#[cfg(not(windows))]
pub(crate) fn take_painted(_stage: &mut NativeStage) {}
#[cfg(not(windows))]
pub(crate) fn minimize_main(_hwnd: isize) {}
#[cfg(not(windows))]
pub(crate) fn restore_main(_hwnd: isize) {}

pub fn native_stage_probe() -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{GetCursor, SendMessageW, SetCursor, WM_SETCURSOR};

        let image = image::load_from_memory(include_bytes!("../../../assets/icon_256.png"))
            .map_err(|error| error.to_string())?
            .to_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        let frame = AgentFrame::from_rgba(size, image.into_raw());
        let mut stage = NativeStage::new();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        let mut painted = false;
        while std::time::Instant::now() < deadline {
            painted = stage.present(Some(&frame), false, None)?;
            let _ = stage.pump();
            take_painted(&mut stage);
            if painted || stage.present(Some(&frame), false, None)? {
                painted = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let hwnd = stage.hwnd();
        let previous_cursor = unsafe { GetCursor() };
        unsafe {
            SendMessageW(
                windows::Win32::Foundation::HWND(hwnd as *mut _),
                WM_SETCURSOR,
                WPARAM(0),
                LPARAM(0),
            )
        };
        let cursor_hidden = unsafe { GetCursor().0.is_null() };
        unsafe { SetCursor(previous_cursor) };
        stage.destroy();
        if !painted {
            return Err("native Agent stage не подтвердил WM_PAINT".into());
        }
        if !cursor_hidden {
            return Err("native Agent stage не скрыл курсор по WM_SETCURSOR".into());
        }
        return Ok(format!(
            "AGENT_STAGE_PROBE OK surface=win32_gdi frame={}x{} wm_paint=confirmed cursor_hidden=true hwnd_released={}",
            size[0], size[1], hwnd
        ));
    }
    #[cfg(not(windows))]
    {
        Err("AGENT_STAGE_PROBE требует Windows".into())
    }
}

#[cfg(test)]
mod visual_lab_zorder_tests {
    use super::stage_z_order_update_needed;

    #[test]
    fn lab_cover_raises_persistent_topmost_stage_without_changing_normal_policy() {
        assert!(!stage_z_order_update_needed(true, true, false));
        assert!(stage_z_order_update_needed(true, true, true));
        assert!(stage_z_order_update_needed(true, false, true));
        assert!(!stage_z_order_update_needed(false, false, true));
        assert!(stage_z_order_update_needed(false, true, false));
        assert!(stage_z_order_update_needed(true, false, false));
    }
}

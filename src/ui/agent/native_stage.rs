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
    use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
        CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect,
        SelectObject, SetBkMode, SetBrushOrgEx, SetStretchBltMode, SetTextColor, StretchDIBits, UpdateWindow,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
        FW_BOLD, HALFTONE, HDC, HFONT, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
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
        x: i32,
        y: i32,
        bgra: Vec<u8>,
        overlay: Option<SceneOverlay>,
    }

    struct PrepareJob {
        frame_id: u64,
        frame: Option<AgentFrame>,
        cover: bool,
        target_size: (i32, i32),
    }

    struct PrepareWorker {
        wake: SyncSender<()>,
        pending: Arc<Mutex<Option<PrepareJob>>>,
        result: Arc<Mutex<Option<(u64, Result<Surface, String>)>>>,
        stop: Arc<AtomicBool>,
        done: Arc<AtomicBool>,
        _join: std::thread::JoinHandle<()>,
    }

    impl PrepareWorker {
        fn spawn() -> Result<Self, String> {
            let (wake, wake_rx) = sync_channel(1);
            let pending = Arc::new(Mutex::new(None::<PrepareJob>));
            let result = Arc::new(Mutex::new(None::<(u64, Result<Surface, String>)>));
            let stop = Arc::new(AtomicBool::new(false));
            let done = Arc::new(AtomicBool::new(false));
            let worker_pending = pending.clone();
            let worker_result = result.clone();
            let worker_stop = stop.clone();
            let worker_done = done.clone();
            let join = std::thread::Builder::new()
                .name("presentator-stage-prepare".into())
                .spawn(move || {
                    while !worker_stop.load(Ordering::SeqCst) {
                        match wake_rx.recv_timeout(Duration::from_millis(100)) {
                            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                        let job = worker_pending.lock().unwrap_or_else(|error| error.into_inner()).take();
                        let Some(job) = job else { continue };
                        if worker_stop.load(Ordering::SeqCst) {
                            break;
                        }
                        let prepared = prepare_surface(
                            job.frame_id,
                            job.frame.as_ref(),
                            job.cover,
                            None,
                            job.target_size,
                        );
                        *worker_result.lock().unwrap_or_else(|error| error.into_inner()) = Some((job.frame_id, prepared));
                    }
                    worker_done.store(true, Ordering::SeqCst);
                })
                .map_err(|error| format!("StageHost prepare worker: {error}"))?;
            Ok(Self { wake, pending, result, stop, done, _join: join })
        }

        fn request(&self, job: PrepareJob) {
            *self.pending.lock().unwrap_or_else(|error| error.into_inner()) = Some(job);
            let _ = self.wake.try_send(());
        }

        fn take_result(&self) -> Option<(u64, Result<Surface, String>)> {
            self.result.lock().unwrap_or_else(|error| error.into_inner()).take()
        }

        fn stop(&self) {
            self.stop.store(true, Ordering::SeqCst);
            let _ = self.wake.try_send(());
        }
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

    fn target_size(rect: (i32, i32, i32, i32)) -> Option<(i32, i32)> {
        (rect.2 > 0 && rect.3 > 0).then_some((rect.2, rect.3))
    }

    fn ltrb_to_xywh(rect: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        (rect.0, rect.1, rect.2 - rect.0, rect.3 - rect.1)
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
        surface_size: (i32, i32),
        target_rect: Option<(i32, i32, i32, i32)>,
        cover: bool,
        prepare: Option<PrepareWorker>,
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
                surface_size: (0, 0),
                target_rect: None,
                cover: true,
                prepare: None,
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

        pub(crate) fn set_target_rect(&mut self, rect: (i32, i32, i32, i32)) {
            self.target_rect = Some(rect);
        }

        fn apply_target_rect(&mut self) {
            let Some(target) = self.target_rect else { return };
            if self.rect().map(ltrb_to_xywh) != Some(target) {
                crate::display::fit_hwnd(self.hwnd(), target, 0);
            }
        }

        fn actual_window_visible(&self) -> bool {
            self.hwnd.0 as isize != 0
                && unsafe { IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() }
        }

        fn prepared_frame_available(&self) -> bool {
            self.frame_id != 0
                && surfaces()
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get(&(self.hwnd.0 as isize))
                    .is_some_and(|surface| surface.frame_id == self.frame_id)
        }

        fn reveal(&mut self) {
            unsafe {
                if IsIconic(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                }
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
        }

        fn show_prepared(&mut self) -> bool {
            if !self.prepared_frame_available()
                || self.actual_window_visible()
                || presentator_visual_lab::viewport().is_some_and(|viewport| !viewport.visible)
            {
                return false;
            }
            self.reveal();
            true
        }

        pub(crate) fn poll_prepare(&mut self, overlay: Option<SceneOverlay>) -> Result<(), String> {
            if let Some((ready_id, prepared)) = self.prepare.as_ref().and_then(PrepareWorker::take_result) {
                if ready_id == self.frame_id {
                    let mut surface = prepared?;
                    surface.overlay = overlay;
                    surfaces()
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .insert(self.hwnd.0 as isize, surface);
                    // Геометрия применяется только вместе с кадром нужного размера.
                    self.apply_target_rect();
                    self.show_prepared();
                    unsafe {
                        let _ = InvalidateRect(self.hwnd, None, false);
                        let _ = UpdateWindow(self.hwnd);
                    }
                    unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }
                        .map_err(|error| format!("DwmFlush(StageHost prepared frame): {error}"))?;
                    presentator_diagnostics::jlog!(
                        "[StageHost] FRAME_GEOMETRY_COMMIT frame={ready_id} rect={:?}",
                        self.target_rect
                    );
                }
            }
            Ok(())
        }

        pub(crate) fn present(
            &mut self,
            frame: Option<&AgentFrame>,
            cover: bool,
            overlay: Option<SceneOverlay>,
        ) -> Result<bool, String> {
            self.ensure()?;
            let mut client = RECT::default();
            unsafe { GetClientRect(self.hwnd, &mut client) }
                .map_err(|error| format!("GetClientRect(Agent stage): {error}"))?;
            let target_size = self
                .target_rect
                .and_then(target_size)
                .unwrap_or((client.right - client.left, client.bottom - client.top));
            self.poll_prepare(overlay.clone())?;
            let identity = frame.map_or(0, AgentFrame::identity);
            let overlay_changed = surfaces()
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .get(&(self.hwnd.0 as isize))
                .is_some_and(|surface| surface.overlay != overlay);
            let source_changed = identity != self.source || self.frame_id == 0;
            let geometry_changed = target_size.0 > 0 && target_size.1 > 0 && target_size != self.surface_size;
            let cover_changed = cover != self.cover;
            if source_changed || geometry_changed || cover_changed {
                self.source = identity;
                self.cover = cover;
                self.surface_size = target_size;
                self.frame_id = self.frame_id.wrapping_add(1).max(1);
                painted_frames()
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .remove(&(self.hwnd.0 as isize));
                if self.prepare.is_none() {
                    self.prepare = Some(PrepareWorker::spawn()?);
                }
                self.prepare.as_ref().expect("prepare worker").request(PrepareJob {
                    frame_id: self.frame_id,
                    frame: frame.cloned(),
                    cover,
                    target_size,
                });
            } else if overlay_changed {
                if let Some(surface) = surfaces()
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get_mut(&(self.hwnd.0 as isize))
                {
                    surface.overlay = overlay.clone();
                }
                unsafe {
                    let _ = InvalidateRect(self.hwnd, None, false);
                }
            }
            if !geometry_changed {
                self.apply_target_rect();
            }
            if self.show_prepared() {
                unsafe {
                    let _ = InvalidateRect(self.hwnd, None, false);
                    let _ = UpdateWindow(self.hwnd);
                }
                unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }
                    .map_err(|error| format!("DwmFlush(StageHost reveal): {error}"))?;
            }
            Ok(self.requested_painted())
        }

        pub(crate) fn is_painted(&self) -> bool {
            self.visible
                && self.painted_id != 0
                && surfaces()
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .get(&(self.hwnd.0 as isize))
                    .is_some_and(|surface| surface.frame_id == self.painted_id)
        }

        pub(crate) fn requested_painted(&self) -> bool {
            self.is_painted() && self.painted_id == self.frame_id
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
            surfaces().lock().unwrap_or_else(|error| error.into_inner()).insert(0, Surface {
                frame_id: 1,
                width: 1,
                height: 1,
                x: 0,
                y: 0,
                bgra: vec![0, 0, 0, 255],
                overlay: None,
            });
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
            self.painted_id = 0;
            self.surface_size = (0, 0);
            self.target_rect = None;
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
            if let Some(prepare) = &self.prepare {
                prepare.stop();
            }
            self.hwnd = HWND(std::ptr::null_mut());
            self.visible = false;
            self.target_rect = None;
        }
    }

    impl Drop for NativeStage {
        fn drop(&mut self) {
            self.destroy();
        }
    }

    impl NativeStage {
        pub(crate) fn workers_done(&self) -> bool {
            self.prepare.as_ref().is_none_or(|worker| {
                worker.done.load(Ordering::SeqCst) || worker._join.is_finished()
            })
        }

        pub(crate) fn wait_workers(&self, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            while !self.workers_done() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            self.workers_done()
        }
    }

    fn prepare_surface(
        frame_id: u64,
        frame: Option<&AgentFrame>,
        cover: bool,
        overlay: Option<SceneOverlay>,
        target_size: (i32, i32),
    ) -> Result<Surface, String> {
        let empty = || Surface {
            frame_id,
            width: 0,
            height: 0,
            x: 0,
            y: 0,
            bgra: Vec::new(),
            overlay: overlay.clone(),
        };
        let Some(frame) = frame else { return Ok(empty()) };
        if target_size.0 <= 0 || target_size.1 <= 0 {
            return Ok(empty());
        }
        let source_width = u32::try_from(frame.size[0]).map_err(|_| "ширина кадра превышает u32".to_string())?;
        let source_height = u32::try_from(frame.size[1]).map_err(|_| "высота кадра превышает u32".to_string())?;
        if source_width == 0 || source_height == 0 {
            return Err("кадр имеет нулевой размер".into());
        }
        let expected = source_width as usize * source_height as usize * 4;
        if frame.rgba.len() != expected {
            return Err(format!("RGBA stride/размер не совпадает: {} != {expected}", frame.rgba.len()));
        }
        let mut rgba = frame.rgba.as_ref().clone();
        for pixel in rgba.chunks_exact_mut(4) {
            let alpha = pixel[3] as u16;
            for channel in &mut pixel[..3] {
                *channel = ((*channel as u16 * alpha + 127) / 255) as u8;
            }
        }
        let source = image::RgbaImage::from_raw(source_width, source_height, rgba)
            .ok_or_else(|| "не удалось создать RGBA buffer".to_string())?;
        let client_width = target_size.0 as u32;
        let client_height = target_size.1 as u32;
        let (scaled, x, y) = if cover {
            let target_aspect = client_width as f64 / client_height as f64;
            let source_aspect = source_width as f64 / source_height as f64;
            let (crop_x, crop_y, crop_width, crop_height) = if source_aspect > target_aspect {
                let width = ((source_height as f64 * target_aspect).round() as u32).clamp(1, source_width);
                ((source_width - width) / 2, 0, width, source_height)
            } else {
                let height = ((source_width as f64 / target_aspect).round() as u32).clamp(1, source_height);
                (0, (source_height - height) / 2, source_width, height)
            };
            let cropped = image::imageops::crop_imm(&source, crop_x, crop_y, crop_width, crop_height).to_image();
            let scaled = if (crop_width, crop_height) == (client_width, client_height) {
                cropped
            } else {
                image::imageops::resize(&cropped, client_width, client_height, image::imageops::FilterType::Lanczos3)
            };
            (scaled, 0, 0)
        } else {
            let scale = (client_width as f64 / source_width as f64)
                .min(client_height as f64 / source_height as f64);
            let width = ((source_width as f64 * scale).round() as u32).max(1);
            let height = ((source_height as f64 * scale).round() as u32).max(1);
            let scaled = if (width, height) == (source_width, source_height) {
                source
            } else {
                image::imageops::resize(&source, width, height, image::imageops::FilterType::Lanczos3)
            };
            let x = (target_size.0 - width as i32) / 2;
            let y = (target_size.1 - height as i32) / 2;
            (scaled, x, y)
        };
        let width = scaled.width();
        let height = scaled.height();
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        const BACKGROUND: [u32; 3] = [31, 111, 200];
        for pixel in scaled.pixels() {
            let alpha = pixel[3] as u32;
            let mut rgb = [0u8; 3];
            for index in 0..3 {
                let value = pixel[index] as u32 + (BACKGROUND[index] * (255 - alpha) + 127) / 255;
                rgb[index] = value.min(255) as u8;
            }
            bgra.extend_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
        Ok(Surface {
            frame_id,
            width,
            height,
            x,
            y,
            bgra,
            overlay,
        })
    }

    fn draw_image(hdc: HDC, rect: &RECT, surface: &Surface) -> bool {
        if surface.width == 0 || surface.height == 0 || surface.bgra.is_empty() {
            return true;
        }
        let source_width = surface.width as i32;
        let source_height = surface.height as i32;
        let x = rect.left + surface.x;
        let y = rect.top + surface.y;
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
            let _ = SetStretchBltMode(hdc, HALFTONE);
            let _ = SetBrushOrgEx(hdc, x, y, None);
            StretchDIBits(
                hdc,
                x,
                y,
                source_width,
                source_height,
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
        if frame != 0 {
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

    #[cfg(test)]
    mod rendering_tests {
        use super::*;

        #[test]
        fn frame_target_preserves_physical_xywh_and_nonzero_origin() {
            assert_eq!(target_size((960, 60, 960, 478)), Some((960, 478)));
            assert_eq!(target_size((0, 60, 1920, 980)), Some((1920, 980)));
            assert_eq!(target_size((960, 60, 0, 478)), None);
            assert_eq!(ltrb_to_xywh((0, 60, 1920, 1040)), (0, 60, 1920, 980));
            assert_eq!(ltrb_to_xywh((960, 60, 1920, 538)), (960, 60, 960, 478));
        }

        #[test]
        fn bgra_stride_orientation_and_channels_are_preserved_at_one_to_one() {
            let frame = AgentFrame::from_rgba([2, 2], vec![
                255, 0, 0, 255, 0, 255, 0, 255,
                0, 0, 255, 255, 255, 255, 255, 255,
            ]);
            let surface = prepare_surface(1, Some(&frame), false, None, (2, 2)).unwrap();
            assert_eq!((surface.width, surface.height, surface.x, surface.y), (2, 2, 0, 0));
            assert_eq!(surface.bgra, vec![
                0, 0, 255, 255, 0, 255, 0, 255,
                255, 0, 0, 255, 255, 255, 255, 255,
            ]);
        }

        #[test]
        fn fit_preserves_aspect_and_centers_letterboxed_content() {
            let frame = AgentFrame::from_rgba([1920, 1080], vec![255; 1920 * 1080 * 4]);
            let surface = prepare_surface(1, Some(&frame), false, None, (960, 478)).unwrap();
            assert_eq!((surface.width, surface.height), (850, 478));
            assert_eq!((surface.x, surface.y), (55, 0));
            assert_eq!(surface.bgra.len(), 850 * 478 * 4);
        }

        #[test]
        fn cover_crops_before_resize_to_bound_output_memory() {
            let frame = AgentFrame::from_rgba([1080, 1920], vec![255; 1080 * 1920 * 4]);
            let surface = prepare_surface(1, Some(&frame), true, None, (1920, 1080)).unwrap();
            assert_eq!((surface.width, surface.height, surface.x, surface.y), (1920, 1080, 0, 0));
            assert_eq!(surface.bgra.len(), 1920 * 1080 * 4);
        }

        #[test]
        fn translucent_pixels_are_composited_without_double_premultiplication() {
            let frame = AgentFrame::from_rgba([1, 1], vec![200, 100, 50, 128]);
            let surface = prepare_surface(1, Some(&frame), false, None, (1, 1)).unwrap();
            assert_eq!(surface.bgra, vec![125, 105, 115, 255]);
        }

        #[test]
        fn invalid_rgba_length_is_rejected_before_gdi() {
            let frame = AgentFrame::from_rgba([2, 2], vec![0; 15]);
            assert!(prepare_surface(1, Some(&frame), false, None, (2, 2)).is_err());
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
    pub(crate) fn poll_prepare(&mut self, _overlay: Option<SceneOverlay>) -> Result<(), String> {
        Ok(())
    }
    pub(crate) fn set_target_rect(&mut self, _rect: (i32, i32, i32, i32)) {}
    pub(crate) fn present(
        &mut self,
        _frame: Option<&AgentFrame>,
        _cover: bool,
        _overlay: Option<SceneOverlay>,
    ) -> Result<bool, String> {
        Ok(true)
    }
    pub(crate) fn is_painted(&self) -> bool { true }
    pub(crate) fn requested_painted(&self) -> bool { true }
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
    pub(crate) fn workers_done(&self) -> bool { true }
    pub(crate) fn wait_workers(&self, _timeout: Duration) -> bool { true }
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

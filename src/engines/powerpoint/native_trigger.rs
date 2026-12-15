#![cfg(windows)]

use super::com::{self, Disp};
use presentator_core::interactive::{InteractiveTrigger, MediaIdentity, TriggerVisibility};
use crate::fleet::protocol::MediaControl;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug)]
pub struct NativeTriggerOutcome {
    pub attempted: bool,
    pub visual_change: bool,
    pub result: Result<(), String>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Rect {
    fn width(self) -> i32 {
        self.right - self.left
    }

    fn height(self) -> i32 {
        self.bottom - self.top
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[link(name = "user32")]
extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowRect(hwnd: isize, rect: *mut i32) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetAncestor(hwnd: isize, flags: u32) -> isize;
    fn SetCursorPos(x: i32, y: i32) -> i32;
    fn GetCursorPos(point: *mut Point) -> i32;
    fn WindowFromPoint(point: Point) -> isize;
    fn GetDpiForWindow(hwnd: isize) -> u32;
    fn GetDpiForSystem() -> u32;
    fn mouse_event(flags: u32, dx: u32, dy: u32, data: u32, extra: usize);
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, dc: isize) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn CreateCompatibleBitmap(dc: isize, width: i32, height: i32) -> isize;
    fn SelectObject(dc: isize, object: isize) -> isize;
    fn DeleteObject(object: isize) -> i32;
    fn DeleteDC(dc: isize) -> i32;
    fn BitBlt(
        destination: isize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        source: isize,
        source_x: i32,
        source_y: i32,
        operation: u32,
    ) -> i32;
    fn GetDIBits(
        dc: isize,
        bitmap: isize,
        start: u32,
        lines: u32,
        bits: *mut core::ffi::c_void,
        info: *mut BitmapInfo,
        usage: u32,
    ) -> i32;
}

struct Frame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

struct PointerGuard {
    view: Disp,
    previous: i64,
}

impl Drop for PointerGuard {
    fn drop(&mut self) {
        if let Err(error) = self.view.put("PointerType", com::i(self.previous as i32)) {
            crate::jlog!("[PptRuntime] PPT_TRIGGER_POINTER_RESTORE_FAILED error={}", error.message());
        }
    }
}

fn shape_by_id(slide: &Disp, shape_id: u32) -> Result<Disp, String> {
    let shapes = slide.obj("Shapes").map_err(|error| error.message())?;
    let count = shapes.int("Count").map_err(|error| error.message())?;
    let mut found = None;
    for index in 1..=count {
        let shape = shapes
            .obj_at("Item", &[com::i(index as i32)])
            .map_err(|error| error.message())?;
        if shape.int("Id").ok() == Some(i64::from(shape_id)) {
            if found.is_some() {
                return Err(format!("Shape.Id={shape_id} неоднозначен на текущем слайде"));
            }
            found = Some(shape);
        }
    }
    found.ok_or_else(|| format!("Shape.Id={shape_id} отсутствует на текущем слайде"))
}

fn verify_interactive_sequence(slide: &Disp, trigger: &InteractiveTrigger) -> Result<(), String> {
    if trigger.id.group_index != 0 || trigger.source_initially_hidden {
        return Err("Native executor поддерживает только первоначально видимый source и начальную trigger group".into());
    }
    if trigger.effects.is_empty() {
        return Err("Native trigger не содержит visual effects".into());
    }
    let mut targets = BTreeSet::new();
    for effect in &trigger.effects {
        let supported = effect.preset_id == Some(1)
            && match effect.visibility {
                TriggerVisibility::Reveal => effect.preset_class == "entr",
                TriggerVisibility::Hide => effect.preset_class == "exit",
                TriggerVisibility::Unknown => false,
            };
        if !supported || !targets.insert(effect.target_shape_id) {
            return Err("Native executor поддерживает только однозначные Appear reveal/hide targets".into());
        }
    }
    let sequences = slide
        .obj("TimeLine")
        .and_then(|timeline| timeline.obj("InteractiveSequences"))
        .map_err(|error| error.message())?;
    let count = sequences.int("Count").map_err(|error| error.message())?;
    let mut matching = 0usize;
    for index in 1..=count {
        let sequence = sequences
            .obj_at("Item", &[com::i(index as i32)])
            .map_err(|error| error.message())?;
        if sequence.int("Count").unwrap_or(0) < 1 {
            continue;
        }
        let source = sequence
            .obj_at("Item", &[com::i(1)])
            .and_then(|effect| effect.obj("Timing"))
            .and_then(|timing| timing.obj("TriggerShape"));
        if let Ok(source) = source {
            if source.int("Id").ok() == Some(i64::from(trigger.id.shape_id)) {
                matching += 1;
            }
        }
    }
    if matching != 1 {
        return Err(format!(
            "TriggerShape.Id={} неоднозначен в PowerPoint InteractiveSequences: matches={matching}",
            trigger.id.shape_id
        ));
    }
    Ok(())
}

fn window_geometry(win: &Disp, pres: &Disp, pid: u32, hwnd: isize) -> Result<(isize, Rect, Rect), String> {
    let mut actual_pid = 0u32;
    let mut raw_window = [0i32; 4];
    unsafe {
        if hwnd == 0
            || GetWindowThreadProcessId(hwnd, &mut actual_pid) == 0
            || actual_pid != pid
            || GetWindowRect(hwnd, raw_window.as_mut_ptr()) == 0
        {
            return Err(format!("Slideshow HWND={hwnd:#x} не принадлежит управляемому PowerPoint PID={pid}"));
        }
    }
    let window = Rect {
        left: raw_window[0],
        top: raw_window[1],
        right: raw_window[2],
        bottom: raw_window[3],
    };
    if window.width() <= 0 || window.height() <= 0 {
        return Err("Slideshow имеет пустую геометрию".into());
    }
    let view = win.obj("View").map_err(|error| error.message())?;
    let zoom = view.int("Zoom").map_err(|error| error.message())? as f64 / 100.0;
    let show_width = win.num("Width").map_err(|error| error.message())?;
    let show_height = win.num("Height").map_err(|error| error.message())?;
    let page = pres.obj("PageSetup").map_err(|error| error.message())?;
    let slide_width_pt = page.num("SlideWidth").map_err(|error| error.message())?;
    let slide_height_pt = page.num("SlideHeight").map_err(|error| error.message())?;
    if zoom <= 0.0 || show_width <= 0.0 || show_height <= 0.0 || slide_width_pt <= 0.0 || slide_height_pt <= 0.0 {
        return Err("PowerPoint вернул некорректные Slide/Show/Zoom dimensions".into());
    }
    let scale_x = f64::from(window.width()) / show_width;
    let scale_y = f64::from(window.height()) / show_height;
    let slide_width = slide_width_pt * zoom * scale_x;
    let slide_height = slide_height_pt * zoom * scale_y;
    let slide_left = f64::from(window.left) + (show_width - slide_width_pt * zoom) / 2.0 * scale_x;
    let slide_top = f64::from(window.top) + (show_height - slide_height_pt * zoom) / 2.0 * scale_y;
    let slide = Rect {
        left: slide_left.round() as i32,
        top: slide_top.round() as i32,
        right: (slide_left + slide_width).round() as i32,
        bottom: (slide_top + slide_height).round() as i32,
    };
    crate::jlog!(
        "[PptRuntime] PPT_TRIGGER_GEOMETRY hwnd={hwnd:#x} pid={pid} window={},{},{},{} slide={},{},{},{} show={show_width}x{show_height} slide_pt={slide_width_pt}x{slide_height_pt} zoom={zoom} window_dpi={} system_dpi={}",
        window.left,
        window.top,
        window.right,
        window.bottom,
        slide.left,
        slide.top,
        slide.right,
        slide.bottom,
        unsafe { GetDpiForWindow(hwnd) },
        unsafe { GetDpiForSystem() }
    );
    Ok((hwnd, window, slide))
}

fn shape_point(shape: &Disp, slide: Rect, slide_size: (f64, f64)) -> Result<Point, String> {
    let left = shape.num("Left").map_err(|error| error.message())?;
    let top = shape.num("Top").map_err(|error| error.message())?;
    let width = shape.num("Width").map_err(|error| error.message())?;
    let height = shape.num("Height").map_err(|error| error.message())?;
    if width <= 0.0 || height <= 0.0 || left < 0.0 || top < 0.0 || left + width > slide_size.0 || top + height > slide_size.1 {
        return Err("Trigger source выходит за границы слайда или имеет пустую геометрию".into());
    }
    Ok(Point {
        x: (f64::from(slide.left) + (left + width / 2.0) * f64::from(slide.width()) / slide_size.0).round() as i32,
        y: (f64::from(slide.top) + (top + height / 2.0) * f64::from(slide.height()) / slide_size.1).round() as i32,
    })
}

fn shape_rect(shape: &Disp, slide: Rect, slide_size: (f64, f64)) -> Result<Rect, String> {
    let left = shape.num("Left").map_err(|error| error.message())?;
    let top = shape.num("Top").map_err(|error| error.message())?;
    let width = shape.num("Width").map_err(|error| error.message())?;
    let height = shape.num("Height").map_err(|error| error.message())?;
    if width <= 0.0 || height <= 0.0 || left < 0.0 || top < 0.0 || left + width > slide_size.0 || top + height > slide_size.1 {
        return Err("Trigger target выходит за границы слайда или имеет пустую геометрию".into());
    }
    Ok(Rect {
        left: (f64::from(slide.left) + left * f64::from(slide.width()) / slide_size.0).round() as i32,
        top: (f64::from(slide.top) + top * f64::from(slide.height()) / slide_size.1).round() as i32,
        right: (f64::from(slide.left) + (left + width) * f64::from(slide.width()) / slide_size.0).round() as i32,
        bottom: (f64::from(slide.top) + (top + height) * f64::from(slide.height()) / slide_size.1).round() as i32,
    })
}

fn capture(rect: Rect, output: Option<&Path>) -> Result<Frame, String> {
    if rect.width() <= 0 || rect.height() <= 0 {
        return Err("Нельзя захватить пустой Native trigger frame".into());
    }
    let width = rect.width();
    let height = rect.height();
    let byte_len = usize::try_from(width)
        .ok()
        .and_then(|width| usize::try_from(height).ok().and_then(|height| width.checked_mul(height)))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "Native trigger frame превышает лимит памяти".to_string())?;
    if byte_len > 256 * 1024 * 1024 {
        return Err("Native trigger frame превышает 256 MiB".into());
    }
    let mut bgra = vec![0u8; byte_len];
    unsafe {
        let screen = GetDC(0);
        if screen == 0 {
            return Err("GetDC для Native trigger не выполнен".into());
        }
        let dc = CreateCompatibleDC(screen);
        if dc == 0 {
            ReleaseDC(0, screen);
            return Err("CreateCompatibleDC для Native trigger не выполнен".into());
        }
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        if bitmap == 0 {
            DeleteDC(dc);
            ReleaseDC(0, screen);
            return Err("CreateCompatibleBitmap для Native trigger не выполнен".into());
        }
        let previous = SelectObject(dc, bitmap);
        let result = (|| {
            const SRCCOPY: u32 = 0x00CC0020;
            if previous == 0 || BitBlt(dc, 0, 0, width, height, screen, rect.left, rect.top, SRCCOPY) == 0 {
                return Err("BitBlt для Native trigger не выполнен".to_string());
            }
            let mut info: BitmapInfo = std::mem::zeroed();
            info.header.size = std::mem::size_of::<BitmapInfoHeader>() as u32;
            info.header.width = width;
            info.header.height = -height;
            info.header.planes = 1;
            info.header.bit_count = 32;
            if GetDIBits(
                dc,
                bitmap,
                0,
                height as u32,
                bgra.as_mut_ptr().cast(),
                &mut info,
                0,
            ) != height
            {
                return Err("GetDIBits для Native trigger не выполнен".to_string());
            }
            Ok(())
        })();
        SelectObject(dc, previous);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(0, screen);
        result?;
    }
    let mut rgba = bgra;
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let frame = Frame {
        width: width as u32,
        height: height as u32,
        rgba,
    };
    if let Some(path) = output {
        let image = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())
            .ok_or_else(|| "Не удалось создать Native trigger RGBA frame".to_string())?;
        image
            .save(path)
            .map_err(|error| format!("Не удалось сохранить Native trigger screenshot: {error}"))?;
    }
    Ok(frame)
}

fn visual_change_ratio(before: &Frame, after: &Frame, rect: Rect, window: Rect) -> Result<f64, String> {
    if before.width != after.width || before.height != after.height || before.rgba.len() != after.rgba.len() {
        return Err("Before/after Native trigger frames имеют разные размеры".into());
    }
    if rect.left < window.left || rect.top < window.top || rect.right > window.right || rect.bottom > window.bottom {
        return Err("Trigger target выходит за границы captured slideshow".into());
    }
    let inset_x = rect.width() / 4;
    let inset_y = rect.height() / 4;
    let left = (rect.left + inset_x - window.left).max(0) as u32;
    let top = (rect.top + inset_y - window.top).max(0) as u32;
    let right = (rect.right - inset_x - window.left).max(0) as u32;
    let bottom = (rect.bottom - inset_y - window.top).max(0) as u32;
    if left >= right || top >= bottom || right > before.width || bottom > before.height {
        return Err("Trigger target не виден целиком в управляемом slideshow".into());
    }
    let step = ((((right - left) as u64 * (bottom - top) as u64) as f64 / 4096.0).sqrt().ceil() as u32).max(1);
    let mut samples = 0u32;
    let mut changed = 0u32;
    for y in (top..bottom).step_by(step as usize) {
        for x in (left..right).step_by(step as usize) {
            let offset = ((y * before.width + x) * 4) as usize;
            let difference = (0..3)
                .map(|channel| before.rgba[offset + channel].abs_diff(after.rgba[offset + channel]))
                .max()
                .unwrap_or(0);
            samples += 1;
            if difference > 24 {
                changed += 1;
            }
        }
    }
    if samples == 0 {
        return Err("Trigger target не содержит visual samples".into());
    }
    Ok(f64::from(changed) / f64::from(samples))
}

#[derive(Debug)]
pub struct NativeMediaOutcome {
    pub attempted: bool,
    pub playing: bool,
    pub result: Result<(), String>,
}

pub fn execute_media(
    win: &Disp,
    pres: &Disp,
    document_sha256: Option<&str>,
    powerpoint_pid: u32,
    managed_hwnd: isize,
    media: &MediaIdentity,
    control: MediaControl,
) -> NativeMediaOutcome {
    let mut attempted = false;
    let result = (|| {
        if !matches!(control, MediaControl::Play | MediaControl::Resume | MediaControl::Restart) {
            return Err("Native media click используется только для Play/Resume/Restart".into());
        }
        if !media.is_valid()
            || document_sha256.is_none_or(|sha| !sha.eq_ignore_ascii_case(&media.presentation_sha256))
        {
            return Err("MediaIdentity не совпадает с SHA-256 управляемого документа".to_string());
        }
        let view = win.obj("View").map_err(|error| error.message())?;
        let slide = view.obj("Slide").map_err(|error| error.message())?;
        let actual_slide = view.int("CurrentShowPosition").map_err(|error| error.message())?;
        let slide_id = slide.int("SlideId").map_err(|error| error.message())?;
        if actual_slide != i64::from(media.slide_number) || slide_id != i64::from(media.slide_id) {
            return Err("MediaIdentity не совпадает с текущим PowerPoint slide/slide_id".to_string());
        }
        let initial_click = view.int("GetClickIndex").map_err(|error| error.message())?;
        let initial_count = view.int("GetClickCount").map_err(|error| error.message())?;
        let source = shape_by_id(&slide, media.shape_id)?;
        if source.int("Visible").map_err(|error| error.message())? != -1 {
            return Err("Media source скрыт в PowerPoint".to_string());
        }
        let (hwnd, window, slide_rect) = window_geometry(win, pres, powerpoint_pid, managed_hwnd)?;
        let page = pres.obj("PageSetup").map_err(|error| error.message())?;
        let slide_size = (
            page.num("SlideWidth").map_err(|error| error.message())?,
            page.num("SlideHeight").map_err(|error| error.message())?,
        );
        let point = shape_point(&source, slide_rect, slide_size)?;
        if point.x < window.left || point.x >= window.right || point.y < window.top || point.y >= window.bottom {
            return Err("Media center находится вне видимого managed slideshow".to_string());
        }
        let previous_pointer = view.int("PointerType").map_err(|error| error.message())?;
        let _pointer_guard = if previous_pointer == 3 {
            view.put("PointerType", com::i(4)).map_err(|error| error.message())?;
            let actual = view.int("PointerType").map_err(|error| error.message())?;
            if actual != 4 {
                return Err(format!("PowerPoint PointerType не включён перед Native media click: actual={actual}"));
            }
            crate::jlog!("[PptRuntime] PPT_MEDIA_POINTER previous=3 actual=4 visible=true");
            Some(PointerGuard {
                view: view.clone(),
                previous: previous_pointer,
            })
        } else {
            None
        };
        if !matches!(previous_pointer, 1 | 3 | 4) {
            return Err(format!("Native media click не поддерживает PowerPoint PointerType={previous_pointer}"));
        }
        let mut foreground_ready = false;
        for _ in 0..10 {
            unsafe { super::activate_existing_window(hwnd) };
            if unsafe { GetForegroundWindow() } == hwnd {
                foreground_ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if !foreground_ready {
            return Err(format!("Managed slideshow HWND={hwnd:#x} не получил foreground"));
        }
        if unsafe { GetForegroundWindow() } != hwnd || unsafe { SetCursorPos(point.x, point.y) } == 0 {
            return Err("Не удалось подготовить foreground/cursor для Native media click".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
        let mut cursor = Point { x: 0, y: 0 };
        let (hit, hit_pid) = unsafe {
            if GetCursorPos(&mut cursor) == 0 {
                return Err("GetCursorPos перед Native media click не выполнен".to_string());
            }
            let hit = WindowFromPoint(cursor);
            let mut hit_pid = 0u32;
            GetWindowThreadProcessId(hit, &mut hit_pid);
            (hit, hit_pid)
        };
        let hit_root = unsafe { GetAncestor(hit, 2) };
        if cursor.x != point.x
            || cursor.y != point.y
            || hit == 0
            || hit_pid != powerpoint_pid
            || (hit != hwnd && hit_root != hwnd)
            || unsafe { GetForegroundWindow() } != hwnd
        {
            return Err(format!(
                "Native media hit-test отклонён: point={},{} cursor={},{} hwnd={hwnd:#x} hit={hit:#x} hit_root={hit_root:#x} pid={hit_pid} expected_pid={powerpoint_pid}",
                point.x, point.y, cursor.x, cursor.y
            ));
        }
        crate::jlog!(
            "[PptRuntime] PPT_MEDIA_INPUT shape={} point={},{} hwnd={hwnd:#x} hit={hit:#x} pid={powerpoint_pid} route=set_cursor_100ms_down_80ms_up",
            media.shape_id,
            point.x,
            point.y
        );
        attempted = true;
        unsafe {
            mouse_event(0x02, 0, 0, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(80));
        unsafe {
            mouse_event(0x04, 0, 0, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(500));
        let after_slide = view.int("CurrentShowPosition").map_err(|error| error.message())?;
        let after_click = view.int("GetClickIndex").map_err(|error| error.message())?;
        let after_count = view.int("GetClickCount").map_err(|error| error.message())?;
        if after_slide != actual_slide || after_click != initial_click || after_count != initial_count {
            return Err(format!(
                "Native media click вызвал unexpected navigation: slide={after_slide}/{actual_slide} click={after_click}/{initial_click} count={after_count}/{initial_count}; повторный click запрещён"
            ));
        }
        let player = view.obj_at("Player", &[com::i(media.shape_id as i32)]).map_err(|error| error.message())?;
        let mut actual = None;
        let mut position = None;
        let mut attempts = 0u32;
        while attempts < 40 {
            attempts += 1;
            actual = player.int("State").ok();
            position = player.num("CurrentPosition").ok();
            if actual == Some(0) && position.is_some_and(|position| position >= 1000.0) {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        crate::jlog!(
            "[PptRuntime] PPT_MEDIA_CLICK_STATE shape={} actual={actual:?} position={position:?} attempts={attempts}",
            media.shape_id
        );
        if actual != Some(0) || position.is_none_or(|position| position < 1000.0) {
            return Err(format!(
                "Native media click не подтвердил playing progress: actual={actual:?} position={position:?}"
            ));
        }
        Ok(())
    })();
    NativeMediaOutcome {
        attempted,
        playing: attempted && result.is_ok(),
        result,
    }
}

pub fn execute(
    win: &Disp,
    pres: &Disp,
    document_sha256: Option<&str>,
    powerpoint_pid: u32,
    managed_hwnd: isize,
    trigger: &InteractiveTrigger,
    evidence_dir: Option<&Path>,
) -> NativeTriggerOutcome {
    let mut attempted = false;
    let result = (|| {
        if !trigger.id.is_valid()
            || document_sha256.is_none_or(|sha| !sha.eq_ignore_ascii_case(&trigger.id.presentation_sha256))
        {
            return Err("TriggerIdentity не совпадает с SHA-256 управляемого документа".to_string());
        }
        if let Some(directory) = evidence_dir {
            std::fs::create_dir_all(directory)
                .map_err(|error| format!("Не удалось создать Native trigger evidence dir: {error}"))?;
        }
        let view = win.obj("View").map_err(|error| error.message())?;
        let slide = view.obj("Slide").map_err(|error| error.message())?;
        let actual_slide = view.int("CurrentShowPosition").map_err(|error| error.message())?;
        let slide_id = slide.int("SlideId").map_err(|error| error.message())?;
        if actual_slide != i64::from(trigger.id.slide_number) || slide_id != i64::from(trigger.id.slide_id) {
            return Err("TriggerIdentity не совпадает с текущим PowerPoint slide/slide_id".to_string());
        }
        let initial_click = view.int("GetClickIndex").map_err(|error| error.message())?;
        let initial_count = view.int("GetClickCount").map_err(|error| error.message())?;
        verify_interactive_sequence(&slide, trigger)?;
        let source = shape_by_id(&slide, trigger.id.shape_id)?;
        if source.int("Visible").map_err(|error| error.message())? != -1 {
            return Err("Trigger source скрыт в PowerPoint".to_string());
        }
        let (hwnd, window, slide_rect) = window_geometry(win, pres, powerpoint_pid, managed_hwnd)?;
        let page = pres.obj("PageSetup").map_err(|error| error.message())?;
        let slide_size = (
            page.num("SlideWidth").map_err(|error| error.message())?,
            page.num("SlideHeight").map_err(|error| error.message())?,
        );
        let point = shape_point(&source, slide_rect, slide_size)?;
        if point.x < window.left || point.x >= window.right || point.y < window.top || point.y >= window.bottom {
            return Err("Trigger center находится вне видимого managed slideshow".to_string());
        }
        let mut targets = Vec::new();
        for effect in &trigger.effects {
            let shape = shape_by_id(&slide, effect.target_shape_id)?;
            let rect = shape_rect(&shape, slide_rect, slide_size)?;
            if rect.left < window.left || rect.top < window.top || rect.right > window.right || rect.bottom > window.bottom {
                return Err(format!("Trigger target Shape.Id={} не виден целиком", effect.target_shape_id));
            }
            targets.push((effect.target_shape_id, rect));
        }
        let previous_pointer = view.int("PointerType").map_err(|error| error.message())?;
        let _pointer_guard = if previous_pointer == 3 {
            view.put("PointerType", com::i(4)).map_err(|error| error.message())?;
            let actual = view.int("PointerType").map_err(|error| error.message())?;
            if actual != 4 {
                return Err(format!("PowerPoint PointerType не включён перед Native trigger: actual={actual}"));
            }
            crate::jlog!("[PptRuntime] PPT_TRIGGER_POINTER previous=3 actual=4 visible=true");
            Some(PointerGuard {
                view: view.clone(),
                previous: previous_pointer,
            })
        } else {
            None
        };
        if !matches!(previous_pointer, 1 | 3 | 4) {
            return Err(format!("Native trigger не поддерживает PowerPoint PointerType={previous_pointer}"));
        }
        let mut foreground_ready = false;
        for _ in 0..10 {
            unsafe { super::activate_existing_window(hwnd) };
            if unsafe { GetForegroundWindow() } == hwnd {
                foreground_ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if !foreground_ready {
            return Err(format!("Managed slideshow HWND={hwnd:#x} не получил foreground"));
        }
        let evidence = |name: &str| evidence_dir.map(|directory| directory.join(name));
        let before = capture(window, evidence(&format!("trigger-{}-before.png", trigger.id.shape_id)).as_deref())?;
        if unsafe { GetForegroundWindow() } != hwnd || unsafe { SetCursorPos(point.x, point.y) } == 0 {
            return Err("Не удалось подготовить foreground/cursor для Native trigger".to_string());
        }
        std::thread::sleep(Duration::from_millis(100));
        let mut cursor = Point { x: 0, y: 0 };
        let (hit, hit_pid) = unsafe {
            if GetCursorPos(&mut cursor) == 0 {
                return Err("GetCursorPos перед Native trigger не выполнен".to_string());
            }
            let hit = WindowFromPoint(cursor);
            let mut hit_pid = 0u32;
            GetWindowThreadProcessId(hit, &mut hit_pid);
            (hit, hit_pid)
        };
        let hit_root = unsafe { GetAncestor(hit, 2) };
        if cursor.x != point.x
            || cursor.y != point.y
            || hit == 0
            || hit_pid != powerpoint_pid
            || (hit != hwnd && hit_root != hwnd)
            || unsafe { GetForegroundWindow() } != hwnd
        {
            return Err(format!(
                "Native trigger hit-test отклонён: point={},{} cursor={},{} hwnd={hwnd:#x} hit={hit:#x} hit_root={hit_root:#x} pid={hit_pid} expected_pid={powerpoint_pid}",
                point.x, point.y, cursor.x, cursor.y
            ));
        }
        crate::jlog!(
            "[PptRuntime] PPT_TRIGGER_INPUT shape={} sequence={} group={} point={},{} hwnd={hwnd:#x} hit={hit:#x} pid={powerpoint_pid} route=set_cursor_100ms_down_80ms_up",
            trigger.id.shape_id,
            trigger.id.sequence_id,
            trigger.id.group_index,
            point.x,
            point.y
        );
        attempted = true;
        unsafe {
            mouse_event(0x02, 0, 0, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(80));
        unsafe {
            mouse_event(0x04, 0, 0, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(500));
        let after_slide = view.int("CurrentShowPosition").map_err(|error| error.message())?;
        let after_click = view.int("GetClickIndex").map_err(|error| error.message())?;
        let after_count = view.int("GetClickCount").map_err(|error| error.message())?;
        let after = capture(window, evidence(&format!("trigger-{}-after.png", trigger.id.shape_id)).as_deref())?;
        if after_slide != actual_slide || after_click != initial_click || after_count != initial_count {
            return Err(format!(
                "Native trigger вызвал unexpected navigation: slide={after_slide}/{actual_slide} click={after_click}/{initial_click} count={after_count}/{initial_count}; повторный click запрещён"
            ));
        }
        if unsafe { GetForegroundWindow() } != hwnd {
            return Err("Native slideshow потерял foreground после trigger; visual outcome не подтверждён".to_string());
        }
        for (shape_id, rect) in targets {
            let ratio = visual_change_ratio(&before, &after, rect, window)?;
            crate::jlog!(
                "[PptRuntime] PPT_TRIGGER_VISUAL shape={} target={} changed_ratio={ratio:.4}",
                trigger.id.shape_id,
                shape_id
            );
            if ratio < 0.2 {
                return Err(format!(
                    "Native trigger target Shape.Id={shape_id} не подтвердил visual change: ratio={ratio:.4}"
                ));
            }
        }
        Ok(())
    })();
    NativeTriggerOutcome {
        attempted,
        visual_change: attempted && result.is_ok(),
        result,
    }
}

pub fn probe() -> Result<String, String> {
    use super::{Host, PptEvent};
    use std::sync::mpsc;
    use std::time::Instant;

    let source = std::env::var_os("PRESENTATOR_PROBE_FILE")
        .map(PathBuf::from)
        .ok_or_else(|| "PRESENTATOR_PROBE_FILE обязателен для --native-trigger-probe".to_string())?;
    let evidence = std::env::var_os("PRESENTATOR_NATIVE_TRIGGER_EVIDENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("target/package1421-evidence/native/rust")
        });
    std::fs::create_dir_all(&evidence)
        .map_err(|error| format!("Не удалось создать Rust trigger evidence dir: {error}"))?;
    std::env::set_var("PRESENTATOR_NATIVE_TRIGGER_EVIDENCE_DIR", &evidence);
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let sha256 = presentator_core::sha256_file_cancellable(&source, &cancel)?;
    let mut analysis = presentator_pptx::analyze_pptx(&source)?;
    for trigger in &mut analysis.interactive_triggers {
        trigger.id.bind_material(&sha256);
    }
    let mut triggers = analysis
        .interactive_triggers
        .into_iter()
        .filter(|trigger| trigger.id.slide_number == 1)
        .take(2)
        .collect::<Vec<_>>();
    triggers.sort_by_key(|trigger| trigger.id.shape_id);
    if triggers.len() != 2 || triggers[0].id.shape_id == triggers[1].id.shape_id {
        return Err("Rust diagnostic требует два независимых trigger на первом слайде".into());
    }

    const SID: u64 = 142_101;
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| {
        let _ = tx.send((sid, event));
    });
    host.open_identified(SID, &source, false, "", None, 0, &sha256)?;
    let run = (|| {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("Rust Native trigger: Ready timeout".into());
            }
            let (sid, event) = rx
                .recv_timeout(remaining)
                .map_err(|error| format!("Rust Native trigger Ready: {error}"))?;
            if sid != SID {
                continue;
            }
            match event {
                PptEvent::Ready(2, _) => break,
                PptEvent::Ready(total, _) => {
                    return Err(format!("Rust Native diagnostic ожидает 2 слайда, фактически {total}"));
                }
                PptEvent::Error(error) => return Err(error),
                _ => {}
            }
        }
        for (index, trigger) in triggers.iter().enumerate() {
            let request_id = index as u64 + 1;
            host.native_trigger(SID, request_id, trigger.clone())?;
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err("Rust Native trigger completion timeout".into());
                }
                let (sid, event) = rx
                    .recv_timeout(remaining)
                    .map_err(|error| format!("Rust Native trigger completion: {error}"))?;
                if sid != SID {
                    continue;
                }
                match event {
                    PptEvent::NativeTriggerCompleted {
                        request_id: actual,
                        trigger: identity,
                        attempted,
                        visual_change,
                        result,
                    } if actual == request_id => {
                        result?;
                        if !attempted || !visual_change || identity != trigger.id {
                            return Err(format!(
                                "Rust Native trigger outcome mismatch: shape={} attempted={attempted} visual_change={visual_change}",
                                trigger.id.shape_id
                            ));
                        }
                        crate::jlog!(
                            "NATIVE_RUST_TRIGGER shape={} sequence={} slide=1 visual_change=true",
                            identity.shape_id,
                            identity.sequence_id
                        );
                        break;
                    }
                    PptEvent::Error(error) => return Err(error),
                    _ => {}
                }
            }
        }
        Ok(format!(
            "NATIVE_TRIGGER_RUST_OK triggers=2 visual_change=true evidence={}",
            evidence.display()
        ))
    })();
    host.close_generation(SID);
    let close_deadline = Instant::now() + Duration::from_secs(15);
    let mut close_error = None;
    while Instant::now() < close_deadline {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok((SID, PptEvent::Closed)) => break,
            Ok((SID, PptEvent::CloseFailed(error))) => {
                close_error = Some(error);
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(error) => {
                close_error = Some(error.to_string());
                break;
            }
        }
    }
    host.shutdown();
    if let Some(error) = close_error {
        return Err(format!("Rust Native trigger Close: {error}"));
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(color: [u8; 4]) -> Frame {
        Frame {
            width: 8,
            height: 8,
            rgba: color.repeat(64),
        }
    }

    #[test]
    fn visual_comparison_requires_target_region_change() {
        let before = frame([255, 255, 255, 255]);
        let mut after = frame([255, 255, 255, 255]);
        for pixel in after.rgba.chunks_exact_mut(4) {
            pixel.copy_from_slice(&[21, 148, 71, 255]);
        }
        let window = Rect { left: 10, top: 20, right: 18, bottom: 28 };
        assert_eq!(visual_change_ratio(&before, &after, window, window).unwrap(), 1.0);
        assert_eq!(visual_change_ratio(&before, &before, window, window).unwrap(), 0.0);
    }

    #[test]
    fn visual_comparison_rejects_clipped_target() {
        let frame = frame([255, 255, 255, 255]);
        let window = Rect { left: 0, top: 0, right: 8, bottom: 8 };
        let clipped = Rect { left: -4, top: 0, right: 4, bottom: 8 };
        assert!(visual_change_ratio(&frame, &frame, clipped, window).is_err());
    }
}

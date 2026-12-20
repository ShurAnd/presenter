use crate::geometry::Rect;
use crate::session::WindowManifest;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisibilityReport {
    pub participant_id: String,
    pub kind: String,
    pub hwnd: i64,
    pub expected: Rect,
    pub actual: Option<Rect>,
    pub positioned: bool,
    pub visible_points: usize,
    pub total_points: usize,
    pub fully_visible: bool,
    pub overlap: bool,
    pub offenders: Vec<String>,
}

impl VisibilityReport {
    pub fn unavailable(participant_id: &str, kind: &str, expected: Rect, reason: String) -> Self {
        Self {
            participant_id: participant_id.into(),
            kind: kind.into(),
            hwnd: 0,
            expected,
            actual: None,
            positioned: false,
            visible_points: 0,
            total_points: 9,
            fully_visible: false,
            overlap: false,
            offenders: vec![reason],
        }
    }
}

#[cfg(windows)]
pub fn inspect_window(kind: &str, hwnd: isize) -> Option<WindowManifest> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible, GWL_EXSTYLE,
        WS_EX_TOPMOST,
    };
    if hwnd == 0 {
        return None;
    }
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        let mut owner_pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut owner_pid));
        Some(WindowManifest {
            kind: kind.into(),
            hwnd: hwnd.0 as i64,
            owner_pid,
            rect: Rect {
                x: rect.left,
                y: rect.top,
                width: rect.right - rect.left,
                height: rect.bottom - rect.top,
            },
            visible: IsWindowVisible(hwnd).as_bool(),
            topmost: GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0,
            class: window_class(hwnd.0 as isize),
        })
    }
}

#[cfg(not(windows))]
pub fn inspect_window(_kind: &str, _hwnd: isize) -> Option<WindowManifest> {
    None
}

#[cfg(windows)]
pub fn coverage(participant_id: &str, kind: &str, hwnd: isize, expected: Rect) -> VisibilityReport {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
        IsWindowVisible, WindowFromPoint, GA_ROOT,
    };
    let mut report = VisibilityReport::unavailable(participant_id, kind, expected, "window unavailable".into());
    report.hwnd = hwnd as i64;
    if hwnd == 0 {
        return report;
    }
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            report.offenders = vec!["window missing, hidden or minimized".into()];
            return report;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            report.offenders = vec!["GetWindowRect failed".into()];
            return report;
        }
        let actual = Rect {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        };
        report.actual = Some(actual);
        report.positioned = actual == expected;
        report.offenders.clear();
        for fy in [10, 50, 90] {
            for fx in [10, 50, 90] {
                let point = POINT {
                    x: expected.x + (expected.width.saturating_sub(1) * fx / 100).max(0),
                    y: expected.y + (expected.height.saturating_sub(1) * fy / 100).max(0),
                };
                let hit = WindowFromPoint(point);
                let root = GetAncestor(hit, GA_ROOT);
                if hit == hwnd || root == hwnd {
                    report.visible_points += 1;
                } else {
                    let mut owner_pid = 0;
                    GetWindowThreadProcessId(root, Some(&mut owner_pid));
                    report.offenders.push(format!(
                        "point={},{} hwnd={:#x} pid={} class={}",
                        point.x,
                        point.y,
                        root.0 as isize,
                        owner_pid,
                        window_class(root.0 as isize)
                    ));
                }
            }
        }
        report.fully_visible = report.positioned && report.visible_points == report.total_points;
        report
    }
}

#[cfg(not(windows))]
pub fn coverage(participant_id: &str, kind: &str, hwnd: isize, expected: Rect) -> VisibilityReport {
    VisibilityReport::unavailable(participant_id, kind, expected, format!("Windows required; hwnd={hwnd}"))
}

#[cfg(windows)]
pub fn enumerate_pid_windows(pid: u32) -> Vec<WindowManifest> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId};
    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> BOOL {
        let (wanted, windows) = &mut *(data.0 as *mut (u32, Vec<WindowManifest>));
        let mut owner = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        if owner == *wanted {
            if let Some(window) = inspect_window("process", hwnd.0 as isize) {
                windows.push(window);
            }
        }
        true.into()
    }
    let mut result = (pid, Vec::new());
    unsafe {
        let _ = EnumWindows(Some(callback), LPARAM(&mut result as *mut _ as isize));
    }
    result.1
}

#[cfg(not(windows))]
pub fn enumerate_pid_windows(_pid: u32) -> Vec<WindowManifest> {
    Vec::new()
}

#[cfg(windows)]
pub fn place_window(hwnd: isize, rect: Rect, visible: bool) -> Result<(), String> {
    place_window_impl(hwnd, rect, visible, false)
}

#[cfg(windows)]
pub fn place_native_window(hwnd: isize, rect: Rect, visible: bool) -> Result<(), String> {
    place_window_impl(hwnd, rect, visible, true)
}

#[cfg(windows)]
fn place_window_impl(hwnd: isize, rect: Rect, visible: bool, topmost: bool) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOP, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE,
        SWP_NOACTIVATE,
    };
    if hwnd == 0 {
        return Err("нулевой HWND".into());
    }
    unsafe {
        let hwnd = HWND(hwnd as *mut _);
        if visible {
            SetWindowPos(
                hwnd,
                if topmost { HWND_TOPMOST } else { HWND_TOP },
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE,
            )
            .map_err(|error| error.to_string())?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn place_window(_hwnd: isize, _rect: Rect, _visible: bool) -> Result<(), String> {
    Err("Visual Lab доступен только в Windows".into())
}

#[cfg(not(windows))]
pub fn place_native_window(_hwnd: isize, _rect: Rect, _visible: bool) -> Result<(), String> {
    Err("Visual Lab доступен только в Windows".into())
}

#[cfg(windows)]
fn window_class(hwnd: isize) -> String {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    let mut class = [0u16; 128];
    let length = unsafe { GetClassNameW(HWND(hwnd as *mut _), &mut class) };
    if length <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&class[..length as usize])
}

#[cfg(not(windows))]
fn window_class(_hwnd: isize) -> String {
    String::new()
}

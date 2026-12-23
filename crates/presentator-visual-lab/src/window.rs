use crate::geometry::Rect;
use crate::session::{ParticipantManifest, WindowManifest};
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum VisibilityStatus {
    Pass,
    Recovered,
    Fail,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisibilityReport {
    pub participant_id: String,
    pub kind: String,
    pub hwnd: i64,
    pub expected: Rect,
    pub actual: Option<Rect>,
    pub actual_before: Option<Rect>,
    pub actual_after: Option<Rect>,
    pub positioned: bool,
    pub visible_points: usize,
    pub visible_points_before: usize,
    pub total_points: usize,
    pub fully_visible: bool,
    pub initial_fully_visible: bool,
    pub window_present: bool,
    pub window_visible: bool,
    pub overlap: bool,
    pub offenders: Vec<String>,
    pub status: VisibilityStatus,
    pub reason: Option<String>,
    pub correction_count: u32,
    pub observed_at_ms: u64,
    pub layout_generation: u64,
}

impl VisibilityReport {
    pub fn unavailable(participant_id: &str, kind: &str, expected: Rect, reason: String) -> Self {
        Self {
            participant_id: participant_id.into(),
            kind: kind.into(),
            hwnd: 0,
            expected,
            actual: None,
            actual_before: None,
            actual_after: None,
            positioned: false,
            visible_points: 0,
            visible_points_before: 0,
            total_points: 9,
            fully_visible: false,
            initial_fully_visible: false,
            window_present: false,
            window_visible: false,
            overlap: false,
            offenders: vec![reason.clone()],
            status: VisibilityStatus::Unknown,
            reason: Some(reason),
            correction_count: 0,
            observed_at_ms: now_ms(),
            layout_generation: 0,
        }
    }

    pub fn finish_observation(&mut self) {
        self.actual_before = self.actual;
        self.visible_points_before = self.visible_points;
        self.initial_fully_visible = self.fully_visible;
        self.status = if self.fully_visible { VisibilityStatus::Pass } else { VisibilityStatus::Fail };
        self.reason = if self.fully_visible {
            None
        } else {
            self.offenders.first().cloned().or_else(|| Some("visibility or geometry mismatch".into()))
        };
    }

    pub fn correction_update(
        &self,
        current: &VisibilityReport,
        status: VisibilityStatus,
        correction_count: u32,
        reason: Option<String>,
    ) -> VisibilityReport {
        let mut report = current.clone();
        report.actual_before = self.actual_before.or(self.actual);
        report.actual_after = current.actual;
        report.visible_points_before = self.visible_points_before;
        report.initial_fully_visible = self.initial_fully_visible;
        report.status = status;
        report.reason = reason;
        report.correction_count = correction_count;
        report
    }
}

#[cfg(windows)]
pub fn inspect_window(kind: &str, hwnd: isize) -> Option<WindowManifest> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, GWL_EXSTYLE,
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
            minimized: IsIconic(hwnd).as_bool(),
            topmost: GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0,
            class: window_class(hwnd.0 as isize),
            player: None,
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
        if !IsWindow(hwnd).as_bool() {
            report.offenders = vec!["window unavailable".into()];
            return report;
        }
        report.window_present = true;
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            report.offenders = vec!["window hidden or minimized".into()];
            report.finish_observation();
            return report;
        }
        report.window_visible = true;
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
        report.finish_observation();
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
        SetWindowPos, ShowWindowAsync, HWND_TOP, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE,
        SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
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
                SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            )
            .map_err(|error| error.to_string())?;
            if ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE).as_bool() {
                Ok(())
            } else {
                Err("ShowWindowAsync(SW_SHOWNOACTIVATE) не запустил операцию".into())
            }
        } else if ShowWindowAsync(hwnd, SW_HIDE).as_bool() {
            Ok(())
        } else {
            Err("ShowWindowAsync(SW_HIDE) не запустил операцию".into())
        }
    }
}

#[cfg(not(windows))]
pub fn place_window(_hwnd: isize, _rect: Rect, _visible: bool) -> Result<(), String> {
    Err("Visual Lab доступен только в Windows".into())
}

#[cfg(not(windows))]
pub fn place_native_window(_hwnd: isize, _rect: Rect, _visible: bool) -> Result<(), String> {
    Err("Visual Lab доступен только в Windows".into())
}

pub fn validate_window_ownership(
    participant: &ParticipantManifest,
    published: &WindowManifest,
    actual: &WindowManifest,
) -> Result<(), String> {
    if published.hwnd <= 0 || actual.hwnd != published.hwnd {
        return Err("HWND отсутствует или был переиспользован".into());
    }
    if published.owner_pid == 0 || actual.owner_pid != published.owner_pid {
        return Err("фактический owner PID не совпадает с manifest".into());
    }
    if actual.class.is_empty() || actual.class != published.class {
        return Err("класс HWND не совпадает с manifest".into());
    }
    match published.kind.as_str() {
        "main" | "pse" if actual.owner_pid == participant.pid && actual.class == "Tauri Window" => Ok(()),
        "stage" | "video"
            if actual.owner_pid == participant.pid && actual.class == "PresentatorAgentNativeStage" => Ok(()),
        "native" => {
            if participant.engine.as_deref() != Some("native")
                || !matches!(actual.class.as_str(), "PPTFrameClass" | "screenClass")
            {
                return Err("Native HWND имеет недопустимый engine или class".into());
            }
            let player = published.player.as_ref().ok_or_else(|| "Native player identity отсутствует".to_string())?;
            if player.show_id == 0 || player.generation == 0 || participant.native_player.as_ref() != Some(player) {
                return Err("Native HWND не принадлежит текущему player".into());
            }
            Ok(())
        }
        _ => Err("HWND не принадлежит допустимому participant surface".into()),
    }
}

pub fn window_may_be_shown(participant: &ParticipantManifest, window: &WindowManifest) -> bool {
    if !matches!(participant.process_state.as_str(), "starting" | "running") {
        return false;
    }
    if window.kind == "native" {
        return participant.native_player.as_ref().is_some_and(|player| !player.closing)
            && window.player.as_ref().is_some_and(|player| !player.closing);
    }
    true
}

pub fn geometry_correction_useful(report: &VisibilityReport) -> bool {
    report.window_present
        && (!report.window_visible || report.actual != Some(report.expected))
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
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

#[cfg(test)]
mod reliability_tests {
    use super::*;
    use crate::geometry::LabViewport;
    use crate::session::{NativePlayerManifest, MANIFEST_SCHEMA};

    fn participant() -> ParticipantManifest {
        let rect = Rect { x: 0, y: 0, width: 640, height: 480 };
        ParticipantManifest {
            schema: MANIFEST_SCHEMA,
            session_id: "window-test".into(),
            participant_id: "agent-01".into(),
            pid: 100,
            profile: "lab-visual-window-test-lab-agent-01".into(),
            agent_id: None,
            engine: Some("native".into()),
            native_player: Some(NativePlayerManifest { show_id: 10, generation: 2, closing: false }),
            render: None,
            lifecycle: None,
            process_state: "running".into(),
            connected: true,
            frontend_ready: true,
            stage_ready: true,
            viewport: LabViewport {
                rect,
                tile_rect: rect,
                dpi: 96,
                session_id: "window-test".into(),
                participant_id: "agent-01".into(),
                generation: 1,
                visible: true,
            },
            windows: Vec::new(),
            updated_at_ms: 0,
            last_error: None,
        }
    }

    fn native_window() -> WindowManifest {
        WindowManifest {
            kind: "native".into(),
            hwnd: 0x1234,
            owner_pid: 200,
            rect: Rect { x: 0, y: 0, width: 640, height: 480 },
            visible: true,
            minimized: false,
            topmost: true,
            class: "PPTFrameClass".into(),
            player: participant().native_player.clone(),
        }
    }

    #[test]
    fn r03_wrong_owner_pid_is_rejected() {
        let participant = participant();
        let published = native_window();
        let mut actual = published.clone();
        actual.owner_pid += 1;
        assert!(validate_window_ownership(&participant, &published, &actual).is_err());
    }

    #[test]
    fn r04_reused_hwnd_with_another_identity_is_rejected() {
        let participant = participant();
        let published = native_window();
        let mut actual = published.clone();
        actual.owner_pid = participant.pid;
        actual.class = "Tauri Window".into();
        assert!(validate_window_ownership(&participant, &published, &actual).is_err());
    }

    #[test]
    fn native_powerpoint_may_have_a_shared_non_agent_owner_pid() {
        let participant = participant();
        let published = native_window();
        assert_ne!(published.owner_pid, participant.pid);
        assert!(validate_window_ownership(&participant, &published, &published).is_ok());
    }

    #[test]
    fn r10_closing_player_is_not_returned_by_show_window() {
        let mut participant = participant();
        let mut window = native_window();
        participant.native_player.as_mut().unwrap().closing = true;
        window.player.as_mut().unwrap().closing = true;
        assert!(!window_may_be_shown(&participant, &window));
        participant.native_player.as_mut().unwrap().closing = false;
        window.player.as_mut().unwrap().closing = false;
        assert!(window_may_be_shown(&participant, &window));
    }

    fn observation(actual: Rect, expected: Rect, fully_visible: bool) -> VisibilityReport {
        let mut report = VisibilityReport::unavailable("agent-01", "primary", expected, "test".into());
        report.hwnd = 0x1234;
        report.window_present = true;
        report.window_visible = true;
        report.actual = Some(actual);
        report.positioned = actual == expected;
        report.visible_points = if fully_visible { 9 } else { 0 };
        report.fully_visible = fully_visible;
        report.finish_observation();
        report
    }

    #[test]
    fn r08_initial_observation_is_preserved_before_correction() {
        let expected = Rect { x: 0, y: 0, width: 640, height: 480 };
        let wrong = Rect { x: 50, y: 60, width: 320, height: 200 };
        let before = observation(wrong, expected, false);
        let after = observation(expected, expected, true);
        let report = before.correction_update(&after, VisibilityStatus::Recovered, 1, Some("geometry changed after stabilization".into()));
        assert_eq!(report.actual_before, Some(wrong));
        assert_eq!(report.actual_after, Some(expected));
        assert!(!report.initial_fully_visible);
        assert_eq!(report.correction_count, 1);
    }

    #[test]
    fn r09_recovered_geometry_is_not_a_clean_pass() {
        let expected = Rect { x: 0, y: 0, width: 640, height: 480 };
        let before = observation(Rect { x: 5, y: 5, width: 10, height: 10 }, expected, false);
        let after = observation(expected, expected, true);
        let report = before.correction_update(&after, VisibilityStatus::Recovered, 1, None);
        assert_eq!(report.status, VisibilityStatus::Recovered);
        assert_ne!(report.status, VisibilityStatus::Pass);
    }

    #[cfg(windows)]
    #[test]
    fn r11_hung_owned_window_does_not_block_async_placement() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
            RegisterClassW, TranslateMessage, CS_HREDRAW, CS_VREDRAW, MSG, PM_REMOVE, WNDCLASSW,
            WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        fn wide(value: &str) -> Vec<u16> {
            value.encode_utf16().chain(std::iter::once(0)).collect()
        }

        unsafe extern "system" fn test_wndproc(
            hwnd: HWND,
            message: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            DefWindowProcW(hwnd, message, wparam, lparam)
        }

        let (created_tx, created_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("visual-lab-owned-hung-window".into())
            .spawn(move || {
                let instance = unsafe { GetModuleHandleW(None) }.unwrap();
                let class_name = wide(&format!("PresentatorVisualLabHungTest{}", std::process::id()));
                let class = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(test_wndproc),
                    hInstance: HINSTANCE(instance.0),
                    lpszClassName: PCWSTR(class_name.as_ptr()),
                    ..Default::default()
                };
                assert_ne!(unsafe { RegisterClassW(&class) }, 0);
                let title = wide("Owned Visual Lab hung-window fault injection");
                let hwnd = unsafe {
                    CreateWindowExW(
                        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                        PCWSTR(class_name.as_ptr()),
                        PCWSTR(title.as_ptr()),
                        WS_POPUP,
                        0,
                        0,
                        64,
                        64,
                        None,
                        None,
                        HINSTANCE(instance.0),
                        None,
                    )
                }
                .unwrap();
                created_tx.send(hwnd.0 as isize).unwrap();
                release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                let deadline = Instant::now() + Duration::from_millis(250);
                let mut message = MSG::default();
                while Instant::now() < deadline {
                    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                        unsafe {
                            let _ = TranslateMessage(&message);
                            DispatchMessageW(&message);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let actual = inspect_window("test", hwnd.0 as isize).map(|window| window.rect);
                done_tx.send(actual).unwrap();
                unsafe { DestroyWindow(hwnd).unwrap() };
            })
            .unwrap();

        let hwnd = created_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let expected = Rect { x: 20, y: 20, width: 320, height: 240 };
        let started = Instant::now();
        let placement = place_window(hwnd, expected, true);
        let elapsed = started.elapsed();
        release_tx.send(()).unwrap();
        let actual = done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        thread.join().unwrap();
        assert!(placement.is_ok(), "async placement failed: {placement:?}");
        assert!(elapsed < Duration::from_millis(500), "hung window blocked caller for {elapsed:?}");
        assert_eq!(actual, Some(expected), "posted placement was not applied after the owner resumed");
    }
}

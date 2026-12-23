use crate::geometry::{compute_layout, LabLayout, Rect};
use crate::session::{
    expected_participant_profiles, participant_path, read_participants, write_lab_manifest, write_layout,
    LabManifest, LabReadiness, ParticipantManifest,
};
use crate::window::{
    coverage, enumerate_pid_windows, geometry_correction_useful, place_native_window, place_window,
    validate_window_ownership, window_may_be_shown, VisibilityReport, VisibilityStatus,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateFontW, CreateRectRgn, DeleteObject, GetMonitorInfoW, GetStockObject,
    MonitorFromPoint, SetBkMode, SetTextColor, SetWindowRgn, UpdateWindow, HBRUSH, HMONITOR, MONITORINFO,
    BLACK_BRUSH, DEFAULT_CHARSET, FW_NORMAL, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
    CLEARTYPE_QUALITY, DEFAULT_PITCH, HFONT, MONITOR_DEFAULTTONEAREST, RGN_OR, TRANSPARENT,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const HOST_CLASS: &str = "PresentatorVisualTestLab";
const ID_START: usize = 100;
const ID_STOP: usize = 101;
const ID_RESTART: usize = 102;
const ID_GRID: usize = 103;
const ID_EXPAND: usize = 200;
const TIMER_ID: usize = 1;
const STOP_GRACE: Duration = Duration::from_secs(18);
const PLACEMENT_CONFIRM_TIMEOUT: Duration = Duration::from_millis(750);
const MAX_PLACEMENT_CORRECTIONS: u32 = 3;
const MAX_VIOLATION_HISTORY: usize = 32;

static HOST_HWND: AtomicIsize = AtomicIsize::new(0);
static BACKGROUND_HWND: AtomicIsize = AtomicIsize::new(0);
static HOST: OnceLock<Mutex<HostState>> = OnceLock::new();
static FONT: OnceLock<FontHandle> = OnceLock::new();

struct FontHandle(HFONT);
unsafe impl Send for FontHandle {}
unsafe impl Sync for FontHandle {}
impl Drop for FontHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}

struct LabInstance(HANDLE);
impl Drop for LabInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct JobHandle(usize);
impl Drop for JobHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.0 as *mut _));
        }
    }
}

#[derive(Clone, Debug)]
pub struct HostOptions {
    pub exe: PathBuf,
    pub agents: usize,
    pub engines: Vec<String>,
    pub monitor: Option<String>,
    pub out_root: PathBuf,
    pub run_id: Option<String>,
    pub port: Option<u16>,
    pub auto_start: bool,
    pub automation: bool,
    pub environment: Vec<(String, String)>,
}

struct TileControls {
    label: isize,
    expand: isize,
}

#[derive(Clone)]
struct PendingPlacement {
    before: VisibilityReport,
    requested: Instant,
    planned: bool,
}

#[derive(Clone)]
struct PlacementState {
    generation: u64,
    rect: Rect,
    stabilized: bool,
    attempts: u32,
    pending: Option<PendingPlacement>,
    failure_recorded: bool,
}

impl PlacementState {
    fn new(generation: u64, rect: Rect) -> Self {
        Self {
            generation,
            rect,
            stabilized: false,
            attempts: 0,
            pending: None,
            failure_recorded: false,
        }
    }
}

pub struct HostState {
    options: HostOptions,
    run_id: String,
    run_dir: PathBuf,
    profile: String,
    port: u16,
    layout: LabLayout,
    expected_profiles: HashMap<String, String>,
    placements: HashMap<String, PlacementState>,
    violations: VecDeque<VisibilityReport>,
    readiness: LabReadiness,
    controls: Vec<TileControls>,
    grid_button: isize,
    controller: Option<Child>,
    _job: Option<JobHandle>,
    state: String,
    ready: bool,
    started_at_ms: u64,
    ready_at_ms: Option<u64>,
    agents_connected_at_ms: Option<u64>,
    started: Instant,
    stop_started: Option<Instant>,
    restart_pending: bool,
    run_counter: usize,
    last_error: Option<String>,
}

impl HostState {
    fn new(options: HostOptions, monitor: Rect, dpi: u32) -> Result<Self, String> {
        let run_counter = 0;
        let (run_id, run_dir, profile, port, layout) = Self::new_run(&options, monitor, dpi, run_counter)?;
        let expected_profiles = expected_participant_profiles(&profile, &layout);
        let readiness = LabReadiness {
            layout_generation: layout.generation,
            expected_participants: layout.participants.len(),
            expected_visible: layout.participants.iter().filter(|participant| participant.viewport.visible).count(),
            ..Default::default()
        };
        Ok(Self {
            options,
            run_id,
            run_dir,
            profile,
            port,
            layout,
            expected_profiles,
            placements: HashMap::new(),
            violations: VecDeque::new(),
            readiness,
            controls: Vec::new(),
            grid_button: 0,
            controller: None,
            _job: None,
            state: "created".into(),
            ready: false,
            started_at_ms: now_ms(),
            ready_at_ms: None,
            agents_connected_at_ms: None,
            started: Instant::now(),
            stop_started: None,
            restart_pending: false,
            run_counter,
            last_error: None,
        })
    }

    fn new_run(
        options: &HostOptions,
        monitor: Rect,
        dpi: u32,
        run_counter: usize,
    ) -> Result<(String, PathBuf, String, u16, LabLayout), String> {
        let run_id = if run_counter == 0 {
            options.run_id.clone().unwrap_or_else(|| {
                format!("{}-{}", timestamp_id(), std::process::id())
            })
        } else {
            format!("{}-{}-r{}", timestamp_id(), std::process::id(), run_counter)
        };
        let run_dir = options.out_root.join(&run_id);
        if run_dir.exists() && options.run_id.is_some() && run_counter == 0 {
            return Err(format!("run directory уже существует: {}", run_dir.display()));
        }
        let profile = format!("lab-visual-{run_id}");
        if profile.len() > 40 {
            return Err("run-id слишком длинный для изолированных профилей Visual Lab".into());
        }
        let port = options.port.unwrap_or(reserve_port()?);
        let layout = compute_layout(
            &run_id,
            1,
            monitor,
            dpi,
            options.agents,
            &options.engines,
            None,
        )?;
        Ok((run_id, run_dir, profile, port, layout))
    }

    fn create_controls(&mut self, host: HWND) -> Result<(), String> {
        FONT.get_or_init(|| {
            let font = unsafe {
                CreateFontW(
                    -(self.layout.tile_header_height * 3 / 5).max(12),
                    0,
                    0,
                    0,
                    FW_NORMAL.0 as i32,
                    0,
                    0,
                    0,
                    u32::from(DEFAULT_CHARSET.0),
                    u32::from(OUT_DEFAULT_PRECIS.0),
                    u32::from(CLIP_DEFAULT_PRECIS.0),
                    u32::from(CLEARTYPE_QUALITY.0),
                    u32::from(DEFAULT_PITCH.0),
                    PCWSTR(wide("Segoe UI").as_ptr()),
                )
            };
            FontHandle(font)
        });
        for (id, text) in [(ID_START, "Запуск"), (ID_STOP, "Стоп"), (ID_RESTART, "Перезапуск"), (ID_GRID, "2x2")] {
            let button = child_window("BUTTON", text, WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32), host, id)?;
            if id == ID_GRID {
                self.grid_button = button.0 as isize;
            }
        }
        for index in 0..4 {
            let label = child_window("STATIC", "", WS_CHILD | WS_VISIBLE, host, 0)?;
            let expand = child_window("BUTTON", "Развернуть", WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32), host, ID_EXPAND + index)?;
            self.controls.push(TileControls { label: label.0 as isize, expand: expand.0 as isize });
        }
        self.apply_controls();
        Ok(())
    }

    fn apply_controls(&mut self) {
        let host = HWND(HOST_HWND.load(Ordering::SeqCst) as *mut _);
        let buttons = [ID_START, ID_STOP, ID_RESTART, ID_GRID];
        let width = (self.layout.monitor.width / 12).clamp(90, 150);
        for (index, id) in buttons.into_iter().enumerate() {
            let button = if id == ID_GRID { self.grid_button } else { find_child(host, id) };
            place_child(button, 8 + index as i32 * (width + 6), 4, width, self.layout.control_height - 8, true);
        }
        let status = format!(
            "Visual Lab · {} · {} Agent · {}:{}",
            self.state,
            self.options.agents,
            self.layout.monitor.width,
            self.layout.monitor.height
        );
        let _ = unsafe { SetWindowTextW(host, PCWSTR(wide(&status).as_ptr())) };
        for (index, control) in self.controls.iter().enumerate() {
            let Some(participant) = self.layout.participants.get(index) else {
                place_child(control.label, 0, 0, 1, 1, false);
                place_child(control.expand, 0, 0, 1, 1, false);
                continue;
            };
            let tile = participant.viewport.tile_rect;
            let show_header = participant.viewport.visible;
            place_child(control.label, tile.x + 8, tile.y + 2, tile.width - 130, self.layout.tile_header_height - 4, show_header);
            place_child(control.expand, tile.right() - 116, tile.y + 2, 108, self.layout.tile_header_height - 4, show_header);
        }
        self.apply_chrome_region();
    }

    fn apply_chrome_region(&self) {
        let mut strips = vec![Rect {
            x: self.layout.monitor.x,
            y: self.layout.monitor.y,
            width: self.layout.monitor.width,
            height: self.layout.control_height,
        }];
        strips.extend(self.layout.participants.iter().filter(|participant| participant.viewport.visible).map(|participant| Rect {
            x: participant.viewport.tile_rect.x,
            y: participant.viewport.tile_rect.y,
            width: participant.viewport.tile_rect.width,
            height: self.layout.tile_header_height,
        }));
        unsafe {
            let region = CreateRectRgn(0, 0, 0, 0);
            for strip in strips {
                let next = CreateRectRgn(strip.x, strip.y, strip.right(), strip.bottom());
                let _ = CombineRgn(region, region, next, RGN_OR);
                let _ = DeleteObject(next);
            }
            let _ = SetWindowRgn(HWND(HOST_HWND.load(Ordering::SeqCst) as *mut _), region, true);
        }
    }

    fn start(&mut self) -> Result<(), String> {
        append_log(&self.run_dir, &format!("start requested exe={} auto={}", self.options.exe.display(), self.options.auto_start));
        if self.controller.is_some() {
            return Ok(());
        }
        if !self.options.exe.is_file() {
            return Err(format!("Presentator EXE не найден: {}", self.options.exe.display()));
        }
        std::fs::create_dir_all(self.run_dir.join("participants")).map_err(|error| error.to_string())?;
        write_layout(&self.run_dir, &self.layout)?;
        let mut command = Command::new(&self.options.exe);
        command
            .arg("--mode")
            .arg("controller")
            .arg("--profile")
            .arg(&self.profile)
            .arg("--lab")
            .arg("--lab-agents")
            .arg(self.options.agents.to_string())
            .arg("--lab-port")
            .arg(self.port.to_string())
            .arg("--visual-lab")
            .arg(&self.run_dir)
            .arg("--visual-lab-participant")
            .arg("controller")
            .arg("--visual-lab-engines")
            .arg(self.options.engines.join(","));
        if self.options.automation {
            command.arg("--embedded-player-probe");
        }
        for (name, value) in &self.options.environment {
            command.env(name, value);
        }
        command
            .current_dir(self.options.exe.parent().unwrap_or_else(|| Path::new(".")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = command.spawn().map_err(|error| format!("не удалось запустить Controller: {error}"))?;
        append_log(&self.run_dir, &format!("controller spawned pid={}", child.id()));
        let job = create_job()?;
        if !assign_child(&job, &child) {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return Err("не удалось назначить Controller владельческий Job Object".into());
        }
        self.controller = Some(child);
        self._job = Some(job);
        self.state = "starting".into();
        self.ready = false;
        self.stop_started = None;
        self.last_error = None;
        self.write_manifest(&read_participants(&self.run_dir, &self.layout, &self.expected_profiles), &[])?;
        Ok(())
    }

    fn request_stop(&mut self, restart: bool) {
        if self.controller.is_none() {
            if restart {
                self.restart_now();
            } else {
                self.state = "stopped".into();
                let _ = self.write_manifest(&read_participants(&self.run_dir, &self.layout, &self.expected_profiles), &[]);
                unsafe {
                    let _ = DestroyWindow(HWND(HOST_HWND.load(Ordering::SeqCst) as *mut _));
                }
            }
            return;
        }
        self.restart_pending |= restart;
        if self.stop_started.is_none() {
            self.state = "stopping".into();
            self.ready = false;
            self.stop_started = Some(Instant::now());
            if let Some(controller) = &self.controller {
                request_controller_close(controller.id(), &self.run_dir);
            }
        }
    }

    fn restart_now(&mut self) {
        let monitor = self.layout.monitor;
        let dpi = self.layout.dpi;
        self.run_counter += 1;
        match Self::new_run(&self.options, monitor, dpi, self.run_counter) {
            Ok((run_id, run_dir, profile, port, layout)) => {
                self.run_id = run_id;
                self.run_dir = run_dir;
                self.profile = profile;
                self.port = port;
                self.layout = layout;
                self.expected_profiles = expected_participant_profiles(&self.profile, &self.layout);
                self.placements.clear();
                self.violations.clear();
                self.readiness = LabReadiness {
                    layout_generation: self.layout.generation,
                    expected_participants: self.layout.participants.len(),
                    expected_visible: self.layout.participants.iter().filter(|participant| participant.viewport.visible).count(),
                    ..Default::default()
                };
                self.ready = false;
                self.ready_at_ms = None;
                self.agents_connected_at_ms = None;
                self.started_at_ms = now_ms();
                self.started = Instant::now();
                self.restart_pending = false;
                self.stop_started = None;
                self.apply_controls();
                if let Err(error) = self.start() {
                    self.fail(error);
                }
            }
            Err(error) => self.fail(error),
        }
    }

    fn expand(&mut self, index: usize, grid: bool) -> Result<(), String> {
        let selected = (!grid).then(|| {
            self.layout
                .participants
                .get(index)
                .map(|participant| participant.participant_id.clone())
                .ok_or_else(|| "область отсутствует".to_string())
        }).transpose()?;
        let next = compute_layout(
            &self.run_id,
            self.layout.generation + 1,
            self.layout.monitor,
            self.layout.dpi,
            self.options.agents,
            &self.options.engines,
            selected.as_deref(),
        )?;
        self.layout = next;
        write_layout(&self.run_dir, &self.layout)?;
        self.apply_controls();
        self.poll();
        Ok(())
    }

    fn fail(&mut self, error: String) {
        self.last_error = Some(error.clone());
        self.state = "failed".into();
        self.ready = false;
        append_log(&self.run_dir, &format!("FAIL {error}"));
        let _ = self.write_manifest(&read_participants(&self.run_dir, &self.layout, &self.expected_profiles), &[]);
        self.request_stop(false);
    }

    fn poll(&mut self) {
        if let Some(controller) = &mut self.controller {
            match controller.try_wait() {
                Ok(Some(status)) => {
                    append_log(&self.run_dir, &format!("controller exited status={status}"));
                    self.controller = None;
                    if self.stop_started.is_none() && status.code().unwrap_or(1) != 0 {
                        self.last_error = Some(format!("Controller завершился с кодом {}", status));
                        self.state = "failed".into();
                    }
                }
                Ok(None) => {}
                Err(error) => self.last_error = Some(format!("не удалось проверить Controller: {error}")),
            }
        }
        if self.controller.is_none() && self.stop_started.is_none() && self.state != "created" {
            self._job = None;
            self.request_stop(false);
        }
        if let Some(deadline) = self.stop_started {
            if deadline.elapsed() >= STOP_GRACE {
                if let Some(controller) = &mut self.controller {
                    let _ = controller.kill();
                    let _ = controller.wait();
                    self.controller = None;
                }
            }
            if self.controller.is_none() {
                self._job = None;
                if self.restart_pending {
                    self.restart_now();
                } else {
                    self.state = "stopped".into();
                    unsafe {
                        let _ = DestroyWindow(HWND(HOST_HWND.load(Ordering::SeqCst) as *mut _));
                    }
                }
                self.stop_started = None;
            }
        }
        let mut participants = read_participants(&self.run_dir, &self.layout, &self.expected_profiles);
        for participant in &mut participants {
            if participant.process_state != "exited" && !process_alive(participant.pid) {
                participant.process_state = "exited".into();
                participant.connected = false;
                participant.frontend_ready = false;
                participant.stage_ready = false;
            }
        }
        let mut visibility = self.check_visibility(&participants);
        if self.stop_started.is_none() {
            self.apply_window_layout(&participants, &mut visibility);
        }
        let connected = participants.iter().filter(|participant| participant.participant_id != "controller" && participant.connected).count();
        if connected == self.options.agents && self.agents_connected_at_ms.is_none() {
            self.agents_connected_at_ms = Some(now_ms());
        }
        self.readiness = compute_readiness(&self.layout, self.options.agents, &participants, &visibility);
        self.ready = self.controller.is_some()
            && self.stop_started.is_none()
            && self.readiness.processes
            && self.readiness.connections
            && self.readiness.layout
            && self.readiness.visibility;
        if self.ready {
            if self.ready_at_ms.is_none() {
                self.ready_at_ms = Some(now_ms());
            }
            self.state = "ready".into();
        } else if self.controller.is_some() && self.stop_started.is_none() && self.state != "failed" {
            self.state = "starting".into();
        }
        self.update_labels(&participants);
        let _ = self.write_manifest(&participants, &visibility);
    }

    fn apply_window_layout(&mut self, participants: &[ParticipantManifest], reports: &mut [VisibilityReport]) {
        for participant in participants {
            let Some(assigned) = self.layout.participant(&participant.participant_id) else { continue };
            if !participant_state_allows_actions(&participant.process_state, process_alive(participant.pid)) {
                continue;
            }
            if !assigned.viewport.visible {
                for window in &participant.windows {
                    let Some(actual) = crate::window::inspect_window(&window.kind, window.hwnd as isize) else { continue };
                    if actual.visible && validate_window_ownership(participant, window, &actual).is_ok() {
                        let _ = place_window(window.hwnd as isize, assigned.viewport.rect, false);
                    }
                }
                continue;
            }
            let Some(window) = primary_window(participant) else { continue };
            let Some(report) = reports.iter_mut().find(|report| {
                report.participant_id == participant.participant_id && report.kind == "primary"
            }) else { continue };
            if agent_owns_material_geometry(participant, window) {
                continue;
            }
            self.apply_primary_placement(participant, window, assigned.engine.as_deref(), report);
        }
    }

    fn apply_primary_placement(
        &mut self,
        participant: &ParticipantManifest,
        window: &crate::session::WindowManifest,
        engine: Option<&str>,
        report: &mut VisibilityReport,
    ) {
        let id = participant.participant_id.clone();
        let mut state = self.placements.get(&id).cloned().unwrap_or_else(|| {
            PlacementState::new(self.layout.generation, report.expected)
        });
        if state.generation != self.layout.generation || state.rect != report.expected {
            state = PlacementState::new(self.layout.generation, report.expected);
        }
        if report.fully_visible {
            let pending = state.pending.take();
            state.stabilized = true;
            state.failure_recorded = false;
            if let Some(pending) = pending {
                if pending.planned {
                    report.status = VisibilityStatus::Pass;
                    report.reason = Some("initial placement confirmed".into());
                    report.correction_count = 0;
                } else {
                    *report = pending.before.correction_update(
                        report,
                        VisibilityStatus::Recovered,
                        state.attempts,
                        pending.before.reason.clone(),
                    );
                    self.record_violation(report.clone());
                }
            }
            state.attempts = 0;
            self.placements.insert(id, state);
            return;
        }

        let mut original = report.clone();
        let mut planned = !state.stabilized;
        if let Some(pending) = state.pending.clone() {
            original = pending.before;
            planned = pending.planned;
            if pending.requested.elapsed() < PLACEMENT_CONFIRM_TIMEOUT {
                *report = original.correction_update(
                    report,
                    VisibilityStatus::Unknown,
                    if planned { 0 } else { state.attempts },
                    Some("placement confirmation pending".into()),
                );
                self.placements.insert(id, state);
                return;
            }
            state.pending = None;
        }

        let should_reposition = should_reposition(true, report.actual != Some(report.expected));
        let may_correct = state.attempts < MAX_PLACEMENT_CORRECTIONS
            && geometry_correction_useful(report)
            && (should_reposition || !report.window_visible)
            && window_may_be_shown(participant, window);
        if !may_correct {
            report.status = if report.window_present { VisibilityStatus::Fail } else { VisibilityStatus::Unknown };
            report.reason = Some(if state.attempts >= MAX_PLACEMENT_CORRECTIONS {
                "placement correction budget exhausted".into()
            } else if !window_may_be_shown(participant, window) {
                "closing or inactive player; ShowWindow rejected".into()
            } else {
                "geometry is correct; visibility offender requires no Z-order correction".into()
            });
            if state.stabilized && !state.failure_recorded {
                self.record_violation(report.clone());
                state.failure_recorded = true;
            }
            self.placements.insert(id, state);
            return;
        }

        let Some(actual) = crate::window::inspect_window(&window.kind, window.hwnd as isize) else {
            report.status = VisibilityStatus::Unknown;
            report.reason = Some("window disappeared before placement".into());
            self.placements.insert(id, state);
            return;
        };
        if let Err(error) = validate_window_ownership(participant, window, &actual) {
            report.status = VisibilityStatus::Unknown;
            report.reason = Some(format!("ownership rejected: {error}"));
            self.placements.insert(id, state);
            return;
        }
        if !process_alive(actual.owner_pid) {
            report.status = VisibilityStatus::Unknown;
            report.reason = Some("window owner process exited".into());
            self.placements.insert(id, state);
            return;
        }
        let placement = if engine == Some("native") {
            place_native_window(window.hwnd as isize, report.expected, true)
        } else {
            place_window(window.hwnd as isize, report.expected, true)
        };
        match placement {
            Ok(()) => {
                state.attempts = state.attempts.saturating_add(1);
                *report = original.correction_update(
                    report,
                    VisibilityStatus::Unknown,
                    if planned { 0 } else { state.attempts },
                    Some(if planned { "initial placement requested" } else { "correction requested" }.into()),
                );
                state.pending = Some(PendingPlacement {
                    before: original,
                    requested: Instant::now(),
                    planned,
                });
            }
            Err(error) => {
                report.status = VisibilityStatus::Fail;
                report.reason = Some(format!("async placement rejected: {error}"));
                if state.stabilized && !state.failure_recorded {
                    self.record_violation(report.clone());
                    state.failure_recorded = true;
                }
            }
        }
        self.placements.insert(id, state);
    }

    fn record_violation(&mut self, report: VisibilityReport) {
        append_log(
            &self.run_dir,
            &format!(
                "VISIBILITY {:?} participant={} hwnd={:#x} before={:?} after={:?} corrections={} generation={} reason={:?}",
                report.status,
                report.participant_id,
                report.hwnd,
                report.actual_before,
                report.actual_after,
                report.correction_count,
                report.layout_generation,
                report.reason,
            ),
        );
        if self.violations.len() == MAX_VIOLATION_HISTORY {
            self.violations.pop_front();
        }
        self.violations.push_back(report);
    }

    fn check_visibility(&self, participants: &[ParticipantManifest]) -> Vec<VisibilityReport> {
        let mut reports = Vec::new();
        for participant in &self.layout.participants {
            if !participant.viewport.visible {
                continue;
            }
            let Some(manifest) = participants.iter().find(|candidate| candidate.participant_id == participant.participant_id) else {
                let mut report = VisibilityReport::unavailable(
                    &participant.participant_id,
                    "primary",
                    participant.viewport.rect,
                    "participant manifest unavailable or invalid".into(),
                );
                report.layout_generation = self.layout.generation;
                reports.push(report);
                continue;
            };
            let mut report = if let Some(window) = primary_window(manifest) {
                let Some(actual) = crate::window::inspect_window(&window.kind, window.hwnd as isize) else {
                    let mut report = VisibilityReport::unavailable(
                        &participant.participant_id,
                        "primary",
                        participant.viewport.rect,
                        "primary window unavailable".into(),
                    );
                    report.hwnd = window.hwnd;
                    report.layout_generation = self.layout.generation;
                    reports.push(report);
                    continue;
                };
                if let Err(error) = validate_window_ownership(manifest, window, &actual) {
                    let mut report = VisibilityReport::unavailable(
                        &participant.participant_id,
                        "primary",
                        participant.viewport.rect,
                        format!("ownership rejected: {error}"),
                    );
                    report.hwnd = window.hwnd;
                    report.window_present = true;
                    report.layout_generation = self.layout.generation;
                    reports.push(report);
                    continue;
                }
                coverage(
                    &participant.participant_id,
                    "primary",
                    window.hwnd as isize,
                    participant.viewport.rect,
                )
            } else {
                VisibilityReport::unavailable(
                    &participant.participant_id,
                    "primary",
                    participant.viewport.rect,
                    "visible primary window unavailable".into(),
                )
            };
            report.layout_generation = self.layout.generation;
            if let Some(actual_rect) = report.actual {
                report.overlap = participants.iter().any(|other| {
                    other.participant_id != participant.participant_id
                        && other.windows.iter().any(|other_window| {
                            other_window.hwnd as i64 != report.hwnd
                                && crate::window::inspect_window("overlap", other_window.hwnd as isize)
                                    .is_some_and(|actual| {
                                        actual.visible && actual.rect.intersection(actual_rect).is_some()
                                    })
                        })
                });
                report.fully_visible &= !report.overlap;
                if report.overlap {
                    report.offenders.push("пересечение с поверхностью другого участника".into());
                }
                report.finish_observation();
            }
            reports.push(report);
        }
        reports
    }

    fn update_labels(&self, participants: &[ParticipantManifest]) {
        for (index, control) in self.controls.iter().enumerate() {
            let Some(assigned) = self.layout.participants.get(index) else { continue };
            let role = if index == 0 { "Operator" } else { &format!("Agent {index}") };
            let engine = assigned.engine.as_deref().unwrap_or("auto");
            let state = participants
                .iter()
                .find(|participant| participant.participant_id == assigned.participant_id)
                .map(|participant| {
                    format!(
                        "{} · {}{}",
                        participant.process_state,
                        if participant.connected { "online" } else { "offline" },
                        if participant.stage_ready { " · stage" } else { "" }
                    )
                })
                .unwrap_or_else(|| "ожидание".into());
            unsafe {
                let _ = SetWindowTextW(HWND(control.label as *mut _), PCWSTR(wide(&format!("{role} · {engine} · {state}")).as_ptr()));
            }
        }
    }

    fn write_manifest(&mut self, participants: &[ParticipantManifest], visibility: &[VisibilityReport]) -> Result<(), String> {
        let manifest = LabManifest {
            schema: crate::session::MANIFEST_SCHEMA,
            session_id: self.run_id.clone(),
            run_dir: self.run_dir.clone(),
            layout_path: self.run_dir.join("layout.json"),
            lab_pid: std::process::id(),
            controller_pid: self.controller.as_ref().map(Child::id),
            state: self.state.clone(),
            ready: self.ready,
            started_at_ms: self.started_at_ms,
            ready_at_ms: self.ready_at_ms,
            agents_connected_at_ms: self.agents_connected_at_ms,
            participants: participants.to_vec(),
            visibility: visibility.to_vec(),
            readiness: self.readiness.clone(),
            violations: self.violations.iter().cloned().collect(),
            last_error: self.last_error.clone(),
        };
        write_lab_manifest(&self.run_dir, &manifest).map(|_| ())
    }
}

pub fn run(options: HostOptions) -> Result<i32, String> {
    validate_options(&options)?;
    let _instance = acquire_lab_instance()?;
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            .map_err(|error| format!("DPI awareness: {error}"))?;
    }
    let monitor = select_monitor(options.monitor.as_deref())?;
    let instance = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: HINSTANCE(instance.0),
        lpszClassName: PCWSTR(wide(HOST_CLASS).as_ptr()),
        hbrBackground: HBRUSH(16 as *mut _),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err("RegisterClassW(PresentatorVisualTestLab) failed".into());
    }
    let background = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(wide(HOST_CLASS).as_ptr()),
            PCWSTR(wide("Presentator Visual Test Lab background").as_ptr()),
            WS_POPUP,
            monitor.x,
            monitor.y,
            monitor.width,
            monitor.height,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )
    }
    .map_err(|error| format!("CreateWindowExW(Visual Lab background): {error}"))?;
    BACKGROUND_HWND.store(background.0 as isize, Ordering::SeqCst);
    let host = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            PCWSTR(wide(HOST_CLASS).as_ptr()),
            PCWSTR(wide("Presentator Visual Test Lab").as_ptr()),
            WS_POPUP,
            monitor.x,
            monitor.y,
            monitor.width,
            monitor.height,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )
    }
    .map_err(|error| format!("CreateWindowExW(Visual Lab chrome): {error}"))?;
    HOST_HWND.store(host.0 as isize, Ordering::SeqCst);
    let dpi = unsafe { GetDpiForWindow(host) }.max(96);
    let mut state = HostState::new(options, monitor, dpi)?;
    state.create_controls(host)?;
    HOST.set(Mutex::new(state)).map_err(|_| "Visual Lab уже запущена".to_string())?;
    unsafe {
        let _ = SetTimer(host, TIMER_ID, 250, None);
        let _ = ShowWindow(background, SW_SHOW);
        let _ = ShowWindow(host, SW_SHOW);
        let _ = UpdateWindow(background);
        let _ = UpdateWindow(host);
        let _ = SetWindowPos(background, HWND_BOTTOM, monitor.x, monitor.y, monitor.width, monitor.height, SWP_NOACTIVATE);
    }
    append_log(&HOST.get().unwrap().lock().unwrap().run_dir, "Visual Test Lab created");
    if HOST.get().unwrap().lock().unwrap().options.auto_start {
        if let Err(error) = HOST.get().unwrap().lock().unwrap().start() {
            HOST.get().unwrap().lock().unwrap().fail(error);
        }
    }
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    if let Some(host) = HOST.get() {
        let mut state = host.lock().unwrap_or_else(|error| error.into_inner());
        state.request_stop(false);
        let deadline = Instant::now() + STOP_GRACE;
        while state.controller.is_some() && Instant::now() < deadline {
            state.poll();
            std::thread::sleep(Duration::from_millis(25));
        }
        if state.state == "failed" || state.last_error.is_some() {
            return Ok(2);
        }
    }
    Ok(0)
}

pub fn request_external_shutdown(run_dir: &Path) -> Result<(), String> {
    let request_id = format!("{}-{}", timestamp_id(), std::process::id());
    let text = format!("{{\"schema\":1,\"action\":\"shutdown\",\"request_id\":\"{request_id}\"}}\n");
    crate::session::write_atomic(&run_dir.join("shutdown.request"), text.as_bytes())
}

pub fn request_layout(run_dir: &Path, participant: Option<&str>) -> Result<String, String> {
    let request_id = format!("layout-{}-{}", now_ms(), std::process::id());
    let request = serde_json::json!({
        "schema": 1,
        "request_id": request_id,
        "action": if participant.is_some() { "expand" } else { "grid" },
        "participant": participant,
    });
    crate::session::write_atomic(
        &run_dir.join("control.request"),
        serde_json::to_vec(&request).map_err(|error| error.to_string())?.as_slice(),
    )?;
    Ok(request_id)
}

fn acquire_lab_instance() -> Result<LabInstance, String> {
    unsafe {
        let handle = CreateMutexW(None, true, PCWSTR(wide("Local\\PresentatorVisualTestLab").as_ptr()))
            .map_err(|error| format!("не удалось создать Visual Lab instance mutex: {error}"))?;
        if windows::Win32::Foundation::GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return Err("другая Presentator Visual Test Lab уже запущена; сначала завершите её".into());
        }
        Ok(LabInstance(handle))
    }
}

fn validate_options(options: &HostOptions) -> Result<(), String> {
    if !(1..=3).contains(&options.agents) {
        return Err("Agents должен быть от 1 до 3".into());
    }
    if options.engines.len() != options.agents {
        return Err("Engines должен содержать по одному движку на каждого Agent".into());
    }
    for engine in &options.engines {
        if !matches!(engine.to_ascii_lowercase().as_str(), "pse" | "native") {
            return Err(format!("движок {engine:?} не поддерживается Visual Lab: допустимы PSE, Native"));
        }
    }
    Ok(())
}

fn select_monitor(device: Option<&str>) -> Result<Rect, String> {
    let monitors = presentator_platform_windows::display::list();
    if monitors.is_empty() {
        return Err("физические мониторы не найдены".into());
    }
    let selected = device
        .and_then(|value| {
            value
                .parse::<usize>()
                .ok()
                .and_then(|index| index.checked_sub(1).and_then(|index| monitors.get(index)))
                .or_else(|| monitors.iter().find(|monitor| monitor.device == value))
        })
        .cloned()
        .unwrap_or_else(|| monitors[0].clone());
    let point = windows::Win32::Foundation::POINT {
        x: selected.rect.0 + selected.rect.2 / 2,
        y: selected.rect.1 + selected.rect.3 / 2,
    };
    unsafe {
        let handle: HMONITOR = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !GetMonitorInfoW(handle, &mut info).as_bool() {
            return Err("GetMonitorInfoW failed".into());
        }
        Rect::new(
            info.rcWork.left,
            info.rcWork.top,
            info.rcWork.right - info.rcWork.left,
            info.rcWork.bottom - info.rcWork.top,
        )
    }
}

fn participant_state_allows_actions(state: &str, process_alive: bool) -> bool {
    process_alive && matches!(state, "starting" | "running")
}

fn compute_readiness(
    layout: &LabLayout,
    expected_agents: usize,
    participants: &[ParticipantManifest],
    visibility: &[VisibilityReport],
) -> LabReadiness {
    let expected = layout.participants.len();
    let expected_visible = layout.participants.iter().filter(|participant| participant.viewport.visible).count();
    let processes = participants.len() == expected
        && participants.iter().all(|participant| {
            participant.pid != 0
                && matches!(participant.process_state.as_str(), "starting" | "running")
                && participant.frontend_ready
        });
    let connections = participants.len() == expected
        && participants.iter().filter(|participant| participant.participant_id != "controller").count()
            == expected_agents
        && participants.iter().all(|participant| {
            participant.participant_id == "controller" || participant.connected
        });
    let layout_ready = participants.len() == expected
        && participants.iter().all(|participant| {
            participant.stage_ready
                && layout.participant(&participant.participant_id)
                    .is_some_and(|assigned| assigned.viewport == participant.viewport)
        });
    let visible = visibility.iter().filter(|report| {
        report.kind == "primary"
            && report.fully_visible
            && matches!(report.status, VisibilityStatus::Pass | VisibilityStatus::Recovered)
            && layout.participant(&report.participant_id)
                .is_some_and(|participant| participant.viewport.visible)
    }).count();
    let visibility_ready = visible == expected_visible
        && layout.participants.iter().filter(|participant| participant.viewport.visible).all(|participant| {
            visibility.iter().any(|report| {
                report.participant_id == participant.participant_id
                    && report.kind == "primary"
                    && report.fully_visible
                    && matches!(report.status, VisibilityStatus::Pass | VisibilityStatus::Recovered)
            })
        });
    LabReadiness {
        processes,
        connections,
        layout: layout_ready,
        visibility: visibility_ready,
        layout_generation: layout.generation,
        expected_participants: expected,
        expected_visible,
        visible,
    }
}

fn should_reposition(is_primary: bool, actual_outside: bool) -> bool {
    is_primary && actual_outside
}

pub(crate) fn agent_main_is_actual_surface(window: &crate::session::WindowManifest) -> bool {
    crate::window::inspect_window("main-observation", window.hwnd as isize)
        .is_some_and(|actual| actual.visible && !actual.minimized)
}

fn surface_state_allows_primary(minimized: bool) -> bool {
    !minimized
}

fn agent_owns_material_geometry(
    participant: &ParticipantManifest,
    window: &crate::session::WindowManifest,
) -> bool {
    window.kind == "stage" && participant.render.is_some()
}

pub(crate) fn primary_window(manifest: &ParticipantManifest) -> Option<&crate::session::WindowManifest> {
    primary_window_with(manifest, |kind, hwnd| crate::window::inspect_window(kind, hwnd))
}

fn primary_window_with(
    manifest: &ParticipantManifest,
    inspect: impl Fn(&str, isize) -> Option<crate::session::WindowManifest>,
) -> Option<&crate::session::WindowManifest> {
    if manifest.participant_id == "controller" {
        return manifest.windows.iter().find(|window| window.kind == "main");
    }
    let active_pse = manifest.render.as_ref().is_some_and(|render| {
        render.engine == "pse" && render.ready && render.show_id != 0 && render.generation != 0
    });
    let preferred: &[&str] = if active_pse {
        &["pse"]
    } else {
        match manifest.engine.as_deref() {
            Some("native") => &["native", "video", "stage", "main"],
            Some("pse") => &["video", "pse", "main", "stage"],
            _ => &["video", "stage", "main"],
        }
    };
    for kind in preferred {
        if let Some(window) = manifest.windows.iter().find(|window| {
            window.kind == *kind
                && inspect(&window.kind, window.hwnd as isize)
                    .is_some_and(|actual| surface_state_allows_primary(actual.minimized))
                && (window.kind != "main" || agent_main_is_actual_surface(window))
                && (window.kind != "native"
                    || (window.player.is_some()
                        && window.player == manifest.native_player
                        && window.player.as_ref().is_some_and(|player| !player.closing)))
        }) {
            return Some(window);
        }
    }
    None
}

pub fn background_primary_ready(manifest: &ParticipantManifest) -> bool {
    let lifecycle_ready = manifest.lifecycle.as_ref().is_some_and(|lifecycle| {
        lifecycle.background_painted == Some(true)
            && lifecycle.background_visible == Some(true)
    });
    let stage_visible = manifest.windows.iter().any(|window| {
        window.kind == "stage" && window.visible && !window.minimized
    });
    let stale_player_visible = manifest.windows.iter().any(|window| {
        matches!(window.kind.as_str(), "pse" | "native")
            && window.visible
            && !window.minimized
    });
    manifest.render.is_none() && lifecycle_ready && stage_visible && !stale_player_visible
}

fn process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0;
        let result = GetExitCodeProcess(process, &mut code).is_ok() && code == 259;
        let _ = CloseHandle(process);
        result
    }
}

fn create_job() -> Result<JobHandle, String> {
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).map_err(|error| error.to_string())?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if let Err(error) = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) {
            let _ = CloseHandle(job);
            return Err(error.to_string());
        }
        Ok(JobHandle(job.0 as usize))
    }
}

fn assign_child(job: &JobHandle, child: &Child) -> bool {
    use std::os::windows::io::AsRawHandle;
    unsafe { AssignProcessToJobObject(HANDLE(job.0 as *mut _), HANDLE(child.as_raw_handle())).is_ok() }
}

fn request_controller_close(pid: u32, run_dir: &Path) {
    let main = participant_path(run_dir, "controller");
    let hwnd = std::fs::read_to_string(main)
        .ok()
        .and_then(|text| serde_json::from_str::<ParticipantManifest>(&text).ok())
        .and_then(|manifest| manifest.windows.into_iter().find(|window| window.kind == "main"))
        .map(|window| window.hwnd as isize)
        .unwrap_or(0);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(HWND(hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return;
    }
    for window in enumerate_pid_windows(pid) {
        if window.visible {
            unsafe {
                let _ = PostMessageW(HWND(window.hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn child_window(class: &str, text: &str, style: WINDOW_STYLE, parent: HWND, id: usize) -> Result<HWND, String> {
    let instance = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(wide(class).as_ptr()),
            PCWSTR(wide(text).as_ptr()),
            style,
            0,
            0,
            1,
            1,
            parent,
            HMENU(id as *mut _),
            HINSTANCE(instance.0),
            None,
        )
    }
    .map_err(|error| format!("CreateWindowExW({class}): {error}"))?;
    if let Some(font) = FONT.get() {
        unsafe {
            SendMessageW(hwnd, WM_SETFONT, WPARAM(font.0.0 as usize), LPARAM(1));
        }
    }
    Ok(hwnd)
}

fn place_child(hwnd: isize, x: i32, y: i32, width: i32, height: i32, visible: bool) {
    if hwnd == 0 {
        return;
    }
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width.max(1),
            height.max(1),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

fn find_child(parent: HWND, id: usize) -> isize {
    unsafe { GetDlgItem(parent, id as i32).unwrap_or_default().0 as isize }
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_CTLCOLORSTATIC => {
            unsafe {
                let hdc = windows::Win32::Graphics::Gdi::HDC(wparam.0 as *mut _);
                let _ = SetTextColor(hdc, windows::Win32::Foundation::COLORREF(0x00ff_ffff));
                let _ = SetBkMode(hdc, TRANSPARENT);
                LRESULT(GetStockObject(BLACK_BRUSH).0 as isize)
            }
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xffff;
            if let Some(host) = HOST.get() {
                let mut state = host.lock().unwrap_or_else(|error| error.into_inner());
                let result = match id {
                    ID_START => state.start(),
                    ID_STOP => {
                        state.request_stop(false);
                        Ok(())
                    }
                    ID_RESTART => {
                        state.request_stop(true);
                        Ok(())
                    }
                    ID_GRID => state.expand(0, true),
                    ID_EXPAND..=203 => state.expand(id - ID_EXPAND, false),
                    _ => Ok(()),
                };
                if let Err(error) = result {
                    state.fail(error);
                }
                drop(state);
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_ID => {
            if let Some(host) = HOST.get() {
                host.lock().unwrap_or_else(|error| error.into_inner()).poll();
            }
            if shutdown_requested() {
                if let Some(host) = HOST.get() {
                    host.lock().unwrap_or_else(|error| error.into_inner()).request_stop(false);
                }
            }
            control_requested();
            LRESULT(0)
        }
        WM_CLOSE => {
            if let Some(host) = HOST.get() {
                host.lock().unwrap_or_else(|error| error.into_inner()).request_stop(false);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                KillTimer(hwnd, TIMER_ID).ok();
                let background = BACKGROUND_HWND.swap(0, Ordering::SeqCst);
                if background != 0 {
                    let _ = DestroyWindow(HWND(background as *mut _));
                }
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn control_requested() {
    let Some(host) = HOST.get() else { return };
    let run_dir = host.lock().unwrap_or_else(|error| error.into_inner()).run_dir.clone();
    let path = run_dir.join("control.request");
    let Ok(text) = std::fs::read_to_string(path) else { return };
    let Ok(request) = serde_json::from_str::<serde_json::Value>(&text) else { return };
    let Some(request_id) = request.get("request_id").and_then(serde_json::Value::as_str) else { return };
    let handled_path = run_dir.join("control.handled");
    if std::fs::read_to_string(&handled_path).ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|handled| handled.get("request_id").and_then(serde_json::Value::as_str).map(str::to_string))
        .as_deref() == Some(request_id)
    {
        return;
    }
    let action = request.get("action").and_then(serde_json::Value::as_str).unwrap_or_default();
    let participant = request.get("participant").and_then(serde_json::Value::as_str);
    let result = {
        let mut state = host.lock().unwrap_or_else(|error| error.into_inner());
        match action {
            "expand" => state.layout.participants.iter().position(|candidate| {
                Some(candidate.participant_id.as_str()) == participant
            }).ok_or_else(|| "неизвестная область для разворачивания".to_string())
                .and_then(|index| state.expand(index, false)),
            "grid" => state.expand(0, true),
            _ => Err(format!("неизвестное Visual Lab action: {action}")),
        }
    };
    let handled = serde_json::json!({
        "request_id": request_id,
        "action": action,
        "status": if result.is_ok() { "confirmed" } else { "failed" },
        "error": result.as_ref().err().cloned(),
        "handled_at_ms": now_ms(),
    });
    if let Ok(bytes) = serde_json::to_vec(&handled) {
        let _ = crate::session::write_atomic(&handled_path, &bytes);
    }
}

fn shutdown_requested() -> bool {
    let Some(host) = HOST.get() else { return false };
    let run_dir = host.lock().unwrap_or_else(|error| error.into_inner()).run_dir.clone();
    let path = run_dir.join("shutdown.request");
    if !path.exists() {
        return false;
    }
    let marker = run_dir.join("shutdown.handled");
    if marker.exists() {
        return false;
    }
    let _ = crate::session::write_atomic(&marker, b"shutdown accepted\n");
    true
}

fn append_log(run_dir: &Path, line: &str) {
    let path = run_dir.join("test-lab.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(file, "{} {line}", now_ms());
    }
}

fn reserve_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
        .map_err(|error| format!("не удалось зарезервировать loopback port: {error}"))?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    drop(listener);
    Ok(port)
}

fn timestamp_id() -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    format!("{seconds}")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::{agent_owns_material_geometry, background_primary_ready, compute_readiness, participant_state_allows_actions, primary_window_with, should_reposition, surface_state_allows_primary};
    use crate::geometry::{compute_layout, LabLayout, Rect};
    use crate::session::{LifecycleManifest, ParticipantManifest, RenderManifest, WindowManifest};
    use crate::window::{VisibilityReport, VisibilityStatus};

    #[test]
    fn minimized_surface_is_rejected_but_hidden_stage_may_be_restored() {
        assert!(!surface_state_allows_primary(true));
        assert!(surface_state_allows_primary(false));
    }

    #[test]
    fn minimized_nonprimary_agent_main_is_never_restored_by_host() {
        assert!(!should_reposition(false, true));
        assert!(!should_reposition(false, false));
    }

    #[test]
    fn primary_surface_is_repositioned_only_when_rect_differs() {
        assert!(should_reposition(true, true));
        assert!(!should_reposition(true, false));
    }

    fn layout(generation: u64, expanded: Option<&str>) -> LabLayout {
        compute_layout(
            "readiness-test",
            generation,
            Rect::new(0, 0, 1920, 1080).unwrap(),
            96,
            3,
            &["pse".into(), "native".into(), "pse".into()],
            expanded,
        )
        .unwrap()
    }

    fn participants(layout: &LabLayout) -> Vec<ParticipantManifest> {
        layout
            .participants
            .iter()
            .enumerate()
            .map(|(index, assigned)| ParticipantManifest {
                schema: crate::session::MANIFEST_SCHEMA,
                session_id: layout.session_id.clone(),
                participant_id: assigned.participant_id.clone(),
                pid: 100 + index as u32,
                profile: format!("profile-{index}"),
                agent_id: (index > 0).then(|| format!("agent-{index}")),
                engine: assigned.engine.clone(),
                native_player: None,
                render: None,
                lifecycle: None,
                process_state: "running".into(),
                connected: index > 0,
                frontend_ready: true,
                stage_ready: true,
                viewport: assigned.viewport.clone(),
                windows: Vec::new(),
                updated_at_ms: 1,
                last_error: None,
            })
            .collect()
    }

    fn visible_reports(layout: &LabLayout) -> Vec<VisibilityReport> {
        layout
            .participants
            .iter()
            .filter(|participant| participant.viewport.visible)
            .map(|participant| {
                let mut report = VisibilityReport::unavailable(
                    &participant.participant_id,
                    "primary",
                    participant.viewport.rect,
                    "test".into(),
                );
                report.window_present = true;
                report.window_visible = true;
                report.actual = Some(participant.viewport.rect);
                report.positioned = true;
                report.visible_points = 9;
                report.fully_visible = true;
                report.status = VisibilityStatus::Pass;
                report.layout_generation = layout.generation;
                report
            })
            .collect()
    }

    #[test]
    fn active_pse_never_falls_back_to_background_stage() {
        let mut manifest = participants(&layout(1, None)).remove(1);
        let rect = manifest.viewport.rect;
        manifest.windows = vec![
            WindowManifest {
                kind: "main".into(),
                hwnd: 101,
                owner_pid: manifest.pid,
                rect,
                visible: true,
                minimized: true,
                topmost: false,
                class: "Tauri Window".into(),
                player: None,
            },
            WindowManifest {
                kind: "pse".into(),
                hwnd: 101,
                owner_pid: manifest.pid,
                rect,
                visible: true,
                minimized: true,
                topmost: false,
                class: "Tauri Window".into(),
                player: None,
            },
            WindowManifest {
                kind: "stage".into(),
                hwnd: 102,
                owner_pid: manifest.pid,
                rect,
                visible: true,
                minimized: false,
                topmost: false,
                class: "PresentatorAgentNativeStage".into(),
                player: None,
            },
        ];
        let windows = manifest.windows.clone();
        let inspect = |kind: &str, hwnd: isize| windows.iter().find(|window| window.hwnd == hwnd as i64 && window.kind == kind).cloned();
        assert_eq!(primary_window_with(&manifest, inspect).map(|window| window.kind.as_str()), Some("stage"));
        manifest.render = Some(RenderManifest {
            engine: "pse".into(),
            show_id: 10,
            generation: 3,
            ready: true,
            ..Default::default()
        });
        let windows = manifest.windows.clone();
        let inspect = |kind: &str, hwnd: isize| windows.iter().find(|window| window.hwnd == hwnd as i64 && window.kind == kind).cloned();
        assert!(primary_window_with(&manifest, inspect).is_none());
        manifest.windows[1].minimized = false;
        let windows = manifest.windows.clone();
        let inspect = |kind: &str, hwnd: isize| windows.iter().find(|window| window.hwnd == hwnd as i64 && window.kind == kind).cloned();
        assert_eq!(primary_window_with(&manifest, inspect).map(|window| window.kind.as_str()), Some("pse"));
    }

    #[test]
    fn background_primary_rejects_stale_pse_until_stage_manifest_is_current() {
        let mut manifest = participants(&layout(1, None)).remove(1);
        manifest.lifecycle = Some(LifecycleManifest {
            background_painted: Some(true),
            background_visible: Some(true),
            ..Default::default()
        });
        manifest.windows = vec![
            WindowManifest {
                kind: "stage".into(),
                visible: true,
                ..Default::default()
            },
            WindowManifest {
                kind: "pse".into(),
                visible: true,
                ..Default::default()
            },
        ];
        assert!(!background_primary_ready(&manifest));
        manifest.windows[1].minimized = true;
        assert!(background_primary_ready(&manifest));
        manifest.render = Some(RenderManifest::default());
        assert!(!background_primary_ready(&manifest));
    }

    #[test]
    fn material_stage_geometry_is_not_moved_before_prepare() {
        let mut manifest = participants(&layout(1, None)).remove(1);
        let window = WindowManifest {
            kind: "stage".into(),
            ..Default::default()
        };
        assert!(!agent_owns_material_geometry(&manifest, &window));
        manifest.render = Some(RenderManifest::default());
        assert!(agent_owns_material_geometry(&manifest, &window));
    }

    #[test]
    fn r05_exited_participant_is_not_actionable_or_ready() {
        let layout = layout(1, None);
        let mut participants = participants(&layout);
        participants[2].process_state = "exited".into();
        participants[2].connected = false;
        participants[2].frontend_ready = false;
        participants[2].stage_ready = false;
        let readiness = compute_readiness(&layout, 3, &participants, &visible_reports(&layout));
        assert!(!readiness.processes);
        assert!(!participant_state_allows_actions("exited", true));
        assert!(!participant_state_allows_actions("running", false));
    }

    #[test]
    fn r06_expand_preserves_readiness_for_visible_layout() {
        let expanded = layout(2, Some("agent-02"));
        let readiness = compute_readiness(&expanded, 3, &participants(&expanded), &visible_reports(&expanded));
        assert_eq!(readiness.expected_participants, 4);
        assert_eq!(readiness.expected_visible, 1);
        assert_eq!(readiness.visible, 1);
        assert!(readiness.processes && readiness.connections && readiness.layout && readiness.visibility);
    }

    #[test]
    fn r07_restore_preserves_readiness_for_all_visible_participants() {
        let restored = layout(3, None);
        let readiness = compute_readiness(&restored, 3, &participants(&restored), &visible_reports(&restored));
        assert_eq!(readiness.expected_visible, 4);
        assert_eq!(readiness.visible, 4);
        assert!(readiness.processes && readiness.connections && readiness.layout && readiness.visibility);
    }

    #[test]
    fn five_expand_restore_cycles_keep_participant_identity_and_readiness() {
        let mut generation = 1;
        for selected in ["controller", "agent-01", "agent-02", "agent-03", "controller"] {
            generation += 1;
            let expanded = layout(generation, Some(selected));
            let expanded_readiness = compute_readiness(
                &expanded,
                3,
                &participants(&expanded),
                &visible_reports(&expanded),
            );
            assert!(expanded_readiness.visibility && expanded_readiness.processes && expanded_readiness.connections);
            generation += 1;
            let restored = layout(generation, None);
            let restored_readiness = compute_readiness(
                &restored,
                3,
                &participants(&restored),
                &visible_reports(&restored),
            );
            assert!(restored_readiness.visibility && restored_readiness.layout);
            assert_eq!(restored.expanded, None);
        }
    }
}

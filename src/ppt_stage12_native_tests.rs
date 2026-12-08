//! Stage 12: actual PowerPoint COM integration. NOT mocked.
//! Tests are ignored by default; they create an actual slideshow window.
//! Run only on a Windows test account without other POWERPNT processes.
use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn preflight() -> PathBuf {
    assert_eq!(
        std::env::var("PRESENTATOR_STAGE12_NATIVE").ok().as_deref(),
        Some("I_UNDERSTAND"),
        "Native PowerPoint tests require explicit opt-in via scripts/verify_stage12.ps1 -Native"
    );
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/stage12_three_slides.pptx");
    assert!(fixture.is_file(), "Missing PowerPoint fixture: {}", fixture.display());
    fixture
}

fn await_event(
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    sid: u64,
    label: &str,
    accept: impl Fn(&PptEvent) -> bool,
) {
    await_event_with_previous(rx, sid, None, label, accept);
}

fn await_event_with_previous(
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    sid: u64,
    previous_sid: Option<u64>,
    label: &str,
    accept: impl Fn(&PptEvent) -> bool,
) {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let left = until.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "PowerPoint timeout waiting for {label}");
        let (actual_sid, event) = rx.recv_timeout(left)
            .unwrap_or_else(|e| panic!("PowerPoint timeout or disconnect waiting for {label}: {e}"));
        // A previous worker may already have queued events before restart.
        // Those events cannot prove readiness or failure of the new session.
        if actual_sid != sid && Some(actual_sid) == previous_sid {
            println!("Ignoring previous PowerPoint session {actual_sid} while waiting for {label}");
            continue;
        }
        assert_eq!(actual_sid, sid, "event from unexpected presentation");
        println!("PowerPoint received event while waiting for {label}");
        if let PptEvent::Error(e) = &event {
            panic!("PowerPoint error while waiting for {label}: {e}");
        }
        if accept(&event) { return; }
    }
}

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: scripts/verify_stage12.ps1 -Native"]
fn stage12_native_ppt_three_slides_navigation_and_close() {
    let fixture = preflight();
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    const SID: u64 = 9012;
    host.open(SID, &fixture, true, "", None, 480).expect("bridge worker must start");
    await_event(&rx, SID, "Ready(3) with a valid slideshow HWND", |e| match e {
        PptEvent::Ready(3, hwnd) => {
            assert_ne!(*hwnd, 0, "PowerPoint must provide a slideshow HWND for focus monitoring");
            true
        }
        _ => false,
    });
    host.goto(2);
    await_event(&rx, SID, "Goto(2)", |e| matches!(e, PptEvent::Pos(2, 3)));
    host.prev();
    await_event(&rx, SID, "Prev->1", |e| matches!(e, PptEvent::Pos(1, 3)));
    host.goto(3);
    await_event(&rx, SID, "Goto(3)", |e| matches!(e, PptEvent::Pos(3, 3)));
    stage87_close(&host, &rx, SID);
    assert_eq!(host.current.load(Ordering::SeqCst), 0);
    host.shutdown();
}

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: scripts/verify_stage12.ps1 -Native"]
fn stage12_native_ppt_missing_file_then_recover() {
    let fixture = preflight();
    let absent = std::env::temp_dir().join(format!(
        "presentator_stage12_absent_{}_{}.pptx", std::process::id(), now_ms()
    ));
    assert!(!absent.exists(), "Unexpected test collision: {}", absent.display());
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    const BAD: u64 = 9121;
    const GOOD: u64 = 9122;
    host.open(BAD, &absent, true, "", None, 480).unwrap();
    let (sid, ev) = rx.recv_timeout(Duration::from_secs(30))
        .expect("PowerPoint must report missing file");
    assert_eq!(sid, BAD);
    match ev {
        PptEvent::Error(message) => assert!(!message.trim().is_empty()),
        _ => panic!("Expected error for missing presentation"),
    }
    host.open(GOOD, &fixture, true, "", None, 480).unwrap();
    await_event(&rx, GOOD, "recovery Ready(3)", |e| matches!(e, PptEvent::Ready(3, _)));
    host.close();
    host.shutdown();
}

fn stage87_pause(point: &str) {
    let key = format!("PRESENTATOR_STAGE87_{}", point.to_ascii_uppercase());
    if let Some(ms) = std::env::var(key).ok().and_then(|value| value.parse::<u64>().ok()) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

fn stage87_close(host: &Host, rx: &mpsc::Receiver<(u64, PptEvent)>, sid: u64) {
    for attempt in 1..=3 {
        host.close_generation(sid);
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "Close was not confirmed after attempt {attempt}");
            let (actual, event) = rx.recv_timeout(left).unwrap();
            assert_eq!(actual, sid, "event from unexpected presentation");
            match event {
                PptEvent::Closed => return,
                PptEvent::CloseFailed(error) => {
                    eprintln!("STAGE87 PPT sid={sid} CloseFailed attempt={attempt}: {error}");
                    break;
                }
                PptEvent::Error(error) => panic!("PowerPoint error during Close: {error}"),
                _ => {}
            }
        }
    }
    panic!("PowerPoint did not release the document after three Close attempts");
}

#[test]
#[ignore = "requires real PowerPoint and an isolated Windows desktop"]
fn stage87_native_ppt_repeated_open_close_releases_document() {
    let fixture = preflight();
    stage87_pause("baseline");
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
    }
    let mut path = std::env::temp_dir().join(format!("presentator_stage87_{}.pptx", crate::net::unique_prefix()));
    std::fs::copy(fixture, &path).unwrap();
    let mut cleanup = Temp(path.clone());
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| {
        eprintln!("STAGE87 PPT sid={sid} event={}", event_label(&event));
        let _ = tx.send((sid, event));
    });
    for cycle in 0..6u64 {
        let sid = 8700 + cycle;
        host.open(sid, &path, true, "", None, 480).unwrap();
        if cycle % 2 == 1 {
            await_event(&rx, sid, "Ready before Close", |event| matches!(event, PptEvent::Ready(3, hwnd) if *hwnd != 0));
        }
        stage87_close(&host, &rx, sid);
        let next = path.with_file_name(format!("presentator_stage87_next_{}.pptx", crate::net::unique_prefix()));
        std::fs::rename(&path, &next).expect("PowerPoint must release the source after Closed");
        path = next;
        cleanup.0 = path.clone();
    }
    host.shutdown();
    stage87_pause("after");
}

fn wait_for_process_exit(pid: u32) {
    use std::process::Command;

    let filter = format!("PID eq {pid}");
    let needle = format!("\"{pid}\"");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let output = Command::new("tasklist.exe")
            .args(["/FI", filter.as_str(), "/FO", "CSV", "/NH"])
            .output()
            .expect("tasklist.exe must be available to verify the PowerPoint process exit");
        assert!(output.status.success(), "tasklist.exe failed while checking PowerPoint PID {pid}");
        if !String::from_utf8_lossy(&output.stdout).contains(&needle) {
            return;
        }
        assert!(Instant::now() < deadline, "PowerPoint process {pid} did not exit after Host::restart");
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[test]
#[ignore = "terminates the PowerPoint process started by this test; run only on an isolated test desktop via scripts/verify_stage14.ps1 -Native"]
fn stage14_native_ppt_process_termination_then_reopen() {
    let fixture = preflight();
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    const BEFORE: u64 = 14101;
    const AFTER: u64 = 14102;

    host.open(BEFORE, &fixture, true, "", None, 480).expect("initial bridge must start");
    await_event(&rx, BEFORE, "initial Ready(3)", |e| matches!(e, PptEvent::Ready(3, _)));

    let pid = host.pid.load(Ordering::SeqCst);
    assert_ne!(pid, 0, "PowerPoint process ID must be recorded before restart");
    host.restart();
    wait_for_process_exit(pid);

    host.open(AFTER, &fixture, true, "", None, 480).expect("bridge must start after PowerPoint termination");
    await_event_with_previous(&rx, AFTER, Some(BEFORE), "Ready(3) after restart", |e| matches!(e, PptEvent::Ready(3, _)));
    host.goto(2);
    await_event_with_previous(&rx, AFTER, Some(BEFORE), "Goto(2) after restart", |e| matches!(e, PptEvent::Pos(2, 3)));
    host.close();
    host.shutdown();
}

#[test]
fn stage14_wait_ignores_previous_session_but_requires_current_ready() {
    let (tx, rx) = mpsc::channel();
    tx.send((1, PptEvent::Ready(3, 0))).unwrap();
    tx.send((1, PptEvent::Error("previous process stopped".into()))).unwrap();
    tx.send((2, PptEvent::Ready(3, 0))).unwrap();
    await_event_with_previous(&rx, 2, Some(1), "current Ready", |e| matches!(e, PptEvent::Ready(3, _)));
    assert!(rx.try_recv().is_err(), "current Ready must have been consumed");
}

#[test]
#[should_panic(expected = "PowerPoint error while waiting for current Ready: current failure")]
fn stage14_wait_does_not_ignore_current_session_error() {
    let (tx, rx) = mpsc::channel();
    tx.send((1, PptEvent::Ready(3, 0))).unwrap();
    tx.send((2, PptEvent::Error("current failure".into()))).unwrap();
    await_event_with_previous(&rx, 2, Some(1), "current Ready", |e| matches!(e, PptEvent::Ready(3, _)));
}

#[test]
#[ignore = "restarts real PowerPoint three times; scripts/verify_stage15.ps1 -Native on an isolated desktop"]
fn stage15_native_ppt_three_restarts_keep_navigation_working() {
    let fixture = preflight();
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    let mut previous = None;
    for cycle in 0..4 {
        let sid = 15100 + cycle;
        host.open(sid, &fixture, true, "", None, 480).expect("bridge must start each cycle");
        await_event_with_previous(&rx, sid, previous, "cycle Ready(3)", |e| matches!(e, PptEvent::Ready(3, _)));
        host.goto(3);
        await_event_with_previous(&rx, sid, previous, "cycle Goto(3)", |e| matches!(e, PptEvent::Pos(3, 3)));
        host.prev();
        await_event_with_previous(&rx, sid, previous, "cycle Prev(2)", |e| matches!(e, PptEvent::Pos(2, 3)));
        assert_eq!(host.current.load(Ordering::SeqCst), sid);
        if cycle < 3 {
            let pid = host.pid.load(Ordering::SeqCst);
            assert_ne!(pid, 0);
            host.restart();
            assert_eq!(host.current.load(Ordering::SeqCst), 0);
            assert_eq!(host.waiting.load(Ordering::SeqCst), 0);
            wait_for_process_exit(pid);
        }
        previous = Some(sid);
    }
    host.close();
    assert_eq!(host.current.load(Ordering::SeqCst), 0);
    host.shutdown();
}

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage5_2_native_preview_exports_without_slideshow() {
    let fixture_4_3 = preflight();
    let fixture_16_9 = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/3.0/pptx_5_slides.pptx");
    assert!(fixture_16_9.is_file());

    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    let dir = std::env::temp_dir().join(format!(
        "presentator_stage5_2_preview_{}_{}", std::process::id(), now_ms()
    ));
    std::fs::create_dir_all(&dir).unwrap();

    run_preview_case(&host, &rx, &fixture_4_3, 5201, 1, 3, &dir.join("4_3.jpg"));
    run_preview_case(&host, &rx, &fixture_16_9, 5202, 4, 5, &dir.join("16_9.jpg"));

    let _ = std::fs::remove_dir_all(&dir);
    host.shutdown();
}

fn run_preview_case(
    host: &Host,
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    fixture: &Path,
    generation: u64,
    open_request: u64,
    expected_slides: usize,
    file: &Path,
) {
    use crate::preview::{fit_size, LARGE_SIZE};
    use std::sync::atomic::AtomicBool;
    let before = crate::fleet::transfer::sha256_file_cancellable(fixture, &AtomicBool::new(false))
        .expect("source hash before preview");
    host.preview_open(generation, open_request, fixture, &before)
        .expect("preview open must be posted");
    let mut opened = None;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && opened.is_none() {
        let (sid, event) = rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .expect("open event");
        assert_eq!(sid, generation);
        match event {
            PptEvent::PreviewOpened { request_id, result } if request_id == open_request => match result {
                Ok((slides, width, height)) => {
                    println!("Preview: slides={slides} page={width}x{height}");
                    opened = Some((slides, width, height));
                }
                Err(error) => panic!("Preview open failed: {error}"),
            },
            PptEvent::Error(error) => panic!("Preview open error: {error}"),
            other => println!("Ignoring event while waiting for open: {}", event_label(&other)),
        }
    }
    let (slides, width, height) = opened.expect("preview must open without slideshow");
    assert!(!host.preview_release_flag().load(Ordering::SeqCst));
    assert_eq!(slides, expected_slides);
    assert!(width > 0.0 && height > 0.0);
    assert!(
        slideshow_window_for_process(host.powerpoint_pid(), fixture.file_name().and_then(|n| n.to_str()).unwrap_or("")) == 0,
        "preview must not create a slideshow window"
    );
    let visible = visible_powerpoint_windows(host.powerpoint_pid());
    assert!(visible.is_empty(), "preview must not create visible PowerPoint windows: {visible:?}");

    let (expected_w, expected_h) = fit_size(LARGE_SIZE, (width / height) as f32);
    let export_request = open_request + 1;
    host.preview_export(
        generation,
        export_request,
        1,
        expected_w,
        expected_h,
        crate::preview::PreviewImageFormat::Jpeg,
        file,
    )
    .expect("preview export must be posted");
    let mut exported = false;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !exported {
        let (sid, event) = rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .expect("export event");
        assert_eq!(sid, generation);
        match event {
            PptEvent::PreviewExported { request_id, result, .. } if request_id == export_request => {
                result.unwrap_or_else(|error| panic!("Preview export failed: {error}"));
                exported = true;
            }
            PptEvent::Error(error) => panic!("Preview export error: {error}"),
            other => println!("Ignoring event while waiting for export: {}", event_label(&other)),
        }
    }
    assert!(exported, "preview export must be confirmed");
    let (w, h) = image::image_dimensions(file).expect("exported JPEG must be readable");
    assert_eq!((w, h), (expected_w, expected_h), "proportions must be preserved");
    let bytes = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    println!("Preview exported {w}x{h}, {bytes} bytes");
    assert!(
        visible_powerpoint_windows(host.powerpoint_pid()).is_empty(),
        "export must not create visible PowerPoint windows"
    );
    let after = crate::fleet::transfer::sha256_file_cancellable(fixture, &AtomicBool::new(false))
        .expect("source hash after preview");
    assert_eq!(before, after, "preview must not modify the original file");

    let close_request = open_request + 2;
    host.preview_close(generation, close_request)
        .expect("preview close must be posted");
    let mut closed = false;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !closed {
        let (sid, event) = rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .expect("close event");
        assert_eq!(sid, generation);
        match event {
            PptEvent::PreviewClosed { request_id, result } if request_id == close_request => {
                result.unwrap_or_else(|error| panic!("Preview close failed: {error}"));
                closed = true;
            }
            PptEvent::Error(error) => panic!("Preview close error: {error}"),
            other => println!("Ignoring event while waiting for close: {}", event_label(&other)),
        }
    }
    assert!(closed, "preview close must be confirmed");
    assert!(host.preview_release_flag().load(Ordering::SeqCst));
}

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage5_2_native_preview_waits_for_active_local_show() {
    let fixture = preflight();
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    const SHOW: u64 = 5210;
    host.open(SHOW, &fixture, true, "", None, 480).expect("show open");
    await_event(&rx, SHOW, "local Ready(3)", |event| matches!(event, PptEvent::Ready(3, _)));

    host.preview_open(5211, 1, &fixture, "").expect("preview request");
    let mut deferred = false;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !deferred {
        let (sid, event) = rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .expect("preview deferred event");
        if sid != 5211 {
            continue;
        }
        match event {
            PptEvent::PreviewOpened { request_id: 1, result } => {
                let error = result.expect_err("preview must not open during local show");
                assert!(error.contains("локальный показ"), "unexpected error: {error}");
                deferred = true;
            }
            PptEvent::Error(error) => panic!("Preview open did not defer cleanly: {error}"),
            other => println!("Ignoring event while waiting for defer: {}", event_label(&other)),
        }
    }
    assert!(deferred, "preview must report deferred COM during local show");
    assert!(host.preview_release_flag().load(Ordering::SeqCst));

    // В автоматизированном сеансе закрытие настоящего slideshow может не
    // подтвердиться (нет интерактивного рабочего стола). Для этого теста
    // достаточно проверить отложенный COM-экспорт; процесс убираем явно.
    let pid = host.powerpoint_pid();
    host.restart();
    if pid != 0 {
        wait_for_process_exit(pid);
    }
}

struct WindowScan {
    pid: u32,
    windows: Vec<String>,
}

unsafe extern "system" fn collect_powerpoint_window(hwnd: isize, data: isize) -> i32 {
    let scan = &mut *(data as *mut WindowScan);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == scan.pid && IsWindowVisible(hwnd) != 0 {
        let mut class = [0u16; 128];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if class == "screenClass" || class == "PPTFrameClass" {
            scan.windows.push(class);
        }
    }
    1
}

fn visible_powerpoint_windows(pid: u32) -> Vec<String> {
    let mut scan = WindowScan { pid, windows: Vec::new() };
    unsafe {
        EnumWindows(collect_powerpoint_window, &mut scan as *mut WindowScan as isize);
    }
    scan.windows
}

fn event_label(event: &PptEvent) -> &'static str {
    match event {
        PptEvent::Telemetry { .. } => "Telemetry",
        PptEvent::Ready(..) => "Ready",
        PptEvent::WindowChanged { .. } => "WindowChanged",
        PptEvent::Pos(..) => "Pos",
        PptEvent::Click { .. } => "Click",
        PptEvent::Ended => "Ended",
        PptEvent::Closed => "Closed",
        PptEvent::CloseFailed(_) => "CloseFailed",
        PptEvent::Slide(_) => "Slide",
        PptEvent::Zoom(_) => "Zoom",
        PptEvent::ZoomFailed(_) => "ZoomFailed",
        PptEvent::Media(..) => "Media",
        PptEvent::MediaError(..) => "MediaError",
        PptEvent::MediaCompleted { .. } => "MediaCompleted",
        PptEvent::ActivateCompleted { .. } => "ActivateCompleted",
        PptEvent::VisibilityConfirmed { .. } => "VisibilityConfirmed",
        PptEvent::GotoCompleted { .. } => "GotoCompleted",
        PptEvent::NextCompleted { .. } => "NextCompleted",
        PptEvent::NativeActionCompleted { .. } => "NativeActionCompleted",
        PptEvent::AnimationMetadata { .. } => "AnimationMetadata",
        PptEvent::PreviewOpened { .. } => "PreviewOpened",
        PptEvent::PreviewExported { .. } => "PreviewExported",
        PptEvent::PreviewClosed { .. } => "PreviewClosed",
        PptEvent::Error(_) => "Error",
    }
}

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage5_2_native_preview_large_deck() {
    let path = std::env::var_os("PRESENTATOR_STAGE5_2_LARGE_PPTX")
        .map(PathBuf::from)
        .expect("set PRESENTATOR_STAGE5_2_LARGE_PPTX to a 100-slide PPTX");
    let slides: usize = std::env::var("PRESENTATOR_STAGE5_2_LARGE_SLIDES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(100);
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    let dir = std::env::temp_dir().join(format!(
        "presentator_stage5_2_large_{}_{}", std::process::id(), now_ms()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let started = Instant::now();
    run_preview_case(&host, &rx, &path, 5220, 1, slides, &dir.join("large.jpg"));
    println!("Large deck preview cold total: {}ms", started.elapsed().as_millis());
    let _ = std::fs::remove_dir_all(&dir);
    host.shutdown();
}

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage5_2_native_preview_engine_cold_and_warm_cache() {
    use crate::preview::{PreviewCache, PreviewEngine, PreviewState};
    use eframe::egui::Context;
    use std::sync::atomic::AtomicBool;

    let fixture = preflight();
    let sha = crate::fleet::transfer::sha256_file_cancellable(&fixture, &AtomicBool::new(false)).unwrap();
    let cache_dir = std::env::temp_dir().join(format!(
        "presentator_stage5_2_engine_{}_{}", std::process::id(), now_ms()
    ));
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    let ctx = Context::default();

    let mut engine = PreviewEngine::new(PreviewCache::open(&cache_dir).unwrap());
    engine.select_material(&sha, "fixture", &fixture);
    let current = engine.current_key().unwrap();
    let cold_started = Instant::now();
    let cold_exports = drive_preview_until_ready(&mut engine, &host, &rx, &ctx, &current);
    let cold = cold_started.elapsed();
    assert_eq!(engine.state(&current), PreviewState::Ready);
    let cold_stats = engine.stats();
    println!(
        "Engine cold: {}ms, exports={cold_exports}, cache={} files/{} bytes, textures={} ({} bytes)",
        cold.as_millis(),
        cold_stats.cache.files,
        cold_stats.cache.bytes,
        cold_stats.textures,
        cold_stats.texture_bytes
    );

    drop(engine);
    let mut engine = PreviewEngine::new(PreviewCache::open(&cache_dir).unwrap());
    engine.select_material(&sha, "fixture", &fixture);
    let warm_started = Instant::now();
    let warm_exports = drive_preview_until_ready(&mut engine, &host, &rx, &ctx, &current);
    let warm = warm_started.elapsed();
    assert_eq!(engine.state(&current), PreviewState::Ready);
    assert_eq!(warm_exports, 0, "warm cache must not export the current slide again");
    assert!(engine.stats().cache_hits >= 1);
    println!(
        "Engine warm: {}ms, exports={warm_exports}, cache_hits={}",
        warm.as_millis(),
        engine.stats().cache_hits
    );
    assert!(warm < cold, "warm preview must be faster than cold");

    host.shutdown();
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage7_img_native_raster_export_and_cache() {
    let fixture_4_3 = preflight();
    let fixture_16_9 =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/3.0/pptx_5_slides.pptx");
    let output = std::env::var_os("PRESENTATOR_STAGE7_IMG_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!(
                "presentator_stage7_img_{}_{}",
                std::process::id(),
                now_ms()
            ))
        });
    std::fs::create_dir_all(&output).unwrap();
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| {
        let _ = tx.send((sid, event));
    });

    run_raster_native_case(
        &host,
        &rx,
        &fixture_16_9,
        4,
        5,
        (1920, 1080),
        &output.join("stage7_img_16x9.png"),
    );
    run_raster_native_case(
        &host,
        &rx,
        &fixture_4_3,
        2,
        3,
        (1440, 1080),
        &output.join("stage7_img_4x3.png"),
    );
    host.shutdown();
    println!("Stage 7.IMG.1 examples: {}", output.display());
}

fn run_raster_native_case(
    host: &Host,
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    fixture: &Path,
    slide: u32,
    total: usize,
    expected_size: (u32, u32),
    output: &Path,
) {
    use crate::preview::{PreviewCache, PreviewEngine, PreviewState};
    use eframe::egui::Context;
    use std::sync::atomic::AtomicBool;

    let name = fixture.file_name().unwrap().to_string_lossy().to_string();
    let sha =
        crate::fleet::transfer::sha256_file_cancellable(fixture, &AtomicBool::new(false)).unwrap();
    let cache_dir = std::env::temp_dir().join(format!(
        "presentator_stage7_img_cache_{}_{}",
        std::process::id(),
        now_ms()
    ));
    let ctx = Context::default();
    let mut engine = PreviewEngine::new(PreviewCache::open(&cache_dir).unwrap());
    engine.select_material(&sha, &name, fixture);
    engine.set_target(slide);
    let key = engine.request_raster_slide(slide).unwrap();
    let cold_exports = drive_preview_until_ready(&mut engine, &host, rx, &ctx, &key);
    assert_eq!(engine.state(&key), PreviewState::Ready);
    let metadata = engine.raster_image(&key).unwrap().clone();
    assert_eq!((metadata.width, metadata.height), expected_size);
    assert_eq!(
        (metadata.slide, metadata.total_slides),
        (slide, total as u32)
    );
    assert_eq!(metadata.sha256, sha);
    assert_eq!(
        metadata.file_size,
        std::fs::metadata(&metadata.path).unwrap().len()
    );
    let decoded = image::open(&metadata.path).expect("exported PNG must be readable");
    assert_eq!((decoded.width(), decoded.height()), expected_size);
    assert_eq!(
        metadata.image_sha256,
        crate::fleet::transfer::sha256_file_cancellable(&metadata.path, &AtomicBool::new(false),)
            .unwrap()
    );
    std::fs::copy(&metadata.path, output).unwrap();
    assert!(visible_powerpoint_windows(host.powerpoint_pid()).is_empty());

    drop(engine);
    let mut engine = PreviewEngine::new(PreviewCache::open(&cache_dir).unwrap());
    engine.select_material(&sha, &name, fixture);
    engine.set_target(slide);
    assert_eq!(engine.request_raster_slide(slide), Some(key.clone()));
    let warm_exports = drive_preview_until_ready(&mut engine, &host, rx, &ctx, &key);
    assert_eq!(engine.state(&key), PreviewState::Ready);
    assert_eq!(engine.last_cache_hit(), Some(&key));
    assert_eq!(
        warm_exports, 0,
        "warm Raster request must not repeat any export"
    );
    assert!(engine.raster_image(&key).is_some());
    assert_eq!(
        crate::fleet::transfer::sha256_file_cancellable(fixture, &AtomicBool::new(false)).unwrap(),
        sha,
        "COM export must not modify the source PPTX"
    );
    println!(
        "Raster {name}: slide={slide}/{total}, {}x{}, {} bytes, cold_exports={cold_exports}, warm_exports={warm_exports}, png={}",
        metadata.width,
        metadata.height,
        metadata.file_size,
        output.display()
    );

    engine.shutdown();
    for action in engine.tick() {
        if let crate::preview::PreviewAction::Close {
            generation,
            request_id,
        } = action
        {
            host.preview_close(generation, request_id).unwrap();
            let event = wait_preview_event(rx, generation, "PreviewClosed");
            if let PptEvent::PreviewClosed {
                request_id: actual,
                result,
            } = event
            {
                assert_eq!(actual, request_id);
                result.unwrap();
                engine.on_close(generation, actual, Ok(()));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&cache_dir);
}

fn drive_preview_until_ready(
    engine: &mut crate::preview::PreviewEngine,
    host: &Host,
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    ctx: &eframe::egui::Context,
    wanted: &crate::preview::PreviewKey,
) -> usize {
    use crate::preview::{PreviewAction, PreviewState};
    use eframe::egui::ColorImage;
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut exports = 0usize;
    while Instant::now() < deadline {
        if engine.state(wanted) == PreviewState::Ready {
            return exports;
        }
        let actions = engine.tick();
        if actions.is_empty() {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        }
        for action in actions {
            match action {
                PreviewAction::Open { generation: gen, request_id, path, sha256 } => {
                    host.preview_open(gen, request_id, &path, &sha256).unwrap();
                    let event = wait_preview_event(rx, gen, "PreviewOpened");
                    match event {
                        PptEvent::PreviewOpened { request_id: actual, result } => {
                            assert_eq!(actual, request_id);
                            engine.on_open(gen, actual, result);
                        }
                        other => panic!("expected PreviewOpened, got {}", event_label(&other)),
                    }
                }
                PreviewAction::Export {
                    generation: gen,
                    request_id,
                    slide,
                    width,
                    height,
                    format,
                    path,
                } => {
                    exports += 1;
                    host.preview_export(
                        gen,
                        request_id,
                        slide as usize,
                        width,
                        height,
                        format,
                        &path,
                    )
                    .unwrap();
                    let event = wait_preview_event(rx, gen, "PreviewExported");
                    match event {
                        PptEvent::PreviewExported { request_id: actual, result, .. } => {
                            assert_eq!(actual, request_id);
                            engine.on_export(gen, actual, result);
                        }
                        other => panic!("expected PreviewExported, got {}", event_label(&other)),
                    }
                }
                PreviewAction::VerifyRaster {
                    generation,
                    request_id,
                    key,
                    path,
                    expected_size,
                    total_slides,
                } => {
                    let result = crate::preview::verify_raster_image(
                        &key,
                        &path,
                        expected_size,
                        total_slides,
                        &std::sync::atomic::AtomicBool::new(false),
                    );
                    engine.on_raster_verified(generation, request_id, &key, result);
                }
                PreviewAction::Close {
                    generation: gen,
                    request_id,
                } => {
                    host.preview_close(gen, request_id).unwrap();
                    let event = wait_preview_event(rx, gen, "PreviewClosed");
                    match event {
                        PptEvent::PreviewClosed { request_id: actual, result } => {
                            assert_eq!(actual, request_id);
                            engine.on_close(gen, actual, result);
                        }
                        other => panic!("expected PreviewClosed, got {}", event_label(&other)),
                    }
                }
                PreviewAction::Decode { generation, request_id, key, path } => {
                    let image = image::open(&path)
                        .map_err(|error| error.to_string())
                        .map(|image| {
                            let rgba = image.to_rgba8();
                            ColorImage::from_rgba_unmultiplied(
                                [rgba.width() as usize, rgba.height() as usize],
                                rgba.as_raw(),
                            )
                        });
                    engine.on_decode(generation, request_id, ctx, &key, image);
                }
            }
        }
    }
    panic!("preview did not become ready before deadline");
}

fn wait_preview_event(
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    generation: u64,
    label: &str,
) -> PptEvent {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let (sid, event) = rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| panic!("timeout waiting for {label}: {error}"));
        if sid != generation {
            continue;
        }
        if let PptEvent::Error(error) = &event {
            panic!("PowerPoint error while waiting for {label}: {error}");
        }
        return event;
    }
}


#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage5_2_native_preview_attaches_user_document_without_closing_it() {
    use super::com::{i, s, Disp};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    let fixture = preflight();
    let inited = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let user_app = Disp::create("PowerPoint.Application").expect("PowerPoint application");
    let user_pres = user_app
        .obj("Presentations")
        .expect("Presentations")
        .obj_at("Open", &[s(&fixture.to_string_lossy()), i(-1), i(0), i(1)])
        .expect("open visible user presentation");
    let user_name = user_pres.text("Name").expect("user presentation name");

    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    const GEN: u64 = 5301;
    host.preview_open(GEN, 1, &fixture, "").expect("preview attach must be posted");
    let mut opened = false;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !opened {
        let (sid, event) = rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .expect("attach event");
        assert_eq!(sid, GEN);
        match event {
            PptEvent::PreviewOpened { request_id: 1, result } => {
                result.unwrap_or_else(|error| panic!("preview attach failed: {error}"));
                opened = true;
            }
            PptEvent::Error(error) => panic!("Preview attach error: {error}"),
            other => println!("Ignoring event while waiting for attach: {}", event_label(&other)),
        }
    }
    assert!(opened, "preview must attach to an already open user document");
    assert!(user_pres.text("Name").is_ok(), "user document must remain open");
    assert!(!host.preview_release_flag().load(Ordering::SeqCst));

    host.preview_close(GEN, 2).expect("detach preview");
    let mut closed = false;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !closed {
        let (sid, event) = rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .expect("detach event");
        assert_eq!(sid, GEN);
        match event {
            PptEvent::PreviewClosed { request_id: 2, result } => {
                result.unwrap_or_else(|error| panic!("preview detach failed: {error}"));
                closed = true;
            }
            PptEvent::Error(error) => panic!("Preview detach error: {error}"),
            other => println!("Ignoring event while waiting for detach: {}", event_label(&other)),
        }
    }
    assert!(closed, "preview close must be confirmed");
    assert_eq!(
        user_pres.text("Name").ok().as_deref(),
        Some(user_name.as_str()),
        "user document must not be closed by preview"
    );
    assert!(host.preview_release_flag().load(Ordering::SeqCst));

    let _ = user_pres.put("Saved", i(-1));
    let _ = user_pres.call("Close", &[]);
    let _ = user_app.call("Quit", &[]);
    host.shutdown();
    if inited {
        unsafe { CoUninitialize() };
    }
}


#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage5_2_native_preview_rapid_a_b_a() {
    let a = preflight();
    let b = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/3.0/pptx_5_slides.pptx");
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    let dir = std::env::temp_dir().join(format!(
        "presentator_stage5_2_aba_{}_{}", std::process::id(), now_ms()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut request = 100;
    for (round, fixture, slides) in [(1u64, &a, 3usize), (2, &b, 5), (3, &a, 3)] {
        let open_request = request;
        request += 1;
        host.preview_open(round, open_request, fixture, "").expect("preview open");
        let mut opened = false;
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until && !opened {
            let (sid, event) = rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("open");
            if sid != round { continue; }
            match event {
                PptEvent::PreviewOpened { request_id, result } if request_id == open_request => {
                    let (actual_slides, _, _) = result.unwrap_or_else(|e| panic!("open round {round}: {e}"));
                    assert_eq!(actual_slides, slides);
                    opened = true;
                }
                PptEvent::Error(error) => panic!("open round {round}: {error}"),
                other => println!("Ignoring: {}", event_label(&other)),
            }
        }
        assert!(opened);
        let export_request = request;
        request += 1;
        let file = dir.join(format!("round{round}.jpg"));
        host.preview_export(
            round,
            export_request,
            1,
            960,
            540,
            crate::preview::PreviewImageFormat::Jpeg,
            &file,
        )
        .expect("export");
        let mut exported = false;
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until && !exported {
            let (sid, event) = rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("export");
            if sid != round { continue; }
            match event {
                PptEvent::PreviewExported { request_id, result, .. } if request_id == export_request => {
                    result.unwrap_or_else(|e| panic!("export round {round}: {e}"));
                    exported = true;
                }
                PptEvent::Error(error) => panic!("export round {round}: {error}"),
                other => println!("Ignoring: {}", event_label(&other)),
            }
        }
        assert!(exported && file.exists());
    }
    let close_request = request;
    host.preview_close(3, close_request).expect("close");
    let _ = std::fs::remove_dir_all(&dir);
    host.shutdown();
}

#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage5_2_native_preview_shutdown_with_active_document() {
    let fixture = preflight();
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    const GEN: u64 = 5401;
    host.preview_open(GEN, 1, &fixture, "").expect("preview open");
    let mut opened = false;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !opened {
        let (sid, event) = rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("open");
        assert_eq!(sid, GEN);
        match event {
            PptEvent::PreviewOpened { request_id: 1, result } => {
                result.unwrap_or_else(|e| panic!("open: {e}"));
                opened = true;
            }
            PptEvent::Error(error) => panic!("open: {error}"),
            other => println!("Ignoring: {}", event_label(&other)),
        }
    }
    assert!(!host.preview_release_flag().load(Ordering::SeqCst));
    host.shutdown();
    assert!(
        host.preview_release_flag().load(Ordering::SeqCst),
        "bridge shutdown must confirm preview release"
    );
}


#[test]
#[ignore = "requires real PowerPoint and explicit opt-in: PRESENTATOR_STAGE12_NATIVE=I_UNDERSTAND"]
fn stage5_2_native_preview_large_deck_navigation() {
    let path = std::env::var_os("PRESENTATOR_STAGE5_2_LARGE_PPTX")
        .map(PathBuf::from)
        .expect("set PRESENTATOR_STAGE5_2_LARGE_PPTX to a 100-slide PPTX");
    let (tx, rx) = mpsc::channel();
    let host = Host::new(move |sid, event| { let _ = tx.send((sid, event)); });
    const GEN: u64 = 5501;
    let dir = std::env::temp_dir().join(format!(
        "presentator_stage5_2_large_nav_{}_{}", std::process::id(), now_ms()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    host.preview_open(GEN, 1, &path, "").expect("open");
    let mut request = 2u64;
    let mut opened = false;
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !opened {
        let (sid, event) = rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("open event");
        assert_eq!(sid, GEN);
        match event {
            PptEvent::PreviewOpened { request_id: 1, result } => {
                let (slides, _, _) = result.unwrap_or_else(|e| panic!("open: {e}"));
                assert_eq!(slides, 100);
                opened = true;
            }
            PptEvent::Error(error) => panic!("open: {error}"),
            other => println!("Ignoring: {}", event_label(&other)),
        }
    }
    for slide in [1usize, 50, 100, 1] {
        let file = dir.join(format!("slide_{slide}.jpg"));
        let req = request;
        request += 1;
        host.preview_export(
            GEN,
            req,
            slide,
            960,
            540,
            crate::preview::PreviewImageFormat::Jpeg,
            &file,
        )
        .expect("export");
        let mut exported = false;
        let until = Instant::now() + Duration::from_secs(30);
        while Instant::now() < until && !exported {
            let (sid, event) = rx.recv_timeout(until.saturating_duration_since(Instant::now())).expect("export event");
            assert_eq!(sid, GEN);
            match event {
                PptEvent::PreviewExported { request_id, result, .. } if request_id == req => {
                    result.unwrap_or_else(|e| panic!("export slide {slide}: {e}"));
                    exported = true;
                }
                PptEvent::Error(error) => panic!("export slide {slide}: {error}"),
                other => println!("Ignoring: {}", event_label(&other)),
            }
        }
        assert!(exported && file.exists(), "slide {slide} exported");
    }
    let _ = std::fs::remove_dir_all(&dir);
    host.shutdown();
}

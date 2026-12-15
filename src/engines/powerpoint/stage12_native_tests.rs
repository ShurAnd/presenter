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

fn run_preview_case(
    host: &Host,
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    fixture: &Path,
    generation: u64,
    open_request: u64,
    expected_slides: usize,
    file: &Path,
) {
    use crate::materials::preview::{fit_size, LARGE_SIZE};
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
        crate::materials::preview::PreviewImageFormat::Jpeg,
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
        PptEvent::NativeTriggerCompleted { .. } => "NativeTriggerCompleted",
        PptEvent::AnimationMetadata { .. } => "AnimationMetadata",
        PptEvent::PreviewOpened { .. } => "PreviewOpened",
        PptEvent::PreviewExported { .. } => "PreviewExported",
        PptEvent::PreviewClosed { .. } => "PreviewClosed",
        PptEvent::Error(_) => "Error",
    }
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
    use crate::materials::preview::{PreviewCache, PreviewEngine, PreviewState};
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
        if let crate::materials::preview::PreviewAction::Close {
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
    engine: &mut crate::materials::preview::PreviewEngine,
    host: &Host,
    rx: &mpsc::Receiver<(u64, PptEvent)>,
    ctx: &eframe::egui::Context,
    wanted: &crate::materials::preview::PreviewKey,
) -> usize {
    use crate::materials::preview::{PreviewAction, PreviewState};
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
                    let result = crate::materials::preview::verify_raster_image(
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

mod lifecycle;
mod navigation;
mod preview;
mod raster;

use super::*;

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
    use crate::materials::preview::{PreviewCache, PreviewEngine, PreviewState};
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
            crate::materials::preview::PreviewImageFormat::Jpeg,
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
            crate::materials::preview::PreviewImageFormat::Jpeg,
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

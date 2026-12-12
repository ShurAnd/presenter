//! Tauri window/application lifecycle. Reload WebView не является shutdown:
//! Runtime и единственный ApplicationApi живут в managed state процесса.
//! Закрытие окна инициирует неблокирующий shutdown и ждёт подтверждения в
//! отдельном потоке; Unconfirmed не выдаётся за успех.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{Manager, RunEvent, WindowEvent};

use super::composition::ControllerState;

pub fn run() -> Result<(), String> {
    let builder = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            super::ipc::api_version,
            super::ipc::frontend_boot,
            super::ipc::frontend_ready,
            super::ipc::lifecycle_status,
            super::ipc::initial_snapshot,
            super::ipc::snapshot,
            super::ipc::snapshot_and_subscribe,
            super::ipc::poll_events,
            super::ipc::unsubscribe_events,
            super::ipc::submit_command,
            super::ipc::submit_secret_command,
            super::ipc::command_result,
            super::ipc::cancel_command,
            super::ipc::preview_resource_bytes,
            super::ipc::thumbnail_resource_bytes,
            super::ipc::pick_material_files,
            super::ipc::pick_save_path,
            super::ipc::request_shutdown,
        ])
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && payload.event() == tauri::webview::PageLoadEvent::Started
            {
                if let Some(state) = webview.try_state::<Arc<ControllerState>>() {
                    // Reload создаёт новую frontend session; старые Rust
                    // subscriptions не должны переживать навигацию.
                    state.events.clear();
                }
            }
        })
        .setup(|app| {
            let state = ControllerState::start(app.handle().clone())
                .map_err(std::io::Error::other)?;
            app.manage(state.clone());
            let frontend_probe = std::env::args().any(|arg| arg == "--tauri-production-probe");
            if frontend_probe {
                let handle = app.handle().clone();
                let probe_state = state.clone();
                std::thread::spawn(move || {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
                    while std::time::Instant::now() < deadline {
                        if probe_state.frontend_ready() {
                            if let Some(report) = probe_state.frontend_report() {
                                let message = format!(
                                    "TAURI_FRONTEND_PROBE OK api={} runtime={} revision={} lifecycle={}",
                                    report.api_version,
                                    report.runtime_instance_id,
                                    report.snapshot_revision,
                                    report.lifecycle
                                );
                                presentator_diagnostics::jlog!("{message}");
                                println!("{message}");
                            }
                            probe_state.begin_exit_with_code(handle, 0);
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(100));
                    }
                    presentator_diagnostics::jlog!(
                        "TAURI_FRONTEND_PROBE FAIL: React readiness timeout"
                    );
                    eprintln!("TAURI_FRONTEND_PROBE FAIL: React readiness timeout");
                    probe_state.begin_exit_with_code(handle, 2);
                });
            } else if std::env::args().any(|arg| arg == "--tauri-auto-close") {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    state.begin_exit(handle);
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            let state = window.state::<Arc<ControllerState>>();
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    if window.label() == "main" {
                        api.prevent_close();
                        state.begin_exit(window.app_handle().clone());
                    }
                }
                WindowEvent::Destroyed => {
                    state.events.clear();
                    state.begin_exit(window.app_handle().clone());
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .map_err(|error| format!("Tauri build: {error}"))?;
    builder.run(|app, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if let Some(state) = app.try_state::<Arc<ControllerState>>() {
                if !state.shutdown_started() {
                    api.prevent_exit();
                    state.begin_exit(app.clone());
                }
            }
        }
    });
    Ok(())
}

/// Real production-executor diagnostic without WebView/Tauri. It starts the
/// same StageHost/PreviewHost/EffectHost composition, adds an image material,
/// opens standalone local playback, waits for a real Active observation and a
/// confirmed Idle close. This is not physical PowerPoint acceptance.
pub fn executor_probe() -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!(
        "presentator-tauri-executor-probe-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let probe_source = std::env::var_os("PRESENTATOR_PROBE_FILE")
        .or_else(|| std::env::var_os("PRESENTATOR_PROBE_PPTX"))
        .map(PathBuf::from);
    let source_name = probe_source
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "probe.png".into());
    let pptx_mode = source_name.to_ascii_lowercase().ends_with(".pptx")
        && std::env::var_os("PRESENTATOR_PROBE_LOCAL").is_none();
    let media_path = dir.join(&source_name);
    if let Some(source) = &probe_source {
        std::fs::copy(source, &media_path).map_err(|error| error.to_string())?;
    } else {
        std::fs::write(&media_path, include_bytes!("../../../assets/icon_256.png"))
            .map_err(|error| error.to_string())?;
    }

    let handle = Arc::new(presentator_application::runtime::ApplicationHandle::start(
        presentator_core::AppMode::Controller,
        None,
        Arc::new(|| {}),
        presentator_application::probe::probe_dependencies(&dir),
    ));
    let (stage_ppt_tx, stage_ppt_rx) = std::sync::mpsc::sync_channel(256);
    let (preview_ppt_tx, preview_ppt_rx) = std::sync::mpsc::sync_channel(256);
    let (video_tx, video_rx) = std::sync::mpsc::sync_channel(128);
    let ppt = Arc::new(crate::engines::powerpoint::Host::new(
        move |generation, event| match event {
            event @ (crate::engines::powerpoint::PptEvent::PreviewOpened { .. }
            | crate::engines::powerpoint::PptEvent::PreviewExported { .. }
            | crate::engines::powerpoint::PptEvent::PreviewClosed { .. }) => {
                let _ = preview_ppt_tx.try_send((generation, event));
            }
            event => {
                let _ = stage_ppt_tx.try_send((generation, event));
            }
        },
    ));
    let stage = super::stage::StageHost::start(
        handle.clone(),
        ppt.clone(),
        stage_ppt_rx,
        video_rx,
        video_tx,
        false,
    )?;
    let raster_ready: super::offline_host::RasterReadyMap =
        Arc::new(Mutex::new(std::collections::BTreeMap::new()));
    let _preview = super::preview_host::PreviewHost::start(
        handle.clone(),
        ppt.clone(),
        preview_ppt_rx,
        Some(raster_ready.clone()),
    )?;
    let mut offline = super::offline_host::OfflineHost::start(handle.clone(), raster_ready)?;
    let mut effects = super::composition::EffectHost::start(
        handle.clone(),
        Some(stage.sender()),
    )?;

    handle
        .try_submit(presentator_application::commands::AppCommand::Playback(
            presentator_application::playback::PlaybackCommand::SetEnabled(true),
        ))
        .map_err(|error| format!("playback enabled: {error:?}"))?;
    handle
        .try_submit(presentator_application::commands::AppCommand::Material(
            presentator_application::material_runtime::MaterialCommand::AddMaterials {
                materials: vec![presentator_application::materials::NewMaterial {
                    path: media_path,
                    name: Some(source_name.clone()),
                }],
                slides_root: dir.join("slides"),
            },
        ))
        .map_err(|error| format!("add material: {error:?}"))?;

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let material_id = loop {
        let snapshot = handle.snapshot();
        if let Some(material) = snapshot
            .materials
            .materials
            .iter()
            .find(|material| material.ready() && material.sha256.is_some())
        {
            break material.id;
        }
        if std::time::Instant::now() >= deadline {
            let _ = effects;
            return Err("executor probe: material не подготовлен".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let raster_requested = std::env::var_os("PRESENTATOR_PROBE_RASTER").is_some();
    let mut raster_verified = false;
    if raster_requested {
        handle
            .try_submit(presentator_application::commands::AppCommand::Raster(
                presentator_application::raster::RasterCommand::PrepareItem(material_id),
            ))
            .map_err(|error| format!("prepare raster: {error:?}"))?;
        let pages = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| u32::try_from(material.pages).unwrap_or(0))
            .unwrap_or(0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        while std::time::Instant::now() < deadline {
            let snapshot = handle.snapshot();
            if snapshot.materials.get(material_id).is_some_and(|material| {
                material.raster_ready
                    && material.raster_slides >= pages
                    && pages > 0
            }) {
                raster_verified = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !raster_verified {
            return Err("raster probe: RasterPreparation не подтвердил готовность".into());
        }
    }
    if std::env::var_os("PRESENTATOR_PROBE_VIDEO_LATE_CLOSE").is_some() {
        let snapshot = handle.snapshot();
        let material = snapshot
            .materials
            .get(material_id)
            .ok_or_else(|| "video late probe: материал отсутствует".to_string())?;
        let sha = material
            .sha256
            .clone()
            .ok_or_else(|| "video late probe: SHA отсутствует".to_string())?;
        let generation = 8_000_000_000u64;
        if !stage
            .sender()
            .probe_retire_video(generation, 0, &"f".repeat(64))
        {
            return Err("video late probe: StageHost не принял retire".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
        let blocked_open = presentator_application::effects::PlatformEffect::LocalOpen {
            id: presentator_application::effects::next_effect_id(),
            generation: generation + 1,
            group_id: 0,
            material_id: Some(material_id),
            material_sha256: sha.clone(),
            size: material.size.unwrap_or(0),
            name: material.name.clone(),
            kind: material.kind,
            source: material.src.clone(),
            total_hint: u32::try_from(material.pages).ok(),
            standalone: true,
            target_slide: None,
            target_click: None,
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(30),
        };
        let _ = stage.sender().apply(blocked_open);
        std::thread::sleep(std::time::Duration::from_millis(300));
        if super::stage::probe_observed_slide().is_some() {
            return Err("video late probe: Open не был заблокирован до Closed".into());
        }
        if !stage.probe_send_video_event(
            generation,
            crate::engines::video::VideoEvent::Closed,
        ) {
            return Err("video late probe: не удалось доставить поздний Closed".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        let open = presentator_application::effects::PlatformEffect::LocalOpen {
            id: presentator_application::effects::next_effect_id(),
            generation: generation + 2,
            group_id: 0,
            material_id: Some(material_id),
            material_sha256: sha.clone(),
            size: material.size.unwrap_or(0),
            name: material.name.clone(),
            kind: material.kind,
            source: material.src.clone(),
            total_hint: u32::try_from(material.pages).ok(),
            standalone: true,
            target_slide: None,
            target_click: None,
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(120),
        };
        stage
            .sender()
            .apply(open)
            .map_err(|_| "video late probe: Open после late Closed не принят".to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            if super::stage::probe_observed_slide() == Some(1) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if super::stage::probe_observed_slide() != Some(1) {
            return Err("video late probe: Open после late Closed не выполнен".into());
        }
        let _ = stage
            .sender()
            .apply(presentator_application::effects::PlatformEffect::LocalClose {
                id: presentator_application::effects::next_effect_id(),
                generation: generation + 2,
                group_id: 0,
                material_sha256: sha,
                kind: material.kind,
                reason: "video_late_close_probe".into(),
                expires_at: std::time::Instant::now() + std::time::Duration::from_secs(45),
            });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        while std::time::Instant::now() < deadline {
            if super::stage::probe_observed_slide().is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if super::stage::probe_observed_slide().is_some() {
            return Err("video late probe: Close после late Closed не подтверждён".into());
        }
        effects.stop();
        offline.stop();
        drop(stage);
        let _ = ppt.stop_async();
        handle.request_shutdown();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while !handle.done_flag().load(std::sync::atomic::Ordering::SeqCst)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let stopped = handle.done_flag().load(std::sync::atomic::Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(format!(
            "TAURI_EXECUTOR_PROBE OK material={material_id} video_late_close=ok runtime_stopped={stopped}"
        ));
    }
    let target_slide_env = std::env::var("PRESENTATOR_PROBE_TARGET_SLIDE")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| *value > 0);
    if let Some(target_slide) = target_slide_env {
        let snapshot = handle.snapshot();
        let material = snapshot
            .materials
            .get(material_id)
            .ok_or_else(|| "stage target probe: материал отсутствует".to_string())?;
        let sha = material
            .sha256
            .clone()
            .ok_or_else(|| "stage target probe: SHA отсутствует".to_string())?;
        let generation = 7_000_000_000u64;
        let open_id = presentator_application::effects::next_effect_id();
        let open = presentator_application::effects::PlatformEffect::LocalOpen {
            id: open_id,
            generation,
            group_id: 0,
            material_id: Some(material_id),
            material_sha256: sha.clone(),
            size: material.size.unwrap_or(0),
            name: material.name.clone(),
            kind: material.kind,
            source: material.src.clone(),
            total_hint: u32::try_from(material.pages).ok(),
            standalone: true,
            target_slide: Some(target_slide),
            target_click: (material.kind == presentator_core::material::MaterialKind::PowerPoint)
                .then_some(0),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(120),
        };
        stage
            .sender()
            .apply(open)
            .map_err(|_| "stage target probe: StageHost не принял Open".to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        while std::time::Instant::now() < deadline {
            let observed = super::stage::probe_observed_slide() == Some(target_slide);
            let visible = material.kind
                != presentator_core::material::MaterialKind::PowerPoint
                || super::stage::probe_ppt_window_visible();
            if observed && visible {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if super::stage::probe_observed_slide() != Some(target_slide) {
            return Err(format!(
                "stage target probe: observed slide {:?}, ожидался {target_slide}",
                super::stage::probe_observed_slide()
            ));
        }
        if matches!(
            material.kind,
            presentator_core::material::MaterialKind::Pdf
                | presentator_core::material::MaterialKind::Image
        ) && !super::stage::probe_window_visible()
        {
            return Err("stage target probe: PDF/Image окно не видимо".into());
        }
        if material.kind == presentator_core::material::MaterialKind::PowerPoint
            && !super::stage::probe_ppt_window_visible()
        {
            return Err("stage target probe: PowerPoint окно не видимо".into());
        }
        let close_id = presentator_application::effects::next_effect_id();
        let close = presentator_application::effects::PlatformEffect::LocalClose {
            id: close_id,
            generation,
            group_id: 0,
            material_sha256: sha,
            kind: material.kind,
            reason: "stage_target_probe".into(),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(45),
        };
        stage
            .sender()
            .apply(close)
            .map_err(|_| "stage target probe: StageHost не принял Close".to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        while std::time::Instant::now() < deadline {
            let closed = if material.kind == presentator_core::material::MaterialKind::PowerPoint {
                super::stage::probe_ppt_close_verified() == Some(false)
            } else {
                super::stage::probe_observed_slide().is_none()
            };
            if closed {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if material.kind == presentator_core::material::MaterialKind::PowerPoint {
            if super::stage::probe_ppt_close_verified() != Some(false) {
                return Err(format!(
                    "stage target probe: PowerPoint Close не подтверждён: verified={:?} visible={}",
                    super::stage::probe_ppt_close_verified(),
                    super::stage::probe_ppt_window_visible()
                ));
            }
        } else if super::stage::probe_observed_slide().is_some() {
            return Err("stage target probe: Close не очистил observed slide".into());
        }
        if matches!(
            material.kind,
            presentator_core::material::MaterialKind::Pdf
                | presentator_core::material::MaterialKind::Image
        ) && super::stage::probe_window_visible()
        {
            return Err("stage target probe: окно осталось видимым".into());
        }
        if material.kind == presentator_core::material::MaterialKind::PowerPoint
            && super::stage::probe_ppt_close_verified() != Some(false)
        {
            return Err(format!(
                "stage target probe: PowerPoint Close не подтверждён фактическим HWND: verified={:?} visible={}",
                super::stage::probe_ppt_close_verified(),
                super::stage::probe_ppt_window_visible()
            ));
        }
        // Повторный Close уже освобождённого ресурса не должен закрыть новый
        // или заново показать старый кадр.
        let duplicate = presentator_application::effects::PlatformEffect::LocalClose {
            id: presentator_application::effects::next_effect_id(),
            generation,
            group_id: 0,
            material_sha256: material
                .sha256
                .clone()
                .ok_or_else(|| "stage target probe: SHA исчез".to_string())?,
            kind: material.kind,
            reason: "duplicate_stage_target_probe".into(),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(5),
        };
        let _ = stage.sender().apply(duplicate);
        std::thread::sleep(std::time::Duration::from_millis(300));
        if super::stage::probe_observed_slide().is_some()
            || (material.kind == presentator_core::material::MaterialKind::PowerPoint
                && (super::stage::probe_ppt_window_visible()
                    || super::stage::probe_ppt_close_verified() != Some(false)))
            || (matches!(
                material.kind,
                presentator_core::material::MaterialKind::Pdf
                    | presentator_core::material::MaterialKind::Image
            ) && super::stage::probe_window_visible())
        {
            return Err("stage target probe: повторный Close изменил состояние".into());
        }
        let reopen_target = if target_slide > 1 { 2 } else { 1 };
        let reopen_generation = generation + 1;
        let reopen_id = presentator_application::effects::next_effect_id();
        let reopen = presentator_application::effects::PlatformEffect::LocalOpen {
            id: reopen_id,
            generation: reopen_generation,
            group_id: 0,
            material_id: Some(material_id),
            material_sha256: material
                .sha256
                .clone()
                .ok_or_else(|| "stage target probe: SHA исчез".to_string())?,
            size: material.size.unwrap_or(0),
            name: material.name.clone(),
            kind: material.kind,
            source: material.src.clone(),
            total_hint: u32::try_from(material.pages).ok(),
            standalone: true,
            target_slide: Some(reopen_target),
            target_click: (material.kind == presentator_core::material::MaterialKind::PowerPoint)
                .then_some(0),
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(120),
        };
        stage
            .sender()
            .apply(reopen)
            .map_err(|_| "stage target probe: StageHost не принял повторный Open".to_string())?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        while std::time::Instant::now() < deadline {
            let observed = super::stage::probe_observed_slide() == Some(reopen_target);
            let visible = material.kind
                != presentator_core::material::MaterialKind::PowerPoint
                || super::stage::probe_ppt_window_visible();
            if observed && visible {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if super::stage::probe_observed_slide() != Some(reopen_target) {
            return Err("stage target probe: повторный Open не подтвердил наблюдаемый слайд".into());
        }
        let _ = stage
            .sender()
            .apply(presentator_application::effects::PlatformEffect::LocalClose {
                id: presentator_application::effects::next_effect_id(),
                generation: reopen_generation,
                group_id: 0,
                material_sha256: material
                    .sha256
                    .clone()
                    .ok_or_else(|| "stage target probe: SHA исчез".to_string())?,
                kind: material.kind,
                reason: "stage_reopen_probe".into(),
                expires_at: std::time::Instant::now() + std::time::Duration::from_secs(45),
            });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        while std::time::Instant::now() < deadline {
            let closed = if material.kind == presentator_core::material::MaterialKind::PowerPoint {
                super::stage::probe_ppt_close_verified() == Some(false)
            } else {
                super::stage::probe_observed_slide().is_none()
            };
            if closed {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if material.kind == presentator_core::material::MaterialKind::PowerPoint {
            if super::stage::probe_ppt_close_verified() != Some(false) {
                return Err("stage target probe: повторный Close не подтверждён".into());
            }
        } else if super::stage::probe_observed_slide().is_some() {
            return Err("stage target probe: повторный Close не освободил ресурс".into());
        }
        effects.stop();
        offline.stop();
        drop(stage);
        let _ = ppt.stop_async();
        handle.request_shutdown();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while !handle.done_flag().load(std::sync::atomic::Ordering::SeqCst)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let stopped = handle.done_flag().load(std::sync::atomic::Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(format!(
            "TAURI_EXECUTOR_PROBE OK material={material_id} stage_target={target_slide} runtime_stopped={stopped}"
        ));
    }
    let mut preview_verified = false;
    let mut nav_verified = false;
    let mut local_stage_opened = false;
    if pptx_mode {
        let _ = handle.try_submit(presentator_application::commands::AppCommand::Preview(
            presentator_application::preview::PreviewCommand::SelectMaterial(Some(material_id)),
        ));
        let pages = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| u32::try_from(material.pages).unwrap_or(0))
            .unwrap_or(0);
        let sha = handle
            .snapshot()
            .materials
            .get(material_id)
            .and_then(|material| material.sha256.clone())
            .unwrap_or_default();
        let root = crate::materials::preview::cache_dir_for_profile();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        let mut thumb_ready = false;
        let mut large_ready = false;
        while std::time::Instant::now() < deadline {
            let thumb = presentator_materials::preview::PreviewKey::new(
                &sha,
                1,
                presentator_materials::preview::THUMB_SIZE,
                presentator_materials::preview::PREVIEW_CACHE_VERSION,
            );
            let large = presentator_materials::preview::PreviewKey::new(
                &sha,
                1,
                presentator_materials::preview::LARGE_SIZE,
                presentator_materials::preview::PREVIEW_CACHE_VERSION,
            );
            thumb_ready = std::fs::metadata(presentator_materials::preview::cache_path_for(
                &root, &thumb,
            ))
            .is_ok();
            large_ready = std::fs::metadata(presentator_materials::preview::cache_path_for(
                &root, &large,
            ))
            .is_ok();
            if thumb_ready && large_ready && pages > 0 {
                let mut all = true;
                for page in 1..=pages {
                    let key = presentator_materials::preview::PreviewKey::new(
                        &sha,
                        page,
                        presentator_materials::preview::THUMB_SIZE,
                        presentator_materials::preview::PREVIEW_CACHE_VERSION,
                    );
                    if !presentator_materials::preview::cache_path_for(&root, &key).is_file() {
                        all = false;
                        break;
                    }
                }
                if all {
                    preview_verified = true;
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !preview_verified {
            return Err(format!(
                "pptx probe: preview cache incomplete pages={pages} thumb={thumb_ready} large={large_ready}"
            ));
        }
    } else {
        handle
            .try_submit(presentator_application::commands::AppCommand::Show(
                presentator_application::commands::ShowCommand::StartAuto { material_id },
            ))
            .map_err(|error| format!("start auto: {error:?}"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
        let mut active = false;
        while std::time::Instant::now() < deadline {
            let snapshot = handle.snapshot();
            if snapshot.show.playback_lifecycle.phase
                == presentator_engine_api::PlaybackPhase::Active
            {
                active = true;
                break;
            }
            if snapshot.show.playback_lifecycle.phase
                == presentator_engine_api::PlaybackPhase::Failed
            {
                return Err(format!(
                    "executor probe: local open failed: {:?}",
                    snapshot.show.playback_lifecycle.error
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !active {
            return Err("executor probe: local Active observation отсутствует".into());
        }
        local_stage_opened = true;
        let stage_kind = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| material.kind);
        if matches!(
            stage_kind,
            Some(presentator_core::material::MaterialKind::Pdf)
                | Some(presentator_core::material::MaterialKind::Image)
        ) && !super::stage::probe_window_visible()
        {
            return Err("executor probe: PDF/Image окно не подтвердило видимость".into());
        }
        if stage_kind == Some(presentator_core::material::MaterialKind::PowerPoint)
            && !super::stage::probe_ppt_window_visible()
        {
            return Err("executor probe: PowerPoint окно не подтвердило видимость".into());
        }
        if super::stage::probe_observed_slide().is_none()
            && matches!(
                stage_kind,
                Some(presentator_core::material::MaterialKind::Pdf)
                    | Some(presentator_core::material::MaterialKind::Image)
                    | Some(presentator_core::material::MaterialKind::PowerPoint)
            )
        {
            return Err("executor probe: observed slide отсутствует у готового ресурса".into());
        }
        if stage_kind == Some(presentator_core::material::MaterialKind::Video) {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some()
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let telemetry = handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .ok_or_else(|| "executor probe: видеотелеметрия отсутствует".to_string())?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < deadline
                && handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| video.duration <= 0.0)
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| video.duration <= 0.0)
            {
                return Err("executor probe: видеотелеметрия без длительности".into());
            }
            let control = |control| {
                handle
                    .try_submit(presentator_application::commands::AppCommand::VideoControl {
                        agent_id: None,
                        control,
                    })
                    .map_err(|error| format!("video control: {error:?}"))
            };
            control(presentator_fleet::protocol::VideoControl::Pause)?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| !video.playing)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| !video.playing)
            {
                return Err("executor probe: Pause не подтверждён телеметрией".into());
            }
            control(presentator_fleet::protocol::VideoControl::Seek(2.5))?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| (video.position - 2.5).abs() <= 1.0)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| (video.position - 2.5).abs() <= 1.0)
            {
                return Err("executor probe: Seek не подтверждён телеметрией".into());
            }
            control(presentator_fleet::protocol::VideoControl::Resume)?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| video.playing)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| video.playing)
            {
                return Err("executor probe: Resume не подтверждён телеметрией".into());
            }
            control(presentator_fleet::protocol::VideoControl::SetMuted(true))?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| video.muted == Some(true))
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| video.muted == Some(true))
            {
                return Err("executor probe: Mute не подтверждён телеметрией".into());
            }
            control(presentator_fleet::protocol::VideoControl::Stop)?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .video
                    .is_some_and(|video| video.stopped && !video.playing)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if !handle
                .snapshot()
                .show
                .playback_lifecycle
                .video
                .is_some_and(|video| video.stopped && !video.playing)
            {
                return Err("executor probe: Stop не подтверждён телеметрией".into());
            }
            presentator_diagnostics::jlog!(
                "[TauriExecutorProbe] VIDEO_TELEMETRY duration={:.2} pause_seek_resume_mute_stop=ok",
                telemetry.duration
            );
        }
        let pages = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| material.pages)
            .unwrap_or(0);
        let kind = handle
            .snapshot()
            .show
            .playback_lifecycle
            .kind;
        if pages > 1
            && matches!(
                kind,
                Some(presentator_core::material::MaterialKind::PowerPoint)
                    | Some(presentator_core::material::MaterialKind::Pdf)
            )
        {
            let before = handle
                .snapshot()
                .show
                .playback_lifecycle
                .position
                .slide
                .unwrap_or(1);
            handle
                .try_submit(presentator_application::commands::AppCommand::Navigate(
                    presentator_application::commands::NavigationCommand::Next,
                ))
                .map_err(|error| format!("next: {error:?}"))?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .position
                    .slide
                    .is_some_and(|slide| slide > before)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let next = handle
                .snapshot()
                .show
                .playback_lifecycle
                .position
                .slide;
            if !next.is_some_and(|slide| slide > before)
                || !super::stage::probe_observed_slide()
                    .is_some_and(|slide| slide > before)
            {
                return Err(format!(
                    "executor probe: local Next не изменил observed slide: before={before} after={next:?} stage={:?}",
                    super::stage::probe_observed_slide()
                ));
            }
            handle
                .try_submit(presentator_application::commands::AppCommand::Navigate(
                    presentator_application::commands::NavigationCommand::Previous,
                ))
                .map_err(|error| format!("previous: {error:?}"))?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            while std::time::Instant::now() < deadline {
                if handle
                    .snapshot()
                    .show
                    .playback_lifecycle
                    .position
                    .slide
                    == Some(before)
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if handle
                .snapshot()
                .show
                .playback_lifecycle
                .position
                .slide
                != Some(before)
            {
                return Err("executor probe: local Previous не вернул observed slide".into());
            }
            nav_verified = true;
        }
        handle
            .try_submit(presentator_application::commands::AppCommand::Show(
                presentator_application::commands::ShowCommand::Close { saved: None },
            ))
            .map_err(|error| format!("close show: {error:?}"))?;
    }
    let offline_requested = std::env::var_os("PRESENTATOR_PROBE_OFFLINE").is_some();
    let mut offline_verified = false;
    if offline_requested {
        let kind = handle
            .snapshot()
            .materials
            .get(material_id)
            .map(|material| material.kind);
        let include_raster =
            kind == Some(presentator_core::material::MaterialKind::PowerPoint);
        let destination = dir.join("probe.presentatorpack");
        handle
            .try_submit(presentator_application::commands::AppCommand::OfflineExport(
                presentator_application::offline::OfflineExportCommand::Export {
                    destination: destination.clone(),
                    selected: vec![material_id],
                    include_original: true,
                    include_raster,
                },
            ))
            .map_err(|error| format!("offline export: {error:?}"))?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        while std::time::Instant::now() < deadline {
            let export = handle.snapshot().offline_export.clone();
            match export.state {
                presentator_application::offline::OfflineExportState::Done => {
                    if destination.is_file() {
                        offline_verified = true;
                        break;
                    }
                    return Err("offline probe: Done без файла пакета".into());
                }
                presentator_application::offline::OfflineExportState::Failed
                | presentator_application::offline::OfflineExportState::Cancelled => {
                    return Err(format!(
                        "offline probe: state={:?} error={:?}",
                        export.state, export.error
                    ));
                }
                _ => {}
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !offline_verified {
            let export = handle.snapshot().offline_export.clone();
            let material = handle
                .snapshot()
                .materials
                .get(material_id)
                .map(|material| {
                    (
                        material.raster_ready,
                        material.raster_slides,
                        material.pages,
                    )
                });
            return Err(format!(
                "offline probe: нет Done state={:?} error={:?} raster_current={:?} raster_ready={} total={} material={:?}",
                export.state,
                export.error,
                export.raster_current,
                export.raster_ready,
                export.raster_total,
                material
            ));
        }
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut idle = false;
    while std::time::Instant::now() < deadline {
        if handle.snapshot().show.playback_lifecycle.phase
            == presentator_engine_api::PlaybackPhase::Idle
        {
            idle = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if !idle {
        return Err("executor probe: local Close не подтвердил Idle".into());
    }
    let closed_kind = handle
        .snapshot()
        .materials
        .get(material_id)
        .map(|material| material.kind);
    if local_stage_opened
        && matches!(
            closed_kind,
            Some(presentator_core::material::MaterialKind::Pdf)
                | Some(presentator_core::material::MaterialKind::Image)
        )
        && super::stage::probe_window_visible()
    {
        return Err("executor probe: PDF/Image окно осталось видимым после Close".into());
    }
    if local_stage_opened
        && closed_kind == Some(presentator_core::material::MaterialKind::PowerPoint)
        && super::stage::probe_ppt_close_verified() != Some(false)
    {
        return Err(format!(
            "executor probe: PowerPoint Close не подтверждён: verified={:?} visible={}",
            super::stage::probe_ppt_close_verified(),
            super::stage::probe_ppt_window_visible()
        ));
    }
    if local_stage_opened && super::stage::probe_observed_slide().is_some() {
        return Err("executor probe: observed slide не очищен после Close".into());
    }
    effects.stop();
    offline.stop();
    drop(stage);
    let _ = ppt.stop_async();
    handle.request_shutdown();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !handle.done_flag().load(std::sync::atomic::Ordering::SeqCst)
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let stopped = handle.done_flag().load(std::sync::atomic::Ordering::SeqCst);
    let _ = std::fs::remove_dir_all(&dir);
    let mode = if pptx_mode {
        "pptx_preview=verified"
    } else {
        "local_open=active local_close=idle"
    };
    Ok(format!(
        "TAURI_EXECUTOR_PROBE OK material={material_id} {mode} raster={raster_verified} nav={nav_verified} offline={offline_verified} runtime_stopped={stopped}"
    ))
}

pub fn probe() -> Result<String, String> {
    // Headless production-composition probe: no WebView2, no second Runtime.
    let handle = presentator_application::runtime::ApplicationHandle::start(
        presentator_core::AppMode::Controller,
        None,
        Arc::new(|| {}),
        presentator_application::probe::probe_dependencies(
            &std::env::temp_dir().join(format!(
                "presentator-tauri-probe-{}",
                std::process::id()
            )),
        ),
    );
    let handle = Arc::new(handle);
    let adapter = Arc::new(super::composition::WorkflowAdapter::new(handle.clone()));
    let owner = presentator_api::ApplicationRuntimeOwner::new();
    let api = owner
        .start_with_handle(adapter, handle.clone())
        .map_err(|error| format!("tauri probe: {error}"))?;
    let snapshot = api.snapshot();
    if snapshot.lifecycle != presentator_api::RuntimeLifecycleDto::Running {
        return Err("Tauri probe Runtime не Running".into());
    }
    let events = super::events::EventRegistry::default();
    let start = events
        .subscribe(&api, 64)
        .map_err(|error| format!("tauri probe subscribe: {error}"))?;
    let batch = events
        .poll(&start.subscription_id.to_string(), 16)
        .map_err(|error| format!("tauri probe poll: {error}"))?;
    let _ = events.unsubscribe(&start.subscription_id.to_string());
    let version = super::ipc::api_version();
    api.request_shutdown();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !api.lifecycle_status().confirmed_stopped && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let lifecycle = api.lifecycle_status();
    if !lifecycle.confirmed_stopped {
        return Err("Tauri probe Runtime не подтвердил остановку".into());
    }
    if lifecycle.unconfirmed || !lifecycle.shutdown_confirmed {
        return Err(format!(
            "Tauri probe shutdown содержит Unconfirmed: {:?}",
            lifecycle
                .shutdown
                .as_ref()
                .map(|shutdown| shutdown.unconfirmed_reasons.clone())
        ));
    }
    Ok(format!(
        "TAURI_SHELL_PROBE OK api={version} instance={} subscription={} events={} resync={} lifecycle={:?} shutdown_confirmed={}",
        snapshot.runtime_instance_id,
        start.subscription_id,
        batch.events.len(),
        batch.resync_required,
        lifecycle.lifecycle,
        lifecycle.shutdown_confirmed
    ))
}

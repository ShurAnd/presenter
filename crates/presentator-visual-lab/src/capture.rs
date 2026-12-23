use crate::geometry::Rect;
use crate::report::{now_ms, OutcomeStatus};
use crate::scenario::{CaptureOutcome, CaptureRequest, StepEvidence, StepFailure};
use crate::session::RenderManifest;
use crate::visual_assertions::{assess, RenderEvidence, VisualSpec};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_CAPTURE_PIXELS: u64 = 32_000_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CaptureMetadata {
    pub schema: u32,
    pub run_id: String,
    pub scenario_id: String,
    pub step_id: String,
    pub participant_id: String,
    pub engine: Option<String>,
    pub material_sha256: Option<String>,
    pub show_id: Option<u64>,
    pub generation: Option<u64>,
    pub frame_dimensions: (u32, u32),
    pub viewport: Rect,
    pub timestamp_ms: u64,
    pub source: String,
    pub render: Option<RenderManifest>,
    pub offenders: Vec<String>,
}

pub fn capture(request: &CaptureRequest) -> Result<CaptureOutcome, StepFailure> {
    let started = std::time::Instant::now();
    let layout = crate::session::read_layout(&request.run_dir.join("layout.json"))
        .map_err(|error| StepFailure::unknown(format!("CaptureUnavailable(layout): {error}")))?;
    let controller: crate::session::ParticipantManifest =
        read_json(&request.run_dir.join("participants/controller.json"))?;
    let profiles = crate::session::expected_participant_profiles(&controller.profile, &layout);
    let participants = crate::session::read_participants(&request.run_dir, &layout, &profiles);
    let selected = request.participant.as_deref();
    let targets: Vec<_> = layout
        .participants
        .iter()
        .filter(|participant| {
            participant.viewport.visible
                && selected.is_none_or(|selected| selected == participant.participant_id)
        })
        .collect();
    if let Some(selected) = selected {
        validate_capture_target(selected, targets.is_empty())?;
    }
    let expected_participants = targets.len();
    let expected_assertions = targets
        .iter()
        .filter(|participant| participant.participant_id != "controller")
        .count();
    validate_capture_plan(expected_participants, expected_assertions)?;
    let mut evidence = StepEvidence {
        actual: "visible screen capture".into(),
        ..Default::default()
    };
    let mut assessments = Vec::new();
    for assigned in targets.iter().copied() {
        let participant = participants
            .iter()
            .find(|participant| participant.participant_id == assigned.participant_id)
            .ok_or_else(|| {
                StepFailure::unknown(format!(
                    "CaptureUnavailable(manifest): {}",
                    assigned.participant_id
                ))
            })?;
        let window = crate::host::primary_window(participant).ok_or_else(|| {
            StepFailure::unknown(format!(
                "CaptureUnavailable(primary window): {}",
                assigned.participant_id
            ))
        })?;
        let report = crate::window::coverage(
            &assigned.participant_id,
            "capture-preflight",
            window.hwnd as isize,
            assigned.viewport.rect,
        );
        if !report.fully_visible {
            return Err(coverage_failure(&report));
        }
        let _ = content_rect(window.hwnd as isize, assigned.viewport.rect)?;
    }
    let capture_started = std::time::Instant::now();
    if selected.is_none() {
        let path = capture_path(request, "layout");
        let metadata = CaptureMetadata {
            schema: 1,
            run_id: request.run_id.clone(),
            scenario_id: request.scenario_id.clone(),
            step_id: request.step_id.clone(),
            participant_id: "layout".into(),
            engine: None,
            material_sha256: None,
            show_id: None,
            generation: None,
            frame_dimensions: (layout.monitor.width as u32, layout.monitor.height as u32),
            viewport: layout.monitor,
            timestamp_ms: now_ms(),
            source: "visible_screen".into(),
            render: None,
            offenders: Vec::new(),
        };
        let frame = capture_checked("layout", None, layout.monitor, layout.monitor)?;
        save_frame(&path, &frame, &metadata)?;
        evidence
            .screenshots
            .push(relative_path(&request.run_dir, &path));
    }
    for assigned in targets.iter().copied() {
        let participant = participants
            .iter()
            .find(|participant| participant.participant_id == assigned.participant_id)
            .ok_or_else(|| {
                StepFailure::unknown(format!(
                    "CaptureUnavailable(manifest): {}",
                    assigned.participant_id
                ))
            })?;
        let window = crate::host::primary_window(participant).ok_or_else(|| {
            StepFailure::unknown(format!(
                "CaptureUnavailable(primary window): {}",
                assigned.participant_id
            ))
        })?;
        let viewport = assigned.viewport.rect;
        if request.expect_released
            && assigned.participant_id != "controller"
            && !crate::session::lifecycle_release_confirmed(
                participant.lifecycle.as_ref(),
                participant.render.is_some(),
            )
        {
            return Err(StepFailure::unconfirmed(format!(
                "release_unconfirmed: {} current={} retired={} queued={} render={}",
                assigned.participant_id,
                participant.lifecycle.as_ref().is_some_and(|state| state.current.is_some()),
                participant.lifecycle.as_ref().map_or("Unknown".into(), |state| state.retired.len().to_string()),
                participant.lifecycle.as_ref().is_some_and(|state| state.queued.is_some()),
                participant.render.is_some(),
            )));
        }
        let report = crate::window::coverage(
            &assigned.participant_id,
            "capture",
            window.hwnd as isize,
            viewport,
        );
        if !report.fully_visible {
            return Err(coverage_failure(&report));
        }
        let rect = content_rect(window.hwnd as isize, viewport)?;
        let frame = capture_checked(
            &assigned.participant_id,
            Some(window.hwnd as isize),
            rect,
            layout.monitor,
        )?;
        let after = crate::window::coverage(
            &assigned.participant_id,
            "capture-after",
            window.hwnd as isize,
            viewport,
        );
        if !after.fully_visible {
            return Err(StepFailure {
                status: OutcomeStatus::Unknown,
                diagnostic: format!(
                    "capture changed/offender after frame: {:?}",
                    after.offenders
                ),
                evidence,
                assessments,
            });
        }
        let path = capture_path(request, &assigned.participant_id);
        let metadata = CaptureMetadata {
            schema: 1,
            run_id: request.run_id.clone(),
            scenario_id: request.scenario_id.clone(),
            step_id: request.step_id.clone(),
            participant_id: assigned.participant_id.clone(),
            engine: participant
                .render
                .as_ref()
                .map(|render| render.engine.clone())
                .or_else(|| participant.engine.clone()),
            material_sha256: participant
                .render
                .as_ref()
                .map(|render| render.material_sha256.clone()),
            show_id: participant.render.as_ref().map(|render| render.show_id),
            generation: participant.render.as_ref().map(|render| render.generation),
            frame_dimensions: frame.dimensions(),
            viewport: rect,
            timestamp_ms: now_ms(),
            source: "visible_screen".into(),
            render: participant.render.clone(),
            offenders: Vec::new(),
        };
        save_frame(&path, &frame, &metadata)?;
        evidence
            .screenshots
            .push(relative_path(&request.run_dir, &path));
        evidence.identities.insert(
            format!("{}:hwnd", assigned.participant_id),
            window.hwnd.to_string(),
        );
        if let Some(render) = &participant.render {
            evidence.identities.insert(
                format!("{}:show_id", assigned.participant_id),
                render.show_id.to_string(),
            );
            evidence.identities.insert(
                format!("{}:generation", assigned.participant_id),
                render.generation.to_string(),
            );
            evidence.identities.insert(
                format!("{}:material", assigned.participant_id),
                render.material_sha256.clone(),
            );
            if let Some(size) = render.rendered {
                evidence.identities.insert(
                    format!("{}:rendered", assigned.participant_id),
                    format!("{}x{}", size.0, size.1),
                );
            }
        }
        if assigned.participant_id != "controller" {
            let mut spec = request
                .assertion
                .clone()
                .unwrap_or_else(VisualSpec::non_blank);
            if let Some(expected) = request.expectations.get(&assigned.participant_id) {
                spec.expected_show_id.get_or_insert(expected.show_id);
                spec.expected_material_sha256
                    .get_or_insert(expected.material_sha256.clone());
                spec.expected_generation.get_or_insert(expected.generation);
            }
            let render = participant
                .render
                .as_ref()
                .map(|render| RenderEvidence {
                    requested: render.requested,
                    rendered: render.rendered,
                    generation: Some(render.generation),
                    page: render.page,
                    show_id: Some(render.show_id),
                    material_sha256: Some(render.material_sha256.clone()),
                    frame_id: Some(render.frame_id),
                    ready: Some(render.ready),
                })
                .unwrap_or_default();
            let diff_started = std::time::Instant::now();
            let assessment = assess(&frame, &spec, &render);
            evidence.identities.insert(
                format!("{}:visual_diff_ms", assigned.participant_id),
                diff_started.elapsed().as_millis().to_string(),
            );
            assessments.push(assessment);
        }
    }
    evidence.identities.insert(
        "capture_ms".into(),
        capture_started.elapsed().as_millis().to_string(),
    );
    evidence.identities.insert(
        "capture_total_ms".into(),
        started.elapsed().as_millis().to_string(),
    );
    evidence.identities.insert(
        "expected_participants".into(),
        expected_participants.to_string(),
    );
    evidence
        .identities
        .insert("checked_participants".into(), targets.len().to_string());
    evidence
        .identities
        .insert("expected_assertions".into(), expected_assertions.to_string());
    evidence
        .identities
        .insert("checked_assertions".into(), assessments.len().to_string());
    validate_capture_counts(
        expected_participants,
        targets.len(),
        expected_assertions,
        assessments.len(),
    )?;
    if let Some(failed) = assessments.iter().find(|assessment| !assessment.passed) {
        let status = if matches!(
            failed.code.as_str(),
            "capture_unavailable" | "render_size_unknown" | "render_request_unknown"
        ) {
            OutcomeStatus::Unknown
        } else {
            OutcomeStatus::Fail
        };
        return Err(StepFailure {
            status,
            diagnostic: format!("{}: {}", failed.code, failed.diagnostic),
            evidence,
            assessments,
        });
    }
    Ok(CaptureOutcome {
        evidence,
        assessments,
    })
}

pub fn coverage_failure(report: &crate::window::VisibilityReport) -> StepFailure {
    StepFailure {
        status: OutcomeStatus::Unknown,
        diagnostic: format!(
            "CaptureUnavailable(offender): participant={} status={:?} visible={}/{} window_present={} window_visible={} positioned={} expected={:?} actual={:?} reason={} offenders={:?}",
            report.participant_id,
            report.status,
            report.visible_points,
            report.total_points,
            report.window_present,
            report.window_visible,
            report.positioned,
            report.expected,
            report.actual,
            report.reason.as_deref().unwrap_or("Unknown"),
            report.offenders,
        ),
        evidence: StepEvidence::default(),
        assessments: Vec::new(),
    }
}

pub fn validate_capture_target(selected: &str, missing: bool) -> Result<(), StepFailure> {
    if missing {
        return Err(StepFailure::fail(format!(
            "missing_target: {selected}; expected Agent отсутствует в текущей layout"
        )));
    }
    Ok(())
}

pub fn validate_capture_plan(
    expected_participants: usize,
    expected_assertions: usize,
) -> Result<(), StepFailure> {
    if expected_participants == 0 {
        return Err(StepFailure::fail("empty_targets: capture не имеет ожидаемых участников"));
    }
    if expected_assertions == 0 {
        return Err(StepFailure::fail(
            "empty_assertions: обязательный capture не имеет Agent assertions",
        ));
    }
    Ok(())
}

pub fn validate_capture_counts(
    expected_participants: usize,
    actual_participants: usize,
    expected_assertions: usize,
    actual_assertions: usize,
) -> Result<(), StepFailure> {
    if expected_participants != actual_participants {
        return Err(StepFailure::fail(format!(
            "participant_count_mismatch: expected={expected_participants} actual={actual_participants}"
        )));
    }
    if expected_assertions != actual_assertions {
        return Err(StepFailure::fail(format!(
            "assertion_count_mismatch: expected={expected_assertions} actual={actual_assertions}"
        )));
    }
    Ok(())
}

fn capture_path(request: &CaptureRequest, suffix: &str) -> PathBuf {
    request
        .run_dir
        .join("captures")
        .join(&request.scenario_id)
        .join(format!(
            "{}-{}-{}.png",
            sanitize(&request.step_id),
            sanitize(&request.name),
            sanitize(suffix),
        ))
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .take(96)
        .collect()
}

fn relative_path(run_dir: &Path, path: &Path) -> String {
    path.strip_prefix(run_dir)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, StepFailure> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| StepFailure::unknown(format!("{}: {error}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|error| StepFailure::unknown(format!("{}: {error}", path.display())))
}

fn save_frame(
    path: &Path,
    frame: &RgbaImage,
    metadata: &CaptureMetadata,
) -> Result<(), StepFailure> {
    let parent = path
        .parent()
        .ok_or_else(|| StepFailure::unknown("capture path has no parent"))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| StepFailure::unknown(format!("capture mkdir: {error}")))?;
    frame
        .save(path)
        .map_err(|error| StepFailure::unknown(format!("CaptureUnavailable(PNG): {error}")))?;
    let metadata_path = path.with_extension("json");
    let text = serde_json::to_string_pretty(metadata)
        .map_err(|error| StepFailure::unknown(error.to_string()))?;
    crate::session::write_atomic(&metadata_path, text.as_bytes()).map_err(StepFailure::unknown)
}

#[cfg(windows)]
fn content_rect(hwnd: isize, viewport: Rect) -> Result<Rect, StepFailure> {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    let hwnd = HWND(hwnd as *mut _);
    let mut rect = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rect) }
        .map_err(|error| StepFailure::unknown(format!("GetClientRect: {error}")))?;
    let mut origin = POINT {
        x: rect.left,
        y: rect.top,
    };
    unsafe { ClientToScreen(hwnd, &mut origin) }
        .ok()
        .map_err(|error| StepFailure::unknown(format!("ClientToScreen: {error}")))?;
    let actual = Rect {
        x: origin.x,
        y: origin.y,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    };
    actual.validate().map_err(StepFailure::unknown)?;
    actual
        .intersection(viewport)
        .filter(|visible| *visible == actual)
        .ok_or_else(|| {
            StepFailure::unknown(format!(
                "content rect выходит за viewport: {actual:?} / {viewport:?}"
            ))
        })
}

#[cfg(not(windows))]
fn content_rect(_hwnd: isize, _viewport: Rect) -> Result<Rect, StepFailure> {
    Err(StepFailure::unknown("CaptureUnavailable: Windows required"))
}

#[cfg(windows)]
fn capture_checked(
    participant: &str,
    hwnd: Option<isize>,
    rect: Rect,
    monitor: Rect,
) -> Result<RgbaImage, StepFailure> {
    if rect.intersection(monitor) != Some(rect) {
        return Err(StepFailure::unknown(format!(
            "{participant}: capture rect вне monitor"
        )));
    }
    let (width, height) = rect
        .size()
        .ok_or_else(|| StepFailure::unknown("invalid capture size"))?;
    if u64::from(width) * u64::from(height) > MAX_CAPTURE_PIXELS {
        return Err(StepFailure::unknown("capture pixel budget exceeded"));
    }
    capture_screen(rect, width, height).map_err(|error| {
        let _ = hwnd;
        StepFailure::unknown(format!("CaptureUnavailable({participant}): {error}"))
    })
}

#[cfg(not(windows))]
fn capture_checked(
    _participant: &str,
    _hwnd: Option<isize>,
    _rect: Rect,
    _monitor: Rect,
) -> Result<RgbaImage, StepFailure> {
    Err(StepFailure::unknown("CaptureUnavailable: Windows required"))
}

#[cfg(windows)]
fn capture_screen(rect: Rect, width: u32, height: u32) -> Result<RgbaImage, String> {
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        SRCCOPY,
    };
    unsafe {
        windows::Win32::Graphics::Dwm::DwmFlush()
            .map_err(|error| format!("DwmFlush(capture): {error}"))?;
        let screen = GetDC(None);
        if screen.0.is_null() {
            return Err("GetDC returned null".into());
        }
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width as i32, height as i32);
        if dc.0.is_null() || bitmap.0.is_null() {
            if !bitmap.0.is_null() {
                let _ = DeleteObject(bitmap);
            }
            if !dc.0.is_null() {
                let _ = DeleteDC(dc);
            }
            ReleaseDC(None, screen);
            return Err("CreateCompatibleDC/Bitmap failed".into());
        }
        let old = SelectObject(dc, bitmap);
        let copied = BitBlt(
            dc,
            0,
            0,
            width as i32,
            height as i32,
            screen,
            rect.x,
            rect.y,
            SRCCOPY,
        );
        let mut bgra = vec![0u8; width as usize * height as usize * 4];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let rows = if copied.is_ok() {
            GetDIBits(
                dc,
                bitmap,
                0,
                height,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut info,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        let _ = SelectObject(dc, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        if rows != height as i32 {
            return Err(format!(
                "BitBlt/GetDIBits returned {rows}, expected {height}"
            ));
        }
        let mut rgba = bgra;
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        RgbaImage::from_raw(width, height, rgba)
            .ok_or_else(|| "RGBA capture stride mismatch".into())
    }
}


#[cfg(test)]
mod negative_controls {
    use super::*;
    use crate::session::{LifecycleManifest, PlayerStateManifest};

    fn request(run_dir: PathBuf) -> CaptureRequest {
        CaptureRequest {
            run_dir,
            run_id: "negative".into(),
            scenario_id: "capture".into(),
            step_id: "q14".into(),
            name: "missing".into(),
            participant: None,
            assertion: None,
            expect_released: false,
            expectations: Default::default(),
        }
    }

    fn released_lifecycle() -> LifecycleManifest {
        LifecycleManifest {
            pse_lease: Some(false),
            background_painted: Some(true),
            background_visible: Some(true),
            ..Default::default()
        }
    }

    #[test]
    fn q14_missing_capture_uses_production_capture_path() {
        let run_dir = std::env::temp_dir().join(format!(
            "presentator-q14-missing-{}-{}",
            std::process::id(),
            crate::report::now_ms()
        ));
        let failure = capture(&request(run_dir)).unwrap_err();
        assert_eq!(failure.status, OutcomeStatus::Unknown);
        assert!(failure.diagnostic.contains("CaptureUnavailable(layout)"));
    }

    #[test]
    fn q15_overlap_uses_production_coverage_failure() {
        let mut report = crate::window::VisibilityReport::unavailable(
            "agent-01",
            "capture",
            Rect::new(0, 0, 64, 36).unwrap(),
            "overlap".into(),
        );
        report.offenders = vec!["hwnd=0x42 pid=42 class=ConsoleWindowClass".into()];
        let failure = coverage_failure(&report);
        assert_eq!(failure.status, OutcomeStatus::Unknown);
        assert!(failure.diagnostic.contains("ConsoleWindowClass"));
    }

    #[test]
    fn q19_missing_agent_is_rejected() {
        assert!(validate_capture_target("agent-02", true).is_err());
    }

    #[test]
    fn q20_empty_targets_are_rejected() {
        assert_eq!(
            validate_capture_plan(0, 1).unwrap_err().diagnostic,
            "empty_targets: capture не имеет ожидаемых участников"
        );
    }

    #[test]
    fn q21_empty_required_assertions_are_rejected() {
        assert!(validate_capture_plan(1, 0)
            .unwrap_err()
            .diagnostic
            .contains("empty_assertions"));
    }

    #[test]
    fn q28_false_idle_with_live_player_is_not_release() {
        let lifecycle = LifecycleManifest {
            current: Some(PlayerStateManifest::default()),
            ..released_lifecycle()
        };
        assert!(!crate::session::lifecycle_release_confirmed(
            Some(&lifecycle),
            false
        ));
    }

    #[test]
    fn q29_background_painted_does_not_override_occlusion() {
        let lifecycle = released_lifecycle();
        assert!(crate::session::lifecycle_release_confirmed(
            Some(&lifecycle),
            false
        ));
        let mut report = crate::window::VisibilityReport::unavailable(
            "agent-01",
            "capture",
            Rect::new(0, 0, 64, 36).unwrap(),
            "occluded".into(),
        );
        report.actual = Some(Rect::new(0, 0, 96, 54).unwrap());
        let failure = coverage_failure(&report);
        assert_eq!(failure.status, OutcomeStatus::Unknown);
        assert!(failure.diagnostic.contains("participant=agent-01"));
        assert!(failure.diagnostic.contains("reason=occluded"));
        assert!(failure.diagnostic.contains("width: 64, height: 36"));
        assert!(failure.diagnostic.contains("width: 96, height: 54"));
    }

    #[test]
    fn q34_missing_release_confirmation_is_not_idle_success() {
        let lifecycle = LifecycleManifest {
            retired: vec![PlayerStateManifest::default()],
            ..released_lifecycle()
        };
        assert!(!crate::session::lifecycle_release_confirmed(
            Some(&lifecycle),
            false
        ));
    }

    #[test]
    fn q35_expected_and_actual_agent_counts_must_match() {
        assert!(validate_capture_counts(3, 2, 3, 3).is_err());
        assert!(validate_capture_counts(3, 3, 3, 2).is_err());
        assert!(validate_capture_counts(3, 3, 3, 3).is_ok());
    }
}

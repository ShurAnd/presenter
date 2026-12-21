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
    let mut evidence = StepEvidence {
        actual: "visible screen capture".into(),
        ..Default::default()
    };
    let mut assessments = Vec::new();
    for assigned in layout.participants.iter().filter(|participant| {
        participant.viewport.visible
            && selected.is_none_or(|selected| selected == participant.participant_id)
    }) {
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
            return Err(StepFailure {
                status: OutcomeStatus::Unknown,
                diagnostic: format!("CaptureUnavailable(offender): {:?}", report.offenders),
                evidence,
                assessments,
            });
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
    for assigned in layout.participants.iter().filter(|participant| {
        participant.viewport.visible
            && selected.is_none_or(|selected| selected == participant.participant_id)
    }) {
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
        let report = crate::window::coverage(
            &assigned.participant_id,
            "capture",
            window.hwnd as isize,
            viewport,
        );
        if !report.fully_visible {
            return Err(StepFailure {
                status: OutcomeStatus::Unknown,
                diagnostic: format!("CaptureUnavailable(offender): {:?}", report.offenders),
                evidence,
                assessments,
            });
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
            let spec = request
                .assertion
                .clone()
                .unwrap_or_else(VisualSpec::non_blank);
            let render = participant
                .render
                .as_ref()
                .map(|render| RenderEvidence {
                    requested: render.requested,
                    rendered: render.rendered,
                    generation: Some(render.generation),
                    page: render.page,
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

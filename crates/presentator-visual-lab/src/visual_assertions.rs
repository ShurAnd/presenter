use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualKind {
    NonBlank,
    Black,
    Reference,
    Same,
    Different,
    Motion,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualSpec {
    pub kind: VisualKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_step: Option<String>,
    #[serde(default)]
    pub cover: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_mean_error: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_p99_error: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_detail_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_render_size: Option<(u32, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_render_fraction: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_show_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_material_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_frame_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_page: Option<u32>,
    #[serde(default)]
    pub require_full_viewport: bool,
    /// Дополнительно требует фактического release именно захваченного Agent.
    #[serde(default)]
    pub expect_released: bool,
    #[serde(default)]
    pub reference_is_capture: bool,
}

impl VisualSpec {
    pub fn non_blank() -> Self {
        Self {
            kind: VisualKind::NonBlank,
            reference: None,
            compare_step: None,
            cover: false,
            max_mean_error: None,
            max_p99_error: None,
            min_detail_ratio: None,
            min_render_size: None,
            min_render_fraction: None,
            expected_show_id: None,
            expected_material_sha256: None,
            expected_frame_id: None,
            expected_generation: None,
            expected_page: None,
            require_full_viewport: false,
            expect_released: false,
            reference_is_capture: false,
        }
    }

    pub fn reference(path: impl Into<PathBuf>, cover: bool) -> Self {
        Self {
            kind: VisualKind::Reference,
            reference: Some(path.into()),
            cover,
            max_mean_error: Some(4.0),
            max_p99_error: Some(32.0),
            min_detail_ratio: Some(0.80),
            ..Self::non_blank()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenderEvidence {
    pub requested: Option<(u32, u32)>,
    pub rendered: Option<(u32, u32)>,
    pub generation: Option<u64>,
    pub page: Option<u32>,
    pub show_id: Option<u64>,
    pub material_sha256: Option<String>,
    pub frame_id: Option<u64>,
    pub ready: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VisualAssessment {
    pub passed: bool,
    pub code: String,
    pub diagnostic: String,
    pub mean_error: Option<f64>,
    pub p99_error: Option<f64>,
    pub detail_ratio: Option<f64>,
    pub changed_fraction: Option<f64>,
}

impl VisualAssessment {
    fn fail(code: &str, diagnostic: impl Into<String>) -> Self {
        Self {
            passed: false,
            code: code.into(),
            diagnostic: diagnostic.into(),
            mean_error: None,
            p99_error: None,
            detail_ratio: None,
            changed_fraction: None,
        }
    }

    fn pass(code: &str, diagnostic: impl Into<String>) -> Self {
        Self::fail(code, diagnostic).with_pass()
    }

    fn with_pass(mut self) -> Self {
        self.passed = true;
        self
    }
}

pub fn assess(frame: &RgbaImage, spec: &VisualSpec, render: &RenderEvidence) -> VisualAssessment {
    if let Some(expected) = spec.expected_show_id {
        if render.show_id != Some(expected) {
            return VisualAssessment::fail(
                "stale_show",
                format!("show {:?}, ожидался {expected}", render.show_id),
            );
        }
    }
    if let Some(expected) = &spec.expected_material_sha256 {
        if !render
            .material_sha256
            .as_ref()
            .is_some_and(|actual| actual.eq_ignore_ascii_case(expected))
        {
            return VisualAssessment::fail("stale_material", "material SHA-256 не совпадает с активным Start");
        }
    }
    if (spec.expected_show_id.is_some()
        || spec.expected_material_sha256.is_some()
        || spec.expected_generation.is_some())
        && render.ready != Some(true)
    {
        return VisualAssessment::fail(
            "render_not_ready",
            format!("render identity существует, но фактическая готовность={:?}", render.ready),
        );
    }
    if let Some(expected) = spec.expected_frame_id {
        if render.frame_id != Some(expected) {
            return VisualAssessment::fail(
                "stale_frame",
                format!("frame {:?}, ожидался {expected}", render.frame_id),
            );
        }
    }
    if let Some((min_width, min_height)) = spec.min_render_size {
        let Some((width, height)) = render.rendered else {
            return VisualAssessment::fail(
                "render_size_unknown",
                "размер render buffer не опубликован",
            );
        };
        if width < min_width || height < min_height {
            return VisualAssessment::fail(
                "render_buffer_too_small",
                format!("render buffer {width}x{height}, минимум {min_width}x{min_height}"),
            );
        }
    }
    if let Some((minimum_x, minimum_y)) = spec.min_render_fraction {
        if !minimum_x.is_finite()
            || !minimum_y.is_finite()
            || !(0.0..=1.0).contains(&minimum_x)
            || !(0.0..=1.0).contains(&minimum_y)
            || minimum_x == 0.0
            || minimum_y == 0.0
        {
            return VisualAssessment::fail("invalid_render_fraction", "доля render target должна быть в (0,1]");
        }
        let Some((width, height)) = render.rendered else {
            return VisualAssessment::fail(
                "render_size_unknown",
                "размер render buffer не опубликован",
            );
        };
        let actual_x = width as f64 / frame.width().max(1) as f64;
        let actual_y = height as f64 / frame.height().max(1) as f64;
        if actual_x + f64::EPSILON < minimum_x || actual_y + f64::EPSILON < minimum_y {
            return VisualAssessment::fail(
                "render_fraction_too_small",
                format!("render fraction {actual_x:.3}x{actual_y:.3}, минимум {minimum_x:.3}x{minimum_y:.3}"),
            );
        }
    }
    if spec.require_full_viewport {
        let Some(requested) = render.requested else {
            return VisualAssessment::fail(
                "render_request_unknown",
                "размер запрошенного рендера не опубликован",
            );
        };
        if requested != frame.dimensions() {
            return VisualAssessment::fail(
                "render_viewport_mismatch",
                format!(
                    "запрошен {}x{}, capture {}x{}",
                    requested.0,
                    requested.1,
                    frame.width(),
                    frame.height()
                ),
            );
        }
    }
    if let Some(expected) = spec.expected_generation {
        if render.generation != Some(expected) {
            return VisualAssessment::fail(
                "stale_generation",
                format!("generation {:?}, ожидалась {expected}", render.generation),
            );
        }
    }
    if let Some(expected) = spec.expected_page {
        if render.page != Some(expected) {
            return VisualAssessment::fail(
                "wrong_page",
                format!("page {:?}, ожидалась {expected}", render.page),
            );
        }
    }
    match spec.kind {
        VisualKind::Black => {
            let max = frame
                .pixels()
                .flat_map(|pixel| pixel.0[..3].iter().copied())
                .max()
                .unwrap_or(0);
            if max <= 3 {
                VisualAssessment::pass("expected_black", "ожидаемый чёрный кадр подтверждён")
            } else {
                VisualAssessment::fail(
                    "unexpected_content",
                    format!("ожидался чёрный кадр, max channel={max}"),
                )
            }
        }
        VisualKind::NonBlank => {
            let (minimum, maximum, energy) = luminance_stats(frame);
            if maximum.saturating_sub(minimum) < 12 && energy < 1.0 {
                VisualAssessment::fail("unexpected_blank", "кадр пустой или равномерный")
            } else {
                VisualAssessment::pass(
                    "non_blank",
                    format!("luminance={minimum}..{maximum}, edge_energy={energy:.3}"),
                )
            }
        }
        VisualKind::Reference | VisualKind::Same | VisualKind::Different | VisualKind::Motion => {
            let Some(reference) = &spec.reference else {
                return VisualAssessment::fail(
                    "reference_missing",
                    "не задан независимый reference",
                );
            };
            let source = match image::open(reference) {
                Ok(image) => image.to_rgba8(),
                Err(error) => {
                    return VisualAssessment::fail(
                        "reference_unavailable",
                        format!("{}: {error}", reference.display()),
                    )
                }
            };
            let expected = if spec.reference_is_capture {
                if source.dimensions() != frame.dimensions() {
                    return VisualAssessment::fail(
                        "capture_dimensions_mismatch",
                        format!(
                            "reference {}x{}, capture {}x{}",
                            source.width(),
                            source.height(),
                            frame.width(),
                            frame.height()
                        ),
                    );
                }
                source
            } else {
                prepare_reference(&source, frame.width(), frame.height(), spec.cover)
            };
            let metrics = compare(frame, &expected);
            let mean_limit = spec.max_mean_error.unwrap_or(4.0);
            let p99_limit = spec.max_p99_error.unwrap_or(32.0);
            let detail_limit = spec.min_detail_ratio.unwrap_or(0.80);
            let mut result = match spec.kind {
                VisualKind::Different => {
                    if metrics.changed_fraction < 0.002 || metrics.mean < 0.25 {
                        VisualAssessment::fail(
                            "previous_material",
                            "кадр совпадает с предыдущим или запрещённым reference состоянием",
                        )
                    } else {
                        VisualAssessment::pass(
                            "different_content",
                            "смена содержимого подтверждена",
                        )
                    }
                }
                VisualKind::Motion => {
                    if metrics.changed_fraction < 0.001 || metrics.mean < 0.25 {
                        VisualAssessment::fail(
                            "motion_missing",
                            "у воспроизводимого видео не обнаружено движение",
                        )
                    } else {
                        VisualAssessment::pass("motion", "движение видео подтверждено")
                    }
                }
                _ => {
                    if metrics.mean > mean_limit
                        || metrics.p99 > p99_limit
                        || metrics.detail_ratio < detail_limit
                        || metrics.corner_mean > 12.0
                    {
                        VisualAssessment::fail(
                            "visual_mismatch",
                            format!(
                                "mean={:.3}/{mean_limit}, p99={:.1}/{p99_limit}, detail={:.3}/{detail_limit}, corners={:.1}/12",
                                metrics.mean, metrics.p99, metrics.detail_ratio, metrics.corner_mean
                            ),
                        )
                    } else {
                        VisualAssessment::pass(
                            "reference_match",
                            "кадр соответствует reference и сохраняет детали",
                        )
                    }
                }
            };
            result.mean_error = Some(metrics.mean);
            result.p99_error = Some(metrics.p99);
            result.detail_ratio = Some(metrics.detail_ratio);
            result.changed_fraction = Some(metrics.changed_fraction);
            result
        }
    }
}

fn luminance_stats(frame: &RgbaImage) -> (u8, u8, f64) {
    let mut minimum = u8::MAX;
    let mut maximum = u8::MIN;
    for pixel in frame.pixels() {
        let value = luminance(pixel);
        minimum = minimum.min(value);
        maximum = maximum.max(value);
    }
    (minimum, maximum, edge_energy(frame))
}

fn luminance(pixel: &Rgba<u8>) -> u8 {
    ((pixel[0] as u32 * 77 + pixel[1] as u32 * 150 + pixel[2] as u32 * 29) >> 8) as u8
}

fn edge_energy(frame: &RgbaImage) -> f64 {
    if frame.width() < 2 || frame.height() < 2 {
        return 0.0;
    }
    let mut sum = 0u64;
    for y in 0..frame.height() {
        for x in 0..frame.width() {
            let value = luminance(frame.get_pixel(x, y)) as i32;
            if x + 1 < frame.width() {
                sum = sum.saturating_add(
                    (value - luminance(frame.get_pixel(x + 1, y)) as i32).unsigned_abs() as u64,
                );
            }
            if y + 1 < frame.height() {
                sum = sum.saturating_add(
                    (value - luminance(frame.get_pixel(x, y + 1)) as i32).unsigned_abs() as u64,
                );
            }
        }
    }
    sum as f64 / (frame.width() as f64 * frame.height() as f64)
}

#[derive(Clone, Copy, Debug)]
struct Metrics {
    mean: f64,
    p99: f64,
    detail_ratio: f64,
    changed_fraction: f64,
    corner_mean: f64,
}

fn compare(actual: &RgbaImage, expected: &RgbaImage) -> Metrics {
    let mut errors = Vec::with_capacity(actual.width() as usize * actual.height() as usize * 3);
    let mut sum = 0u64;
    let mut changed = 0usize;
    for (left, right) in actual.pixels().zip(expected.pixels()) {
        let mut pixel_changed = false;
        for channel in 0..3 {
            let error = left[channel].abs_diff(right[channel]);
            errors.push(error);
            sum = sum.saturating_add(error as u64);
            pixel_changed |= error > 16;
        }
        changed += usize::from(pixel_changed);
    }
    errors.sort_unstable();
    let count = errors.len().max(1);
    let p99 = errors[((errors.len() - 1) * 99 / 100).min(errors.len() - 1)] as f64;
    let expected_energy = edge_energy(expected);
    let detail_ratio = if expected_energy <= 0.001 {
        1.0
    } else {
        edge_energy(actual) / expected_energy
    };
    Metrics {
        mean: sum as f64 / count as f64,
        p99,
        detail_ratio,
        changed_fraction: changed as f64
            / (actual.width() as f64 * actual.height() as f64).max(1.0),
        corner_mean: corner_mean_error(actual, expected),
    }
}

fn corner_mean_error(actual: &RgbaImage, expected: &RgbaImage) -> f64 {
    let patch = (actual.width().min(actual.height()) / 20).max(1);
    let mut worst = 0.0f64;
    for (x0, y0) in [
        (0, 0),
        (actual.width() - patch, 0),
        (0, actual.height() - patch),
        (actual.width() - patch, actual.height() - patch),
    ] {
        let mut sum = 0u64;
        let mut count = 0u64;
        for y in y0..y0 + patch {
            for x in x0..x0 + patch {
                let left = actual.get_pixel(x, y);
                let right = expected.get_pixel(x, y);
                for channel in 0..3 {
                    sum = sum.saturating_add(left[channel].abs_diff(right[channel]) as u64);
                    count += 1;
                }
            }
        }
        worst = worst.max(sum as f64 / count.max(1) as f64);
    }
    worst
}

fn prepare_reference(source: &RgbaImage, width: u32, height: u32, cover: bool) -> RgbaImage {
    let (crop_x, crop_y, crop_width, crop_height) = if cover {
        let target_aspect = width as f64 / height as f64;
        let source_aspect = source.width() as f64 / source.height() as f64;
        if source_aspect > target_aspect {
            let crop_width =
                ((source.height() as f64 * target_aspect).round() as u32).clamp(1, source.width());
            (
                (source.width() - crop_width) / 2,
                0,
                crop_width,
                source.height(),
            )
        } else {
            let crop_height =
                ((source.width() as f64 / target_aspect).round() as u32).clamp(1, source.height());
            (
                0,
                (source.height() - crop_height) / 2,
                source.width(),
                crop_height,
            )
        }
    } else {
        (0, 0, source.width(), source.height())
    };
    let source = imageops::crop_imm(source, crop_x, crop_y, crop_width, crop_height).to_image();
    let (target_width, target_height, x, y) = if cover {
        (width, height, 0, 0)
    } else {
        let scale =
            (width as f64 / source.width() as f64).min(height as f64 / source.height() as f64);
        let target_width = ((source.width() as f64 * scale).round() as u32).max(1);
        let target_height = ((source.height() as f64 * scale).round() as u32).max(1);
        (
            target_width,
            target_height,
            (width - target_width) / 2,
            (height - target_height) / 2,
        )
    };
    let resized = if source.dimensions() == (target_width, target_height) {
        source
    } else {
        imageops::resize(
            &source,
            target_width,
            target_height,
            imageops::FilterType::Lanczos3,
        )
    };
    let mut canvas = RgbaImage::from_pixel(width, height, Rgba([31, 111, 200, 255]));
    imageops::overlay(&mut canvas, &resized, x as i64, y as i64);
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference() -> RgbaImage {
        let mut image = RgbaImage::from_pixel(64, 36, Rgba([20, 40, 90, 255]));
        for (x, y, color) in [
            (0, 0, [255, 0, 0, 255]),
            (63, 0, [0, 255, 0, 255]),
            (0, 35, [0, 0, 255, 255]),
            (63, 35, [255, 255, 255, 255]),
        ] {
            image.put_pixel(x, y, Rgba(color));
        }
        for x in 8..56 {
            for y in 12..14 {
                image.put_pixel(x, y, Rgba([255, 255, 255, 255]));
            }
        }
        for (x, y) in [(12, 20), (16, 22), (20, 24), (24, 26), (28, 28)] {
            image.put_pixel(x, y, Rgba([240, 240, 240, 255]));
        }
        image
    }

    fn spec() -> VisualSpec {
        VisualSpec {
            max_mean_error: Some(5.0),
            max_p99_error: Some(40.0),
            min_detail_ratio: Some(0.75),
            ..VisualSpec::reference("unused.png", false)
        }
    }

    fn evidence() -> RenderEvidence {
        RenderEvidence {
            requested: Some((64, 36)),
            rendered: Some((64, 36)),
            generation: Some(7),
            page: Some(1),
            show_id: Some(10),
            material_sha256: Some("a".repeat(64)),
            frame_id: Some(70),
            ready: Some(true),
        }
    }

    fn temporary_reference(tag: &str, image: &RgbaImage) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "presentator-visual-{tag}-{}.png",
            std::process::id()
        ));
        image.save(&path).unwrap();
        path
    }

    fn expect_fail(
        tag: &str,
        actual: RgbaImage,
        mut spec: VisualSpec,
        evidence: RenderEvidence,
        code: &str,
    ) {
        let path = temporary_reference(tag, &reference());
        spec.reference = Some(path.clone());
        let result = assess(&actual, &spec, &evidence);
        let _ = std::fs::remove_file(path);
        assert!(!result.passed, "{tag}: {result:?}");
        assert_eq!(result.code, code, "{tag}");
    }

    #[test]
    fn current_render_without_ready_confirmation_is_rejected() {
        let spec = VisualSpec {
            expected_show_id: Some(10),
            ..spec()
        };
        expect_fail(
            "render-not-ready",
            reference(),
            spec,
            RenderEvidence {
                ready: Some(false),
                ..evidence()
            },
            "render_not_ready",
        );
    }

    #[test]
    fn q01_16x16_frame_is_rejected_before_visual_pass() {
        let mut spec = spec();
        spec.min_render_size = Some((64, 36));
        expect_fail(
            "q01",
            reference(),
            spec,
            RenderEvidence {
                rendered: Some((16, 16)),
                ..evidence()
            },
            "render_buffer_too_small",
        );
    }

    #[test]
    fn q02_960x16_frame_is_rejected() {
        let mut spec = spec();
        spec.min_render_size = Some((64, 36));
        expect_fail(
            "q02",
            reference(),
            spec,
            RenderEvidence {
                rendered: Some((960, 16)),
                ..evidence()
            },
            "render_buffer_too_small",
        );
    }

    #[test]
    fn q03_16x478_frame_is_rejected() {
        let mut spec = spec();
        spec.min_render_size = Some((64, 36));
        expect_fail(
            "q03",
            reference(),
            spec,
            RenderEvidence {
                rendered: Some((16, 478)),
                ..evidence()
            },
            "render_buffer_too_small",
        );
    }

    #[test]
    fn q04_unexpected_black_is_rejected() {
        expect_fail(
            "q04",
            RgbaImage::new(64, 36),
            spec(),
            evidence(),
            "visual_mismatch",
        );
    }

    #[test]
    fn q05_unexpected_white_is_rejected() {
        expect_fail(
            "q05",
            RgbaImage::from_pixel(64, 36, Rgba([255; 4])),
            spec(),
            evidence(),
            "visual_mismatch",
        );
    }

    #[test]
    fn q06_previous_material_is_rejected() {
        let actual = RgbaImage::from_pixel(64, 36, Rgba([20, 40, 90, 255]));
        expect_fail("q06", actual, spec(), evidence(), "visual_mismatch");
    }

    #[test]
    fn q07_wrong_pdf_page_is_rejected() {
        let mut spec = spec();
        spec.expected_page = Some(2);
        expect_fail("q07", reference(), spec, evidence(), "wrong_page");
    }

    #[test]
    fn q08_wrong_slide_is_rejected_by_reference() {
        let mut actual = reference();
        actual.put_pixel(0, 0, Rgba([255, 255, 0, 255]));
        expect_fail("q08", actual, spec(), evidence(), "visual_mismatch");
    }

    #[test]
    fn q09_swapped_red_blue_channels_are_rejected() {
        let mut actual = reference();
        for pixel in actual.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        expect_fail("q09", actual, spec(), evidence(), "visual_mismatch");
    }

    #[test]
    fn q10_flipped_image_is_rejected() {
        let actual = imageops::flip_vertical(&reference());
        expect_fail("q10", actual, spec(), evidence(), "visual_mismatch");
    }

    #[test]
    fn q11_blurred_small_text_is_rejected_by_detail_metric() {
        let actual = imageops::blur(&reference(), 2.0);
        expect_fail("q11", actual, spec(), evidence(), "visual_mismatch");
    }

    #[test]
    fn q12_cropped_corner_markers_are_rejected() {
        let mut actual = reference();
        for (x, y) in [(0, 0), (63, 0), (0, 35), (63, 35)] {
            actual.put_pixel(x, y, Rgba([20, 40, 90, 255]));
        }
        expect_fail("q12", actual, spec(), evidence(), "visual_mismatch");
    }

    #[test]
    fn q13_stale_generation_is_rejected() {
        let mut spec = spec();
        spec.expected_generation = Some(8);
        expect_fail("q13", reference(), spec, evidence(), "stale_generation");
    }

    fn background_instead_of_material(tag: &str) {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/background.png");
        let background = image::open(&path).unwrap().to_rgba8();
        let actual = prepare_reference(&background, 64, 36, true);
        let spec = VisualSpec {
            kind: VisualKind::Different,
            reference: Some(path),
            cover: true,
            ..VisualSpec::non_blank()
        };
        let result = assess(&actual, &spec, &evidence());
        assert!(!result.passed, "{tag}: {result:?}");
        assert_eq!(result.code, "previous_material", "{tag}");
    }

    #[test]
    fn q22_background_instead_of_second_pse_is_rejected() {
        background_instead_of_material("q22");
    }

    #[test]
    fn q23_background_instead_of_pse_is_rejected() {
        background_instead_of_material("q23");
    }

    #[test]
    fn q24_background_instead_of_native_is_rejected() {
        background_instead_of_material("q24");
    }

    #[test]
    fn q25_correct_frame_from_old_show_is_rejected() {
        let mut spec = spec();
        spec.expected_show_id = Some(11);
        expect_fail("q25", reference(), spec, evidence(), "stale_show");
    }

    #[test]
    fn q26_correct_frame_with_another_generation_is_rejected() {
        let mut spec = spec();
        spec.expected_generation = Some(8);
        expect_fail("q26", reference(), spec, evidence(), "stale_generation");
    }

    #[test]
    fn q27_correct_material_on_wrong_page_is_rejected() {
        let mut spec = spec();
        spec.expected_page = Some(2);
        expect_fail("q27", reference(), spec, evidence(), "wrong_page");
    }

    #[test]
    fn q30_stopped_video_does_not_pass_motion_assertion() {
        let mut spec = spec();
        spec.kind = VisualKind::Motion;
        expect_fail("q30", reference(), spec, evidence(), "motion_missing");
    }

    #[test]
    fn q31_reused_old_screenshot_is_rejected_by_frame_identity() {
        let mut spec = spec();
        spec.expected_frame_id = Some(71);
        expect_fail("q31", reference(), spec, evidence(), "stale_frame");
    }

    #[test]
    fn q32_stretched_16x16_frame_is_rejected_by_reference_path() {
        let small = RgbaImage::from_pixel(16, 16, Rgba([20, 40, 90, 255]));
        let actual = imageops::resize(&small, 64, 36, imageops::FilterType::Nearest);
        expect_fail("q32", actual, spec(), evidence(), "visual_mismatch");
    }

    #[test]
    fn q16_small_antialias_differences_do_not_create_false_fail() {
        let mut actual = reference();
        for pixel in actual.pixels_mut().step_by(17) {
            for channel in &mut pixel.0[..3] {
                *channel = channel.saturating_add(1);
            }
        }
        let path = temporary_reference("q16", &reference());
        let mut spec = spec();
        spec.reference = Some(path.clone());
        let result = assess(&actual, &spec, &evidence());
        let _ = std::fs::remove_file(path);
        assert!(result.passed, "{result:?}");
    }

    #[test]
    fn q17_expected_black_material_is_not_unexpected_blank() {
        let spec = VisualSpec {
            kind: VisualKind::Black,
            ..VisualSpec::non_blank()
        };
        assert!(assess(&RgbaImage::new(64, 36), &spec, &evidence()).passed);
    }

    #[test]
    fn q18_low_resolution_source_does_not_require_synthetic_details() {
        let low = RgbaImage::from_pixel(8, 8, Rgba([20, 40, 90, 255]));
        let path = temporary_reference("q18", &low);
        let spec = VisualSpec {
            kind: VisualKind::Reference,
            reference: Some(path.clone()),
            min_detail_ratio: Some(0.80),
            ..VisualSpec::non_blank()
        };
        let actual = prepare_reference(&low, 8, 8, false);
        let result = assess(&actual, &spec, &evidence());
        let _ = std::fs::remove_file(path);
        assert!(result.passed, "{result:?}");
    }
}

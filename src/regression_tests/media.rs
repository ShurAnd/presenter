use super::*;

#[test]
fn pdf_preference_falls_back_to_pdfium_for_unknown_values() {
    assert_eq!(render::PdfEngine::from_config("hayro"), render::PdfEngine::Hayro);
    assert_eq!(render::PdfEngine::from_config("HAYRO"), render::PdfEngine::Hayro);
    assert_eq!(render::PdfEngine::from_config("unexpected"), render::PdfEngine::Pdfium);
    assert_eq!(render::PdfEngine::Pdfium.label(), "PDFium");
}

#[test]
fn pdf_zoom_centered_uses_expected_fraction() {
    let view = render::viewport(16.0 / 9.0, (1920.0, 1080.0), 2.0, (0.5, 0.5));
    for (actual, expected) in view.iter().zip([0.25, 0.25, 0.75, 0.75]) {
        assert!((actual - expected).abs() < 0.0001, "{view:?}");
    }
}

#[test]
fn pdf_zoom_cannot_pan_outside_page() {
    for center in [(-5.0, -5.0), (5.0, 5.0), (0.5, 0.5)] {
        let view = render::viewport(4.0 / 3.0, (1920.0, 1080.0), 3.0, center);
        assert!(view[0] >= -0.0001 && view[1] >= -0.0001, "{view:?}");
        assert!(view[2] <= 1.0001 && view[3] <= 1.0001, "{view:?}");
        assert!(view[0] < view[2] && view[1] < view[3]);
    }
}

#[test]
fn pdf_view_key_clamps_and_rounds() {
    assert_eq!(render::view_key([-2.0, 0.1234, 0.9, 4.0]), [0, 1234, 9000, 10000]);
    assert_eq!(render::view_key([0.0, 0.0, 1.0, 1.0]), FULL_VIEW);
}

#[test]
fn pdf_page_keys_distinguish_page_size_and_view() {
    let base = PageKey { id: 1, page: 0, w: 1920, h: 1080, thumb: false, view: FULL_VIEW };
    let mut keys = HashSet::new();
    keys.insert(base);
    keys.insert(PageKey { page: 1, ..base });
    keys.insert(PageKey { w: 480, h: 270, thumb: true, ..base });
    keys.insert(PageKey { view: [0, 0, 5000, 5000], ..base });
    keys.insert(base);
    assert_eq!(keys.len(), 4);
}

use super::*;

    #[test]
    fn pdf_page_step_respects_both_edges_and_unknown_total() {
        assert_eq!(pdf_page_step(1, Some(3), -1), None);
        assert_eq!(pdf_page_step(1, Some(3), 1), Some(2));
        assert_eq!(pdf_page_step(3, Some(3), 1), None);
        assert_eq!(pdf_page_step(3, Some(3), -1), Some(2));
        assert_eq!(pdf_page_step(2, None, 1), Some(3));
        assert_eq!(pdf_page_step(2, None, -1), Some(1));
    }

    #[test]
    fn operator_image_and_pdf_fit_preserve_aspect_and_do_not_stretch() {
        let wide = fit_operator_size(egui::vec2(400.0, 400.0), 16.0 / 9.0);
        assert!((wide.x / wide.y - 16.0 / 9.0).abs() < 0.001);
        assert!(wide.x <= 400.0 && wide.y <= 400.0);
        let tall = fit_operator_size(egui::vec2(400.0, 200.0), 1.0 / 2.0);
        assert!((tall.x / tall.y - 0.5).abs() < 0.001);
        assert!(tall.x <= 400.0 && tall.y <= 200.0);
    }

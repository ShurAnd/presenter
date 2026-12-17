use super::*;

    #[test]
    fn native_and_raster_modes_are_distinct_for_the_same_powerpoint() {
        let native = current(1, 10, file("a.pptx", 'a'));
        let file = file("a.pptx", 'a');
        assert_eq!(
            open_decision_mode(Some(&native), None, None, 2, 10, DisplayMode::Raster, &file, false),
            OpenDecision::Start,
            "смена Native->Raster того же файла требует нового runtime"
        );
        assert_eq!(
            open_decision_mode(Some(&native), None, None, 1, 10, DisplayMode::Raster, &file, false),
            OpenDecision::Conflict,
            "тот же operation_id не может сменить способ показа"
        );
        let mut raster = current(2, 20, file.clone());
        raster.display_mode = DisplayMode::Raster;
        assert_eq!(
            open_decision_mode(Some(&raster), None, None, 3, 20, DisplayMode::Raster, &file, false),
            OpenDecision::Existing
        );
        assert_eq!(
            open_decision_mode(Some(&raster), None, None, 4, 20, DisplayMode::Native, &file, false),
            OpenDecision::Start
        );
    }

    #[test]
    fn queued_new_raster_does_not_reuse_previous_runtime_total() {
        let mut old = current(1, 10, file("a.pptx", 'a'));
        old.display_mode = DisplayMode::Raster;
        assert_eq!(raster_navigation_total(Some(&old), Some(3), Some(3), 10), Some(3));
        assert_eq!(
            raster_navigation_total(Some(&old), Some(3), Some(3), 20),
            None,
            "новый материал в очереди не проверяется по total старого runtime"
        );
        old.closing = true;
        assert_eq!(raster_navigation_total(Some(&old), Some(3), Some(3), 10), None);
        assert_eq!(raster_navigation_total(None, Some(3), Some(3), 20), None);
    }

    #[test]
    fn stopping_rejects_new_open() {
        assert_eq!(open_decision(None, None, None, 1, &file("a.pptx", 'a'), true), OpenDecision::Rejected);
    }

    #[test]
    fn close_before_raster_worker_start_finishes_without_runtime() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.display_mode = DisplayMode::Raster;
        show.current = Some(presentation);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.close(2, 10);
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
    }

    #[test]
    fn lost_raster_release_is_not_reported_as_closed() {
        let (tx, rx) = std::sync::mpsc::channel();
        drop(tx);
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.display_mode = DisplayMode::Raster;
        presentation.raster_release = Some(rx);
        show.current = Some(presentation);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Closing;
        show.poll_raster_release();
        assert_eq!(show.status.phase, PresentationPhase::Failed);
        assert!(show.current.is_some(), "неподтверждённый runtime не освобождается");
        assert!(show.status.error.as_deref().unwrap_or("").contains("Raster"));
    }

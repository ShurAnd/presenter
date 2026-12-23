use super::*;

    #[test]
    fn native_and_pse_modes_are_distinct_for_the_same_powerpoint() {
        let native = current(1, 10, file("a.pptx", 'a'));
        let file = file("a.pptx", 'a');
        assert_eq!(
            open_decision_mode(Some(&native), None, None, 2, 10, DisplayMode::Pse, &file, false),
            OpenDecision::Start,
            "смена Native->PSE того же файла требует нового runtime"
        );
        assert_eq!(
            open_decision_mode(Some(&native), None, None, 1, 10, DisplayMode::Pse, &file, false),
            OpenDecision::Conflict,
            "тот же operation_id не может сменить способ показа"
        );
        let mut second_pse = current(2, 20, file.clone());
        second_pse.display_mode = DisplayMode::Pse;
        assert_eq!(
            open_decision_mode(Some(&second_pse), None, None, 3, 20, DisplayMode::Pse, &file, false),
            OpenDecision::Existing
        );
        assert_eq!(
            open_decision_mode(Some(&second_pse), None, None, 4, 20, DisplayMode::Native, &file, false),
            OpenDecision::Start
        );
    }

    #[test]
    fn stopping_rejects_new_open() {
        assert_eq!(open_decision(None, None, None, 1, &file("a.pptx", 'a'), true), OpenDecision::Rejected);
    }

    #[test]
    fn close_before_pse_worker_start_finishes_without_runtime() {
        let mut show = empty_show();
        let mut presentation = current(1, 10, file("a.pptx", 'a'));
        presentation.display_mode = DisplayMode::Pse;
        show.current = Some(presentation);
        show.status.operation_id = 1;
        show.status.show_id = 10;
        show.status.phase = PresentationPhase::Preparing;
        show.close(2, 10);
        assert!(show.current.is_none());
        assert_eq!(show.status.phase, PresentationPhase::Idle);
    }

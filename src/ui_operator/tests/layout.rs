use super::*;

    #[test]
    fn operator_single_window_and_reopen_preserve_group() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        app.show_go_to(4);
        app.operator_open();
        assert!(app.operator.open, "первое открытие");
        app.operator_open();
        assert!(app.operator.open, "повторный вызов не создаёт второе окно");
        assert_eq!(app.operator_group_view().unwrap().target, 4);

        app.operator.open = false;
        assert!(
            app.show_control.active().is_some(),
            "закрытие окна не завершает группу"
        );
        app.operator_open();
        let view = app.operator_group_view().unwrap();
        assert_eq!(view.target, 4, "повторное открытие восстанавливает цель");
        assert_eq!(app.operator.scroll_target, Some(4));
    }

    #[test]
    fn auto_open_setting_controls_window() {
        let mut app = app();
        assert!(!app.cfg.operator_auto_open, "в новой конфигурации отдельное окно не открывается автоматически");
        app.operator_auto_open_after_start(true);
        assert!(!app.operator.open);
        app.cfg.operator_auto_open = true;
        app.operator_auto_open_after_start(true);
        assert!(app.operator.open);
        app.operator.open = false;
        app.cfg.operator_auto_open = false;
        app.operator_auto_open_after_start(true);
        assert!(!app.operator.open, "выключенная настройка не открывает окно");
        app.operator_auto_open_after_start(false);
        assert!(!app.operator.open);

        let saved: Config = serde_json::from_str(r#"{"operator_auto_open":true}"#).unwrap();
        assert!(saved.operator_auto_open, "явно сохранённый выбор пользователя сохраняется");
        let missing: Config = serde_json::from_str("{}").unwrap();
        assert!(!missing.operator_auto_open);
    }

    #[test]
    fn timer_survives_operator_window_reopen() {
        let mut app = app();
        let t0 = Instant::now();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, t0);
        app.operator_tick(t0 + Duration::from_secs(4));
        assert_eq!(app.operator.timer.elapsed(t0 + Duration::from_secs(4)), Some(Duration::from_secs(4)));
        app.operator.open = false;
        app.operator.open = true;
        app.operator_tick(t0 + Duration::from_secs(6));
        assert_eq!(app.operator.timer.elapsed(t0 + Duration::from_secs(6)), Some(Duration::from_secs(6)));
    }

    #[test]
    fn close_with_partial_success_keeps_window_open() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a", "agent-b"]);
        let now = Instant::now();
        shown(&mut app, &handles, 1, 10, now);
        app.operator.open = true;
        app.fleet_close_presentations();
        assert!(app.operator_group_view().unwrap().closing);

        send_status(
            &mut app,
            "agent-a",
            handles[0].1,
            2,
            PresentationPhase::Idle,
            None,
            None,
            now,
        );
        assert!(
            app.operator_group_view().is_some(),
            "группа ждёт подтверждения второго Agent"
        );
        send_status(
            &mut app,
            "agent-b",
            handles[1].1,
            2,
            PresentationPhase::Idle,
            None,
            None,
            now,
        );
        assert!(app.operator_group_view().is_none());
        assert!(app.operator.open, "окно оператора остаётся открытым");
    }

    #[test]
    fn timer_and_status_contrast_with_both_palettes() {
        fn channel(value: u8) -> f32 {
            let value = value as f32 / 255.0;
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        fn luminance(color: Color32) -> f32 {
            0.2126 * channel(color.r())
                + 0.7152 * channel(color.g())
                + 0.0722 * channel(color.b())
        }
        fn contrast(a: Color32, b: Color32) -> f32 {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }
        for dark in [false, true] {
            theme::configure(&egui::Context::default(), dark);
            for running in [false, true] {
                assert!(contrast(timer_color(running), ui_surface()) >= 4.5);
            }
            for color in [ok_text_color(), warn_text_color()] {
                for surface in [ui_surface(), ui_bg()] {
                    assert!(contrast(color, surface) >= 4.5);
                }
            }
        }
    }

    #[test]
    fn primary_controller_controls_keep_rects_for_enabled_and_disabled_states() {
        let ctx = egui::Context::default();
        let all_enabled = primary_control_rects(&ctx, [true; 7]);
        let all_disabled = primary_control_rects(&ctx, [false; 7]);
        let mixed = primary_control_rects(&ctx, [true, false, true, true, false, false, true]);
        assert_eq!(all_enabled, all_disabled);
        assert_eq!(all_enabled, mixed);
        assert_eq!(all_enabled.len(), CONTROLLER_PRIMARY_CONTROLS.len());
        let mut x = all_enabled[0].min.x;
        for rect in &all_enabled {
            assert!((rect.min.x - x).abs() < 0.01, "слоты идут строго по порядку");
            x = rect.max.x + CONTROLLER_CONTROL_GAP;
        }
    }

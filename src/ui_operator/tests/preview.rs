use super::*;

    #[test]
    fn selecting_next_material_does_not_interrupt_active_group() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 3, 10, Instant::now());
        app.show_go_to(3);
        app.session.items.push(Item {
            id: 515,
            name: "next.pdf".into(),
            kind: "PDF".into(),
            src: std::path::PathBuf::from("next.pdf"),
            pdf: Some(std::path::PathBuf::from("next.pdf")),
            pages: 8,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.ui.selected = Some(515);
        app.operator_tick(Instant::now());
        assert_eq!(app.ui.selected, Some(515));
        assert_eq!(
            app.preview_selected,
            Some(515),
            "выбор другого материала обновляет ленту при активной группе"
        );
        assert_eq!(app.show.active().unwrap().group_id, 7);
        assert_eq!(app.show.active().unwrap().material.name, NAME);
        assert_eq!(app.show.active().unwrap().target_slide, 3);
    }

    #[test]
    fn thumbnails_are_virtualized_and_scroll_does_not_change_target() {
        let (first, last) = visible_thumbnail_rows(0.0, 1400.0, 132.0, 8.0, 100);
        assert_eq!(first, 0);
        assert!(last > 0 && last < 20, "в кадре только видимые элементы: {last}");
        let (first, last) = visible_thumbnail_rows(7000.0, 8400.0, 132.0, 8.0, 100);
        assert!(first > 40 && last < 70, "дальняя прокрутка: {first}..{last}");
        assert!(last <= 100);

        let mut engine = crate::materials::preview::PreviewEngine::new(
            crate::materials::preview::PreviewCache::open_with_limits(
                std::env::temp_dir().join(format!(
                    "operator_virtual_{}_{}",
                    std::process::id(),
                    Instant::now().elapsed().as_nanos()
                )),
                1024 * 1024,
                32,
            )
            .unwrap(),
        );
        engine.select_material(SHA, NAME, std::env::temp_dir().join("deck.pptx"));
        engine.set_target(10);
        engine.set_thumbnail_range(50, 60);
        assert_eq!(engine.thumbnail_range(), Some((50, 60)));
        assert_eq!(engine.target_slide(), Some(10), "прокрутка не меняет цель");
    }

    #[test]
    fn material_a_b_a_uses_distinct_keys_and_returns_to_a() {
        let mut app = app();
        let path_a = std::env::temp_dir().join("operator-a.pptx");
        let path_b = std::env::temp_dir().join("operator-b.pptx");
        app.preview.select_material(SHA, "a.pptx", &path_a);
        app.preview.set_target(5);
        let key_a = app.preview.current_key().unwrap();
        app.preview.select_material(OTHER_SHA, "b.pptx", &path_b);
        assert_eq!(app.preview.target_slide(), Some(1), "новый материал начинается с 1");
        let key_b = app.preview.current_key().unwrap();
        assert_ne!(key_a, key_b);
        app.preview.select_material(SHA, "a.pptx", &path_a);
        assert_eq!(app.preview.material().unwrap().sha256, SHA);
        assert_eq!(app.preview.target_slide(), Some(1));
    }

    #[test]
    fn independent_local_material_survives_operator_close_and_group_close() {
        let mut app = app();
        app.session.items.push(Item {
            id: 1,
            name: "local.pdf".into(),
            kind: "PDF".into(),
            src: std::env::temp_dir().join("local.pdf"),
            pdf: Some(std::env::temp_dir().join("local.pdf")),
            pages: 3,
            status: Status::Ready,
            slides: None,
            repeat: false,
            linked: Vec::new(),
        });
        app.apply(Cmd::Open { id: 1 });
        let local_gen = app.session.show.as_ref().unwrap().gen;
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        app.operator_open();
        app.operator.open = false;
        assert_eq!(app.session.show.as_ref().map(|show| show.gen), Some(local_gen));

        app.show_restore_all();
        assert_eq!(
            app.session.show.as_ref().map(|show| show.gen),
            Some(local_gen),
            "комплексное восстановление группы не закрывает независимый локальный материал"
        );
        app.fleet_close_presentations();
        assert_eq!(
            app.session.show.as_ref().map(|show| show.gen),
            Some(local_gen),
            "закрытие группы не закрывает независимый локальный материал"
        );
    }

    #[test]
    fn preview_unavailable_does_not_block_remote_navigation() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        app.preview_worker_unavailable("тестовая недоступность");
        assert!(app.preview_material_error.is_some());
        app.show_next();
        assert_eq!(app.show.active().unwrap().target_slide, 2);
    }

    #[test]
    fn thumbnail_click_selects_slide_through_coordinator() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 10, Instant::now());
        let ctx = app.ctx.clone();
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1366.0, 768.0));
        let mut close = false;
        let first = egui::RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        let output = ctx.run(first, |ctx| app.operator_ui(ctx, &mut close));
        let pos = output.shapes.iter().find_map(|shape| {
            let egui::epaint::Shape::Text(text) = &shape.shape else { return None };
            let center = text.pos + text.galley.size() * 0.5;
            (text.galley.job.text == "3" && shape.clip_rect.contains(center)).then_some(center)
        }).expect("видимая подпись третьей миниатюры");
        let press = egui::RawInput {
            screen_rect: Some(rect),
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let _ = ctx.run(press, |ctx| app.operator_ui(ctx, &mut close));
        let release = egui::RawInput {
            screen_rect: Some(rect),
            events: vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(release, |ctx| app.operator_ui(ctx, &mut close));
        assert_eq!(
            app.show.active().unwrap().target_slide,
            3,
            "клик по третьей миниатюре создаёт групповой переход"
        );
    }

    #[test]
    fn long_thumbnail_strip_renders_only_visible_items() {
        let mut app = app();
        let handles = start_group(&mut app, &["agent-a"]);
        shown(&mut app, &handles, 1, 100, Instant::now());
        app.preview.select_material(SHA, NAME, std::env::temp_dir().join("operator-long.pptx"));
        app.preview.set_target(50);
        app.operator.last_target = Some(50);
        app.operator.scroll_target = Some(50);
        let ctx = app.ctx.clone();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1366.0, 768.0),
            )),
            ..Default::default()
        };
        let mut close = false;
        let _ = ctx.run(input, |ctx| app.operator_ui(ctx, &mut close));
        let range = app.preview.thumbnail_range().unwrap();
        assert!(
            range.1 < 100,
            "в очередь попали только видимые миниатюры, а не все 100: {range:?}"
        );
        assert!(range.0 <= 50 && range.1 >= 50);
    }

    #[test]
    fn controller_center_column_is_a_narrow_thumbnail_strip() {
        for width in [150.0_f32, 186.0, 320.0, 900.0] {
            let (cell_w, image_h, cell_h) = operator_thumb_cell(width);
            assert!((132.0..=190.0).contains(&cell_w), "ширина колонки: {cell_w}");
            assert!((72.0..=120.0).contains(&image_h), "высота кадра: {image_h}");
            assert!(cell_h > image_h, "номер и индикатор не перекрывают кадр");
            if width >= 480.0 {
                assert!(cell_w < width / 2.0, "лента не занимает большое превью");
            }
        }
    }

    #[test]
    fn thumbnail_texture_requires_ready_material_and_matching_sha() {
        let key = crate::materials::preview::PreviewKey::new(
            SHA,
            1,
            crate::materials::preview::THUMB_SIZE,
            crate::materials::preview::PREVIEW_CACHE_VERSION,
        );
        assert!(
            thumbnail_key_matches(true, Some(&key), Some(SHA)),
            "миниатюра своего материала принимается"
        );
        assert!(
            !thumbnail_key_matches(true, Some(&key), Some(OTHER_SHA)),
            "миниатюра другого материала не выдаётся за текущую"
        );
        assert!(
            !thumbnail_key_matches(false, Some(&key), Some(SHA)),
            "пока материал не подтверждён, текстура не показывается"
        );
    }

    #[test]
    fn image_group_uses_single_preview_without_next_or_goto() {
        let mut app = app();
        app.show.transitional_mut().start(
            700,
            crate::fleet::protocol::FileMeta { sha256: "a".repeat(64), size: 1, name: "photo.png".into() },
            vec![show_coordinator::ParticipantSeed {
                agent_id: "agent-a".into(),
                session_id: 1,
                show_id: 700,
                slide_sync: true,
            chairman_control: false, raster_show: false, chairman_ack: false,
            }],
        );
        app.preview.select_material(&"a".repeat(64), "photo.png", "photo.png");
        let group = app.operator_group_view().unwrap();
        assert_eq!(group.kind, Some(crate::core::material::MaterialKind::Image));
        assert_eq!(group.target, 0);
        assert!(app.show.next(Instant::now(), &mut || 1).is_err());
    }

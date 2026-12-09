use super::*;

    #[test]
    fn rapid_image_switch_discards_stale_and_publishes_current() {
        let mut engine = test_engine("image-ab");
        let ctx = Context::default();
        engine.select_material(&sha('a'), "a.jpg", "a.jpg");
        let (old_gen, old_req, old_key) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key, .. } => {
                (generation, request_id, key)
            }
            other => panic!("expected A decode, got {other:?}"),
        };
        engine.select_material(&sha('b'), "b.jpg", "b.jpg");
        let (new_gen, new_req, new_key) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key, .. } => {
                (generation, request_id, key)
            }
            other => panic!("expected B decode, got {other:?}"),
        };
        engine.on_decode(old_gen, old_req, &ctx, &old_key, Ok(image()));
        assert_ne!(engine.state(&old_key), PreviewState::Ready);
        assert_eq!(engine.state(&new_key), PreviewState::Generating);
        engine.on_decode(new_gen, new_req, &ctx, &new_key, Ok(image()));
        assert_eq!(engine.state(&new_key), PreviewState::Ready);
    }

    #[test]
    fn raster_key_separates_profile_format_version_and_source() {
        let base = PreviewKey::for_raster(&sha('a'), 2, RASTER_1920X1080_PNG);
        let other_profile = RasterProfile {
            id: "raster-1280x720",
            bounds: PreviewSize::new(1280, 720),
            ..RASTER_1920X1080_PNG
        };
        assert_ne!(
            base,
            PreviewKey::for_raster(&sha('b'), 2, RASTER_1920X1080_PNG)
        );
        assert_ne!(
            base,
            PreviewKey::for_raster(&sha('a'), 3, RASTER_1920X1080_PNG)
        );
        assert_ne!(base, PreviewKey::for_raster(&sha('a'), 2, other_profile));
        assert_ne!(
            base,
            PreviewKey::for_raster(
                &sha('a'),
                2,
                RasterProfile {
                    version: RASTER_EXPORT_VERSION + 1,
                    ..RASTER_1920X1080_PNG
                },
            )
        );
        assert_ne!(
            base,
            PreviewKey::for_raster(
                &sha('a'),
                2,
                RasterProfile {
                    format: PreviewImageFormat::Jpeg,
                    ..RASTER_1920X1080_PNG
                },
            )
        );
        assert!(base.cache_stem().contains("raster-1920x1080"));
        assert!(base.cache_stem().contains("-png-v1"));
        let operator = PreviewKey::new(&sha('a'), 2, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        assert_ne!(base.cache_stem(), operator.cache_stem());
        assert_eq!(
            operator.cache_stem(),
            format!(
                "{}-s00002-1920x1080-v{PREVIEW_CACHE_VERSION}",
                sha('a')
            )
        );
    }

    #[test]
    fn changed_source_sha_never_reuses_raster_key() {
        let mut engine = test_engine("raster-sha");
        open(&mut engine, &sha('a'), 3);
        let old = engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        export_raster_and_ready(&mut engine);
        open(&mut engine, &sha('b'), 3);
        let new = engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        assert_ne!(old, new);
        assert_ne!(engine.cache().path(&old), engine.cache().path(&new));
        export_raster_and_ready(&mut engine);
        assert_eq!(engine.raster_image(&new).unwrap().sha256, sha('b'));
        assert!(engine.raster_image(&old).is_none());
    }

    #[test]
    fn raster_priorities_follow_current_next_previous_then_others() {
        let mut engine = test_engine("raster-priority");
        open(&mut engine, &sha('a'), 10);
        engine.set_target(5);
        let keys: Vec<PreviewKey> = [4, 5, 6, 10]
            .into_iter()
            .map(|slide| engine.request_raster_slide(slide).unwrap())
            .collect();
        only_raster_requests(&mut engine);
        assert_eq!(engine.requests.len(), 4);
        assert_eq!(
            engine.requests[&keys[0]].priority,
            PreviewPriority::Previous
        );
        assert_eq!(engine.requests[&keys[1]].priority, PreviewPriority::Current);
        assert_eq!(engine.requests[&keys[2]].priority, PreviewPriority::Next);
        assert_eq!(engine.requests[&keys[3]].priority, PreviewPriority::Other);
        for expected in [5, 6, 4, 10] {
            let (key, _) = engine.next_queued().unwrap();
            assert_eq!(key.slide, expected);
            engine.requests.remove(&key);
        }
        engine.set_target(6);
        assert_eq!(engine.requests[&keys[2]].priority, PreviewPriority::Current);
        assert_eq!(
            engine.requests[&keys[1]].priority,
            PreviewPriority::Previous
        );
        assert!(engine.set_raster_priority(&keys[3], PreviewPriority::Next));
        assert_eq!(engine.requests[&keys[3]].priority, PreviewPriority::Next);
        engine.cancel_raster_request(&keys[3]);
        assert!(!engine.raster_requests.contains(&keys[3]));
        assert!(!engine.set_raster_priority(&keys[3], PreviewPriority::Current));
    }

    #[test]
    fn raster_queue_is_bounded_and_backfilled_after_ready() {
        let mut engine = test_engine("raster-queue");
        open(&mut engine, &sha('a'), 100);
        for slide in 1..=100 {
            engine.request_raster_slide(slide).unwrap();
        }
        only_raster_requests(&mut engine);
        assert_eq!(engine.raster_requests.len(), 100);
        assert!(engine.requests.len() <= MAX_QUEUE);
        let before = engine.requests.len();
        let ready = export_raster_and_ready(&mut engine);
        assert_eq!(ready.slide, 1);
        assert!(engine.requests.len() <= MAX_QUEUE);
        assert!(
            engine.requests.len() > before,
            "освободившееся место заполнено следующими запрошенными слайдами"
        );
    }

    #[test]
    fn raster_verifier_rejects_wrong_dimensions_format_and_partial_file() {
        let dir = temp_dir("raster-verify");
        std::fs::create_dir_all(&dir).unwrap();
        let key = PreviewKey::for_raster(&sha('a'), 1, RASTER_1920X1080_PNG);
        let wrong = dir.join("wrong.png");
        write_png(&wrong, 100, 100);
        assert!(
            verify_raster_image(&key, &wrong, (1920, 1080), 1, &AtomicBool::new(false),).is_err()
        );
        let jpeg = dir.join("actual.jpg");
        write_jpeg(&jpeg);
        let disguised = dir.join("disguised.png");
        std::fs::copy(jpeg, &disguised).unwrap();
        let error =
            verify_raster_image(&key, &disguised, (8, 8), 1, &AtomicBool::new(false)).unwrap_err();
        assert!(error.contains("формат"), "{error}");

        let mut cache = PreviewCache::open(&dir).unwrap();
        let path = cache.prepare_path(&key).unwrap();
        let part = PathBuf::from(format!("{}.part.png", path.display()));
        std::fs::write(&part, b"incomplete").unwrap();
        assert!(!cache.contains(&key));
        drop(cache);
        let _cache = PreviewCache::open(&dir).unwrap();
        assert!(!part.exists());
    }

    #[test]
    fn partially_written_file_is_not_ready_and_is_cleaned() {
        let dir = temp_dir("part");
        let key = PreviewKey::new(&sha('a'), 1, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        let path = {
            let cache = PreviewCache::open(&dir).unwrap();
            cache.prepare_path(&key).unwrap()
        };
        let part = PathBuf::from(format!("{}.part.jpg", path.display()));
        std::fs::write(&part, b"incomplete").unwrap();
        let mut cache = PreviewCache::open(&dir).unwrap();
        assert!(!cache.contains(&key), ".part не считается готовым изображением");
        assert!(!part.exists(), "частичный файл удалён при открытии кэша");
    }

    #[test]
    fn current_slide_has_priority_over_next_and_thumbnails() {
        let mut engine = test_engine("priority");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let current = export_and_ready(&mut engine, &ctx);
        assert_eq!(current.slide, 1);
        let (_, _, next, _) = next_export(&mut engine);
        assert_eq!((next.slide, next.size), (2, LARGE_SIZE));
    }

    #[test]
    fn queue_is_bounded_and_keeps_current_slide() {
        let mut engine = test_engine("queue");
        open(&mut engine, &sha('a'), 300);
        engine.set_thumbnail_range(1, 300);
        assert_eq!(engine.thumbnail_range, Some((1, 300)), "диапазон заменяется, не накапливается");
        assert!(engine.requests.len() <= MAX_QUEUE, "очередь ограничена");
        let current = engine.current_key().unwrap();
        assert!(engine.requests.contains_key(&current), "текущий слайд не вытесняется");
    }

    #[test]
    fn temporary_open_error_keeps_ready_thumbnails_and_textures() {
        let mut engine = test_engine("open-error-retains");
        let generation = open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let ctx = Context::default();
        assert!(engine.insert_texture(&ctx, key.clone(), image()));
        engine.states.insert(key.clone(), PreviewState::Ready);
        engine.requests.insert(
            key.clone(),
            RequestMeta {
                priority: PreviewPriority::Thumbnail,
                seq: 0,
            },
        );
        let request_id = engine.next_request_id();
        engine.document = Some(PreviewDocument::Opening {
            generation,
            request_id,
            sent_at: Instant::now(),
        });
        engine.on_open(
            generation,
            request_id,
            Err("временная занятость COM".into()),
        );
        assert_eq!(
            engine.state(&key),
            PreviewState::Ready,
            "готовая миниатюра не переводится в Unavailable"
        );
        assert!(engine.textures.contains_key(&key), "текстура сохраняется");
    }

    #[test]
    fn unavailable_powerpoint_marks_images_unavailable() {
        let mut engine = test_engine("unavailable");
        engine.select_material(&sha('a'), "deck.pptx", "deck.pptx");
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.on_open(generation, request_id, Err("PowerPoint недоступен".into()));
        let key = engine.current_key().unwrap();
        assert!(matches!(engine.state(&key), PreviewState::Unavailable(_)));
        assert_eq!(engine.unavailable_reason(), Some("PowerPoint недоступен"));
        let close = engine.tick().into_iter().next().expect("Close after failed Open");
        let (close_generation, close_request) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(close_generation, close_request, Ok(()));
        assert!(engine.tick().is_empty(), "без PowerPoint экспорт не начинается");
        // Повторный выбор того же материала — новая явная попытка.
        engine.select_material(&sha('a'), "deck.pptx", "deck.pptx");
        assert!(matches!(
            engine.tick().into_iter().next(),
            Some(PreviewAction::Open { .. })
        ));
    }

    #[test]
    fn thumbnail_only_image_requests_one_thumbnail_not_large_preview() {
        let mut engine = test_engine("image-thumb");
        engine.set_thumbnail_only(true);
        engine.select_material(&sha('i'), "photo.png", "photo.png");
        let actions = engine.tick_at(Instant::now());
        let decode = actions
            .iter()
            .find_map(|action| match action {
                PreviewAction::Decode { key, .. } => Some(key),
                _ => None,
            })
            .expect("изображение декодируется без COM");
        assert_eq!(decode.size, THUMB_SIZE);
        assert!(
            engine
                .requests
                .keys()
                .all(|key| key.size != LARGE_SIZE),
            "полноразмерный кадр Controller не запрашивается"
        );
    }

    #[test]
    fn closing_during_generation_ignores_late_result() {
        let mut engine = test_engine("shutdown");
        open(&mut engine, &sha('a'), 10);
        let (generation, request_id, key, _) = next_export(&mut engine);
        engine.clear_material();
        engine.on_export(generation, request_id, Ok(()));
        assert_ne!(engine.state(&key), PreviewState::Ready);
        let actions = engine.tick();
        assert!(
            actions.iter().any(|action| matches!(action, PreviewAction::Close { .. })),
            "при закрытии принадлежащий предпросмотру документ закрывается"
        );
    }

    #[test]
    fn unconfirmed_close_is_retried_and_never_reopens_on_unknown_state() {
        let mut engine = test_engine("close-retry");
        open(&mut engine, &sha('a'), 10);
        engine.set_com_available(false);
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(generation, request_id, Err("COM занят".into()));
        assert!(engine.close_error().is_some());
        engine.retry_close();
        engine.set_com_available(true);
        let action = engine.tick().into_iter().next().expect("Close retry");
        assert!(matches!(action, PreviewAction::Close { .. }), "повторный Close, не Open");
        let (generation, request_id) = match action {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            _ => unreachable!(),
        };
        engine.on_close(generation, request_id, Ok(()));
        assert!(engine.close_error().is_none());
        let action = engine.tick().into_iter().next().expect("Open after close");
        assert!(matches!(action, PreviewAction::Open { .. }));
    }

    #[test]
    fn preview_close_requires_matching_generation_and_request() {
        let mut engine = test_engine("close-generation");
        let generation = open(&mut engine, &sha('a'), 10);
        engine.set_com_available(false);
        let (close_gen, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        assert_eq!(close_gen, generation);
        engine.on_close(close_gen + 1, request_id, Ok(()));
        assert!(engine.close_error().is_none(), "чужое поколение не подтверждает закрытие");
        engine.on_close(close_gen, request_id + 1, Ok(()));
        assert!(engine.close_error().is_none(), "чужой request_id не подтверждает закрытие");
        engine.on_close(close_gen, request_id, Ok(()));
        assert!(engine.close_error().is_none());
    }

    #[test]
    fn reset_selection_during_open_a_closes_late_document() {
        let mut engine = test_engine("reset-open-a");
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let (old_gen, old_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open A, got {other:?}"),
        };
        engine.clear_material();
        engine.on_open(old_gen, old_req, Ok((10, 10.0, 5.625)));
        let close = engine.tick().into_iter().next().expect("Close late A");
        let (gen, req) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        assert_eq!(gen, old_gen);
        engine.on_close(gen, req, Ok(()));
        assert!(engine.tick().is_empty(), "nothing to reopen after reset");
        assert!(engine.document.is_none());
    }

    #[test]
    fn close_failed_during_replacement_blocks_new_open_until_retry() {
        let mut engine = test_engine("replacement-close-failed");
        open(&mut engine, &sha('a'), 10);
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close A") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(cg, cr, Err("COM занят".into()));
        assert!(engine.close_error().is_some());
        assert!(engine.tick().is_empty(), "no Open B on unconfirmed close");
        engine.retry_close();
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close retry") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close retry, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        assert!(matches!(
            engine.tick().into_iter().next(),
            Some(PreviewAction::Open { .. })
        ));
    }

    #[test]
    fn shutdown_closes_document_and_does_not_reopen() {
        let mut engine = test_engine("shutdown-doc");
        open(&mut engine, &sha('a'), 10);
        engine.shutdown();
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close on shutdown") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        assert!(engine.document.is_none());
        assert!(engine.tick().is_empty());
    }

    #[test]
    fn local_show_priority_closes_and_resumes_preview_after_confirmation() {
        let mut engine = test_engine("local-priority");
        open(&mut engine, &sha('a'), 10);
        engine.set_com_available(false);
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close for local show") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        assert!(engine.tick().is_empty(), "no exports while local show is active");
        engine.on_close(cg, cr, Ok(()));
        assert!(engine.tick().is_empty(), "preview remains paused");
        engine.set_com_available(true);
        let (og, or) = match engine.tick().into_iter().next().expect("Reopen preview") {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.on_open(og, or, Ok((10, 10.0, 5.625)));
        assert!(engine.is_ready());
    }

    #[test]
    fn visible_thumbnail_range_is_replaced_not_accumulated() {
        let mut engine = test_engine("thumb-range");
        open(&mut engine, &sha('a'), 100);
        engine.set_thumbnail_range(1, 10);
        assert_eq!(engine.thumbnail_range, Some((1, 10)));
        engine.set_thumbnail_range(50, 60);
        assert_eq!(engine.thumbnail_range, Some((50, 60)));
        assert!(
            engine.requests.keys().all(|key| {
                key.size == LARGE_SIZE
                    || key.slide <= 3
                    || (50..=60).contains(&key.slide)
            }),
            "no intermediate thumbnail tasks for invisible slides"
        );
        assert!(engine.requests.len() <= MAX_QUEUE);
        engine.set_target(100);
        engine.set_target(1);
        assert!(engine.current_key().is_some());
    }

    #[test]
    fn priority_demotes_former_current_to_next() {
        let mut engine = test_engine("priority-demote");
        open(&mut engine, &sha('a'), 10);
        engine.set_target(2);
        let current = engine.current_key().unwrap();
        assert_eq!(engine.requests.get(&current).map(|m| m.priority), Some(PreviewPriority::Current));
        engine.set_target(1);
        let old = engine.key_for(2, LARGE_SIZE).unwrap();
        assert_eq!(engine.requests.get(&old).map(|m| m.priority), Some(PreviewPriority::Next));
    }

    #[test]
    fn local_show_open_error_can_be_retried_after_show_ends() {
        let mut engine = test_engine("local-open-retry");
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let (gen, req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.set_com_available(false);
        engine.on_open(gen, req, Err("локальный показ PowerPoint активен".into()));
        let close = engine.tick().into_iter().next().expect("Close after rejected Open");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        engine.set_com_available(true);
        assert!(matches!(
            engine.tick().into_iter().next(),
            Some(PreviewAction::Open { .. })
        ));
    }

    #[test]
    fn open_a_in_flight_then_local_show_priority_closes_after_result() {
        let mut engine = test_engine("local-open-inflight");
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let (gen, req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.set_com_available(false);
        engine.on_open(gen, req, Ok((10, 10.0, 5.625)));
        let (cg, cr) = match engine.tick().into_iter().next().expect("Close after Open") {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        assert!(engine.tick().is_empty());
    }

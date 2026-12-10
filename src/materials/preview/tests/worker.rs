use super::*;

    #[test]
    fn static_image_preview_uses_decode_without_com_export() {
        let mut engine = test_engine("image-static");
        engine.select_material(&sha('i'), "photo.png", "photo.png");
        let (generation, request_id, key) = match engine.tick().into_iter().next().expect("Decode action") {
            PreviewAction::Decode { generation, request_id, key, .. } => (generation, request_id, key),
            other => panic!("image preview must decode without Open/COM, got {other:?}"),
        };
        assert_eq!(key.slide, 1);
        engine.on_decode(generation, request_id, &Context::default(), &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn optional_export_is_deferred_while_operator_navigation_is_busy() {
        let mut engine = test_engine("defer-nav");
        open(&mut engine, &sha('a'), 10);
        engine.set_defer_optional_exports(true);
        assert!(
            engine.tick().is_empty(),
            "Current/Next экспорт уступает навигации"
        );
        engine.set_defer_optional_exports(false);
        assert!(
            engine
                .tick()
                .iter()
                .any(|action| matches!(action, PreviewAction::Export { .. })),
            "после навигации экспорт возобновляется"
        );
    }

    #[test]
    fn image_decode_does_not_wait_for_previous_com_document_close() {
        let mut engine = test_engine("image-after-ppt");
        engine.select_material(&sha('p'), "deck.pptx", "deck.pptx");
        let (ppt_gen, open_req) = match engine.tick().into_iter().next().expect("Open action") {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open, got {other:?}"),
        };
        engine.on_open(ppt_gen, open_req, Ok((10, 16.0, 9.0)));
        engine.select_material(&sha('i'), "photo.jpg", "photo.jpg");
        let actions = engine.tick();
        assert!(
            actions.iter().any(|action| matches!(action, PreviewAction::Close { .. })),
            "старый COM-документ закрывается"
        );
        let (generation, request_id, key) = actions
            .into_iter()
            .find_map(|action| match action {
                PreviewAction::Decode { generation, request_id, key, .. } => {
                    Some((generation, request_id, key))
                }
                _ => None,
            })
            .expect("изображение декодируется, не дожидаясь Close старого документа");
        engine.on_decode(generation, request_id, &Context::default(), &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn export_size_preserves_slide_aspect() {
        assert_eq!(fit_size(LARGE_SIZE, 16.0 / 9.0), (1920, 1080));
        assert_eq!(fit_size(LARGE_SIZE, 4.0 / 3.0), (1440, 1080));
        assert_eq!(fit_size(THUMB_SIZE, 4.0 / 3.0), (240, 180));
        assert_eq!(fit_size(THUMB_SIZE, 16.0 / 9.0), (320, 180));
        assert_eq!(fit_size(LARGE_SIZE, 1.0), (1080, 1080));
        assert_eq!(fit_size(LARGE_SIZE, 2.0), (1920, 960));
        assert_eq!(fit_size(LARGE_SIZE, 9.0 / 16.0), (608, 1080));
    }

    #[test]
    fn raster_export_returns_verified_metadata_without_texture() {
        let mut engine = test_engine("raster-metadata");
        open(&mut engine, &sha('a'), 3);
        let key = engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        assert_eq!(engine.request_raster_slide(1), Some(key.clone()));
        assert_eq!(engine.requests.len(), 1, "одинаковые запросы объединены");
        export_raster_and_ready(&mut engine);
        let metadata = engine.raster_image(&key).unwrap();
        assert_eq!(metadata.sha256, sha('a'));
        assert_eq!((metadata.slide, metadata.total_slides), (1, 3));
        assert_eq!((metadata.width, metadata.height), (1920, 1080));
        assert_eq!(metadata.path.extension().unwrap(), "png");
        assert_eq!(
            metadata.file_size,
            std::fs::metadata(&metadata.path).unwrap().len()
        );
        assert_eq!(
            metadata.image_sha256,
            crate::fleet::transfer::sha256_file_cancellable(
                &metadata.path,
                &AtomicBool::new(false),
            )
            .unwrap()
        );
        assert_eq!(engine.state(&key), PreviewState::Ready);
        assert_eq!(engine.texture_count(), 0);
        assert!(engine
            .raster_image(&engine.current_key().unwrap())
            .is_none());
    }

    #[test]
    fn stale_or_canceled_raster_results_are_not_published() {
        let mut engine = test_engine("raster-stale");
        open(&mut engine, &sha('a'), 3);
        engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        let (generation, request_id, key, path) = next_export(&mut engine);
        write_png(&path, 1920, 1080);
        engine.select_material(&sha('b'), "deck.pptx", "deck.pptx");
        engine.on_export(generation, request_id, Ok(()));
        assert_ne!(engine.state(&key), PreviewState::Ready);
        assert!(engine.raster_image(&key).is_none());

        let mut engine = test_engine("raster-cancel");
        open(&mut engine, &sha('a'), 3);
        engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        let (generation, request_id, key, path) = next_export(&mut engine);
        write_png(&path, 1920, 1080);
        engine.on_export(generation, request_id, Ok(()));
        engine.cancel_raster_request(&key);
        assert!(
            engine.tick().is_empty(),
            "отменённая проверка не запускается"
        );
        assert_eq!(engine.state(&key), PreviewState::NotRequested);
        assert!(engine.raster_image(&key).is_none());
    }

    #[test]
    fn raster_worker_verifies_png_asynchronously_and_stops() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let path = temp_dir("raster-worker").join("slide.png");
        write_png(&path, 1920, 1080);
        let key = PreviewKey::for_raster(&sha('w'), 2, RASTER_1920X1080_PNG);
        assert!(worker.verify_raster(7, 8, key.clone(), path, (1920, 1080), 5));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(crate::engines::pdf::render::Out::PreviewRasterVerified {
                    generation: 7,
                    request_id: 8,
                    key: actual,
                    result,
                }) => {
                    assert_eq!(actual, key);
                    let metadata = result.unwrap();
                    assert_eq!((metadata.width, metadata.height), (1920, 1080));
                    assert_eq!(metadata.total_slides, 5);
                    break;
                }
                Ok(crate::engines::pdf::render::Out::PreviewWorkerDown { reason }) => {
                    panic!("worker down: {reason}")
                }
                Ok(_) => continue,
                Err(error) => panic!("raster verification timeout: {error}"),
            }
        }
        worker.stop();
        assert!(!worker.is_alive());
    }

    #[test]
    fn changed_material_sha_creates_a_new_key_and_export() {
        let mut engine = test_engine("sha");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let first = export_and_ready(&mut engine, &ctx);
        open(&mut engine, &sha('b'), 10);
        let (_, _, changed, _) = next_export(&mut engine);
        assert_ne!(first, changed);
        assert_eq!(changed.sha256, sha('b'));
        assert_eq!(engine.stats().cache_misses, 1);
    }

    #[test]
    fn rapid_target_change_ignores_stale_export_and_starts_new_current() {
        let mut engine = test_engine("rapid-target");
        open(&mut engine, &sha('a'), 10);
        let (generation, request_id, stale, _) = next_export(&mut engine);
        assert_eq!(stale.slide, 1);
        engine.set_target(3);
        engine.on_export(generation, request_id, Ok(()));
        assert_ne!(engine.state(&stale), PreviewState::Ready);
        let (_, _, fresh, _) = next_export(&mut engine);
        assert_eq!(fresh.slide, 3);
        assert_eq!(engine.state(&fresh), PreviewState::Generating);
    }

    #[test]
    fn export_error_marks_failed_without_false_ready() {
        let mut engine = test_engine("export-error");
        open(&mut engine, &sha('a'), 10);
        let (generation, request_id, key, _) = next_export(&mut engine);
        engine.on_export(generation, request_id, Err("PowerPoint занят".into()));
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        assert_ne!(engine.state(&key), PreviewState::Ready);
        let next = engine.tick().into_iter().next().expect("next request");
        assert!(
            matches!(next, PreviewAction::Export { .. }),
            "ошибка одного слайда не останавливает очередь"
        );
    }

    #[test]
    fn thumbnail_only_mode_skips_large_current_and_next_exports() {
        let mut engine = test_engine("thumb-only");
        engine.set_thumbnail_only(true);
        let _ = open(&mut engine, &sha('a'), 10);
        let (_, _, key, _) = next_export(&mut engine);
        assert_eq!(key.size, THUMB_SIZE, "во встроенном режиме экспортируется миниатюра");
        assert!(
            engine
                .requests
                .keys()
                .all(|key| key.size == THUMB_SIZE || key.is_raster()),
            "полноразмерные Current/Next не ставятся в очередь"
        );
        engine.set_thumbnail_only(false);
        assert!(
            engine.requests.keys().any(|key| key.size == LARGE_SIZE),
            "после выхода из встроенного режима полноразмерный запрос возвращается"
        );
    }

    #[test]
    fn preview_worker_stops_during_queued_hash() {
        let (tx, _rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let path = temp_dir("worker-hash").join("material.bin");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![7u8; 4 * 1024 * 1024]).unwrap();
        assert!(worker.hash(
            1,
            path,
            Arc::new(AtomicBool::new(false))
        ));
        let started = std::time::Instant::now();
        worker.stop();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "worker завершается при закрытии программы"
        );
    }

    #[test]
    fn canceled_hash_a_does_not_kill_worker_and_b_succeeds() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let a = temp_dir("worker-cancel-a").join("a.pptx");
        let b = temp_dir("worker-cancel-b").join("b.pptx");
        write_bytes(&a, b"a");
        write_bytes(&b, b"b");
        let cancel_a = Arc::new(AtomicBool::new(true));
        assert!(worker.hash(1, a, cancel_a));
        assert!(worker.hash(2, b, Arc::new(AtomicBool::new(false))));
        let result = wait_worker_hash(&rx, 2, Duration::from_secs(5));
        assert!(result.is_ok(), "B must succeed after canceled A: {result:?}");
        assert!(worker.is_alive());
        worker.stop();
        assert!(!worker.is_alive());
    }

    #[test]
    fn cancel_during_hash_keeps_worker_available_for_decode() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let big = temp_dir("worker-cancel-big").join("big.bin");
        write_bytes(&big, &vec![7u8; 32 * 1024 * 1024]);
        let cancel = Arc::new(AtomicBool::new(false));
        assert!(worker.hash(10, big, cancel.clone()));
        std::thread::sleep(Duration::from_millis(2));
        cancel.store(true, Ordering::SeqCst);
        let result = wait_worker_hash(&rx, 10, Duration::from_secs(10));
        assert!(result.is_err(), "cancellation must be reported as error");
        assert!(worker.is_alive(), "per-job cancellation must not stop worker");

        let image_path = temp_dir("worker-after-cancel").join("ok.jpg");
        write_jpeg(&image_path);
        let key = PreviewKey::new(&sha('k'), 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
        assert!(worker.decode(3, 4, key.clone(), image_path));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(crate::engines::pdf::render::Out::PreviewDecoded { request_id: 4, key: got, result: Ok(_), .. }) => {
                    assert_eq!(got, key);
                    break;
                }
                Ok(crate::engines::pdf::render::Out::PreviewWorkerDown { reason }) => panic!("worker down: {reason}"),
                Ok(_) => continue,
                Err(error) => panic!("decode after cancellation timed out: {error}"),
            }
        }
        worker.stop();
    }

    #[test]
    fn rapid_three_hash_requests_merge_to_latest() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let a = temp_dir("worker-abc-a").join("a.bin");
        let b = temp_dir("worker-abc-b").join("b.bin");
        let c = temp_dir("worker-abc-c").join("c.bin");
        write_bytes(&a, &vec![1u8; 1024 * 1024]);
        write_bytes(&b, &vec![2u8; 1024 * 1024]);
        write_bytes(&c, b"c");
        let cancel = Arc::new(AtomicBool::new(false));
        assert!(worker.hash(21, a, cancel.clone()));
        assert!(worker.hash(22, b, cancel.clone()));
        cancel.store(true, Ordering::SeqCst);
        assert!(worker.hash(23, c, Arc::new(AtomicBool::new(false))));
        let result = wait_worker_hash(&rx, 23, Duration::from_secs(5));
        assert!(result.is_ok(), "latest request must succeed: {result:?}");
        worker.stop();
    }

    #[test]
    fn a_b_a_during_export_reuses_late_file_without_publishing_it() {
        let mut engine = test_engine("aba-export");
        open(&mut engine, &sha('a'), 10);
        let (gen, req, key, path) = next_export(&mut engine);
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        let close = engine.tick().into_iter().next().expect("Close A");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close A, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        let (bg, br) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open B, got {other:?}"),
        };
        engine.on_open(bg, br, Ok((10, 10.0, 5.625)));
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let close = engine.tick().into_iter().next().expect("Close B");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close B, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        let (ag, ar) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open A again, got {other:?}"),
        };
        engine.on_open(ag, ar, Ok((10, 10.0, 5.625)));
        write_jpeg(&path);
        engine.on_export(gen, req, Ok(()));
        assert_ne!(engine.state(&key), PreviewState::Ready);
        let action = engine.tick().into_iter().next().expect("cache decode for A");
        match action {
            PreviewAction::Decode { key: decoded, .. } => assert_eq!(decoded, key),
            other => panic!("late export must be reused from cache, got {other:?}"),
        }
        assert!(engine.stats().cache_hits >= 1);
    }

    #[test]
    fn material_change_after_export_before_decode_ignores_old_decode() {
        let mut engine = test_engine("decode-after-export");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let (gen, req, key, path) = next_export(&mut engine);
        write_jpeg(&path);
        engine.on_export(gen, req, Ok(()));
        let pending = engine.pending_decode.clone().expect("pending decode");
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        assert!(engine.pending_decode.is_none());
        engine.on_decode(
            pending.generation,
            pending.request_id,
            &ctx,
            &pending.key,
            Ok(image()),
        );
        assert_ne!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn old_decode_a_does_not_complete_new_a_after_a_b_a() {
        let mut engine = test_engine("decode-aba");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let path = engine.cache().prepare_path(&key).unwrap();
        write_jpeg(&path);
        let (old_gen, old_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key);
                (generation, request_id)
            }
            other => panic!("expected Decode A, got {other:?}"),
        };
        engine.select_material(&sha('b'), "b.pptx", "b.pptx");
        let close = engine.tick().into_iter().next().expect("Close A");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close A, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        let (bg, br) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open B, got {other:?}"),
        };
        engine.on_open(bg, br, Ok((10, 10.0, 5.625)));
        engine.select_material(&sha('a'), "a.pptx", "a.pptx");
        let close = engine.tick().into_iter().next().expect("Close B");
        let (cg, cr) = match close {
            PreviewAction::Close { generation, request_id } => (generation, request_id),
            other => panic!("expected Close B, got {other:?}"),
        };
        engine.on_close(cg, cr, Ok(()));
        let (ag, ar) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Open { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Open A again, got {other:?}"),
        };
        engine.on_open(ag, ar, Ok((10, 10.0, 5.625)));
        let (new_gen, new_req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key);
                (generation, request_id)
            }
            other => panic!("expected new Decode, got {other:?}"),
        };
        engine.on_decode(old_gen, old_req, &ctx, &key, Ok(image()));
        assert_ne!(engine.state(&key), PreviewState::Ready, "old request ignored");
        engine.on_decode(new_gen, new_req, &ctx, &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn retry_failed_requeues_export_without_reselecting_material() {
        let mut engine = test_engine("retry-failed");
        open(&mut engine, &sha('a'), 10);
        let (gen, req, key, _) = next_export(&mut engine);
        engine.on_export(gen, req, Err("PowerPoint занят".into()));
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        engine.retry_failed();
        let action = engine.tick().into_iter().next().expect("retry export");
        match action {
            PreviewAction::Export { .. } => {}
            other => panic!("expected Export retry, got {other:?}"),
        }
    }

    #[test]
    fn losing_com_cancels_inflight_export_and_retries_after_recovery() {
        let mut engine = test_engine("com-lost-export");
        open(&mut engine, &sha('a'), 10);
        let (_gen, _req, key, _path) = next_export(&mut engine);
        engine.set_com_available(false);
        assert!(engine.export_inflight.is_none(), "export_inflight освобождён");
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        engine.set_com_available(true);
        let action = engine
            .tick()
            .into_iter()
            .find(|action| matches!(action, PreviewAction::Export { .. }));
        assert!(action.is_some(), "после восстановления запрос поставлен заново");
    }

    #[test]
    fn lost_export_is_failed_after_timeout_and_does_not_block_forever() {
        let mut engine = test_engine("export-timeout");
        open(&mut engine, &sha('a'), 10);
        let (_gen, _req, key, _path) = next_export(&mut engine);
        engine.set_defer_optional_exports(true);
        let deferred_at = Instant::now();
        assert!(
            engine.tick_at(deferred_at + PREVIEW_EXPORT_TIMEOUT * 2).is_empty(),
            "во время навигации экспорт намеренно отложен"
        );
        assert!(engine.export_inflight.is_some());
        engine.set_defer_optional_exports(false);
        let after_timeout = Instant::now() + PREVIEW_EXPORT_TIMEOUT + Duration::from_secs(1);
        let _ = engine.tick_at(after_timeout);
        assert!(
            engine
                .export_inflight
                .as_ref()
                .is_none_or(|inflight| inflight.key != key),
            "потерянный запрос не остаётся выполняющимся"
        );
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        // Следующий tick не зависает на старом запросе.
        let _ = engine.tick_at(after_timeout + Duration::from_secs(1));
    }

    #[test]
    fn decode_dimensions_are_bounded_before_allocation() {
        assert!(preview_dimensions_allowed(1920, 1080));
        assert!(!preview_dimensions_allowed(0, 100));
        assert!(!preview_dimensions_allowed(9000, 10));
        assert!(!preview_dimensions_allowed(9000, 9000));
    }

    #[test]
    fn worker_unavailable_fails_inflight_decode() {
        let mut engine = test_engine("worker-down");
        open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let path = engine.cache().prepare_path(&key).unwrap();
        write_jpeg(&path);
        let (gen, req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Decode, got {other:?}"),
        };
        let _ = (gen, req);
        engine.on_worker_down("worker завершился");
        assert!(matches!(engine.state(&key), PreviewState::Failed(_)));
        assert!(engine.decode_inflight.is_none());
    }

    #[test]
    fn unexpected_worker_channel_close_reports_unavailable() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let file = temp_dir("worker-channel-down").join("x.bin");
        write_bytes(&file, b"x");
        assert!(worker.hash(31, file, Arc::new(AtomicBool::new(false))));
        let _ = wait_worker_hash(&rx, 31, Duration::from_secs(5));
        worker.tx.take(); // имитируем неожиданную потерю канала
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(crate::engines::pdf::render::Out::PreviewWorkerDown { reason }) => {
                    assert!(!reason.is_empty());
                    break;
                }
                Ok(_) => continue,
                Err(error) => panic!("worker down event missing: {error}"),
            }
        }
        assert!(!worker.is_alive());
        worker.stop();
    }

    #[test]
    fn two_rapid_exports_both_finish_decoding() {
        let mut engine = test_engine("double-decode");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let (gen1, req1, key1, path1) = next_export(&mut engine);
        write_jpeg(&path1);
        engine.on_export(gen1, req1, Ok(()));
        let (dg1, dr1) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key1);
                (generation, request_id)
            }
            other => panic!("expected first Decode, got {other:?}"),
        };
        // Второй экспорт завершается, пока первое изображение ещё декодируется.
        let (gen2, req2, key2, path2) = next_export(&mut engine);
        write_jpeg(&path2);
        engine.on_export(gen2, req2, Ok(()));
        assert!(
            engine.tick().is_empty(),
            "second decode waits for the first result"
        );
        engine.on_decode(dg1, dr1, &ctx, &key1, Ok(image()));
        assert_eq!(engine.state(&key1), PreviewState::Ready);
        let (dg2, dr2) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key2);
                (generation, request_id)
            }
            other => panic!("expected second Decode, got {other:?}"),
        };
        engine.on_decode(dg2, dr2, &ctx, &key2, Ok(image()));
        assert_eq!(engine.state(&key2), PreviewState::Ready);
    }

    #[test]
    fn snapshot_worker_copies_and_verifies_source() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let source = temp_dir("snapshot-source").join("deck.pptx");
        write_bytes(&source, b"presentation bytes");
        let sha = crate::fleet::transfer::sha256_file_cancellable(&source, &AtomicBool::new(false)).unwrap();
        let snapshot = source.parent().unwrap().join(".copy.pptx");
        assert!(worker.snapshot(
            41,
            source.clone(),
            snapshot.clone(),
            Some(sha.clone()),
            Arc::new(AtomicBool::new(false)),
        ));
        let result = wait_worker_snapshot(&rx, 41, Duration::from_secs(5)).unwrap();
        assert_eq!(result.sha256, sha);
        assert_eq!(result.source_fingerprint, source_fingerprint(&source));
        assert_eq!(std::fs::read(&snapshot).unwrap(), b"presentation bytes");
        worker.stop();
    }

    #[test]
    fn canceled_snapshot_removes_only_its_part_file() {
        let dir = temp_dir("snapshot-cancel");
        let source = dir.join("deck.pptx");
        write_bytes(&source, b"source bytes");
        let snapshot = dir.join(".presentator-preview-ns-2-a-deck.pptx");
        let cancel = AtomicBool::new(true);
        let result = prepare_snapshot(&source, &snapshot, None, &cancel);
        assert!(result.is_err());
        assert!(!snapshot.exists(), "отменённый снимок не публикуется");
        assert!(!snapshot_part_path(&snapshot).exists(), "временный файл убран");
        assert_eq!(std::fs::read(&source).unwrap(), b"source bytes");
    }

    #[test]
    fn snapshot_worker_rejects_source_changed_during_copy() {
        let (tx, rx) = mpsc::channel();
        let mut worker = PreviewWorker::new(tx, || {});
        let source = temp_dir("snapshot-changed").join("deck.pptx");
        write_bytes(&source, b"old bytes");
        let old_sha = crate::fleet::transfer::sha256_file_cancellable(&source, &AtomicBool::new(false)).unwrap();
        write_bytes(&source, b"new bytes after hash");
        let snapshot = source.parent().unwrap().join(".copy.pptx");
        assert!(worker.snapshot(
            42,
            source,
            snapshot.clone(),
            Some(old_sha),
            Arc::new(AtomicBool::new(false)),
        ));
        let result = wait_worker_snapshot(&rx, 42, Duration::from_secs(5));
        assert!(result.is_err());
        assert!(!snapshot.exists(), "rejected snapshot must not be published");
        worker.stop();
    }

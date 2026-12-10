use super::*;

    #[test]
    fn cache_key_contains_sha_slide_size_and_version() {
        let base = PreviewKey::new(&sha('a'), 1, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        let other_sha = PreviewKey::new(&sha('b'), 1, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        let other_slide = PreviewKey::new(&sha('a'), 2, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        let other_size = PreviewKey::new(&sha('a'), 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
        let other_version = PreviewKey::new(&sha('a'), 1, LARGE_SIZE, PREVIEW_CACHE_VERSION + 1);
        assert_ne!(base, other_sha);
        assert_ne!(base, other_slide);
        assert_ne!(base, other_size);
        assert_ne!(base, other_version);
        assert_eq!(PreviewSize::new(1920, 1080), LARGE_SIZE);
        assert!(base.cache_stem().contains("s00001"));
        assert!(base.cache_stem().contains("1920x1080"));
        assert!(base
            .cache_stem()
            .contains(&format!("-v{PREVIEW_CACHE_VERSION}")));
        assert_eq!(base.sha256, sha('a'));
    }

    #[test]
    fn raster_cache_survives_restart_without_second_export() {
        let dir = temp_dir("raster-restart");
        let key = {
            let mut engine = PreviewEngine::new(PreviewCache::open(&dir).unwrap());
            open(&mut engine, &sha('a'), 3);
            let key = engine.request_raster_slide(2).unwrap();
            engine.set_target(2);
            only_raster_requests(&mut engine);
            export_raster_and_ready(&mut engine);
            key
        };
        let mut engine = PreviewEngine::new(PreviewCache::open(&dir).unwrap());
        open(&mut engine, &sha('a'), 3);
        engine.set_target(2);
        assert_eq!(engine.request_raster_slide(2), Some(key.clone()));
        only_raster_requests(&mut engine);
        let verified = finish_raster_verify(&mut engine);
        assert_eq!(verified, key);
        assert_eq!(engine.state(&key), PreviewState::Ready);
        assert_eq!(engine.stats().cache_hits, 1);
        assert_eq!(engine.stats().cache_misses, 0);
        assert!(engine.raster_image(&key).is_some());
    }

    #[test]
    fn evicted_raster_file_is_not_ready_and_can_be_requested_again() {
        let mut engine = test_engine("raster-evicted");
        open(&mut engine, &sha('a'), 3);
        let key = engine.request_raster_slide(1).unwrap();
        only_raster_requests(&mut engine);
        export_raster_and_ready(&mut engine);
        let path = engine.raster_image(&key).unwrap().path.clone();
        std::fs::remove_file(path).unwrap();
        assert_eq!(engine.state(&key), PreviewState::NotRequested);
        assert!(engine.raster_image(&key).is_none());
        assert_eq!(engine.request_raster_slide(1), Some(key.clone()));
        assert_eq!(engine.state(&key), PreviewState::Queued);
        only_raster_requests(&mut engine);
        assert!(matches!(engine.next_queued(), Some((queued, _)) if queued == key));
    }

    #[test]
    fn repeated_request_uses_disk_cache_after_restart_without_second_export() {
        let dir = temp_dir("restart");
        let key = PreviewKey::new(&sha('a'), 1, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        {
            let mut cache = PreviewCache::open(&dir).unwrap();
            let path = cache.prepare_path(&key).unwrap();
            write_jpeg(&path);
            assert!(cache.note_written(&key).is_some());
        }
        // «Перезапуск»: новый экземпляр кэша видит готовый файл.
        let mut engine = PreviewEngine::new(PreviewCache::open(&dir).unwrap());
        open(&mut engine, &sha('a'), 1);
        let action = engine.tick().into_iter().next().expect("Decode action");
        let (decode_generation, decode_request) = match action {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key);
                (generation, request_id)
            }
            other => panic!("expected cache Decode, got {other:?}"),
        };
        assert_eq!(engine.stats().cache_hits, 1);
        assert_eq!(engine.stats().cache_misses, 0);
        assert_eq!(engine.last_cache_hit(), Some(&key));
        engine.on_decode(decode_generation, decode_request, &Context::default(), &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
        let actions = engine.tick();
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                PreviewAction::Decode { key: decoded, .. } if decoded == &key
            )),
            "повторный запрос не читает текущий слайд заново"
        );
        assert!(
            !actions.iter().any(|action| matches!(
                action,
                PreviewAction::Export { width, .. } if *width == LARGE_SIZE.width
            )),
            "текущий слайд не экспортируется повторно"
        );
    }

    #[test]
    fn corrupted_cached_image_is_deleted_and_regenerated_once() {
        let mut engine = test_engine("corrupt");
        engine.select_material(&sha('a'), "deck.pptx", "deck.pptx");
        let key = engine.current_key().unwrap();
        let path = engine.cache().prepare_path(&key).unwrap();
        std::fs::write(&path, b"not a jpeg").unwrap();
        open(&mut engine, &sha('a'), 10);
        let action = engine.tick().into_iter().next().expect("Decode action");
        let (decode_generation, decode_request) = match action {
            PreviewAction::Decode { generation, request_id, path: decoded_path, .. } => {
                assert_eq!(decoded_path, path);
                (generation, request_id)
            }
            other => panic!("expected cached Decode, got {other:?}"),
        };
        engine.on_decode(
            decode_generation,
            decode_request,
            &Context::default(),
            &key,
            Err("повреждено".into()),
        );
        assert_eq!(engine.state(&key), PreviewState::Queued);
        assert!(!path.exists(), "повреждённый файл удалён");
        let (_, _, regenerated, _) = next_export(&mut engine);
        assert_eq!(regenerated, key);
    }

    #[test]
    fn rapid_material_a_b_a_reuses_a_cached_image() {
        let mut engine = test_engine("aba");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let a_key = export_and_ready(&mut engine, &ctx);
        open(&mut engine, &sha('b'), 10);
        // B ещё не готов, оператор уже вернулся к A.
        open(&mut engine, &sha('a'), 10);
        let action = engine.tick().into_iter().next().expect("Decode action");
        match action {
            PreviewAction::Decode { key, .. } => assert_eq!(key, a_key),
            other => panic!("expected cached Decode for A, got {other:?}"),
        }
        assert_eq!(engine.stats().cache_hits, 1);
    }

    #[test]
    fn textures_are_limited_by_count_and_bytes() {
        let mut engine = test_engine("textures");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        for slide in 1..=100 {
            let key = engine.key_for(slide, THUMB_SIZE).unwrap();
            engine.insert_texture(&ctx, key, image());
        }
        assert!(engine.texture_count() <= MAX_TEXTURES);
        assert!(engine.texture_bytes() <= MAX_TEXTURE_BYTES);
    }

    #[test]
    fn cache_clear_removes_only_preview_cache() {
        let mut engine = test_engine("clear");
        open(&mut engine, &sha('a'), 10);
        let ctx = Context::default();
        let key = export_and_ready(&mut engine, &ctx);
        assert!(engine.cache().path(&key).exists());
        assert!(engine.stats().cache.files > 0);
        engine.clear_cache().unwrap();
        assert_eq!(engine.stats().cache.files, 0);
        assert!(!engine.cache().path(&key).exists());
    }

    #[test]
    fn different_profile_caches_are_isolated() {
        let dir_a = temp_dir("profile-a");
        let dir_b = temp_dir("profile-b");
        let key = PreviewKey::new(&sha('a'), 1, LARGE_SIZE, PREVIEW_CACHE_VERSION);
        let mut cache_a = PreviewCache::open(&dir_a).unwrap();
        let mut cache_b = PreviewCache::open(&dir_b).unwrap();
        let path = cache_a.prepare_path(&key).unwrap();
        write_jpeg(&path);
        cache_a.note_written(&key);
        assert!(cache_a.contains(&key));
        assert!(!cache_b.contains(&key), "другой профиль не видит кэш");
        let path_a = cache_a.path(&key);
        cache_a.clear().unwrap();
        assert!(!path_a.exists());
        // B не затронут очисткой A (в нём нет файла, но каталог жив).
        assert!(cache_b.root().exists());
    }

    #[test]
    fn cache_only_serves_ready_thumbnail_without_com_open() {
        let mut engine = test_engine("cache-only");
        let ctx = Context::default();
        engine.set_thumbnail_only(true);
        engine.set_cache_only(true);
        engine.select_material_with_total(&sha('a'), "deck.pptx", "deck.pptx", 5);
        engine.set_thumbnail_range(2, 2);
        let key = engine.thumbnail_key(2).unwrap();
        let path = engine.cache.prepare_path(&key).unwrap();
        write_jpeg(&path);
        engine.cache.note_written(&key);
        let action = engine.tick().into_iter().next().expect("cache decode");
        let (generation, request_id) = match action {
            PreviewAction::Decode {
                generation,
                request_id,
                key: decoded,
                ..
            } => {
                assert_eq!(decoded, key);
                (generation, request_id)
            }
            other => panic!("expected Decode from disk, got {other:?}"),
        };
        assert_eq!(engine.state(&key), PreviewState::Generating);
        assert!(engine.document.is_none(), "COM-документ не открывается");
        // Результат проходит фактический обработчик, а не только постановку
        // запроса. В cache_only открытый документ не требуется.
        engine.on_decode(
            generation,
            request_id,
            &ctx,
            &key,
            Ok(image()),
        );
        assert_eq!(engine.state(&key), PreviewState::Ready);
        assert!(engine.texture(&key).is_some(), "GPU-текстура создана");
        assert!(engine.cache_only());
        assert!(
            engine.tick().is_empty(),
            "готовое изображение не декодируется повторно"
        );
        // Повторная доставка того же результата не меняет состояние.
        engine.on_decode(generation, request_id, &ctx, &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn cache_only_a_b_a_reuses_disk_files_without_opening_document() {
        let mut engine = test_engine("cache-only-aba");
        let ctx = Context::default();
        engine.set_thumbnail_only(true);
        engine.set_cache_only(true);
        let a = sha('a');
        let b = sha('b');
        for value in [&a, &b] {
            let key = PreviewKey::new(value, 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
            let path = engine.cache.prepare_path(&key).unwrap();
            write_jpeg(&path);
            engine.cache.note_written(&key);
        }
        for (value, name) in [(&a, "a.pptx"), (&b, "b.pptx"), (&a, "a.pptx")] {
            engine.select_material_with_total(value, name, name, 2);
            engine.set_thumbnail_range(1, 1);
            let key = engine.thumbnail_key(1).unwrap();
            let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
                PreviewAction::Decode {
                    generation,
                    request_id,
                    ..
                } => (generation, request_id),
                other => panic!("expected Decode for {name}, got {other:?}"),
            };
            engine.on_decode(generation, request_id, &ctx, &key, Ok(image()));
            assert_eq!(engine.state(&key), PreviewState::Ready);
            assert!(engine.texture(&key).is_some());
            assert!(engine.document.is_none(), "COM-документ не открывается");
        }
    }

    #[test]
    fn cache_only_pdf_thumbnail_also_does_not_require_document() {
        let mut engine = test_engine("cache-only-pdf");
        let ctx = Context::default();
        engine.set_thumbnail_only(true);
        engine.set_cache_only(true);
        engine.select_material_with_total(&sha('p'), "deck.pdf", "deck.pdf", 3);
        engine.set_thumbnail_range(2, 2);
        let key = engine.thumbnail_key(2).unwrap();
        let path = engine.cache.prepare_path(&key).unwrap();
        write_jpeg(&path);
        engine.cache.note_written(&key);
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Decode, got {other:?}"),
        };
        engine.on_decode(generation, request_id, &ctx, &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
        assert!(engine.texture(&key).is_some());
        assert!(engine.document.is_none());
    }

    #[test]
    fn cache_only_decode_rejects_stale_and_foreign_results_without_requiring_document() {
        let mut engine = test_engine("cache-only-guards");
        let ctx = Context::default();
        engine.set_thumbnail_only(true);
        engine.set_cache_only(true);
        engine.select_material_with_total(&sha('a'), "deck.pptx", "deck.pptx", 5);
        engine.set_thumbnail_range(2, 2);
        let key = engine.thumbnail_key(2).unwrap();
        let path = engine.cache.prepare_path(&key).unwrap();
        write_jpeg(&path);
        engine.cache.note_written(&key);
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Decode, got {other:?}"),
        };
        let other_key = PreviewKey::new(&sha('z'), 2, THUMB_SIZE, PREVIEW_CACHE_VERSION);
        engine.on_decode(generation, request_id + 1, &ctx, &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Generating);
        engine.on_decode(generation + 1, request_id, &ctx, &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Generating);
        engine.on_decode(generation, request_id, &ctx, &other_key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Generating);
        assert!(engine.texture(&key).is_none());
        engine.on_decode(generation, request_id, &ctx, &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn cache_only_corrupt_jpeg_waits_for_repair_without_tight_loop() {
        let mut engine = test_engine("cache-only-corrupt");
        let ctx = Context::default();
        engine.set_thumbnail_only(true);
        engine.set_cache_only(true);
        engine.select_material_with_total(&sha('c'), "deck.pptx", "deck.pptx", 4);
        engine.set_thumbnail_range(1, 1);
        let key = engine.thumbnail_key(1).unwrap();
        let path = engine.cache.prepare_path(&key).unwrap();
        write_jpeg(&path);
        engine.cache.note_written(&key);
        let (generation, request_id) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Decode, got {other:?}"),
        };
        engine.on_decode(
            generation,
            request_id,
            &ctx,
            &key,
            Err("повреждённый JPEG".into()),
        );
        assert_eq!(engine.state(&key), PreviewState::Queued);
        assert_eq!(engine.take_repair_requests(), vec![sha('c')]);
        assert!(
            engine.tick().is_empty(),
            "повреждённый файл не декодируется повторно каждый кадр"
        );
        assert!(engine.texture(&key).is_none());
    }

    #[test]
    fn cache_only_missing_thumbnail_waits_without_export() {
        let mut engine = test_engine("cache-only-miss");
        engine.set_thumbnail_only(true);
        engine.set_cache_only(true);
        engine.select_material_with_total(&sha('b'), "deck.pptx", "deck.pptx", 5);
        engine.set_thumbnail_range(3, 3);
        assert!(
            engine.tick().is_empty(),
            "отсутствующая миниатюра не запускает COM-экспорт"
        );
        assert_eq!(
            engine.state(&engine.thumbnail_key(3).unwrap()),
            PreviewState::Queued
        );
    }

    #[test]
    fn disk_cache_limit_removes_oldest_and_protects_working_files() {
        let dir = temp_dir("limit");
        let oldest = PreviewKey::new(&sha('a'), 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
        let newest = PreviewKey::new(&sha('a'), 2, THUMB_SIZE, PREVIEW_CACHE_VERSION);
        let now = SystemTime::now();
        for (key, modified) in [
            (&oldest, now - Duration::from_secs(10)),
            (&newest, now),
        ] {
            let cache = PreviewCache::open(&dir).unwrap();
            let path = cache.prepare_path(key).unwrap();
            std::fs::write(&path, vec![1u8; 100]).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(modified).unwrap();
            drop(file);
        }
        let mut cache = PreviewCache::open_with_limits(&dir, 150, 10).unwrap();
        assert!(cache.stats().bytes <= 150, "лимит выдержан при открытии кэша");
        assert!(cache.path(&newest).exists(), "самый новый файл сохранён");
        assert!(!cache.path(&oldest).exists(), "самый старый файл удалён");
        let protected: HashSet<PathBuf> = [cache.path(&newest)].into_iter().collect();
        cache.enforce_limits(&protected);
        assert!(cache.path(&newest).exists(), "защищённый файл не удаляется");
    }

    #[test]
    fn evicted_preview_texture_reloads_from_disk_without_export() {
        let mut engine = test_engine("texture-reload-large");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let path = engine.cache().prepare_path(&key).unwrap();
        write_jpeg(&path);
        let (gen, req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key);
                (generation, request_id)
            }
            other => panic!("expected Decode, got {other:?}"),
        };
        engine.on_decode(gen, req, &ctx, &key, Ok(image()));
        assert_eq!(engine.state(&key), PreviewState::Ready);
        engine.set_target(5);
        for slide in 100..160 {
            let other = PreviewKey::new(&sha('z'), slide, THUMB_SIZE, PREVIEW_CACHE_VERSION);
            engine.insert_texture(&ctx, other, image());
        }
        assert!(engine.texture(&key).is_none(), "old large texture evicted");
        assert_ne!(engine.state(&key), PreviewState::Ready);
        engine.set_target(1);
        let action = engine.tick().into_iter().next().expect("reload from cache");
        match action {
            PreviewAction::Decode { key: decoded, .. } => assert_eq!(decoded, key),
            other => panic!("expected Decode, got {other:?}"),
        }
        assert!(engine.stats().cache_hits >= 2);
    }

    #[test]
    fn current_and_next_textures_are_not_evicted() {
        let mut engine = test_engine("texture-protect");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let current = engine.current_key().unwrap();
        let next = engine.next_key().unwrap();
        engine.insert_texture(&ctx, current.clone(), image());
        engine.insert_texture(&ctx, next.clone(), image());
        for slide in 100..200 {
            let other = PreviewKey::new(&sha('z'), slide, THUMB_SIZE, PREVIEW_CACHE_VERSION);
            engine.insert_texture(&ctx, other, image());
        }
        assert!(engine.texture(&current).is_some());
        assert!(engine.texture(&next).is_some());
        assert!(engine.texture_count() <= MAX_TEXTURES);
    }

    #[test]
    fn stale_successful_export_is_accounted_in_disk_cache() {
        let mut engine = test_engine("stale-export-cache");
        open(&mut engine, &sha('a'), 10);
        let (gen, req, key, path) = next_export(&mut engine);
        engine.set_target(5);
        write_jpeg(&path);
        engine.on_export(gen, req, Ok(()));
        assert_eq!(engine.stats().cache.files, 1, "stale file counted");
        assert_ne!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn cache_lookup_updates_size_accounting_after_file_replacement() {
        let mut engine = test_engine("cache-size-adjust");
        let key = PreviewKey::new(&sha('a'), 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
        let path = engine.cache().prepare_path(&key).unwrap();
        write_jpeg(&path);
        engine.cache.note_written(&key);
        let before = engine.stats().cache.bytes;
        std::fs::write(&path, vec![0u8; 12345]).unwrap();
        assert!(engine.cache.lookup(&key).is_some());
        let after = engine.stats().cache.bytes;
        assert_ne!(before, after);
        assert_eq!(after, 12345);
    }

    #[test]
    fn clear_cache_during_export_is_deferred_and_safe() {
        let mut engine = test_engine("clear-during-export");
        open(&mut engine, &sha('a'), 10);
        let (gen, req, key, path) = next_export(&mut engine);
        write_jpeg(&path);
        engine.clear_cache().unwrap();
        assert!(engine.cache_clear_pending());
        assert!(path.exists(), "active export file must not be deleted");
        engine.on_export(gen, req, Ok(()));
        assert!(!engine.cache_clear_pending());
        assert_eq!(engine.stats().cache.files, 0);
        assert_ne!(engine.state(&key), PreviewState::Ready);
    }

    #[test]
    fn bounded_eviction_never_removes_more_than_requested() {
        let dir = temp_dir("bounded-evict");
        let mut cache = PreviewCache::open_with_limits(&dir, 1000, 100).unwrap();
        for slide in 1..=6 {
            let key = PreviewKey::new(&sha('b'), slide, THUMB_SIZE, PREVIEW_CACHE_VERSION);
            let path = cache.prepare_path(&key).unwrap();
            std::fs::write(&path, vec![0u8; 40]).unwrap();
            std::thread::sleep(Duration::from_millis(3));
            cache.lookup(&key);
        }
        cache.set_limits(100, 100);
        assert!(cache.is_over_limit());
        let removed = cache.enforce_limits_bounded(&HashSet::new(), 2);
        assert_eq!(removed, 2);
        assert!(cache.is_over_limit(), "remaining files evicted in later ticks");
        let more = cache.enforce_limits_bounded(&HashSet::new(), 2);
        assert_eq!(more, 2);
    }

    #[test]
    fn thumbnail_texture_eviction_reloads_from_disk() {
        let mut engine = test_engine("thumb-reload");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let large_current = engine.key_for(1, LARGE_SIZE).unwrap();
        let large_next = engine.key_for(2, LARGE_SIZE).unwrap();
        engine.insert_texture(&ctx, large_current.clone(), image());
        engine.insert_texture(&ctx, large_next.clone(), image());
        engine.states.insert(large_current, PreviewState::Ready);
        engine.states.insert(large_next, PreviewState::Ready);
        engine.set_thumbnail_range(1, 1);
        let key = engine.thumbnail_key(1).unwrap();
        let path = engine.cache().prepare_path(&key).unwrap();
        write_jpeg(&path);
        let action = engine.tick().into_iter().next().expect("thumb decode");
        let (gen, req) = match action {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key);
                (generation, request_id)
            }
            other => panic!("expected Decode, got {other:?}"),
        };
        engine.on_decode(gen, req, &ctx, &key, Ok(image()));
        engine.set_target(8);
        for slide in 100..170 {
            let other = PreviewKey::new(&sha('q'), slide, THUMB_SIZE, PREVIEW_CACHE_VERSION);
            engine.insert_texture(&ctx, other, image());
        }
        assert!(engine.texture(&key).is_none());
        let large_current = engine.key_for(1, LARGE_SIZE).unwrap();
        let large_next = engine.key_for(2, LARGE_SIZE).unwrap();
        engine.insert_texture(&ctx, large_current.clone(), image());
        engine.insert_texture(&ctx, large_next.clone(), image());
        engine.states.insert(large_current, PreviewState::Ready);
        engine.states.insert(large_next, PreviewState::Ready);
        engine.set_target(1);
        engine.set_thumbnail_range(1, 1);
        let action = engine.tick().into_iter().next().expect("thumb reload");
        match action {
            PreviewAction::Decode { key: decoded, .. } => assert_eq!(decoded, key),
            other => panic!("expected Decode, got {other:?}"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn symlinked_cache_bucket_is_rejected_when_symlinks_are_available() {
        use std::os::windows::fs::symlink_dir;
        let dir = temp_dir("symlink-cache");
        let outside = temp_dir("symlink-outside");
        std::fs::create_dir_all(&outside).unwrap();
        let cache = PreviewCache::open(&dir).unwrap();
        let bucket = cache.root().join(CACHE_VERSION_DIR).join("aa");
        std::fs::create_dir_all(cache.root().join(CACHE_VERSION_DIR)).unwrap();
        if symlink_dir(&outside, &bucket).is_err() {
            return; // Windows без прав на symlink — сценарий не применим.
        }
        let key = PreviewKey::new(&sha('a'), 1, THUMB_SIZE, PREVIEW_CACHE_VERSION);
        assert!(cache.prepare_path(&key).is_err(), "symlink bucket must be rejected");
        assert!(outside.exists(), "outside directory untouched");
    }

    #[test]
    fn clear_cache_during_decode_is_deferred_and_safe() {
        let mut engine = test_engine("clear-during-decode");
        let ctx = Context::default();
        open(&mut engine, &sha('a'), 10);
        let key = engine.current_key().unwrap();
        let path = engine.cache().prepare_path(&key).unwrap();
        write_jpeg(&path);
        let (gen, req) = match engine.tick().into_iter().next().unwrap() {
            PreviewAction::Decode { generation, request_id, .. } => (generation, request_id),
            other => panic!("expected Decode, got {other:?}"),
        };
        engine.clear_cache().unwrap();
        assert!(engine.cache_clear_pending());
        assert!(path.exists(), "file must survive while decode is in flight");
        engine.on_decode(gen, req, &ctx, &key, Ok(image()));
        assert!(!engine.cache_clear_pending());
        assert_eq!(engine.stats().cache.files, 0);
        assert_ne!(engine.state(&key), PreviewState::Ready);
    }

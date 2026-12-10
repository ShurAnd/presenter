use super::*;
    use crate::test_support::temp_dir;
    use eframe::egui::ColorImage;

    fn test_engine(tag: &str) -> PreviewEngine {
        let cache = PreviewCache::open_with_limits(temp_dir(tag), 8 * 1024 * 1024, 200).unwrap();
        PreviewEngine::new(cache)
    }

    fn sha(ch: char) -> String {
        ch.to_string().repeat(64)
    }

    fn image() -> ColorImage {
        ColorImage::from_rgba_unmultiplied([4, 4], &[200u8; 4 * 4 * 4])
    }

    fn write_jpeg(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(8, 8, image::Rgb([210, 20, 20]))
            .save(path)
            .unwrap();
    }

    fn write_png(path: &Path, width: u32, height: u32) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(width, height, image::Rgb([20, 90, 210]))
            .save(path)
            .unwrap();
    }

    /// Выбрать материал и подтверждённо заменить/открыть документ.
    fn open(engine: &mut PreviewEngine, sha: &str, total: usize) -> u64 {
        engine.select_material(sha, "deck.pptx", "deck.pptx");
        for _ in 0..8 {
            let action = engine.tick().into_iter().next().expect("Open action");
            match action {
                PreviewAction::Open { generation, request_id, .. } => {
                    engine.on_open(generation, request_id, Ok((total, 10.0, 5.625)));
                    return generation;
                }
                PreviewAction::Close { generation, request_id } => {
                    engine.on_close(generation, request_id, Ok(()));
                }
                other => panic!("expected Open, got {other:?}"),
            }
        }
        panic!("document did not open");
    }

    fn next_export(engine: &mut PreviewEngine) -> (u64, u64, PreviewKey, PathBuf) {
        match engine.tick().into_iter().next().expect("Export action") {
            PreviewAction::Export {
                generation,
                request_id,
                slide: _,
                width,
                height,
                path,
                ..
            } => {
                assert!(width > 0 && height > 0);
                let key = engine
                    .export_inflight
                    .as_ref()
                    .expect("inflight export")
                    .key
                    .clone();
                (generation, request_id, key, path)
            }
            other => panic!("expected Export, got {other:?}"),
        }
    }

    fn export_and_ready(engine: &mut PreviewEngine, ctx: &Context) -> PreviewKey {
        let (generation, request_id, key, path) = next_export(engine);
        write_jpeg(&path);
        engine.on_export(generation, request_id, Ok(()));
        let action = engine.tick().into_iter().next().expect("Decode action");
        match action {
            PreviewAction::Decode { generation, request_id, key: decoded, .. } => {
                assert_eq!(decoded, key);
                engine.on_decode(generation, request_id, ctx, &decoded, Ok(image()));
                key
            }
            other => panic!("expected Decode, got {other:?}"),
        }
    }

    fn only_raster_requests(engine: &mut PreviewEngine) {
        engine.requests.retain(|key, _| key.is_raster());
        engine
            .states
            .retain(|key, state| key.is_raster() || *state != PreviewState::Queued);
    }

    fn finish_raster_verify(engine: &mut PreviewEngine) -> PreviewKey {
        let action = engine
            .tick()
            .into_iter()
            .next()
            .expect("VerifyRaster action");
        match action {
            PreviewAction::VerifyRaster {
                generation,
                request_id,
                key,
                path,
                expected_size,
                total_slides,
            } => {
                let result = verify_raster_image(
                    &key,
                    &path,
                    expected_size,
                    total_slides,
                    &AtomicBool::new(false),
                );
                engine.on_raster_verified(generation, request_id, &key, result);
                key
            }
            other => panic!("expected VerifyRaster, got {other:?}"),
        }
    }

    fn export_raster_and_ready(engine: &mut PreviewEngine) -> PreviewKey {
        let (generation, request_id, key, path) = next_export(engine);
        assert!(key.is_raster());
        assert_eq!(key.format, PreviewImageFormat::Png);
        let (width, height) = fit_size(key.size, 16.0 / 9.0);
        write_png(&path, width, height);
        engine.on_export(generation, request_id, Ok(()));
        let verified = finish_raster_verify(engine);
        assert_eq!(verified, key);
        key
    }

    fn write_bytes(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn wait_worker_hash(
        rx: &mpsc::Receiver<crate::engines::pdf::render::Out>,
        wanted: u64,
        timeout: Duration,
    ) -> Result<String, String> {
        let until = Instant::now() + timeout;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(crate::engines::pdf::render::Out::PreviewHash { request_id, result, .. }) if request_id == wanted => {
                    return result;
                }
                Ok(crate::engines::pdf::render::Out::PreviewWorkerDown { reason }) => panic!("worker down: {reason}"),
                Ok(_) => continue,
                Err(error) => panic!("timeout waiting for hash {wanted}: {error}"),
            }
        }
    }

    fn wait_worker_snapshot(
        rx: &mpsc::Receiver<crate::engines::pdf::render::Out>,
        wanted: u64,
        timeout: Duration,
    ) -> Result<PreparedSnapshot, String> {
        let until = Instant::now() + timeout;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok(crate::engines::pdf::render::Out::PreviewSnapshot { request_id, result, .. }) if request_id == wanted => {
                    return result;
                }
                Ok(crate::engines::pdf::render::Out::PreviewWorkerDown { reason }) => panic!("worker down: {reason}"),
                Ok(_) => continue,
                Err(error) => panic!("timeout waiting for snapshot {wanted}: {error}"),
            }
        }
    }

    mod cache;
    mod snapshots;
    mod thumbnails;
    mod worker;

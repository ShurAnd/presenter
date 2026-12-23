//! Удалённый показ одного изображения на Agent.
//!
//! Декодирование идёт в отдельном потоке; GUI и сеть не блокируются. На сцену
//! попадает только уменьшенная по лимиту памяти текстура, поэтому большие
//! PNG/JPEG/BMP/WebP не раздувают память без ограничений. Для анимированных
//! GIF/APNG/WebP используется первый кадр: отдельного движка анимаций в 6.3 нет.

use crate::*;

pub(crate) enum ImageEvent {
    Ready,
    Failed(String),
}

pub(crate) struct ImageRuntime {
    rx: Receiver<(u64, Result<egui::ColorImage, String>)>,
    worker: Option<std::thread::JoinHandle<bool>>,
    frame: Option<super::frame::AgentFrame>,
    error: Option<String>,
    size: Option<[usize; 2]>,
}

impl ImageRuntime {
    pub(crate) fn new(gen: u64, path: PathBuf, max_side: u32) -> Result<Self, String> {
        let (tx, rx) = channel();
        let worker = std::thread::Builder::new()
            .name("agent-image".into())
            .spawn(move || {
                let result = background::load_static_file(&path, max_side);
                let _ = tx.send((gen, result));
                true
            })
            .map_err(|error| format!("не удалось запустить загрузку изображения: {error}"))?;
        Ok(Self { rx, worker: Some(worker), frame: None, error: None, size: None })
    }

    #[cfg(test)]
    fn new_with_decode_gate(gen: u64, path: PathBuf, max_side: u32, gate: Receiver<()>) -> Result<Self, String> {
        let (tx, rx) = channel();
        let worker = std::thread::Builder::new()
            .name("agent-image-gated-test".into())
            .spawn(move || {
                let result = gate.recv_timeout(Duration::from_secs(2))
                    .map_err(|error| format!("decode gate: {error}"))
                    .and_then(|()| background::load_static_file(&path, max_side));
                let _ = tx.send((gen, result));
                true
            })
            .map_err(|error| format!("не удалось запустить загрузку изображения: {error}"))?;
        Ok(Self { rx, worker: Some(worker), frame: None, error: None, size: None })
    }

    pub(crate) fn poll(&mut self, gen: u64) -> Vec<ImageEvent> {
        let mut events = Vec::new();
        while let Ok((id, result)) = self.rx.try_recv() {
            if id != gen {
                continue;
            }
            match result {
                Ok(image) => {
                    self.size = Some(image.size);
                    self.frame = Some(super::frame::AgentFrame::from_color(image));
                    self.error = None;
                    events.push(ImageEvent::Ready);
                }
                Err(error) => {
                    self.error = Some(error.clone());
                    events.push(ImageEvent::Failed(error));
                }
            }
        }
        events
    }

    pub(crate) fn frame(&self) -> Option<&super::frame::AgentFrame> {
        self.frame.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn size(&self) -> Option<[usize; 2]> {
        self.size
    }

    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn stop_async(&mut self) -> Option<Receiver<()>> {
        let worker = self.worker.take()?;
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new()
            .name("agent-image-release".into())
            .spawn(move || {
                if matches!(worker.join(), Ok(true)) {
                    let _ = tx.send(());
                }
            });
        Some(rx)
    }
}

impl Drop for ImageRuntime {
    fn drop(&mut self) {
        let _ = self.stop_async();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/3.0/image_1920x1080.png")
    }

    #[test]
    fn image_decodes_async_and_reports_actual_size() {
        let mut runtime = ImageRuntime::new(7, png(), 4096).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ready = false;
        while Instant::now() < deadline && !ready {
            for event in runtime.poll(7) {
                if matches!(event, ImageEvent::Ready) {
                    ready = true;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ready, "изображение не декодировано");
        assert!(runtime.frame().is_some());
        assert_eq!(runtime.size(), Some([1920, 1080]));
        assert_eq!(runtime.error(), None);
        runtime.stop_async().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn oversized_image_is_rejected_by_decode_limit() {
        let path = std::env::temp_dir().join(format!("presentator_large_image_{}.png", crate::network::net::unique_prefix()));
        image::RgbImage::from_pixel(9000, 1, image::Rgb([10, 20, 30])).save(&path).unwrap();
        let error = background::load_static_file(&path, 8192).unwrap_err();
        assert!(!error.is_empty(), "превышение лимита должно быть ошибкой");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn delayed_image_decode_is_pending_until_gate_and_releases_worker() {
        let (gate_tx, gate_rx) = channel();
        let mut runtime = ImageRuntime::new_with_decode_gate(12, png(), 4096, gate_rx).unwrap();
        assert!(runtime.poll(12).is_empty());
        assert!(runtime.frame().is_none());
        gate_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut ready = false;
        while Instant::now() < deadline && !ready {
            ready = runtime.poll(12).iter().any(|event| matches!(event, ImageEvent::Ready));
            if !ready {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(ready);
        assert_eq!(runtime.size(), Some([1920, 1080]));
        runtime.stop_async().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn stale_generation_and_corrupt_image_are_reported_without_hanging() {
        let mut runtime = ImageRuntime::new(8, png(), 4096).unwrap();
        // Дожидаемся фактического завершения worker, а не полного тайм-аута:
        // после этого готовый результат уже лежит в канале и должен быть
        // отброшен только из-за чужого поколения.
        let done = runtime.stop_async().expect("image worker release");
        done.recv_timeout(Duration::from_secs(5)).expect("image worker did not finish");
        assert!(runtime.poll(999).is_empty(), "результат чужого поколения не должен приниматься");
        assert!(runtime.frame().is_none(), "чужое поколение не должно создать текстуру");
        let path = std::env::temp_dir().join(format!("presentator_bad_image_{}.png", crate::network::net::unique_prefix()));
        std::fs::write(&path, b"not an image").unwrap();
        let mut broken = ImageRuntime::new(9, path.clone(), 4096).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut failed = false;
        while Instant::now() < deadline && !failed {
            for event in broken.poll(9) {
                if let ImageEvent::Failed(error) = event {
                    assert!(!error.is_empty());
                    failed = true;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(failed, "повреждённое изображение не выдано как ошибка");
        broken.stop_async().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
        let _ = std::fs::remove_file(path);
    }
}

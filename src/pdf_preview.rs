use super::*;
use crate::preview::PreviewKey;
use render::{Out, PageKey, Renderer, FULL_VIEW};

pub(crate) enum PdfPreviewEvent {
    Opened { generation: u64, request_id: u64, result: Result<(usize, f64, f64), String> },
    Rendered { generation: u64, request_id: u64, key: PreviewKey, result: Result<egui::ColorImage, String> },
    Closed { generation: u64, request_id: u64, result: Result<(), String> },
}

enum Command {
    Open { request_id: u64, path: PathBuf },
    Render { request_id: u64, path: PathBuf, page: usize, width: u32, height: u32 },
    Close { generation: u64, request_id: u64 },
    Stop,
}

pub(crate) struct PdfPreview {
    tx: Sender<Command>,
    rx: Receiver<Out>,
    worker: Option<std::thread::JoinHandle<bool>>,
    opens: HashMap<u64, u64>,
    renders: HashMap<u64, (u64, PreviewKey)>,
    generations: HashSet<u64>,
}

impl PdfPreview {
    pub(crate) fn new(preferred: &str) -> Self {
        let (tx, command_rx) = channel();
        let (out_tx, rx) = channel();
        let preferred = preferred.to_string();
        let worker = std::thread::Builder::new().name("pdf-preview".into()).spawn(move || {
            let mut renderer: Option<Renderer> = None;
            let mut clean = true;
            let mut uncertain = false;
            while let Ok(command) = command_rx.recv() {
                match command {
                    Command::Open { request_id, path } => {
                        if uncertain {
                            let _ = out_tx.send(Out::Prepared {
                                id: request_id,
                                result: Err("прежний PDF renderer не подтвердил освобождение".into()),
                                linked: Vec::new(),
                            });
                            continue;
                        }
                        if let Some(mut old) = renderer.take() {
                            if let Some(done) = old.stop_async() {
                                clean &= done.recv().is_ok();
                            }
                        }
                        let created = Renderer::new(out_tx.clone(), || {}, &preferred);
                        created.prepare(request_id, path, out_tx.clone(), || {});
                        renderer = Some(created);
                    }
                    Command::Render { request_id, path, page, width, height } => {
                        if let Some(renderer) = &renderer {
                            renderer.want(&path, vec![PageKey {
                                id: request_id,
                                page,
                                w: width,
                                h: height,
                                thumb: false,
                                view: FULL_VIEW,
                            }]);
                        } else {
                            let _ = out_tx.send(Out::PageErr {
                                key: PageKey {
                                    id: request_id,
                                    page,
                                    w: width,
                                    h: height,
                                    thumb: false,
                                    view: FULL_VIEW,
                                },
                                msg: "PDF-документ предпросмотра не открыт".into(),
                            });
                        }
                    }
                    Command::Close { generation, request_id } => {
                        let result = if uncertain {
                            Err("завершение прежнего PDF renderer не подтверждено".to_string())
                        } else if let Some(mut old) = renderer.take() {
                            match old.stop_async() {
                                Some(done) => done.recv().map_err(|_| "завершение PDF renderer не подтверждено".to_string()),
                                None => Ok(()),
                            }
                        } else {
                            Ok(())
                        };
                        uncertain = result.is_err();
                        clean &= result.is_ok();
                        let _ = out_tx.send(Out::PdfPreviewClosed { generation, request_id, result });
                    }
                    Command::Stop => break,
                }
            }
            if let Some(mut old) = renderer.take() {
                if let Some(done) = old.stop_async() {
                    clean &= done.recv().is_ok();
                }
            }
            clean
        }).ok();
        Self { tx, rx, worker, opens: HashMap::new(), renders: HashMap::new(), generations: HashSet::new() }
    }

    pub(crate) fn owns(&self, generation: u64) -> bool {
        self.generations.contains(&generation)
    }

    pub(crate) fn open(&mut self, generation: u64, request_id: u64, path: PathBuf) -> Result<(), String> {
        self.generations.insert(generation);
        self.tx.send(Command::Open { request_id, path })
            .map_err(|_| "PDF worker предпросмотра недоступен".to_string())?;
        self.opens.insert(request_id, generation);
        Ok(())
    }

    pub(crate) fn render(&mut self, generation: u64, request_id: u64, key: PreviewKey, path: PathBuf, page: usize, width: u32, height: u32) -> Result<(), String> {
        self.tx.send(Command::Render { request_id, path, page, width, height })
            .map_err(|_| "PDF worker предпросмотра недоступен".to_string())?;
        self.renders.insert(request_id, (generation, key));
        Ok(())
    }

    pub(crate) fn close(&self, generation: u64, request_id: u64) -> Result<(), String> {
        self.tx.send(Command::Close { generation, request_id })
            .map_err(|_| "PDF worker предпросмотра недоступен".to_string())
    }

    pub(crate) fn poll(&mut self) -> Vec<PdfPreviewEvent> {
        let mut events = Vec::new();
        while let Ok(out) = self.rx.try_recv() {
            match out {
                Out::Prepared { id, result, .. } => {
                    if let Some(generation) = self.opens.remove(&id) {
                        let result = result.map(|(_, pages)| (pages, 16.0, 9.0));
                        events.push(PdfPreviewEvent::Opened { generation, request_id: id, result });
                    }
                }
                Out::Page { key, image } => {
                    if let Some((generation, preview_key)) = self.renders.remove(&key.id) {
                        events.push(PdfPreviewEvent::Rendered {
                            generation,
                            request_id: key.id,
                            key: preview_key,
                            result: Ok(image),
                        });
                    }
                }
                Out::PageErr { key, msg } => {
                    if let Some((generation, preview_key)) = self.renders.remove(&key.id) {
                        events.push(PdfPreviewEvent::Rendered {
                            generation,
                            request_id: key.id,
                            key: preview_key,
                            result: Err(msg),
                        });
                    }
                }
                Out::PdfPreviewClosed { generation, request_id, result } => {
                    if result.is_ok() {
                        self.generations.remove(&generation);
                    }
                    events.push(PdfPreviewEvent::Closed { generation, request_id, result });
                }
                _ => {}
            }
        }
        events
    }

    pub(crate) fn stop_async(&mut self) -> Option<Receiver<()>> {
        let _ = self.tx.send(Command::Stop);
        let worker = self.worker.take()?;
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("pdf-preview-shutdown".into()).spawn(move || {
            if matches!(worker.join(), Ok(true)) {
                let _ = tx.send(());
            }
        });
        Some(rx)
    }
}

impl Drop for PdfPreview {
    fn drop(&mut self) {
        let _ = self.stop_async();
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::{PreviewSize, PREVIEW_CACHE_VERSION};

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/3.0/pdf_10_slides.pdf")
    }

    fn key(page: u32) -> PreviewKey {
        PreviewKey::new(&"a".repeat(64), page, PreviewSize::new(640, 480), PREVIEW_CACHE_VERSION)
    }

    #[test]
    fn pdf_preview_opens_renders_and_confirms_close_without_powerpoint() {
        let mut preview = PdfPreview::new("hayro");
        preview.open(3, 11, fixture()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut opened = false;
        while Instant::now() < deadline && !opened {
            for event in preview.poll() {
                if let PdfPreviewEvent::Opened { generation: 3, request_id: 11, result } = event {
                    assert_eq!(result.unwrap().0, 10);
                    opened = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(opened, "PDF preview did not open");
        preview.render(3, 12, key(1), fixture(), 0, 640, 480).unwrap();
        let mut rendered = false;
        while Instant::now() < deadline && !rendered {
            for event in preview.poll() {
                if let PdfPreviewEvent::Rendered { generation: 3, request_id: 12, key, result } = event {
                    assert_eq!(key.slide, 1);
                    assert!(!result.unwrap().pixels.is_empty());
                    rendered = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(rendered, "PDF preview page was not rendered");
        preview.close(3, 13).unwrap();
        let mut closed = false;
        while Instant::now() < deadline && !closed {
            for event in preview.poll() {
                if let PdfPreviewEvent::Closed { generation: 3, request_id: 13, result } = event {
                    result.unwrap();
                    closed = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(closed, "PDF preview close was not confirmed");
        preview.stop_async().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn local_renderer_and_operator_pdf_preview_have_independent_queues() {
        let (tx, rx) = channel();
        let mut local = Renderer::new(tx, || {}, "hayro");
        let local_key = PageKey { id: 99, page: 2, w: 640, h: 480, thumb: false, view: FULL_VIEW };
        local.want(&fixture(), vec![local_key]);
        let mut preview = PdfPreview::new("hayro");
        preview.open(4, 21, fixture()).unwrap();
        preview.render(4, 22, key(1), fixture(), 0, 640, 480).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut local_done = false;
        let mut preview_done = false;
        while Instant::now() < deadline && (!local_done || !preview_done) {
            while let Ok(out) = rx.try_recv() {
                if matches!(out, Out::Page { key, .. } if key == local_key) {
                    local_done = true;
                }
            }
            for event in preview.poll() {
                if let PdfPreviewEvent::Rendered { request_id: 22, result, .. } = event {
                    result.unwrap();
                    preview_done = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(local_done, "операторский предпросмотр отменил локальный рендер");
        assert!(preview_done, "локальный показ перехватил предпросмотр");
        preview.close(4, 23).unwrap();
        if let Some(done) = preview.stop_async() {
            done.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        if let Some(done) = local.stop_async() {
            done.recv_timeout(Duration::from_secs(10)).unwrap();
        }
    }
}

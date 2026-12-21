use crate::*;
use render::{Out, PageKey, Renderer, FULL_VIEW};
use std::sync::mpsc::SyncSender;
use std::sync::Mutex;

const PDF_PREFETCH_AHEAD: usize = 2;
/// Ограничения памяти одного PDF runtime. Текущая и последняя показанная
/// страницы сохраняются отдельно, поэтому вытеснение не оставляет сцену пустой.
const PDF_TEXTURE_LIMIT: usize = 8;
const PDF_TEXTURE_BYTES_LIMIT: u64 = 64 * 1024 * 1024;
const PDF_FAILED_LIMIT: usize = 24;
const PDF_WAKE_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PdfPosition {
    desired: u32,
    total: Option<u32>,
    shown: Option<u32>,
}

impl PdfPosition {
    pub(crate) fn request(&mut self, page: u32) -> Result<(), String> {
        if page == 0 || self.total.is_some_and(|total| page > total) {
            return Err("номер страницы вне допустимого диапазона".into());
        }
        self.desired = page;
        Ok(())
    }

    pub(crate) fn set_total(&mut self, total: usize) -> Result<u32, String> {
        let total = u32::try_from(total).ok().filter(|total| *total > 0)
            .ok_or_else(|| "в PDF нет страниц".to_string())?;
        self.total = Some(total);
        if self.desired > total {
            return Err("запрошенная страница вне допустимого диапазона".into());
        }
        Ok(total)
    }

    pub(crate) fn confirm_presented(&mut self, page: usize) -> Option<u32> {
        let page = u32::try_from(page).ok()?.checked_add(1)?;
        if page != self.desired || self.total.is_some_and(|total| page > total) || self.shown == Some(page) {
            return None;
        }
        self.shown = Some(page);
        Some(page)
    }

    pub(crate) fn desired(self) -> u32 { self.desired }
    pub(crate) fn shown(self) -> Option<u32> { self.shown }
    pub(crate) fn total(self) -> Option<u32> { self.total }
}

pub(crate) enum PdfEvent {
    PageCount(usize),
    Failed { page: Option<usize>, error: String },
}

struct PdfTexture {
    frame: crate::engines::image::frame::AgentFrame,
    bytes: u64,
}

pub(crate) struct PdfRuntime {
    /// Будит worker после изменения желаемого набора. Ёмкость 1: новые
    /// изменения перезаписывают слот, а не растят очередь.
    wake: SyncSender<()>,
    wanted: Arc<Mutex<Option<Vec<PageKey>>>>,
    last_want: Option<Vec<PageKey>>,
    stop: Arc<AtomicBool>,
    rx: Receiver<Out>,
    worker: Option<std::thread::JoinHandle<bool>>,
    pub(crate) position: PdfPosition,
    textures: HashMap<PageKey, PdfTexture>,
    failed: HashSet<PageKey>,
    shown_texture: Option<crate::engines::image::frame::AgentFrame>,
    page_px: (u32, u32),
}

impl PdfRuntime {
    pub(crate) fn new(gen: u64, path: PathBuf) -> Result<Self, String> {
        let engine = crate::load_main_config().pdf_engine;
        Self::with_engine(gen, path, &engine)
    }

    fn with_engine(gen: u64, path: PathBuf, preferred: &str) -> Result<Self, String> {
        let preferred = preferred.to_string();
        let (wake, wake_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let wanted = Arc::new(Mutex::new(None::<Vec<PageKey>>));
        let stop = Arc::new(AtomicBool::new(false));
        let (out_tx, rx) = channel();
        let worker_path = path.clone();
        let worker_wanted = wanted.clone();
        let worker_stop = stop.clone();
        let worker = std::thread::Builder::new()
            .name("agent-pdf".into())
            .spawn(move || {
                let mut renderer = Renderer::new(out_tx.clone(), || {}, &preferred);
                renderer.prepare(gen, worker_path.clone(), out_tx.clone(), || {});
                loop {
                    if worker_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    match wake_rx.recv_timeout(PDF_WAKE_INTERVAL) {
                        Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            if worker_stop.load(Ordering::SeqCst) {
                                break;
                            }
                            let keys = worker_wanted
                                .lock()
                                .unwrap_or_else(|error| error.into_inner())
                                .take();
                            if let Some(keys) = keys {
                                renderer.want(&worker_path, keys);
                            }
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                let released = renderer.stop_async().is_none_or(|done| done.recv().is_ok());
                drop(renderer);
                released
            })
            .map_err(|error| format!("не удалось запустить PDF worker: {error}"))?;
        let mut position = PdfPosition::default();
        let _ = position.request(1);
        Ok(Self {
            wake,
            wanted,
            last_want: None,
            stop,
            rx,
            worker: Some(worker),
            position,
            textures: HashMap::new(),
            failed: HashSet::new(),
            shown_texture: None,
            page_px: (0, 0),
        })
    }

    pub(crate) fn request(&mut self, page: u32) -> Result<(), String> {
        self.position.request(page)
    }

    pub(crate) fn poll(&mut self, gen: u64) -> Vec<PdfEvent> {
        let mut events = Vec::new();
        while let Ok(out) = self.rx.try_recv() {
            match out {
                Out::Prepared { id, result, .. } if id == gen => match result {
                    Ok((_, pages)) => events.push(PdfEvent::PageCount(pages)),
                    Err(error) => events.push(PdfEvent::Failed { page: None, error }),
                },
                Out::Page { key, image } if key.id == gen => {
                    self.failed.remove(&key);
                    let bytes = (image.size[0] as u64)
                        .saturating_mul(image.size[1] as u64)
                        .saturating_mul(4);
                    let frame = crate::engines::image::frame::AgentFrame::from_color(image);
                    self.textures.insert(key, PdfTexture { frame, bytes });
                    self.trim();
                }
                Out::PageErr { key, msg } if key.id == gen => {
                    self.failed.insert(key);
                    self.trim();
                    events.push(PdfEvent::Failed { page: Some(key.page), error: msg });
                }
                _ => {}
            }
        }
        events
    }

    fn trim(&mut self) {
        let desired = self.position.desired().saturating_sub(1) as usize;
        // Показанная страница больше не защищается целиком: её фактический
        // кадр хранится отдельно в `shown_texture`, поэтому старые варианты
        // размера не должны обходить лимит памяти.
        self.textures.retain(|key, _| key.page.abs_diff(desired) <= PDF_PREFETCH_AHEAD + 1);
        let current_key = self
            .textures
            .keys()
            .find(|key| key.page == desired && (key.w, key.h) == self.page_px)
            .cloned();
        let mut bytes = self.textures.values().map(|entry| entry.bytes).sum::<u64>();
        while self.textures.len() > PDF_TEXTURE_LIMIT || bytes > PDF_TEXTURE_BYTES_LIMIT {
            let Some(victim) = self
                .textures
                .keys()
                .filter(|key| Some(*key) != current_key.as_ref())
                .max_by_key(|key| (key.page.abs_diff(desired), key.page))
                .cloned()
            else {
                break;
            };
            if let Some(entry) = self.textures.remove(&victim) {
                bytes = bytes.saturating_sub(entry.bytes);
            }
        }
        if self.failed.len() > PDF_FAILED_LIMIT {
            self.failed.retain(|key| key.page.abs_diff(desired) <= PDF_PREFETCH_AHEAD + 1);
        }
        if self.failed.len() > PDF_FAILED_LIMIT {
            self.failed.clear();
        }
    }

    pub(crate) fn want(&mut self, width: u32, height: u32, gen: u64) {
        if width == 0 || height == 0 {
            return;
        }
        self.page_px = (width, height);
        let current = self.position.desired().saturating_sub(1) as usize;
        self.failed.retain(|key| key.page.abs_diff(current) <= PDF_PREFETCH_AHEAD + 2);
        let total = self.position.total().map(|total| total as usize);
        let key = PageKey {
            id: gen,
            page: current,
            w: self.page_px.0,
            h: self.page_px.1,
            thumb: false,
            view: FULL_VIEW,
        };
        let mut keys = vec![key];
        if let Some(total) = total {
            for page in current + 1..=current.saturating_add(PDF_PREFETCH_AHEAD).min(total - 1) {
                keys.push(PageKey { page, ..key });
            }
            if let Some(page) = current.checked_sub(1) {
                keys.push(PageKey { page, ..key });
            }
        }
        keys.retain(|key| !self.textures.contains_key(key) && !self.failed.contains(key));
        if self.last_want.as_ref() == Some(&keys) {
            return;
        }
        self.last_want = Some(keys.clone());
        *self.wanted.lock().unwrap_or_else(|error| error.into_inner()) = Some(keys);
        let _ = self.wake.try_send(());
    }

    pub(crate) fn requested_size(&self) -> (u32, u32) {
        self.page_px
    }

    pub(crate) fn frame(&self, gen: u64) -> Option<(usize, crate::engines::image::frame::AgentFrame, bool)> {
        let desired = self.position.desired().saturating_sub(1) as usize;
        let key = PageKey {
            id: gen,
            page: desired,
            w: self.page_px.0,
            h: self.page_px.1,
            thumb: false,
            view: FULL_VIEW,
        };
        if let Some(entry) = self.textures.get(&key) {
            return Some((desired, entry.frame.clone(), true));
        }
        self.position.shown().and_then(|page| {
            self.shown_texture.clone().map(|frame| (page.saturating_sub(1) as usize, frame, false))
        })
    }

    pub(crate) fn confirm_presented(&mut self, page: usize, frame: crate::engines::image::frame::AgentFrame) -> Option<u32> {
        let confirmed = self.position.confirm_presented(page)?;
        self.shown_texture = Some(frame);
        Some(confirmed)
    }

    pub(crate) fn stop_async(&mut self) -> Option<Receiver<()>> {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.wake.try_send(());
        let worker = self.worker.take()?;
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new()
            .name("agent-pdf-release".into())
            .spawn(move || {
                if matches!(worker.join(), Ok(true)) {
                    let _ = tx.send(());
                }
            });
        Some(rx)
    }

    #[cfg(test)]
    fn cache_stats(&self) -> (usize, u64, usize) {
        (
            self.textures.len(),
            self.textures.values().map(|entry| entry.bytes).sum(),
            self.failed.len(),
        )
    }
}

impl Drop for PdfRuntime {
    fn drop(&mut self) {
        let _ = self.stop_async();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_frame(
        _name: impl Into<String>,
        image: egui::ColorImage,
        _options: egui::TextureOptions,
    ) -> crate::engines::image::frame::AgentFrame {
        crate::engines::image::frame::AgentFrame::from_color(image)
    }

    #[test]
    fn position_is_unknown_until_the_requested_page_is_presented() {
        let mut position = PdfPosition::default();
        position.request(1).unwrap();
        assert_eq!(position.shown(), None);
        assert_eq!(position.confirm_presented(0), Some(1));
        assert_eq!(position.shown(), Some(1));
        assert_eq!(position.confirm_presented(0), None, "повторный кадр не создаёт новое состояние");
    }

    #[test]
    fn latest_page_wins_and_stale_render_cannot_move_position_back() {
        let mut position = PdfPosition::default();
        position.set_total(100).unwrap();
        position.request(1).unwrap();
        position.confirm_presented(0);
        position.request(50).unwrap();
        position.request(51).unwrap();
        assert_eq!(position.confirm_presented(49), None);
        assert_eq!(position.shown(), Some(1));
        assert_eq!(position.confirm_presented(50), Some(51));
        position.request(52).unwrap();
        assert_eq!(position.confirm_presented(50), None);
        assert_eq!(position.shown(), Some(51));
    }

    #[test]
    fn navigation_rejects_zero_and_pages_beyond_actual_total() {
        let mut position = PdfPosition::default();
        position.set_total(3).unwrap();
        assert_eq!(position.total(), Some(3));
        assert!(position.request(0).is_err());
        assert!(position.request(4).is_err());
        position.request(3).unwrap();
        assert_eq!(position.confirm_presented(2), Some(3));
        assert_eq!(position.confirm_presented(3), None);
        assert!(PdfPosition::default().set_total(0).is_err());
    }

    #[test]
    fn repeated_want_is_coalesced_and_latest_page_replaces_previous_set() {
        let mut runtime = PdfRuntime::with_engine(12, fixture(), "hayro").unwrap();
        runtime.position.set_total(100).unwrap();
        runtime.position.request(1).unwrap();
        runtime.want(640, 480, 12);
        let first = runtime.last_want.clone().expect("first desired set");
        runtime.want(640, 480, 12);
        assert_eq!(runtime.last_want.as_ref(), Some(&first), "повторный кадр не должен ставить новую команду");
        runtime.position.request(2).unwrap();
        runtime.want(640, 480, 12);
        let second = runtime.last_want.clone().expect("updated desired set");
        assert_ne!(first, second);
        assert!(second.iter().any(|key| key.page == 1), "текущая страница должна иметь приоритет");
        runtime.stop_async().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn texture_cache_is_bounded_by_count_and_bytes_without_dropping_desired_page() {
        let ctx = egui::Context::default();
        let mut runtime = PdfRuntime::with_engine(13, fixture(), "hayro").unwrap();
        runtime.position.set_total(100).unwrap();
        runtime.position.request(10).unwrap();
        for page in 0..20usize {
            let (w, h) = (512usize, 512usize);
            let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &vec![0u8; w * h * 4]);
            let key = PageKey {
                id: 13,
                page,
                w: w as u32,
                h: h as u32,
                thumb: false,
                view: FULL_VIEW,
            };
            let texture = test_frame(format!("bounded-{page}"), image, egui::TextureOptions::LINEAR);
            runtime.textures.insert(key, PdfTexture { frame: texture, bytes: (2048 * 2048 * 4) as u64 });
        }
        for page in 0..100usize {
            runtime.failed.insert(PageKey {
                id: 13, page, w: 1, h: 1, thumb: false, view: FULL_VIEW,
            });
        }
        runtime.trim();
        let (count, bytes, failed) = runtime.cache_stats();
        assert!(count <= PDF_TEXTURE_LIMIT, "texture count {count}");
        assert!(bytes <= PDF_TEXTURE_BYTES_LIMIT, "texture bytes {bytes}");
        assert!(failed <= PDF_FAILED_LIMIT, "failed keys {failed}");
        assert!(runtime.textures.keys().any(|key| key.page == 9), "текущая страница вытеснена");
        runtime.stop_async().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn trim_does_not_protect_all_resized_variants_of_the_shown_page() {
        let ctx = egui::Context::default();
        let mut runtime = PdfRuntime::with_engine(14, fixture(), "hayro").unwrap();
        runtime.position.set_total(10).unwrap();
        runtime.position.request(2).unwrap();
        runtime.page_px = (640, 480);
        let mut displayed = None;
        for index in 0..16u32 {
            let key = PageKey {
                id: 14,
                page: 1,
                w: 640 + index,
                h: 480 + index,
                thumb: false,
                view: FULL_VIEW,
            };
            let image = egui::ColorImage::from_rgba_unmultiplied([2, 2], &[0u8; 16]);
            let texture = test_frame(format!("resized-{index}"), image, egui::TextureOptions::LINEAR);
            if index == 0 {
                displayed = Some(texture.clone());
            }
            runtime.textures.insert(key, PdfTexture { frame: texture, bytes: 8 * 1024 * 1024 });
        }
        runtime.confirm_presented(1, displayed.unwrap());
        runtime.trim();
        let (count, bytes, _) = runtime.cache_stats();
        assert!(count <= PDF_TEXTURE_LIMIT, "варианты одной страницы обошли лимит: {count}");
        assert!(bytes <= PDF_TEXTURE_BYTES_LIMIT, "варианты одной страницы обошли лимит байт: {bytes}");
        assert!(runtime.shown_texture.is_some(), "последний показанный кадр потерян");
        assert!(runtime.textures.keys().any(|key| (key.page, key.w, key.h) == (1, 640, 480)),
            "текущий вариант показанной страницы вытеснен");
        runtime.stop_async().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn g24_stale_size_and_generation_after_resize_cannot_replace_current_frame() {
        let mut runtime = PdfRuntime::with_engine(21, fixture(), "hayro").unwrap();
        runtime.position.set_total(3).unwrap();
        runtime.want(960, 478, 21);
        let make_frame = |width| {
            let image = egui::ColorImage::from_rgba_unmultiplied([width, 478], &vec![255; width * 478 * 4]);
            crate::engines::image::frame::AgentFrame::from_color(image)
        };
        for (id, width, height) in [(20, 960, 478), (21, 16, 16), (21, 960, 478)] {
            let key = PageKey { id, page: 0, w: width, h: height, thumb: false, view: FULL_VIEW };
            runtime.textures.insert(key, PdfTexture {
                frame: make_frame(width as usize),
                bytes: (width * height * 4) as u64,
            });
        }
        assert_eq!(runtime.frame(21).map(|(_, frame, current)| (frame.size, current)), Some(([960, 478], true)));
        runtime.want(1920, 980, 21);
        assert!(runtime.frame(21).is_none(), "старый размер не должен выдаваться за актуальный кадр");
        assert!(runtime.frame(20).is_none(), "старая generation не должна выдаваться за актуальный кадр");
        assert!(runtime.last_want.as_ref().is_some_and(|keys| keys.iter().all(|key| key.id == 21 && key.w == 1920 && key.h == 980)));
        runtime.stop_async().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
    }

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/3.0/pdf_10_slides.pdf")
    }

    fn wait_page(runtime: &mut PdfRuntime, ctx: &egui::Context, gen: u64, page: u32) -> crate::engines::image::frame::AgentFrame {
        let _ = ctx;
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            runtime.want(640, 480, gen);
            for event in runtime.poll(gen) {
                match event {
                    PdfEvent::PageCount(pages) => {
                        assert_eq!(pages, 10);
                        runtime.position.set_total(pages).unwrap();
                    }
                    PdfEvent::Failed { error, .. } => panic!("PDF render failed: {error}"),
                }
            }
            if let Some((rendered, texture, true)) = runtime.frame(gen) {
                if rendered == page as usize - 1 && runtime.position.total().is_some() {
                    return texture;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("PDF page {page} was not rendered");
    }

    #[test]
    fn runtime_opens_pdf_renders_actual_pages_without_powerpoint_and_confirms_release() {
        for engine in ["hayro", "pdfium"] {
            let ctx = egui::Context::default();
            let mut runtime = PdfRuntime::with_engine(7, fixture(), engine).unwrap();
            assert_eq!(runtime.position.shown(), None);
            let first = wait_page(&mut runtime, &ctx, 7, 1);
            assert_eq!(runtime.position.total(), Some(10));
            assert_eq!(runtime.confirm_presented(0, first), Some(1));
            runtime.request(10).unwrap();
            let last = wait_page(&mut runtime, &ctx, 7, 10);
            assert_eq!(runtime.confirm_presented(0, last.clone()), None, "старая страница не подтверждает новую цель");
            assert_eq!(runtime.confirm_presented(9, last), Some(10));
            let done = runtime.stop_async().expect("PDF worker release");
            done.recv_timeout(Duration::from_secs(15)).expect("PDF document and workers were not released");
        }
    }

    #[test]
    fn corrupt_pdf_is_an_error_and_release_is_still_confirmed() {
        let path = std::env::temp_dir().join(format!("presentator_bad_{}.pdf", crate::network::net::unique_prefix()));
        std::fs::write(&path, b"%PDF broken").unwrap();
        let ctx = egui::Context::default();
        let mut runtime = PdfRuntime::with_engine(8, path.clone(), "hayro").unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut failed = false;
        while Instant::now() < deadline && !failed {
            for event in runtime.poll(8) {
                if let PdfEvent::Failed { page: None, .. } = event {
                    failed = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(failed, "повреждённый PDF не выдан как готовый");
        let done = runtime.stop_async().unwrap();
        done.recv_timeout(Duration::from_secs(10)).unwrap();
        let _ = std::fs::remove_file(path);
    }
}

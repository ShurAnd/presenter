use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use pdfium_render::prelude::{PdfDocument, PdfPoints, Pdfium, PdfRenderConfig};
use presentator_engine_api::{AlphaRepresentation, ImageBuffer, PixelFormat};

/// Исполнитель PDF (сохранён в локальной конфигурации сервера показа).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PdfEngine {
    #[default]
    Pdfium,
    Hayro,
}

impl PdfEngine {
    pub fn from_config(value: &str) -> Self {
        if value.eq_ignore_ascii_case("hayro") { Self::Hayro } else { Self::Pdfium }
    }
    pub fn as_str(self) -> &'static str {
        match self { Self::Pdfium => "pdfium", Self::Hayro => "hayro" }
    }
    pub fn label(self) -> &'static str {
        match self { Self::Pdfium => "PDFium", Self::Hayro => "Hayro" }
    }
}


#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PageKey {
    pub id: u64,
    pub page: usize,
    pub w: u32,
    pub h: u32,
    /// Миниатюра для превью у оператора (готовится и в JPEG — для клиентов).
    pub thumb: bool,
    /// Какая часть страницы: (лево, верх, право, низ) в десятитысячных долях; `FULL_VIEW` — вся.
    /// При увеличении рендерится только видимый кусок — в разрешении экрана, поэтому чётко.
    pub view: [u16; 4],
}

/// Вся страница.
pub const FULL_VIEW: [u16; 4] = [0, 0, 10000, 10000];

/// Ступени увеличения слайда.
pub const ZOOMS: [f32; 7] = [1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0];

/// Видимая часть страницы при увеличении `zoom` вокруг центра `center` (доли страницы):
/// (лево, верх, право, низ) в долях страницы. `aspect` — ширина страницы к высоте, `screen` — размер
/// экрана. При 100 % — вся страница; центр сдвигается так, чтобы за край страницы не выходить.
pub fn viewport(aspect: f32, screen: (f32, f32), zoom: f32, center: (f32, f32)) -> [f32; 4] {
    let (sw, sh) = (screen.0.max(1.0), screen.1.max(1.0));
    let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { sw / sh };
    // Размер страницы на экране при 100 % (вписана целиком) и при увеличении.
    let (fw, fh) = if aspect > sw / sh { (sw, sw / aspect) } else { (sh * aspect, sh) };
    let (vw, vh) = ((sw / (fw * zoom)).min(1.0), (sh / (fh * zoom)).min(1.0));
    let cx = center.0.clamp(vw / 2.0, 1.0 - vw / 2.0);
    let cy = center.1.clamp(vh / 2.0, 1.0 - vh / 2.0);
    [cx - vw / 2.0, cy - vh / 2.0, cx + vw / 2.0, cy + vh / 2.0]
}

/// Видимая часть — в ключ страницы (десятитысячные доли).
pub fn view_key(v: [f32; 4]) -> [u16; 4] {
    v.map(|x| (x.clamp(0.0, 1.0) * 10000.0).round() as u16)
}

/// Размер миниатюры превью: страница вписывается в эту рамку.
pub const THUMB_W: u32 = 480;
pub const THUMB_H: u32 = 270;


#[derive(Debug)]
pub enum PdfEvent {
    Prepared { id: u64, result: Result<(Option<PathBuf>, usize), String> },
    PdfSize { id: u64, width: f64, height: f64 },
    Page { key: PageKey, image: ImageBuffer },
    PageErr { key: PageKey, msg: String },
    Thumb { id: u64, page: usize, image: ImageBuffer, jpg: Vec<u8> },
    ThumbErr { id: u64, page: usize },
}

pub type PdfEventSink = Arc<dyn Fn(PdfEvent) + Send + Sync>;

pub fn inspect_pdf(path: &Path) -> Result<(usize, Option<(f64, f64)>), String> {
    let pdf = load_pdf(path)?;
    let pages = pdf.pages();
    let count = pages.len();
    if count == 0 {
        return Err("в файле нет страниц".into());
    }
    let size = pages.get(0).map(|page| page.render_dimensions()).and_then(|(w, h)| {
        (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w as f64, h as f64))
    });
    Ok((count, size))
}

pub fn load_pdf(path: &Path) -> Result<Pdf, String> {
    let data = std::fs::read(path).map_err(|e| format!("не удалось прочитать файл: {e}"))?;
    Pdf::new(data).map_err(|e| format!("не удалось открыть PDF: {e:?}"))
}
/// Миниатюра (вписана в THUMB_W×THUMB_H) и она же в JPEG.
pub fn thumb_of(image: &ImageBuffer) -> Option<(ImageBuffer, Vec<u8>)> {
    let rgba = straight_rgba(image).ok()?;
    let (w, h) = (rgba.width(), rgba.height());
    let k = (THUMB_W as f32 / w as f32).min(THUMB_H as f32 / h as f32).min(1.0);
    let (tw, th) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
    let small = image::imageops::resize(&rgba, tw, th, image::imageops::FilterType::Triangle);
    let thumb = ImageBuffer::rgba_straight(tw, th, small.into_raw()).ok()?;
    let jpg = to_jpeg(&thumb).ok()?;
    Some((thumb, jpg))
}

/// Изображение страницы → JPEG для отправки клиентам.
pub fn to_jpeg(image: &ImageBuffer) -> Result<Vec<u8>, String> {
    let rgba = straight_rgba(image)?;
    let rgb: Vec<u8> = rgba.pixels().flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect();
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 82)
        .encode(&rgb, rgba.width(), rgba.height(), image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

fn straight_rgba(image: &ImageBuffer) -> Result<image::RgbaImage, String> {
    let row_len = image.width() as usize * image.format().bytes_per_pixel();
    let mut rgba = Vec::with_capacity(image.packed_len().map_err(|error| error.to_string())?);
    for row in 0..image.height() as usize {
        let start = row * image.row_stride();
        let pixels = image.data().get(start..start + row_len).ok_or("image row exceeds buffer")?;
        match image.format() {
            PixelFormat::Rgb8 => {
                for rgb in pixels.chunks_exact(3) {
                    rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                }
            }
            PixelFormat::Rgba8 => {
                for pixel in pixels.chunks_exact(4) {
                    match image.alpha() {
                        AlphaRepresentation::Straight => rgba.extend_from_slice(pixel),
                        AlphaRepresentation::Premultiplied => {
                            let alpha = pixel[3];
                            if alpha == 0 {
                                rgba.extend_from_slice(&[0, 0, 0, 0]);
                            } else {
                                for channel in &pixel[..3] {
                                    let value = ((*channel as u16 * 255) + alpha as u16 / 2) / alpha as u16;
                                    rgba.push(value.min(255) as u8);
                                }
                                rgba.push(alpha);
                            }
                        }
                        AlphaRepresentation::None => return Err("RGBA buffer has no alpha representation".into()),
                    }
                }
            }
        }
    }
    image::RgbaImage::from_raw(image.width(), image.height(), rgba)
        .ok_or_else(|| "invalid RGBA buffer".into())
}

/// Рендерит страницу так, чтобы она целиком вписалась в w×h пикселей.
pub fn render_page(pdf: &Pdf, key: PageKey) -> Result<ImageBuffer, String> {
    let pages = pdf.pages();
    let page = pages.get(key.page).ok_or("нет такой страницы")?;
    let (pw, ph) = page.render_dimensions();
    if pw <= 0.0 || ph <= 0.0 {
        return Err("страница нулевого размера".into());
    }
    if key.view != FULL_VIEW {
        return render_region(page, pw, ph, key);
    }
    let scale = (key.w as f32 / pw).min(key.h as f32 / ph).min(65000.0 / pw.max(ph)).max(0.01);
    let settings = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
    let cache = RenderCache::new();
    let pix = hayro::render(page, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &settings);
    ImageBuffer::rgba_premultiplied(pix.width() as u32, pix.height() as u32, pix.data_as_u8_slice().to_vec())
        .map_err(|error| error.to_string())
}

/// Кусок страницы (`key.view`), вписанный в `key.w`×`key.h`: только он и рендерится — в разрешении
/// экрана, поэтому при любом увеличении чётко, а время и память — как у обычной страницы.
fn render_region(page: &hayro::hayro_syntax::page::Page, pw: f32, ph: f32, key: PageKey) -> Result<ImageBuffer, String> {
    use hayro::hayro_interpret::util::TransformExt;
    use hayro::kurbo::Affine;
    use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
    let v = key.view.map(|x| x as f64 / 10000.0);
    let (rx, ry) = (v[0] * pw as f64, v[1] * ph as f64);
    let (rw, rh) = (((v[2] - v[0]) * pw as f64).max(1.0), ((v[3] - v[1]) * ph as f64).max(1.0));
    let s = (key.w as f64 / rw).min(key.h as f64 / rh);
    let (w, h) = ((rw * s).round().clamp(1.0, 16384.0) as u16, (rh * s).round().clamp(1.0, 16384.0) as u16);
    let transform = Affine::translate((-rx * s, -ry * s)) * Affine::scale(s) * page.initial_transform(true).to_kurbo();
    let cache = RenderCache::new();
    let mut ctx = RenderContext::new(w, h);
    hayro::render_into(page, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &mut ctx, transform);
    ctx.flush();
    let mut pix = Pixmap::new(w, h);
    ctx.render_with(&mut pix, &mut Resources::default(), RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() });
    ImageBuffer::rgba_premultiplied(w as u32, h as u32, pix.data_as_u8_slice().to_vec())
        .map_err(|error| error.to_string())
}
/// Подготовка PDFium и рендер идут в одном выделенном потоке. Это важно:
/// глобальное состояние PDFium небезопасно для параллельных вызовов из разных
/// потоков. Для Hayro остаётся прежний пул до четырёх потоков.
pub struct Renderer {
    #[doc(hidden)]
    pub shared: Arc<Shared>,
    pdfium_ready: bool,
    pdfium_error: Option<String>,
    /// Потоки рендера: нужны, чтобы подтвердить фактическое завершение при смене режима.
    workers: Vec<std::thread::JoinHandle<()>>,
}

/// PDFium-render использует process-wide bindings, но сам PDFium не обязан быть
/// потокобезопасным. При смене Controller старый worker может ещё завершаться,
/// поэтому все операции сериализуем.
pub static PDFIUM_SERIAL: Mutex<()> = Mutex::new(());

pub struct Shared {
    pub queue: Mutex<Queue>,
    pub cv: Condvar,
    /// Controller пересоздан или приложение закрывается: фоновые PDF-потоки
    /// должны завершиться, чтобы не накапливаться при смене режима.
    pub stop: AtomicBool,
    /// Открытый документ и epoch очереди — один на все потоки Hayro.
    pub hayro_doc: Mutex<Option<(PathBuf, u64, Arc<Pdf>)>>,
    pub prepare_workers: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

pub struct Queue {
    pub pdf: Option<PathBuf>,
    pub jobs: Vec<PageKey>,
    pub busy: HashSet<(u64, PageKey)>,
    /// Ключи, которые GUI запрашивал последним кадром. Результат, переставший
    /// быть нужным (сменился масштаб/страница/показ), не доставляется.
    pub wanted: HashSet<PageKey>,
    /// Версия очереди: прежние результаты после переключения PDF/движка не показываются.
    pub epoch: u64,
    pub engine: PdfEngine,
    pub pdfium_prepares: Vec<(u64, PathBuf)>,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            pdf: None, jobs: Vec::new(), busy: HashSet::new(), wanted: HashSet::new(),
            epoch: 0, engine: PdfEngine::Hayro, pdfium_prepares: Vec::new(),
        }
    }
}

impl Renderer {
    pub fn new(
        out: PdfEventSink,
        wake: impl Fn() + Send + Sync + 'static,
        preferred: &str,
        pdfium_library: impl Fn() -> Result<Option<PathBuf>, String> + Send + 'static,
    ) -> Renderer {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()), cv: Condvar::new(),
            stop: AtomicBool::new(false),
            hayro_doc: Mutex::new(None),
            prepare_workers: Mutex::new(Vec::new()),
        });
        let wake = Arc::new(wake);
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4);
        let mut handles = Vec::with_capacity(workers + 1);
        for _ in 0..workers {
            let (shared, out, wake) = (shared.clone(), out.clone(), wake.clone());
            if let Ok(h) = std::thread::Builder::new().name("pdf-hayro".into()).spawn(move || hayro_worker(&shared, &out, &*wake)) {
                handles.push(h);
            }
        }

        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        {
            let (shared, out, wake) = (shared.clone(), out.clone(), wake.clone());
            if let Ok(h) = std::thread::Builder::new().name("pdf-pdfium".into()).spawn(move || pdfium_worker(&shared, &out, &*wake, ready_tx, &pdfium_library)) {
                handles.push(h);
            }
        }
        // PDFium загружается только в PDFium-потоке, один раз за сеанс.
        let availability = ready_rx.recv().unwrap_or_else(|_| Err("поток PDFium не запустился".into()));
        let pdfium_error = availability.err();
        let pdfium_ready = pdfium_error.is_none();
        {
            let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            if pdfium_ready && PdfEngine::from_config(preferred) == PdfEngine::Pdfium {
                q.engine = PdfEngine::Pdfium;
            }
        }
        Renderer { shared, pdfium_ready, pdfium_error, workers: handles }
    }

    pub fn engine(&self) -> PdfEngine {
        self.shared.queue.lock().unwrap_or_else(|e| e.into_inner()).engine
    }

    pub fn pdfium_error(&self) -> Option<&str> {
        self.pdfium_error.as_deref()
    }

    pub fn set_engine(&self, engine: PdfEngine) -> Result<(), String> {
        if engine == PdfEngine::Pdfium && !self.pdfium_ready {
            return Err(format!("PDFium недоступен: {}", self.pdfium_error.as_deref().unwrap_or("библиотека не загружена")));
        }
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.engine != engine {
            q.engine = engine;
            q.epoch = q.epoch.wrapping_add(1);
            q.jobs.clear();
            q.wanted.clear();
            drop(q);
            self.shared.hayro_doc.lock().unwrap_or_else(|e| e.into_inner()).take();
            self.shared.cv.notify_all();
        }
        Ok(())
    }

    /// Подготовка PDF в том же PDFium worker, что и показ.
    pub fn prepare(&self, id: u64, src: PathBuf) {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.pdfium_prepares.push((id, src));
        self.shared.cv.notify_all();
    }

    /// Какие страницы нужны сейчас, по убыванию важности.
    pub fn want(&self, pdf: &Path, keys: Vec<PageKey>) {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.pdf.as_deref() != Some(pdf) {
            q.epoch = q.epoch.wrapping_add(1);
            q.pdf = Some(pdf.to_path_buf());
        }
        q.wanted = keys.iter().copied().collect();
        let jobs: Vec<PageKey> = keys.into_iter().filter(|k| !q.busy.contains(&(q.epoch, *k))).collect();
        if q.jobs == jobs { return; }
        q.jobs = jobs;
        if !q.jobs.is_empty() { self.shared.cv.notify_all(); }
    }

    pub fn cancel(&self) {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.epoch = q.epoch.wrapping_add(1);
        q.jobs.clear();
        q.wanted.clear();
        q.pdf = None;
        drop(q);
        self.shared.hayro_doc.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.shared.cv.notify_all();
    }

    /// Остановить потоки рендера и вернуть сигнал их фактического завершения.
    /// Не блокирует GUI: ждать можно в координаторе завершения.
    pub fn stop_async(&mut self) -> Option<std::sync::mpsc::Receiver<()>> {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.cv.notify_all();
        let mut handles = std::mem::take(&mut self.workers);
        handles.extend(std::mem::take(&mut *self.shared.prepare_workers.lock().unwrap_or_else(|e| e.into_inner())));
        if handles.is_empty() {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("render-shutdown".into())
            .spawn(move || {
                for h in handles {
                    let _ = h.join();
                }
                let _ = tx.send(());
            })
            .ok();
        Some(rx)
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // Если никто не ждёт (обычный выход), потоки всё равно завершаются и не копятся.
        let _ = self.stop_async();
    }
}

fn next_job(shared: &Shared, engine: PdfEngine) -> Option<(PageKey, PathBuf, u64)> {
    let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            return None;
        }
        if !q.jobs.is_empty() && q.engine == engine {
            let key = q.jobs.remove(0);
            let epoch = q.epoch;
            q.busy.insert((epoch, key));
            return Some((key, q.pdf.clone().unwrap_or_default(), epoch));
        }
        let (guard, _) = shared
            .cv
            .wait_timeout(q, std::time::Duration::from_millis(100))
            .unwrap_or_else(|e| e.into_inner());
        q = guard;
    }
}

pub fn result_is_current(q: &Queue, epoch: u64, path: &Path, key: PageKey) -> bool {
    q.epoch == epoch && q.pdf.as_deref() == Some(path) && q.wanted.contains(&key)
}

pub fn deliver(shared: &Shared, out: &PdfEventSink, wake: &(dyn Fn() + Send + Sync),
           key: PageKey, path: &Path, epoch: u64, result: Result<ImageBuffer, String>) {
    let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
    q.busy.remove(&(epoch, key));
    let current = result_is_current(&q, epoch, path, key);
    drop(q);
    if !current { return; }
    let (id, page) = (key.id, key.page);
    let ev = match result {
        Ok(image) if key.thumb => match to_jpeg(&image) {
            Ok(jpg) => PdfEvent::Thumb { id, page, image, jpg },
            Err(_) => PdfEvent::ThumbErr { id, page },
        },
        Ok(image) => PdfEvent::Page { key, image },
        Err(_) if key.thumb => PdfEvent::ThumbErr { id, page },
        Err(msg) => PdfEvent::PageErr { key, msg },
    };
    out(ev);
    wake();
}

fn hayro_worker(shared: &Shared, out: &PdfEventSink, wake: &(dyn Fn() + Send + Sync)) {
    while let Some((key, path, epoch)) = next_job(shared, PdfEngine::Hayro) {
        let doc = {
            let mut d = shared.hayro_doc.lock().unwrap_or_else(|e| e.into_inner());
            match d.as_ref().filter(|(p, cached_epoch, _)| *p == path && *cached_epoch == epoch) {
                Some((_, _, pdf)) => Ok(pdf.clone()),
                None => load_pdf(&path).map(|pdf| {
                    let pdf = Arc::new(pdf);
                    *d = Some((path.clone(), epoch, pdf.clone()));
                    pdf
                }),
            }
        };
        let res = doc.and_then(|pdf| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render_page(&pdf, key)))
                .unwrap_or_else(|_| Err("ошибка Hayro при отрисовке страницы".into()))
        });
        deliver(shared, out, wake, key, &path, epoch, res);
    }
}

/// PDFium используется только отсюда — его документ остаётся открытым между
/// слайдами, чтобы дорогие PDF не разбирались заново при каждом перелистывании.
fn pdfium_worker(
    shared: &Shared,
    out: &PdfEventSink,
    wake: &(dyn Fn() + Send + Sync),
    ready: std::sync::mpsc::SyncSender<Result<(), String>>,
    pdfium_library: &dyn Fn() -> Result<Option<PathBuf>, String>,
) {
    // Windows: PDFium поставляется ВНУТРИ presentator.exe; никакие DLL возле
    // программы не нужны. Как и libmpv, он извлекается в служебный каталог
    // LOCALAPPDATA, а загружается по полному пути. Системные DLL не ищем:
    // это исключает случайную загрузку другой несовместимой версии PDFium.
    let bindings = pdfium_library().and_then(|path| match path {
        Some(path) => Pdfium::bind_to_library(&path)
            .map_err(|e| format!("не удалось загрузить встроенный PDFium: {e:?}")),
        None => Pdfium::bind_to_system_library().map_err(|e| format!("PDFium не найден: {e:?}")),
    });
    // Повторное создание Controller в одном процессе не должно быть фатальным:
    // pdfium-render хранит bindings в process-wide OnceCell, поэтому при
    // AlreadyInitialized переиспользуем существующую инициализацию.
    let pdfium = match bindings {
        Ok(bindings) => Pdfium::new(bindings),
        Err(e) if format!("{e:?}").contains("PdfiumLibraryBindingsAlreadyInitialized") => {
            Pdfium::default()
        }
        Err(e) => {
            let _ = ready.send(Err(format!("{e:?}")));
            return;
        }
    };
    let _ = ready.send(Ok(()));
    let mut cached: Option<(PathBuf, u64, PdfDocument<'_>)> = None;
    'worker: loop {
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        enum Work { Prepare(u64, PathBuf, u64), Page(PageKey, PathBuf, u64) }
        let task = {
            let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if shared.stop.load(Ordering::SeqCst) {
                    break 'worker;
                }
                if cached.as_ref().is_some_and(|(_, epoch, _)| *epoch != q.epoch) {
                    cached = None;
                }
                // Показ важнее предварительного подсчёта страниц других файлов.
                if !q.jobs.is_empty() && q.engine == PdfEngine::Pdfium {
                    let key = q.jobs.remove(0);
                    let epoch = q.epoch;
                    q.busy.insert((epoch, key));
                    break Work::Page(key, q.pdf.clone().unwrap_or_default(), epoch);
                }
                if !q.pdfium_prepares.is_empty() {
                    let (id, path) = q.pdfium_prepares.remove(0);
                    break Work::Prepare(id, path, q.epoch);
                }
                let (guard, _) = shared
                    .cv
                    .wait_timeout(q, std::time::Duration::from_millis(100))
                    .unwrap_or_else(|e| e.into_inner());
                q = guard;
            }
        };
        let (path, epoch) = match &task {
            Work::Prepare(_, path, epoch) | Work::Page(_, path, epoch) => (path.clone(), *epoch),
        };
        let _pdfium_serial = PDFIUM_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        if cached.as_ref().is_none_or(|(p, cached_epoch, _)| p != &path || *cached_epoch != epoch) {
            cached = None; // Сначала закрываем прошлый документ, освобождая память.
            if let Ok(doc) = pdfium.load_pdf_from_file(&path, None) {
                cached = Some((path.clone(), epoch, doc));
            }
        }
        let opened = cached
            .as_ref()
            .filter(|(p, cached_epoch, _)| p == &path && *cached_epoch == epoch)
            .map(|(_, _, d)| d);
        match task {
            Work::Prepare(id, _, _) => {
                let mut size = None;
                let result = opened.ok_or_else(|| "PDFium не смог открыть документ".to_string())
                    .and_then(|doc| {
                        let pages = doc.pages().len() as usize;
                        if pages == 0 { Err("в PDF нет страниц".into()) }
                        else {
                            if let Ok(page) = doc.pages().get(0) {
                                let (w, h) = (page.width().value as f64, page.height().value as f64);
                                if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
                                    size = Some((w, h));
                                }
                            }
                            Ok((Some(path.clone()), pages))
                        }
                    });
                if let Some((width, height)) = size {
                    out(PdfEvent::PdfSize { id, width, height });
                }
                out(PdfEvent::Prepared { id, result });
                wake();
            }
            Work::Page(key, _, epoch) => {
                let result = opened.ok_or_else(|| "PDFium не смог открыть документ".to_string())
                    .and_then(|doc| {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render_pdfium_page(doc, key)))
                            .unwrap_or_else(|_| Err("ошибка PDFium при отрисовке страницы".into()))
                    });
                deliver(shared, out, wake, key, &path, epoch, result);
            }
        }
    }
}

/// Одна страница или её видимый фрагмент, без огромных промежуточных битмапов.
/// Для увеличения используем set_origin() и маленький конечный битмап.
pub fn render_pdfium_page(doc: &PdfDocument<'_>, key: PageKey) -> Result<ImageBuffer, String> {
    let index = i32::try_from(key.page).map_err(|_| "номер страницы слишком большой")?;
    let page = doc.pages().get(index).map_err(|e| format!("нет такой страницы: {e:?}"))?;
    let (pw, ph) = (page.width().value as f64, page.height().value as f64);
    if !pw.is_finite() || !ph.is_finite() || pw <= 0.0 || ph <= 0.0 {
        return Err("страница PDF нулевого размера".into());
    }
    let v = key.view.map(|n| n as f64 / 10000.0);
    let (rx, ry) = (v[0] * pw, v[1] * ph);
    let (rw, rh) = ((v[2] - v[0]) * pw, (v[3] - v[1]) * ph);
    if rw <= 0.0 || rh <= 0.0 || key.w == 0 || key.h == 0 {
        return Err("неверная видимая часть PDF".into());
    }
    let scale = (key.w as f64 / rw).min(key.h as f64 / rh);
    // Ограничение памяти и размера PdfiumBitmap при аномальных PDF.
    let (w, h) = ((rw * scale).round().clamp(1.0, 8192.0) as i32,
                  (rh * scale).round().clamp(1.0, 8192.0) as i32);
    if (w as u64) * (h as u64) > 33_554_432 {
        return Err("страница слишком велика для рендера (лимит 32 Мпикс)".into());
    }
    // Важно: масштаб вычисляем после округления пикселей, чтобы края совпадали.
    let actual_scale = (w as f64 / rw).min(h as f64 / rh) as f32;
    // PDFium рисует страницу матричным путём (form data выключены), а в этом
    // режиме set_origin() не применяется вовсе — смещение видимой области
    // должно быть частью самой матрицы: сначала масштаб, затем сдвиг к (rx, ry).
    let config = PdfRenderConfig::new()
        .set_fixed_size(w, h)
        .translate(PdfPoints::new(-rx as f32), PdfPoints::new(-ry as f32))
        .and_then(|c| c.scale(actual_scale, actual_scale))
        .map_err(|e| format!("ошибка настройки PDFium: {e:?}"))?;
    let bitmap = page.render_with_config(&config)
        .map_err(|e| format!("ошибка PDFium при отрисовке страницы: {e:?}"))?;
    let width = bitmap.width() as usize;
    let height = bitmap.height() as usize;
    let rgba = bitmap.as_rgba_bytes();
    if rgba.len() != width.saturating_mul(height).saturating_mul(4) {
        return Err("PDFium вернул буфер неожиданного размера".into());
    }
    ImageBuffer::rgba_straight(width as u32, height as u32, rgba)
        .map_err(|error| error.to_string())
}

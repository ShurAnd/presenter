//! Desktop material preparation and GUI adapter for the neutral PDF renderer.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
#[cfg(test)]
use std::sync::atomic::AtomicBool;
#[cfg(test)]
use std::sync::Condvar;

use eframe::egui::ColorImage;
#[cfg(test)]
use pdfium_render::prelude::Pdfium;
use presentator_engine_api::ImageBuffer;
use presentator_engines::pdf::{PdfEvent, PdfEventSink};

pub use presentator_engines::pdf::{
    viewport, view_key, PdfEngine, PageKey, FULL_VIEW, THUMB_H, THUMB_W, ZOOMS,
};

pub enum Out {
    /// `linked` — у PPTX: видео и звук по ссылке на файлы, которых нет на этом компьютере.
    Prepared { id: u64, result: Result<(Option<PathBuf>, usize), String>, linked: Vec<String> },
    /// Реальные пропорции первой страницы PDF для предпросмотра (до Prepared).
    PdfSize { id: u64, width: f64, height: f64 },
    Ppt { gen: u64, ev: crate::engines::powerpoint::PptEvent },
    /// Esc, нажатый в слайд-шоу PowerPoint (перехвачен до PowerPoint).
    ShowEsc,
    /// Свежие показатели этого компьютера (сборщик работает, пока запущен сервер).
    Health(crate::diagnostics::health::HealthInfo),
    Video { gen: u64, ev: crate::engines::video::VideoEvent },
    /// Фон сцены загружен (номер загрузки — устаревшие отбрасываются).
    Background { gen: u64, result: Result<crate::engines::image::background::Frames, String> },
    /// Картинка, открытая как презентация, загружена (номер показа — устаревшие отбрасываются).
    Image { gen: u64, result: Result<crate::engines::image::background::Frames, String> },
    /// События плеера (музыка и вставки).
    Audio(crate::engines::audio::AudioEvent),
    Page { key: PageKey, image: ColorImage },
    PageErr { key: PageKey, msg: String },
    /// Миниатюра слайда для превью: картинка и она же в JPEG (для клиентов).
    Thumb { id: u64, page: usize, image: ColorImage, jpg: Vec<u8> },
    /// Слайд PowerPoint крупной картинкой (для увеличения) прочитан с диска.
    PptZoom { gen: u64, page: usize, image: Result<ColorImage, String> },
    /// Изображение предпросмотра оператора прочитано/декодировано.
    PreviewDecoded {
        generation: u64,
        request_id: u64,
        key: crate::materials::preview::PreviewKey,
        result: Result<presentator_engine_api::ImageBuffer, String>,
    },
    PreviewRasterVerified {
        generation: u64,
        request_id: u64,
        key: crate::materials::preview::PreviewKey,
        result: Result<crate::materials::preview::RasterImageMetadata, String>,
    },
    PdfPreviewClosed {
        generation: u64,
        request_id: u64,
        result: Result<(), String>,
    },
    /// SHA-256 исходного материала для ключа дискового кэша предпросмотра.
    PreviewHash { request_id: u64, path: PathBuf, result: Result<String, String> },
    /// Проверенный неизменяемый снимок исходника для предпросмотра.
    PreviewSnapshot {
        request_id: u64,
        source: PathBuf,
        snapshot: PathBuf,
        result: Result<crate::materials::preview::PreparedSnapshot, String>,
    },
    /// OOXML-анализ завершён; принадлежность проверяется по всему запросу.
    PptxAnalyzed {
        request: crate::materials::pptx_analysis_app::AnalysisRequest,
        sha256: String,
        result: Result<crate::materials::pptx_analysis::PptxAnalysis, String>,
    },
    /// Worker предпросмотра неожиданно завершился.
    PreviewWorkerDown { reason: String },
    ThumbErr { id: u64, page: usize },
}

pub use crate::core::material::{AUDIO_EXTS, VIDEO_EXTS};

/// Готовит остальные форматы в отдельном потоке, PDFium-файлы обрабатывает
/// PDFium-поток (чтобы не обращаться к PDFium одновременно из разных потоков).
fn spawn_prepare(id: u64, src: PathBuf, out: Sender<Out>, wake: impl Fn() + Send + 'static) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name("pdf-prepare".into()).spawn(move || {
        let result = std::panic::catch_unwind(|| prepare_inner(&src))
            .unwrap_or_else(|_| Err("внутренняя ошибка при обработке файла".into()));
        let (result, size) = match result {
            Ok((pdf, pages, size)) => (Ok((pdf, pages)), size),
            Err(error) => (Err(error), None),
        };
        if let Some((width, height)) = size {
            let _ = out.send(Out::PdfSize { id, width, height });
        }
        let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let linked = if result.is_ok() && (ext == "pptx" || ext == "ppsx") { linked_media(&src) } else { Vec::new() };
        let _ = out.send(Out::Prepared { id, result, linked });
        wake();
    })
}

#[cfg(test)]
fn prepare_in_background(id: u64, src: PathBuf, out: Sender<Out>, wake: impl Fn() + Send + 'static) {
    let _ = spawn_prepare(id, src, out, wake);
}


/// Миниатюра слайда PPTX из картинки, которую сохранил мост к PowerPoint, — в отдельном потоке.
pub fn load_thumb(id: u64, page: usize, file: PathBuf, out: Sender<Out>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let loaded = std::fs::read(&file).ok().and_then(|jpg| Some((crate::network::net::decode_image(&jpg)?, jpg)));
        let _ = out.send(match loaded {
            Some((image, jpg)) => Out::Thumb { id, page, image, jpg },
            None => Out::ThumbErr { id, page },
        });
        wake();
    });
}

/// Картинка, открытая как презентация: загрузить в отдельном потоке (кадры — на сцену) и сделать
/// миниатюру для превью.
pub fn load_image(id: u64, gen: u64, path: PathBuf, max_side: u32, out: Sender<Out>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let result = crate::engines::image::background::load_file(&path, max_side);
        let thumb = result.as_ref().ok().and_then(|f| f.first()).and_then(|f| thumb_of(&f.0));
        let _ = out.send(Out::Image { gen, result });
        if let Some((image, jpg)) = thumb {
            let _ = out.send(Out::Thumb { id, page: 0, image, jpg });
        }
        wake();
    });
}


fn thumb_of(img: &ColorImage) -> Option<(ColorImage, Vec<u8>)> {
    let image = neutral_image(img).ok()?;
    let (thumb, jpg) = presentator_engines::pdf::thumb_of(&image)?;
    let image = crate::ui::common::image::into_color_image(thumb).ok()?;
    Some((image, jpg))
}

#[cfg(test)]
fn to_jpeg(image: &ColorImage) -> Result<Vec<u8>, String> {
    presentator_engines::pdf::to_jpeg(&neutral_image(image)?)
}

fn neutral_image(image: &ColorImage) -> Result<ImageBuffer, String> {
    let [width, height] = image.size;
    let data: Vec<u8> = image.pixels.iter().flat_map(|pixel| pixel.to_srgba_unmultiplied()).collect();
    ImageBuffer::rgba_straight(width as u32, height as u32, data).map_err(|error| error.to_string())
}

fn prepare_inner(src: &Path) -> Result<(Option<PathBuf>, usize, Option<(f64, f64)>), String> {
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "pdf" => {
            let (count, size) = presentator_engines::pdf::inspect_pdf(src)?;
            Ok((Some(src.to_path_buf()), count, size))
        }
        // PPTX показывает сам PowerPoint; здесь только считаем слайды для списка.
        "pptx" | "ppsx" => Ok((None, count_slides(src)?, None)),
        // Картинка — презентация из одного слайда; проверяем, что она читается.
        e if crate::engines::image::background::EXTS.contains(&e) => {
            image::image_dimensions(src).map_err(|e| format!("не удалось прочитать картинку: {e}"))?;
            Ok((None, 1, None))
        }
        "ppt" | "pps" => {
            std::fs::File::open(src).map_err(|e| format!("не удалось прочитать файл: {e}"))?;
            Ok((None, 0, None))
        }
        // Видео открывает сам проигрыватель; здесь только проверяем, что файл читается.
        e if VIDEO_EXTS.contains(&e) => {
            std::fs::File::open(src).map_err(|e| format!("не удалось прочитать файл: {e}"))?;
            Ok((None, 0, None))
        }
        _ => Err("неподдерживаемый формат".into()),
    }
}


/// Видео и звук, вставленные в PPTX **ссылкой** на файл (а не внутрь презентации), которых нет на
/// этом компьютере: «имя файла (слайд N)», по порядку слайдов. На сервер уходит только сам PPTX —
/// такие видео на экране не появятся. Ссылки — связи слайда с `TargetMode="External"` и типом
/// video / audio / media; онлайн-видео (http) — не файл, их не считаем.
pub fn linked_media(src: &Path) -> Vec<String> {
    let Ok(analysis) = crate::materials::pptx_analysis::analyze_pptx(src) else {
        return Vec::new();
    };
    let mut found = std::collections::BTreeSet::new();
    for dependency in analysis.external_dependencies {
        if dependency.status != crate::materials::pptx_analysis::ExternalStatus::Missing
            || !matches!(
                dependency.kind,
                crate::materials::pptx_analysis::ExternalKind::LinkedVideo
                    | crate::materials::pptx_analysis::ExternalKind::LinkedAudio
                    | crate::materials::pptx_analysis::ExternalKind::LinkedMedia
            )
        {
            continue;
        }
        let file = crate::materials::pptx_analysis::resolve_local_target(src, &dependency.target)
            .ok()
            .and_then(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or(dependency.target);
        found.insert((dependency.slide.unwrap_or(0), file));
    }
    found.into_iter().map(|(slide, file)| format!("{file} (слайд {slide})")).collect()
}

/// PPTX — ZIP/OOXML; порядок задаёт presentation.xml, а не имена slideN.xml.
fn count_slides(src: &Path) -> Result<usize, String> {
    crate::materials::pptx_analysis::analyze_pptx(src).map(|analysis| analysis.slide_count)
}


/// Прочитать крупную картинку слайда PowerPoint (для увеличения) в отдельном потоке.
pub fn load_ppt_zoom(gen: u64, page: usize, path: PathBuf, out: Sender<Out>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let image = image::open(&path).map_err(|e| e.to_string()).map(|img| {
            let rgba = img.to_rgba8();
            ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
        });
        let _ = out.send(Out::PptZoom { gen, page, image });
        wake();
    });
}


fn map_pdf_event(event: PdfEvent) -> Out {
    match event {
        PdfEvent::Prepared { id, result } => Out::Prepared { id, result, linked: Vec::new() },
        PdfEvent::PdfSize { id, width, height } => Out::PdfSize { id, width, height },
        PdfEvent::Page { key, image } => match crate::ui::common::image::into_color_image(image) {
            Ok(image) => Out::Page { key, image },
            Err(msg) => Out::PageErr { key, msg },
        },
        PdfEvent::PageErr { key, msg } => Out::PageErr { key, msg },
        PdfEvent::Thumb { id, page, image, jpg } => {
            match crate::ui::common::image::into_color_image(image) {
                Ok(image) => Out::Thumb { id, page, image, jpg },
                Err(_) => Out::ThumbErr { id, page },
            }
        }
        PdfEvent::ThumbErr { id, page } => Out::ThumbErr { id, page },
    }
}

/// Существующий desktop API сохранён; независимый renderer исполняет только PDF.
pub struct Renderer {
    inner: presentator_engines::pdf::Renderer,
    prepare_workers: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>>,
}

impl Renderer {
    pub fn new(out: Sender<Out>, wake: impl Fn() + Send + Sync + 'static, preferred: &str) -> Renderer {
        let sink: PdfEventSink = Arc::new(move |event| {
            let _ = out.send(map_pdf_event(event));
        });
        #[cfg(windows)]
        let pdfium_library = || crate::platform::windows::pdfium_bundle::extract_pdfium().map(Some);
        #[cfg(not(windows))]
        let pdfium_library = || Ok(None);
        Self {
            inner: presentator_engines::pdf::Renderer::new(sink, wake, preferred, pdfium_library),
            prepare_workers: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn engine(&self) -> PdfEngine {
        self.inner.engine()
    }

    pub fn pdfium_error(&self) -> Option<&str> {
        self.inner.pdfium_error()
    }

    pub fn set_engine(&self, engine: PdfEngine) -> Result<(), String> {
        self.inner.set_engine(engine)
    }

    pub fn prepare(&self, id: u64, src: PathBuf, out: Sender<Out>, wake: impl Fn() + Send + 'static) {
        let pdf = src.extension().is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("pdf"));
        if pdf && self.engine() == PdfEngine::Pdfium {
            self.inner.prepare(id, src);
            return;
        }
        match spawn_prepare(id, src, out.clone(), wake) {
            Ok(handle) => self.prepare_workers.lock().unwrap_or_else(|e| e.into_inner()).push(handle),
            Err(error) => {
                let _ = out.send(Out::Prepared {
                    id,
                    result: Err(format!("не удалось запустить подготовку PDF: {error}")),
                    linked: Vec::new(),
                });
            }
        }
    }

    pub fn want(&self, pdf: &Path, keys: Vec<PageKey>) {
        self.inner.want(pdf, keys);
    }

    pub fn cancel(&self) {
        self.inner.cancel();
    }

    pub fn stop_async(&mut self) -> Option<std::sync::mpsc::Receiver<()>> {
        let inner = self.inner.stop_async();
        let handles = std::mem::take(&mut *self.prepare_workers.lock().unwrap_or_else(|e| e.into_inner()));
        if handles.is_empty() {
            return inner;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("render-prepare-shutdown".into())
            .spawn(move || {
                for handle in handles {
                    let _ = handle.join();
                }
                if let Some(inner) = inner {
                    let _ = inner.recv();
                }
                let _ = tx.send(());
            })
            .ok();
        Some(rx)
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let _ = self.stop_async();
    }
}

#[cfg(test)]
impl std::ops::Deref for Renderer {
    type Target = presentator_engines::pdf::Renderer;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

#[cfg(test)]
use presentator_engines::pdf::{result_is_current, Queue, Shared, PDFIUM_SERIAL};

#[cfg(test)]
fn load_pdf(path: &Path) -> Result<hayro::hayro_syntax::Pdf, String> {
    presentator_engines::pdf::load_pdf(path)
}

#[cfg(test)]
fn render_page(pdf: &hayro::hayro_syntax::Pdf, key: PageKey) -> Result<ColorImage, String> {
    presentator_engines::pdf::render_page(pdf, key)
        .and_then(crate::ui::common::image::into_color_image)
}

#[cfg(test)]
fn render_pdfium_page(
    doc: &pdfium_render::prelude::PdfDocument<'_>,
    key: PageKey,
) -> Result<ColorImage, String> {
    presentator_engines::pdf::render_pdfium_page(doc, key)
        .and_then(crate::ui::common::image::into_color_image)
}

#[cfg(test)]
fn deliver(
    shared: &Shared,
    out: &Sender<Out>,
    wake: &(dyn Fn() + Send + Sync),
    key: PageKey,
    path: &Path,
    epoch: u64,
    result: Result<ColorImage, String>,
) {
    let result = result.map(|image| neutral_image(&image).expect("valid test image"));
    let sink: PdfEventSink = Arc::new({
        let out = out.clone();
        move |event| {
            let _ = out.send(map_pdf_event(event));
        }
    });
    presentator_engines::pdf::deliver(shared, &sink, wake, key, path, epoch, result);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pptx_slide_count_ignores_related_files_and_notes() {
        let dir = crate::materials::pptx_analysis::fixtures::scratch("render-count");
        let path = dir.join("deck.pptx");
        crate::materials::pptx_analysis::fixtures::write_pptx(
            &path,
            &[
                crate::materials::pptx_analysis::fixtures::TestSlide::new("ppt/slides/slide1.xml"),
                crate::materials::pptx_analysis::fixtures::TestSlide::new("ppt/slides/slide2.xml"),
            ],
        );
        let result = count_slides(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(result.unwrap(), 2);
    }

    #[test]
    fn pptx_slide_count_reports_invalid_archives() {
        let path = std::env::temp_dir().join(format!("presentator-bad-{}.pptx", crate::network::net::unique_prefix()));
        std::fs::write(&path, b"not a zip").unwrap();
        let result = count_slides(&path);
        let _ = std::fs::remove_file(&path);
        assert!(result.is_err());
    }

    #[test]
    fn media_link_path_decodes_percent_encoding() {
        let pptx = Path::new("C:/presentations/session.pptx");
        let target = crate::materials::pptx_analysis::resolve_local_target(pptx, "../media/clip%20one.mp4").unwrap();
        assert_eq!(target.file_name().unwrap().to_string_lossy(), "clip one.mp4");
        let target = crate::materials::pptx_analysis::resolve_local_target(pptx, "file:///D:/Media/a%20b.mov").unwrap();
        assert_eq!(target.file_name().unwrap().to_string_lossy(), "a b.mov");
    }

    #[test]
    fn repeated_renderer_creation_reuses_pdfium_without_already_initialized_error() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let first = Renderer::new(tx.clone(), || {}, "pdfium");
        let second = Renderer::new(tx, || {}, "pdfium");
        let error = second.pdfium_error().unwrap_or_default();
        assert!(
            !error.contains("PdfiumLibraryBindingsAlreadyInitialized"),
            "повторное создание Controller не должно повторно инициализировать PDFium: {error}"
        );
        drop(first);
        drop(second);
    }

    #[test]
    fn pdf_engine_preference() {
        assert_eq!(PdfEngine::from_config("pdfium"), PdfEngine::Pdfium);
        assert_eq!(PdfEngine::from_config(""), PdfEngine::Pdfium);
        assert_eq!(PdfEngine::from_config("Hayro"), PdfEngine::Hayro);
        assert_eq!(PdfEngine::Hayro.as_str(), "hayro");
    }

    /// Проверка PDFium на Windows со встроенной в EXE библиотекой:
    /// $env:TEST_PDF="C:\\temp\\complex.pdf"
    /// cargo test --release pdfium_smoke -- --ignored --nocapture
    #[test]
    #[ignore]
    fn pdfium_smoke() {
        let file = PathBuf::from(std::env::var("TEST_PDF").expect("TEST_PDF = путь к PDF"));
        let (tx, rx) = std::sync::mpsc::channel();
        let renderer = Renderer::new(tx.clone(), || {}, "pdfium");
        assert_eq!(renderer.engine(), PdfEngine::Pdfium, "{:?}", renderer.pdfium_error());
        renderer.prepare(100, file.clone(), tx, || {});
        let count = loop {
            match rx.recv_timeout(std::time::Duration::from_secs(60)).expect("PDF prepare timeout") {
            Out::PdfSize { .. } => continue,
            Out::Prepared { result: Ok((_, pages)), .. } => break pages,
            Out::Prepared { result: Err(e), .. } => panic!("PDFium prepare: {e}"),
            _ => panic!("неожиданное событие при подготовке PDF"),
        };
        };
        assert!(count > 0);
        renderer.want(&file, vec![PageKey { id: 100, page: 0, w: 1920, h: 1080, thumb: false, view: FULL_VIEW }]);
        match rx.recv_timeout(std::time::Duration::from_secs(90)).expect("PDF render timeout") {
            Out::Page { image, .. } => assert!(image.size[0] > 0 && image.size[1] > 0),
            Out::PageErr { msg, .. } => panic!("PDFium render: {msg}"),
            _ => panic!("неожиданное событие при отрисовке PDF"),
        }
    }

    /// Видео по ссылке: находится только ссылка на отсутствующий файл (не онлайн-видео, не вставленное
    /// внутрь, не существующий файл); %20 в пути раскодируется.
    #[test]
    fn finds_linked_media() {
        use crate::materials::pptx_analysis::fixtures::*;
        let dir = scratch("render-linked");
        let present = dir.join("есть.mp4");
        std::fs::write(&present, b"x").unwrap();
        let pictures = format!(
            "{}{}{}",
            video_pic("rId1", Some("rId2")),
            video_pic("rId3", None),
            video_pic("rId4", None)
        );
        let slide = media_slide(&pictures)
            .rel("rId1", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video", "file:///C:/нет/ролик%201.mp4", true)
            .rel("rId2", "http://schemas.microsoft.com/office/2007/relationships/media", "file:///C:/нет/ролик%201.mp4", true)
            .rel("rId3", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video", &format!("file:///{}", present.display().to_string().replace('\\', "/")), true)
            .rel("rId4", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video", "https://www.youtube.com/embed/x", true)
            .rel("rId5", "http://schemas.openxmlformats.org/officeDocument/2006/relationships/video", "../media/media1.mp4", false);
        let pptx = dir.join("t.pptx");
        write_pptx(&pptx, &[slide]);
        assert_eq!(linked_media(&pptx), vec!["ролик 1.mp4 (слайд 1)".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
    use std::time::Instant;

    /// Только рендер, без окна и текстур: чередуем два PDF, как при переключении презентаций.
    /// TEST_PDF="a.pdf;b.pdf" TEST_ROUNDS=60 cargo test --release soak_render -- --ignored --nocapture
    #[test]
    #[ignore]
    fn soak_render() {
        let files: Vec<PathBuf> = std::env::var("TEST_PDF").unwrap().split(';').map(PathBuf::from).collect();
        let rounds: usize = std::env::var("TEST_ROUNDS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
        let (tx, rx) = std::sync::mpsc::channel();
        let r = Renderer::new(tx, || {}, "hayro");
        for i in 0..rounds {
            let pdf = &files[i % files.len()];
            let keys: Vec<PageKey> = (0..5).map(|page| PageKey { id: i as u64, page, w: 1920, h: 1080, thumb: false, view: FULL_VIEW }).collect();
            r.want(pdf, keys);
            for _ in 0..5 {
                rx.recv().unwrap();
            }
            println!("ROUND {i}");
        }
    }

    #[test]
    fn viewport_math() {
        let eq = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        // 100 % — вся страница, центр не важен.
        assert!(eq(viewport(16.0 / 9.0, (1920.0, 1080.0), 1.0, (0.9, 0.1)), [0.0, 0.0, 1.0, 1.0]));
        // 16:9 на 16:9, 200 % — половина по каждой оси, в центре.
        assert!(eq(viewport(16.0 / 9.0, (1920.0, 1080.0), 2.0, (0.5, 0.5)), [0.25, 0.25, 0.75, 0.75]));
        // Центр у самого края — видимая часть прижимается к краю, а не выходит за него.
        assert!(eq(viewport(16.0 / 9.0, (1920.0, 1080.0), 2.0, (0.0, 1.0)), [0.0, 0.5, 0.5, 1.0]));
        // Страница 4:3 на экране 16:9 при 125 %: по высоте видна часть, по ширине — вся (поля по бокам).
        let v = viewport(4.0 / 3.0, (1920.0, 1080.0), 1.25, (0.5, 0.5));
        assert!(eq(v, [0.0, 0.1, 1.0, 0.9]), "{v:?}");
    }

    /// Увеличенный кусок совпадает с тем же местом страницы, отрендеренной целиком крупнее:
    /// TEST_PDF="a.pdf" cargo test --release zoom_region_matches -- --ignored --nocapture
    #[test]
    #[ignore]
    fn zoom_region_matches() {
        let pdf = load_pdf(Path::new(&std::env::var("TEST_PDF").unwrap())).unwrap();
        let (w, h) = (960u32, 540u32);
        let fit = render_page(&pdf, PageKey { id: 0, page: 0, w, h, thumb: false, view: FULL_VIEW }).unwrap();
        let aspect = fit.size[0] as f32 / fit.size[1] as f32;
        let v = viewport(aspect, (w as f32, h as f32), 3.0, (0.3, 0.6));
        let region = render_page(&pdf, PageKey { id: 0, page: 0, w, h, thumb: false, view: view_key(v) }).unwrap();
        let big = render_page(&pdf, PageKey { id: 0, page: 0, w: w * 3, h: h * 3, thumb: false, view: FULL_VIEW }).unwrap();
        println!("страница {}x{}, кусок {:?} -> {}x{}, крупная {}x{}", fit.size[0], fit.size[1], v, region.size[0], region.size[1], big.size[0], big.size[1]);
        // Сравниваем по сетке точек: кусок против того же места крупной страницы.
        let (mut diff, mut n, mut inked) = (0u64, 0u64, 0u32);
        for gy in 1..40 {
            for gx in 1..40 {
                let (rx, ry) = (region.size[0] * gx / 40, region.size[1] * gy / 40);
                let bx = ((v[0] + (v[2] - v[0]) * gx as f32 / 40.0) * big.size[0] as f32) as usize;
                let by = ((v[1] + (v[3] - v[1]) * gy as f32 / 40.0) * big.size[1] as f32) as usize;
                let a = region.pixels[ry * region.size[0] + rx];
                let b = big.pixels[by.min(big.size[1] - 1) * big.size[0] + bx.min(big.size[0] - 1)];
                inked += (a.r() < 240 || a.g() < 240 || a.b() < 240) as u32;
                diff += (a.r() as i32 - b.r() as i32).unsigned_abs() as u64 + (a.g() as i32 - b.g() as i32).unsigned_abs() as u64 + (a.b() as i32 - b.b() as i32).unsigned_abs() as u64;
                n += 3;
            }
        }
        let mean = diff as f64 / n as f64;
        println!("средняя разница цвета: {mean:.1} из 255; точек не на белом: {inked} из {}", n / 3);
        assert!(mean < 12.0, "кусок не совпадает со страницей: {mean}");
    }

    // ------------------------------------------------------------- PDF: увеличение

    /// Минимальный PDF 800×600: четыре цветных квадранта и чёрный квадрат 40×40 pt
    /// в центре. Одинаково читается PDFium и Hayro, внешние утилиты не нужны.
    fn write_synthetic_pdf(path: &Path) {
        let content = "1 0 0 rg 0 300 400 300 re f\n\
                       0 1 0 rg 400 300 400 300 re f\n\
                       0 0 1 rg 0 0 400 300 re f\n\
                       1 1 0 rg 400 0 400 300 re f\n\
                       0 0 0 rg 380 280 40 40 re f\n";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 800 600] /Contents 4 0 R >>".to_string(),
            format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        ];
        let mut out = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.push_str(&format!("{} 0 obj\n{body}\nendobj\n", i + 1));
        }
        let xref = out.len();
        out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1));
        for offset in &offsets { out.push_str(&format!("{offset:010} 00000 n \n")); }
        out.push_str(&format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            offsets.len() + 1
        ));
        std::fs::write(path, out).unwrap();
    }

    #[cfg(target_os = "windows")]
    fn test_pdfium() -> Pdfium {
        let bindings = crate::platform::windows::pdfium_bundle::extract_pdfium()
            .and_then(|p| Pdfium::bind_to_library(&p).map_err(|e| format!("{e:?}")));
        match bindings {
            Ok(b) => Pdfium::new(b),
            Err(e) if e.contains("PdfiumLibraryBindingsAlreadyInitialized") => Pdfium::default(),
            Err(e) => panic!("PDFium недоступен: {e}"),
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn test_pdfium() -> Pdfium {
        Pdfium::new(Pdfium::bind_to_system_library().expect("PDFium"))
    }

    fn render_with(engine: PdfEngine, path: &Path, key: PageKey) -> ColorImage {
        match engine {
            PdfEngine::Hayro => render_page(&load_pdf(path).unwrap(), key).unwrap(),
            PdfEngine::Pdfium => {
                let _serial = PDFIUM_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
                let pdfium = test_pdfium();
                let doc = pdfium.load_pdf_from_file(path, None).unwrap();
                render_pdfium_page(&doc, key).unwrap()
            }
        }
    }

    fn pixel(img: &ColorImage, fx: f32, fy: f32) -> eframe::egui::Color32 {
        let x = ((img.size[0].saturating_sub(1)) as f32 * fx).round() as usize;
        let y = ((img.size[1].saturating_sub(1)) as f32 * fy).round() as usize;
        img.pixels[y * img.size[0] + x]
    }

    fn color_close(a: eframe::egui::Color32, b: eframe::egui::Color32, tol: i32) -> bool {
        (a.r() as i32 - b.r() as i32).abs() <= tol
            && (a.g() as i32 - b.g() as i32).abs() <= tol
            && (a.b() as i32 - b.b() as i32).abs() <= tol
    }

    fn dark_run_at_middle(img: &ColorImage) -> usize {
        let y = img.size[1] / 2;
        img.pixels[y * img.size[0]..(y + 1) * img.size[0]]
            .iter()
            .filter(|p| p.r() < 80 && p.g() < 80 && p.b() < 80)
            .count()
    }

    fn temp_pdf(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("presentator_pdf_{tag}_{}", crate::network::net::unique_prefix()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shapes.pdf");
        write_synthetic_pdf(&path);
        (dir, path)
    }

    fn engines() -> [PdfEngine; 2] {
        [PdfEngine::Hayro, PdfEngine::Pdfium]
    }

    #[test]
    fn pdf_zoom_enlarges_content_for_both_engines() {
        let (dir, path) = temp_pdf("enlarge");
        let fit_key = PageKey { id: 1, page: 0, w: 400, h: 300, thumb: false, view: FULL_VIEW };
        let view = view_key(viewport(800.0 / 600.0, (400.0, 300.0), 2.0, (0.5, 0.5)));
        assert_eq!(view, [2500, 2500, 7500, 7500], "200 % — центральная половина страницы");
        let zoom_key = PageKey { view, ..fit_key };
        for engine in engines() {
            let fit = render_with(engine, &path, fit_key);
            let zoom = render_with(engine, &path, zoom_key);
            let center = pixel(&fit, 0.5, 0.5);
            assert!(center.r() < 80 && center.g() < 80 && center.b() < 80, "{engine:?}: центр не чёрный");
            let run_fit = dark_run_at_middle(&fit);
            let run_zoom = dark_run_at_middle(&zoom);
            assert!(run_fit >= 10, "{engine:?}: центральный квадрат слишком мал ({run_fit} px)");
            let ratio = run_zoom as f32 / run_fit as f32;
            assert!(
                (1.7..=2.3).contains(&ratio),
                "{engine:?}: содержимое не увеличилось вдвое: {run_fit} -> {run_zoom} px (x{ratio:.2})"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_zoom_region_matches_page_area_for_both_engines() {
        let (dir, path) = temp_pdf("region");
        let full = PageKey { id: 1, page: 0, w: 800, h: 600, thumb: false, view: FULL_VIEW };
        // (видимая часть, где в полной странице лежит её центр)
        let quadrants = [
            ([0u16, 0, 5000, 5000], 0.25f32, 0.25f32),
            ([5000, 0, 10000, 5000], 0.75, 0.25),
            ([0, 5000, 5000, 10000], 0.25, 0.75),
            ([5000, 5000, 10000, 10000], 0.75, 0.75),
        ];
        for engine in engines() {
            let whole = render_with(engine, &path, full);
            for (i, (view, fx, fy)) in quadrants.iter().enumerate() {
                let key = PageKey { id: 1, page: 0, w: 200, h: 150, thumb: false, view: *view };
                let region = render_with(engine, &path, key);
                let got = pixel(&region, 0.5, 0.5);
                let expected = pixel(&whole, *fx, *fy);
                assert!(
                    color_close(got, expected, 35),
                    "{engine:?}: квадрант {i} показывает {got:?}, а должен {expected:?}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_pan_moves_visible_region_for_both_engines() {
        let (dir, path) = temp_pdf("pan");
        for engine in engines() {
            let key = PageKey { id: 1, page: 0, w: 200, h: 150, thumb: false, view: [0, 0, 5000, 5000] };
            let left = render_with(engine, &path, key);
            let right = render_with(engine, &path, PageKey { view: [5000, 0, 10000, 5000], ..key });
            let l = pixel(&left, 0.5, 0.5);
            let r = pixel(&right, 0.5, 0.5);
            assert!(l.r() > 180 && l.g() < 70 && l.b() < 70, "{engine:?}: слева не красный: {l:?}");
            assert!(r.r() < 70 && r.g() > 120 && r.b() < 70, "{engine:?}: справа не зелёный: {r:?}");
            assert!(!color_close(l, r, 30), "{engine:?}: перемещение не изменило область");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdf_zoom_100_restores_full_page_for_both_engines() {
        let (dir, path) = temp_pdf("fit");
        let view = view_key(viewport(4.0 / 3.0, (400.0, 300.0), 1.0, (0.9, 0.1)));
        assert_eq!(view, FULL_VIEW, "при 100 % видна вся страница");
        for engine in engines() {
            let fit = render_with(engine, &path, PageKey { id: 1, page: 0, w: 400, h: 300, thumb: false, view });
            let whole = render_with(engine, &path, PageKey { id: 1, page: 0, w: 400, h: 300, thumb: false, view: FULL_VIEW });
            assert_eq!(fit.size, whole.size);
            assert_eq!(fit.pixels, whole.pixels, "{engine:?}: возврат к 100 % не совпал с исходной страницей");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pdfium_and_hayro_zoom_agree() {
        let (dir, path) = temp_pdf("compare");
        let key = PageKey { id: 1, page: 0, w: 400, h: 300, thumb: false, view: [2500, 2500, 7500, 7500] };
        let hayro = render_with(PdfEngine::Hayro, &path, key);
        let pdfium = render_with(PdfEngine::Pdfium, &path, key);
        assert_eq!(hayro.size, pdfium.size);
        let mut diff = 0u64;
        let mut n = 0u64;
        for (a, b) in hayro.pixels.iter().zip(pdfium.pixels.iter()) {
            diff += (a.r() as i32 - b.r() as i32).unsigned_abs() as u64;
            diff += (a.g() as i32 - b.g() as i32).unsigned_abs() as u64;
            diff += (a.b() as i32 - b.b() as i32).unsigned_abs() as u64;
            n += 3;
        }
        let mean = diff as f64 / n as f64;
        assert!(mean < 20.0, "PDFium и Hayro расходятся: {mean:.1} из 255");
        for engine in engines() {
            let c = pixel(&render_with(engine, &path, key), 0.5, 0.5);
            assert!(c.r() < 80 && c.g() < 80 && c.b() < 80, "{engine:?}: центр не чёрный");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_render_result_is_not_current_after_view_change() {
        let path = PathBuf::from("synthetic.pdf");
        let a = PageKey { id: 1, page: 0, w: 200, h: 150, thumb: false, view: FULL_VIEW };
        let b = PageKey { view: [2500, 2500, 7500, 7500], ..a };
        let mut q = Queue { pdf: Some(path.clone()), epoch: 1, ..Queue::default() };
        q.wanted.insert(a);
        assert!(result_is_current(&q, 1, &path, a));
        assert!(!result_is_current(&q, 0, &path, a), "старая версия очереди");
        q.wanted.remove(&a);
        q.wanted.insert(b);
        assert!(!result_is_current(&q, 1, &path, a), "сменился масштаб — старый результат не нужен");
        assert!(result_is_current(&q, 1, &path, b));
        q.pdf = Some(PathBuf::from("other.pdf"));
        assert!(!result_is_current(&q, 1, &path, b), "сменился документ");
    }

    #[test]
    fn renderer_want_tracks_current_page_and_view() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let r = Renderer::new(tx, || {}, "hayro");
        let path = PathBuf::from("synthetic.pdf");
        let a = PageKey { id: 1, page: 0, w: 200, h: 150, thumb: false, view: FULL_VIEW };
        let b = PageKey { view: [2500, 2500, 7500, 7500], ..a };
        r.want(&path, vec![a]);
        {
            let q = r.shared.queue.lock().unwrap();
            assert!(q.wanted.contains(&a));
        }
        r.want(&path, vec![b]);
        {
            let q = r.shared.queue.lock().unwrap();
            assert!(!q.wanted.contains(&a), "старый масштаб снят с ожидания");
            assert!(q.wanted.contains(&b));
        }
        r.cancel();
    }

    #[test]
    fn renderer_stop_async_confirms_worker_exit() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut r = Renderer::new(tx, || {}, "hayro");
        let done = r.stop_async().expect("потоки рендера запущены");
        assert!(
            done.recv_timeout(std::time::Duration::from_secs(5)).is_ok(),
            "потоки рендера не завершились"
        );
        assert!(r.stop_async().is_none(), "повторно ждать нечего");
    }

    /// Время рендера каждой страницы под 1920x1080 (или TEST_SIZE):
    /// TEST_PDF="a.pdf" cargo test --release bench_render -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench_render() {
        let path = PathBuf::from(std::env::var("TEST_PDF").unwrap());
        let t = Instant::now();
        let pdf = load_pdf(&path).unwrap();
        println!("загрузка: {} мс", t.elapsed().as_millis());
        // TEST_SIZE="3840x2160" — другой размер экрана.
        let size = std::env::var("TEST_SIZE").unwrap_or_else(|_| "1920x1080".into());
        let (w, h) = size.split_once('x').map(|(w, h)| (w.parse().unwrap(), h.parse().unwrap())).unwrap();
        for page in 0..pdf.pages().len() {
            let t = Instant::now();
            render_page(&pdf, PageKey { id: 0, page, w, h, thumb: false, view: FULL_VIEW }).unwrap();
            let full = t.elapsed().as_millis();
            // Увеличение 300 % — кусок в центре.
            let tz = Instant::now();
            let view = view_key(viewport(16.0 / 9.0, (w as f32, h as f32), 3.0, (0.5, 0.5)));
            let img = render_page(&pdf, PageKey { id: 0, page, w, h, thumb: false, view }).unwrap();
            println!("  целиком {full} мс; 300 %: {} мс, {}x{}", tz.elapsed().as_millis(), img.size[0], img.size[1]);
            println!("страница {}: {} мс", page + 1, t.elapsed().as_millis());
        }
    }
}

// Stage 8: preparation, image decoding, caching, and queue event delivery.
// These tests drive real file formats using isolated temporary files, without native windows.
#[cfg(test)]
mod stage8_tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("presentator_stage8_render_{}", crate::network::net::unique_prefix()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn file(&self, name: &str) -> PathBuf { self.0.join(name) }
    }
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn small_img() -> ColorImage {
        ColorImage::from_rgba_unmultiplied([2, 2], &[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ])
    }

    fn test_key(thumb: bool) -> PageKey {
        PageKey { id: 2, page: 3, w: 12, h: 8, thumb, view: FULL_VIEW }
    }

    #[test]
    fn prepare_image_reports_one_page() {
        let scratch = Scratch::new();
        let path = scratch.file("slide.png");
        std::fs::write(&path, include_bytes!("../../../assets/icon_256.png")).unwrap();
        let (pdf, pages, size) = prepare_inner(&path).unwrap();
        assert!(pdf.is_none());
        assert_eq!(pages, 1);
        assert_eq!(size, None);
    }

    #[test]
    fn prepare_image_invalid_pixels_are_rejected() {
        let scratch = Scratch::new();
        let path = scratch.file("broken.png");
        std::fs::write(&path, b"not an image").unwrap();
        assert!(prepare_inner(&path).is_err());
    }

    #[test]
    fn prepare_ppt_and_video_only_need_readable_files() {
        let scratch = Scratch::new();
        for name in ["legacy.ppt", "legacy.pps", "movie.mp4", "movie.webm"] {
            let path = scratch.file(name);
            std::fs::write(&path, b"fixture").unwrap();
            assert!(matches!(prepare_inner(&path), Ok((None, 0, None))), "{name}");
        }
    }

    #[test]
    fn prepare_missing_video_and_unknown_extension_rejected() {
        let scratch = Scratch::new();
        assert!(prepare_inner(&scratch.file("missing.mp4")).is_err());
        assert!(prepare_inner(&scratch.file("unsupported.xyz")).is_err());
    }

    #[test]
    fn prepare_invalid_pptx_and_pdf_report_errors() {
        let scratch = Scratch::new();
        for name in ["invalid.pptx", "invalid.pdf"] {
            let path = scratch.file(name);
            std::fs::write(&path, b"not a valid document").unwrap();
            assert!(prepare_inner(&path).is_err(), "{name}");
        }
    }

    #[test]
    fn background_preparation_reports_result_from_thread() {
        let scratch = Scratch::new();
        let path = scratch.file("unreadable.png");
        let (tx, rx) = mpsc::channel();
        prepare_in_background(47, path, tx, || {});
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Out::Prepared { id: 47, result: Err(_), linked } => assert!(linked.is_empty()),
            _ => panic!("expected preparation error"),
        }
    }

    #[test]
    fn background_preparation_valid_image_returns_ready_page() {
        let scratch = Scratch::new();
        let path = scratch.file("valid.png");
        std::fs::write(&path, include_bytes!("../../../assets/icon_256.png")).unwrap();
        let (tx, rx) = mpsc::channel();
        prepare_in_background(48, path, tx, || {});
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Out::Prepared { id: 48, result: Ok((None, 1)), linked } => assert!(linked.is_empty()),
            _ => panic!("expected ready image"),
        }
    }

    #[test]
    fn load_image_returns_frames_and_thumbnail() {
        let scratch = Scratch::new();
        let path = scratch.file("photo.png");
        std::fs::write(&path, include_bytes!("../../../assets/icon_256.png")).unwrap();
        let (tx, rx) = mpsc::channel();
        load_image(81, 11, path, 1024, tx, || {});
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Out::Image { gen: 11, result: Ok(frames) } => assert_eq!(frames.len(), 1),
            _ => panic!("expected decoded image"),
        }
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Out::Thumb { id: 81, page: 0, image, jpg } => {
                assert!(!jpg.is_empty());
                assert!(image.size[0] <= THUMB_W as usize);
                assert!(image.size[1] <= THUMB_H as usize);
            }
            _ => panic!("expected image thumbnail"),
        }
    }

    #[test]
    fn load_image_failure_emits_no_thumbnail() {
        let scratch = Scratch::new();
        let (tx, rx) = mpsc::channel();
        load_image(81, 12, scratch.file("missing.png"), 1024, tx, || {});
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Out::Image { gen: 12, result: Err(_), .. })));
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn load_thumb_supports_valid_bytes_without_extension_assumption() {
        let scratch = Scratch::new();
        let path = scratch.file("slide.jpg");
        std::fs::write(&path, include_bytes!("../../../assets/icon_256.png")).unwrap();
        let (tx, rx) = mpsc::channel();
        load_thumb(17, 5, path, tx, || {});
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Out::Thumb { id: 17, page: 5, image, jpg } => {
                assert_eq!(image.size, [256, 256]);
                assert!(!jpg.is_empty());
            }
            _ => panic!("expected valid thumbnail"),
        }
    }

    #[test]
    fn load_thumb_reports_error_for_missing_file() {
        let scratch = Scratch::new();
        let (tx, rx) = mpsc::channel();
        load_thumb(17, 4, scratch.file("missing.jpg"), tx, || {});
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Out::ThumbErr { id: 17, page: 4 })));
    }

    #[test]
    fn load_ppt_zoom_can_decode_png_image() {
        let scratch = Scratch::new();
        let path = scratch.file("zoom.png");
        std::fs::write(&path, include_bytes!("../../../assets/icon_256.png")).unwrap();
        let (tx, rx) = mpsc::channel();
        load_ppt_zoom(18, 3, path, tx, || {});
        match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
            Out::PptZoom { gen: 18, page: 3, image: Ok(img) } => assert_eq!(img.size, [256, 256]),
            _ => panic!("expected decoded zoom image"),
        }
    }

    #[test]
    fn load_ppt_zoom_reports_missing_file() {
        let scratch = Scratch::new();
        let (tx, rx) = mpsc::channel();
        load_ppt_zoom(19, 1, scratch.file("missing.jpg"), tx, || {});
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Out::PptZoom { gen: 19, page: 1, image: Err(_) })));
    }

    #[test]
    fn thumbnail_encoding_and_resize_preserve_dimensions() {
        let thumb = thumb_of(&small_img()).unwrap();
        assert_eq!(thumb.0.size, [2, 2]);
        assert!(!thumb.1.is_empty());
        assert!(to_jpeg(&small_img()).unwrap().len() > 10);
    }

    #[test]
    fn thumbnail_large_image_is_downscaled() {
        let img = ColorImage::from_rgba_unmultiplied([1000, 500], &vec![255; 1000 * 500 * 4]);
        let (thumb, jpg) = thumb_of(&img).unwrap();
        assert!(thumb.size[0] <= THUMB_W as usize);
        assert!(thumb.size[1] <= THUMB_H as usize);
        assert!(!jpg.is_empty());
    }

    #[test]
    fn deliver_page_event_only_for_current_epoch() {
        let shared = Shared { queue: Mutex::new(Queue::default()), cv: Condvar::new(), stop: AtomicBool::new(false), hayro_doc: Mutex::new(None), prepare_workers: Mutex::new(Vec::new()) };
        let path = PathBuf::from("stage8.pdf");
        {
            let mut q = shared.queue.lock().unwrap();
            q.epoch = 5;
            q.pdf = Some(path.clone());
            q.wanted.insert(test_key(false));
        }
        let (tx, rx) = mpsc::channel();
        deliver(&shared, &tx, &|| {}, test_key(false), &path, 4, Ok(small_img()));
        assert!(rx.try_recv().is_err());
        deliver(&shared, &tx, &|| {}, test_key(false), &path, 5, Ok(small_img()));
        assert!(matches!(rx.try_recv(), Ok(Out::Page { key, .. }) if key.page == 3));
    }

    #[test]
    fn deliver_page_failure_keeps_key_and_message() {
        let shared = Shared { queue: Mutex::new(Queue::default()), cv: Condvar::new(), stop: AtomicBool::new(false), hayro_doc: Mutex::new(None), prepare_workers: Mutex::new(Vec::new()) };
        let path = PathBuf::from("stage8.pdf");
        shared.queue.lock().unwrap().pdf = Some(path.clone());
        shared.queue.lock().unwrap().wanted.insert(test_key(false));
        let (tx, rx) = mpsc::channel();
        deliver(&shared, &tx, &|| {}, test_key(false), &path, 0, Err("bad page".into()));
        assert!(matches!(rx.try_recv(), Ok(Out::PageErr { key, msg }) if key.page == 3 && msg == "bad page"));
    }

    #[test]
    fn deliver_drops_result_not_requested_anymore() {
        let shared = Shared { queue: Mutex::new(Queue::default()), cv: Condvar::new(), stop: AtomicBool::new(false), hayro_doc: Mutex::new(None), prepare_workers: Mutex::new(Vec::new()) };
        let path = PathBuf::from("stage8.pdf");
        {
            let mut q = shared.queue.lock().unwrap();
            q.pdf = Some(path.clone());
            // Ключ больше не запрашивался (сменился масштаб/страница) — результат не доставляем.
        }
        let (tx, rx) = mpsc::channel();
        deliver(&shared, &tx, &|| {}, test_key(false), &path, 0, Ok(small_img()));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn deliver_thumbnail_on_success_and_error() {
        let shared = Shared { queue: Mutex::new(Queue::default()), cv: Condvar::new(), stop: AtomicBool::new(false), hayro_doc: Mutex::new(None), prepare_workers: Mutex::new(Vec::new()) };
        let path = PathBuf::from("stage8.pdf");
        shared.queue.lock().unwrap().pdf = Some(path.clone());
        shared.queue.lock().unwrap().wanted.insert(test_key(true));
        let (tx, rx) = mpsc::channel();
        deliver(&shared, &tx, &|| {}, test_key(true), &path, 0, Ok(small_img()));
        assert!(matches!(rx.try_recv(), Ok(Out::Thumb { id: 2, page: 3, .. })));
        deliver(&shared, &tx, &|| {}, test_key(true), &path, 0, Err("bad thumb".into()));
        assert!(matches!(rx.try_recv(), Ok(Out::ThumbErr { id: 2, page: 3 })));
    }

    #[test]
    fn relative_links_decode_utf8_and_reject_bad_escapes() {
        let target = crate::materials::pptx_analysis::resolve_local_target(Path::new("deck/one.pptx"), "../media/%D1%82%D0%B5%D1%81%D1%82%20clip.mp4").unwrap();
        assert_eq!(target.file_name().unwrap().to_string_lossy(), "тест clip.mp4");
        assert!(crate::materials::pptx_analysis::resolve_local_target(Path::new("deck/one.pptx"), "a%Q2.mp4").is_err());
    }

    #[test]
    fn linked_media_missing_archive_returns_empty_list() {
        let scratch = Scratch::new();
        assert!(linked_media(&scratch.file("gone.pptx")).is_empty());
        let invalid = scratch.file("invalid.pptx");
        std::fs::write(&invalid, b"not zip").unwrap();
        assert!(linked_media(&invalid).is_empty());
    }

    #[test]
    fn viewport_rejects_nan_aspect_and_tiny_screens() {
        let view = viewport(f32::NAN, (0.0, 0.0), 2.0, (0.5, 0.5));
        assert!(view.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
        let key = view_key([-1.0, 0.49999, 2.0, 1.0]);
        assert_eq!(key, [0, 5000, 10000, 10000]);
    }

    #[test]
    fn pdf_engine_labels_match_serialized_preference() {
        assert_eq!(PdfEngine::Pdfium.label(), "PDFium");
        assert_eq!(PdfEngine::Hayro.label(), "Hayro");
        assert_eq!(PdfEngine::Hayro.as_str(), "hayro");
    }

    fn minimal_test_pdf() -> Vec<u8> {
        use std::fmt::Write as _;

        let stream = b"0.2 0.4 0.8 rg 0 0 72 54 re f";
        let objects = [
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 72 54] /Resources << >> /Contents 4 0 R >>".to_vec(),
            [format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes(), stream.to_vec(), b"\nendstream".to_vec()].concat(),
        ];

        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::with_capacity(objects.len());
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            pdf.extend_from_slice(object);
            pdf.extend_from_slice(b"\nendobj\n");
        }

        let xref = pdf.len();
        let mut tail = String::new();
        writeln!(&mut tail, "xref\n0 {}", objects.len() + 1).unwrap();
        tail.push_str("0000000000 65535 f \n");
        for offset in offsets {
            writeln!(&mut tail, "{offset:010} 00000 n ").unwrap();
        }
        write!(&mut tail, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).unwrap();
        pdf.extend_from_slice(tail.as_bytes());
        pdf
    }

    #[test]
    fn hayro_render_recovers_after_corrupt_pdf() {
        use std::sync::mpsc;

        let scratch = Scratch::new();
        let broken = scratch.file("broken.pdf");
        let valid = scratch.file("valid.pdf");
        std::fs::write(&broken, b"not a PDF document").unwrap();
        std::fs::write(&valid, minimal_test_pdf()).unwrap();

        let (tx, rx) = mpsc::channel();
        let renderer = Renderer::new(tx.clone(), || {}, "hayro");
        assert_eq!(renderer.engine(), PdfEngine::Hayro);

        let bad_key = PageKey { id: 1401, page: 0, w: 144, h: 108, thumb: false, view: FULL_VIEW };
        renderer.want(&broken, vec![bad_key]);
        match rx.recv_timeout(Duration::from_secs(15)).expect("corrupt PDF render timeout") {
            Out::PageErr { key, msg } => {
                assert_eq!(key, bad_key);
                assert!(!msg.trim().is_empty());
            }
            _ => panic!("corrupt PDF must report PageErr"),
        }

        let good_key = PageKey { id: 1402, page: 0, w: 144, h: 108, thumb: false, view: FULL_VIEW };
        renderer.want(&valid, vec![good_key]);
        match rx.recv_timeout(Duration::from_secs(15)).expect("render recovery timeout") {
            Out::Page { key, image } => {
                assert_eq!(key, good_key);
                assert!(image.size[0] > 0 && image.size[1] > 0);
                assert!(image.pixels.iter().any(|pixel| pixel.r() != 255 || pixel.g() != 255 || pixel.b() != 255));
            }
            Out::PageErr { msg, .. } => panic!("valid PDF failed after recovery: {msg}"),
            _ => panic!("valid PDF must produce a rendered page"),
        }
        renderer.cancel();
    }
    #[test]
    fn cancel_releases_hayro_document_cache() {
        let scratch = Scratch::new();
        let path = scratch.file("cancel.pdf");
        std::fs::write(&path, minimal_test_pdf()).unwrap();
        let (tx, rx) = mpsc::channel();
        let renderer = Renderer::new(tx, || {}, "hayro");
        let key = PageKey { id: 8700, page: 0, w: 144, h: 108, thumb: false, view: FULL_VIEW };
        renderer.want(&path, vec![key]);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(15)), Ok(Out::Page { key: actual, .. }) if actual == key));
        assert!(renderer.shared.hayro_doc.lock().unwrap().is_some());
        renderer.cancel();
        assert!(renderer.shared.hayro_doc.lock().unwrap().is_none(), "Close должен освобождать документ Hayro");
    }

    #[test]
    fn pdfium_cancel_allows_rename_and_reopen() {
        let scratch = Scratch::new();
        let path = scratch.file("cancel.pdf");
        std::fs::write(&path, minimal_test_pdf()).unwrap();
        let (tx, rx) = mpsc::channel();
        let mut renderer = Renderer::new(tx, || {}, "pdfium");
        assert_eq!(renderer.engine(), PdfEngine::Pdfium, "{:?}", renderer.pdfium_error());
        let key = PageKey { id: 8701, page: 0, w: 144, h: 108, thumb: false, view: FULL_VIEW };
        renderer.want(&path, vec![key]);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(15)), Ok(Out::Page { key: actual, .. }) if actual == key));
        renderer.cancel();

        let renamed = scratch.file("released.pdf");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut last_error = None;
        while std::time::Instant::now() < deadline {
            match std::fs::rename(&path, &renamed) {
                Ok(()) => {
                    last_error = None;
                    break;
                }
                Err(error) => {
                    last_error = Some(error);
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
        assert!(last_error.is_none(), "PDFium удержал файл после Close: {last_error:?}");

        renderer.want(&renamed, vec![key]);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(15)), Ok(Out::Page { key: actual, .. }) if actual == key));
        renderer.stop_async().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
    }

    #[test]
    fn hayro_bad_page_then_crop_and_full_render_on_same_renderer() {
        let scratch = Scratch::new();
        let path = scratch.file("recovery.pdf");
        std::fs::write(&path, minimal_test_pdf()).unwrap();
        let (tx, rx) = mpsc::channel();
        let renderer = Renderer::new(tx, || {}, "hayro");
        for cycle in 0..3 {
            let bad = PageKey { id: 1500 + cycle, page: 99, w: 144, h: 108, thumb: false, view: FULL_VIEW };
            renderer.want(&path, vec![bad]);
            match rx.recv_timeout(Duration::from_secs(15)).expect("bad-page timeout") {
                Out::PageErr { key, msg } => { assert_eq!(key, bad); assert!(!msg.trim().is_empty()); }
                _ => panic!("out-of-range page must fail"),
            }
            for view in [[2500, 2500, 7500, 7500], FULL_VIEW] {
                let good = PageKey { page: 0, view, ..bad };
                renderer.want(&path, vec![good]);
                match rx.recv_timeout(Duration::from_secs(15)).expect("recovery render timeout") {
                    Out::Page { key, image } => {
                        assert_eq!(key, good);
                        assert_eq!(image.size, [144, 108]);
                        assert_eq!(image.pixels.len(), 144 * 108);
                        let center = image.pixels[54 * 144 + 72];
                        assert!(center.b() > center.r(), "expected blue fixture content");
                    }
                    _ => panic!("worker must render crop and full page after page error"),
                }
            }
        }
        renderer.cancel();
    }

    #[test]
    fn hayro_thumbnail_error_then_jpeg_delivery() {
        let scratch = Scratch::new();
        let path = scratch.file("thumbnail.pdf");
        std::fs::write(&path, minimal_test_pdf()).unwrap();
        let (tx, rx) = mpsc::channel();
        let renderer = Renderer::new(tx, || {}, "hayro");
        let bad = PageKey { id: 1550, page: 99, w: 144, h: 108, thumb: true, view: FULL_VIEW };
        renderer.want(&path, vec![bad]);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(15)), Ok(Out::ThumbErr { id: 1550, page: 99 })));
        renderer.want(&path, vec![PageKey { page: 0, ..bad }]);
        match rx.recv_timeout(Duration::from_secs(15)).expect("thumbnail recovery timeout") {
            Out::Thumb { id, page, image, jpg } => {
                assert_eq!((id, page), (1550, 0));
                assert_eq!(image.size, [144, 108]);
                let decoded = image::load_from_memory(&jpg).expect("thumbnail must be valid JPEG");
                assert_eq!((decoded.width(), decoded.height()), (144, 108));
            }
            _ => panic!("worker must deliver a JPEG thumbnail after ThumbErr"),
        }
        renderer.cancel();
    }

}

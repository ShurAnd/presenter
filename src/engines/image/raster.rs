//! Удалённый показ PowerPoint как последовательности статических PNG.
//!
//! RasterRuntime не запускает PowerPoint и COM. Один фоновый worker получает
//! проверенный через cache worker PNG, удерживает его от вытеснения на время
//! декодирования и отдаёт готовую текстуру GUI. Желаемый слайд всегда один:
//! запоздалые результаты не меняют фактически показанный кадр.

use crate::*;
use crate::fleet::agent::RasterResolver;
use crate::fleet::raster::{
    RasterSlideMetadata, RasterSlideQuery, RASTER_EXPORT_VERSION, RASTER_PROFILE_1920X1080,
};
use crate::fleet::protocol::FileMeta;
use crate::fleet::transfer::SharedCache;
use std::collections::HashMap;
use std::sync::mpsc::SyncSender;
use std::sync::Mutex;

/// Слабые планшеты 4 ГБ: текущий, следующий, предыдущий и показанный кадры.
/// 1920×1080 RGBA занимает около 8,3 МиБ, поэтому общий предел консервативен.
const RASTER_TEXTURE_LIMIT: usize = 4;
const RASTER_TEXTURE_BYTES_LIMIT: u64 = 64 * 1024 * 1024;
const RASTER_MAX_SIDE: u32 = 4096;
const RASTER_WAKE_INTERVAL: Duration = Duration::from_millis(100);

pub(crate) enum RasterEvent {
    Ready { total: u32 },
    Failed { slide: u32, error: String },
}

struct RasterTexture {
    texture: egui::TextureHandle,
    bytes: u64,
}

struct RasterDecoded {
    slide: u32,
    total: u32,
    image: egui::ColorImage,
}

enum RasterWorkEvent {
    Ready(RasterDecoded),
    Failed { slide: u32, error: String },
}

/// Снимает pin ровно после чтения и декодирования файла. Если worker
/// останавливается или результат больше не нужен, Drop всё равно освободит
/// удержание; вызывающая сторона не может забыть это сделать.
struct PinnedFile {
    cache: SharedCache,
    sha256: String,
}

impl Drop for PinnedFile {
    fn drop(&mut self) {
        let mut cache = self.cache.lock().unwrap_or_else(|error| error.into_inner());
        cache.unpin(&self.sha256);
    }
}

pub(crate) struct RasterRuntime {
    gen: u64,
    presentation_sha256: String,
    desired: u32,
    shown: Option<u32>,
    total: Option<u32>,
    wake: SyncSender<()>,
    wanted: Arc<Mutex<Option<Vec<u32>>>>,
    stop: Arc<AtomicBool>,
    rx: Receiver<RasterWorkEvent>,
    worker: Option<std::thread::JoinHandle<bool>>,
    textures: HashMap<u32, RasterTexture>,
    shown_texture: Option<egui::TextureHandle>,
    last_error: Option<String>,
}

impl RasterRuntime {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        gen: u64,
        presentation: &FileMeta,
        profile: String,
        export_version: u32,
        initial_slide: u32,
        total: Option<u32>,
        resolver: RasterResolver,
        cache: Option<SharedCache>,
    ) -> Result<Self, String> {
        if profile != RASTER_PROFILE_1920X1080 {
            return Err(format!("Raster-профиль «{profile}» не поддерживается"));
        }
        if export_version != RASTER_EXPORT_VERSION {
            return Err(format!(
                "версия Raster-экспорта {export_version} не поддерживается (нужна {RASTER_EXPORT_VERSION})"
            ));
        }
        if initial_slide == 0 {
            return Err("начальная позиция Raster не задана".into());
        }
        if total.is_some_and(|total| total == 0 || initial_slide > total) {
            return Err(format!("слайд {initial_slide} вне диапазона Raster-презентации"));
        }
        let cache = cache.ok_or_else(|| "кэш Agent недоступен для Raster".to_string())?;
        let total = total.or_else(|| {
            let cache = cache.lock().unwrap_or_else(|error| error.into_inner());
            cache
                .raster_manifest(&presentation.sha256, &profile, export_version)
                .map(|manifest| manifest.total_slides)
        });
        if total.is_some_and(|total| initial_slide > total) {
            return Err(format!("слайд {initial_slide} вне диапазона Raster-презентации"));
        }
        let presentation_sha256 = presentation.sha256.to_ascii_lowercase();
        let (wake, wake_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let wanted = Arc::new(Mutex::new(None::<Vec<u32>>));
        let stop = Arc::new(AtomicBool::new(false));
        let (out_tx, rx) = channel();
        let worker_wanted = wanted.clone();
        let worker_stop = stop.clone();
        let worker_sha = presentation_sha256.clone();
        let worker_profile = profile.clone();
        let worker = std::thread::Builder::new()
            .name("agent-raster".into())
            .spawn(move || {
                loop {
                    if worker_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let queue = worker_wanted
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .take();
                    let Some(queue) = queue else {
                        match wake_rx.recv_timeout(RASTER_WAKE_INTERVAL) {
                            Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    };
                    for slide in queue {
                        if worker_stop.load(Ordering::SeqCst) {
                            break;
                        }
                        // Новое намерение заменяет оставшуюся очередь. Уже
                        // начатое декодирование завершится, но GUI отбросит его,
                        // если слайд больше не является желаемым.
                        if worker_wanted
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .is_some()
                        {
                            break;
                        }
                        let event = decode_slide(
                            &resolver,
                            &cache,
                            &worker_sha,
                            &worker_profile,
                            export_version,
                            slide,
                        );
                        if out_tx.send(event).is_err() {
                            return true;
                        }
                    }
                }
                true
            })
            .map_err(|error| format!("не удалось запустить Raster worker: {error}"))?;
        let mut runtime = Self {
            gen,
            presentation_sha256,
            desired: initial_slide,
            shown: None,
            total,
            wake,
            wanted,
            stop,
            rx,
            worker: Some(worker),
            textures: HashMap::new(),
            shown_texture: None,
            last_error: None,
        };
        runtime.request(initial_slide)?;
        Ok(runtime)
    }

    pub(crate) fn shown(&self) -> Option<u32> {
        self.shown
    }

    pub(crate) fn total(&self) -> Option<u32> {
        self.total
    }

    pub(crate) fn request(&mut self, slide: u32) -> Result<(), String> {
        if slide == 0 || self.total.is_some_and(|total| slide > total) {
            return Err("номер слайда вне диапазона Raster".into());
        }
        self.desired = slide;
        self.last_error = None;
        let mut queue = Vec::new();
        if !self.textures.contains_key(&slide) {
            queue.push(slide);
        }
        if let Some(total) = self.total {
            for neighbor in [slide.saturating_add(1), slide.saturating_sub(1)] {
                if neighbor >= 1
                    && neighbor <= total
                    && neighbor != slide
                    && !self.textures.contains_key(&neighbor)
                {
                    queue.push(neighbor);
                }
            }
        }
        if !queue.is_empty() {
            *self.wanted.lock().unwrap_or_else(|error| error.into_inner()) = Some(queue);
            let _ = self.wake.try_send(());
        } else {
            // Отменяем ещё не начатую старую очередь; уже начатое декодирование
            // завершится, но не станет текущим кадром.
            *self.wanted.lock().unwrap_or_else(|error| error.into_inner()) = None;
        }
        self.trim();
        Ok(())
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context, gen: u64) -> Vec<RasterEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.rx.try_recv() {
            match event {
                RasterWorkEvent::Ready(decoded) => {
                    if gen != self.gen {
                        continue;
                    }
                    self.total = Some(decoded.total);
                    let bytes = decoded.image.size[0]
                        .saturating_mul(decoded.image.size[1])
                        .saturating_mul(4) as u64;
                    let texture = ctx.load_texture(
                        format!(
                            "agent-raster-{gen}-{}-{}",
                            &self.presentation_sha256[..self.presentation_sha256.len().min(12)],
                            decoded.slide
                        ),
                        decoded.image,
                        egui::TextureOptions::LINEAR,
                    );
                    self.textures.insert(decoded.slide, RasterTexture { texture, bytes });
                    self.trim();
                    if decoded.slide == self.desired {
                        self.last_error = None;
                        events.push(RasterEvent::Ready { total: decoded.total });
                    }
                }
                RasterWorkEvent::Failed { slide, error } => {
                    if slide == self.desired {
                        self.last_error = Some(error.clone());
                        events.push(RasterEvent::Failed { slide, error });
                    }
                }
            }
        }
        events
    }

    /// Слайд для сцены: готовый целевой, иначе последний показанный. Пока
    /// новый PNG не декодирован, предыдущий кадр остаётся на экране.
    pub(crate) fn texture(&self) -> Option<(u32, egui::TextureHandle, bool)> {
        if let Some(entry) = self.textures.get(&self.desired) {
            return Some((self.desired, entry.texture.clone(), true));
        }
        self.shown.and_then(|slide| {
            self.shown_texture
                .clone()
                .map(|texture| (slide, texture, false))
        })
    }

    /// Подтверждение только после фактической отрисовки кадра на сцене.
    pub(crate) fn confirm_presented(&mut self, slide: u32, texture: egui::TextureHandle) -> Option<u32> {
        if slide != self.desired
            || self.shown == Some(slide)
            || !self.textures.contains_key(&slide)
        {
            return None;
        }
        self.shown = Some(slide);
        self.shown_texture = Some(texture);
        self.last_error = None;
        self.prefetch_neighbors();
        Some(slide)
    }

    /// После подтверждения кадра готовим соседей. Это не меняет желаемый
    /// слайд и не создаёт поток на каждый переход: очередь одна и ограничена.
    fn prefetch_neighbors(&mut self) {
        let Some(total) = self.total else { return };
        let slide = self.desired;
        let mut queue = Vec::new();
        for neighbor in [slide.saturating_add(1), slide.saturating_sub(1)] {
            if neighbor >= 1 && neighbor <= total && neighbor != slide && !self.textures.contains_key(&neighbor) {
                queue.push(neighbor);
            }
        }
        if queue.is_empty() {
            return;
        }
        *self.wanted.lock().unwrap_or_else(|error| error.into_inner()) = Some(queue);
        let _ = self.wake.try_send(());
    }

    fn trim(&mut self) {
        let desired = self.desired;
        let shown = self.shown;
        self.textures.retain(|slide, _| {
            *slide == desired || Some(*slide) == shown || slide.abs_diff(desired) <= 1
        });
        let mut bytes = self.textures.values().map(|entry| entry.bytes).sum::<u64>();
        while self.textures.len() > RASTER_TEXTURE_LIMIT || bytes > RASTER_TEXTURE_BYTES_LIMIT {
            let Some(victim) = self
                .textures
                .keys()
                .filter(|slide| **slide != desired && Some(**slide) != shown)
                .max_by_key(|slide| slide.abs_diff(desired))
                .copied()
            else {
                break;
            };
            if let Some(entry) = self.textures.remove(&victim) {
                bytes = bytes.saturating_sub(entry.bytes);
            }
        }
    }

    #[cfg(test)]
    fn texture_stats(&self) -> (usize, u64) {
        (
            self.textures.len(),
            self.textures.values().map(|entry| entry.bytes).sum(),
        )
    }

    pub(crate) fn stop_async(&mut self) -> Option<Receiver<()>> {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.wake.try_send(());
        let worker = self.worker.take()?;
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new()
            .name("agent-raster-release".into())
            .spawn(move || {
                if matches!(worker.join(), Ok(true)) {
                    let _ = tx.send(());
                }
            });
        Some(rx)
    }
}

impl Drop for RasterRuntime {
    fn drop(&mut self) {
        let _ = self.stop_async();
    }
}

fn decode_slide(
    resolver: &RasterResolver,
    cache: &SharedCache,
    presentation_sha256: &str,
    profile: &str,
    export_version: u32,
    slide: u32,
) -> RasterWorkEvent {
    let query = RasterSlideQuery::new(presentation_sha256, slide, profile, export_version);
    let reply = resolver.resolve_pinned(query);
    let candidate = match reply.recv() {
        Ok(Ok(candidate)) => candidate,
        Ok(Err(error)) => return RasterWorkEvent::Failed { slide, error },
        Err(_) => {
            return RasterWorkEvent::Failed {
                slide,
                error: "cache worker прервал проверку Raster-слайда".into(),
            }
        }
    };
    let metadata = candidate.metadata.clone();
    let pinned = PinnedFile {
        cache: cache.clone(),
        sha256: metadata.image_sha256.clone(),
    };
    if metadata.slide != slide {
        return RasterWorkEvent::Failed {
            slide,
            error: "Raster-манифест вернул другой номер слайда".into(),
        };
    }
    let event = decode_candidate(&candidate.path, &metadata, presentation_sha256, profile, export_version)
        .map(|(total, image)| RasterWorkEvent::Ready(RasterDecoded { slide, total, image }))
        .unwrap_or_else(|error| RasterWorkEvent::Failed { slide, error });
    drop(pinned);
    event
}

fn decode_candidate(
    path: &Path,
    metadata: &RasterSlideMetadata,
    presentation_sha256: &str,
    profile: &str,
    export_version: u32,
) -> Result<(u32, egui::ColorImage), String> {
    metadata.validate()?;
    if !metadata
        .presentation_sha256
        .eq_ignore_ascii_case(presentation_sha256)
        || metadata.profile != profile
        || metadata.export_version != export_version
    {
        return Err("Raster-слайд относится к другому источнику или профилю".into());
    }
    if metadata.width > RASTER_MAX_SIDE
        || metadata.height > RASTER_MAX_SIDE
        || u64::from(metadata.width).saturating_mul(u64::from(metadata.height))
            > background::STATIC_IMAGE_MAX_PIXELS
    {
        return Err("Raster-слайд превышает допустимый размер изображения".into());
    }
    let image = background::load_static_file(path, RASTER_MAX_SIDE)?;
    if image.size[0] as u32 != metadata.width || image.size[1] as u32 != metadata.height {
        return Err(format!(
            "Raster-слайд имеет размер {}x{}, ожидался {}x{}",
            image.size[0], image.size[1], metadata.width, metadata.height
        ));
    }
    Ok((metadata.total_slides, image))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: usize, height: usize) -> egui::ColorImage {
        egui::ColorImage::from_rgba_unmultiplied([width, height], &vec![0u8; width * height * 4])
    }

    #[test]
    fn texture_cache_is_bounded_and_keeps_current_and_shown() {
        let ctx = egui::Context::default();
        let (wake, _wake_rx) = std::sync::mpsc::sync_channel(1);
        let (_tx, rx) = channel();
        let mut runtime = RasterRuntime {
            gen: 1,
            presentation_sha256: "a".repeat(64),
            desired: 10,
            shown: Some(9),
            total: Some(100),
            wake,
            wanted: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
            rx,
            worker: None,
            textures: HashMap::new(),
            shown_texture: None,
            last_error: None,
        };
        for slide in 1..=20u32 {
            let texture = ctx.load_texture(
                format!("raster-test-{slide}"),
                image(32, 18),
                egui::TextureOptions::LINEAR,
            );
            runtime.textures.insert(
                slide,
                RasterTexture {
                    texture,
                    bytes: 32 * 18 * 4,
                },
            );
        }
        runtime.shown_texture = runtime.textures.get(&9).map(|entry| entry.texture.clone());
        runtime.trim();
        let (count, bytes) = runtime.texture_stats();
        assert!(count <= RASTER_TEXTURE_LIMIT, "texture count {count}");
        assert!(bytes <= RASTER_TEXTURE_BYTES_LIMIT, "texture bytes {bytes}");
        assert!(runtime.textures.contains_key(&10), "целевой слайд вытеснен");
        assert!(runtime.textures.contains_key(&9), "показанный слайд вытеснен");
    }

    #[test]
    fn previous_texture_stays_until_new_slide_is_confirmed() {
        let ctx = egui::Context::default();
        let (wake, _wake_rx) = std::sync::mpsc::sync_channel(1);
        let (_tx, rx) = channel();
        let mut runtime = RasterRuntime {
            gen: 2,
            presentation_sha256: "b".repeat(64),
            desired: 2,
            shown: Some(1),
            total: Some(3),
            wake,
            wanted: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
            rx,
            worker: None,
            textures: HashMap::new(),
            shown_texture: None,
            last_error: None,
        };
        let first = ctx.load_texture("raster-first", image(8, 8), egui::TextureOptions::LINEAR);
        runtime.textures.insert(1, RasterTexture { texture: first.clone(), bytes: 256 });
        runtime.shown_texture = Some(first.clone());
        let (slide, _, desired) = runtime.texture().expect("предыдущий кадр");
        assert_eq!(slide, 1);
        assert!(!desired, "новый слайд ещё не готов");
        let second = ctx.load_texture("raster-second", image(8, 8), egui::TextureOptions::LINEAR);
        runtime.textures.insert(2, RasterTexture { texture: second.clone(), bytes: 256 });
        let (slide, _, desired) = runtime.texture().expect("целевой кадр");
        assert_eq!(slide, 2);
        assert!(desired);
        assert_eq!(runtime.confirm_presented(2, second.clone()), Some(2));
        assert_eq!(runtime.shown(), Some(2));
        assert_eq!(
            runtime.confirm_presented(2, second),
            None,
            "повторная отрисовка того же кадра не создаёт новое подтверждение"
        );
        assert_eq!(runtime.confirm_presented(1, first), None);
    }

    #[test]
    fn stale_decoded_slide_does_not_replace_desired_or_shown() {
        let ctx = egui::Context::default();
        let (wake, _wake_rx) = std::sync::mpsc::sync_channel(1);
        let (tx, rx) = channel();
        let mut runtime = RasterRuntime {
            gen: 3,
            presentation_sha256: "e".repeat(64),
            desired: 5,
            shown: Some(2),
            total: Some(10),
            wake,
            wanted: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
            rx,
            worker: None,
            textures: HashMap::new(),
            shown_texture: None,
            last_error: None,
        };
        let previous = ctx.load_texture("raster-previous", image(8, 8), egui::TextureOptions::LINEAR);
        runtime.textures.insert(2, RasterTexture { texture: previous.clone(), bytes: 256 });
        runtime.shown_texture = Some(previous);
        tx.send(RasterWorkEvent::Ready(RasterDecoded {
            slide: 8,
            total: 10,
            image: image(16, 16),
        })).unwrap();
        assert!(runtime.poll(&ctx, 3).is_empty(), "чужой слайд не подтверждается");
        let (slide, _, desired) = runtime.texture().expect("предыдущий кадр");
        assert_eq!(slide, 2);
        assert!(!desired);

        tx.send(RasterWorkEvent::Ready(RasterDecoded {
            slide: 5,
            total: 10,
            image: image(16, 16),
        })).unwrap();
        let events = runtime.poll(&ctx, 3);
        assert!(matches!(events.as_slice(), [RasterEvent::Ready { total: 10 }]));
        let (slide, texture, desired) = runtime.texture().expect("целевой кадр");
        assert_eq!(slide, 5);
        assert!(desired);
        assert_eq!(runtime.confirm_presented(5, texture), Some(5));
        assert_eq!(runtime.shown(), Some(5));
    }

    #[test]
    fn decode_real_png_checks_declared_dimensions() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/3.0/image_1920x1080.png");
        let metadata = RasterSlideMetadata {
            presentation_sha256: "f".repeat(64),
            slide: 1,
            total_slides: 1,
            profile: RASTER_PROFILE_1920X1080.into(),
            export_version: RASTER_EXPORT_VERSION,
            width: 1920,
            height: 1080,
            image_sha256: "a".repeat(64),
            image_size: 1,
        };
        let (total, image) = decode_candidate(
            &path,
            &metadata,
            &"f".repeat(64),
            RASTER_PROFILE_1920X1080,
            RASTER_EXPORT_VERSION,
        )
        .unwrap();
        assert_eq!(total, 1);
        assert_eq!(image.size, [1920, 1080]);
        let wrong = RasterSlideMetadata { width: 100, ..metadata };
        assert!(decode_candidate(
            &path,
            &wrong,
            &"f".repeat(64),
            RASTER_PROFILE_1920X1080,
            RASTER_EXPORT_VERSION,
        )
        .is_err());
    }

    #[test]
    fn requesting_an_already_shown_slide_cancels_a_stale_target() {
        let ctx = egui::Context::default();
        let (wake, _wake_rx) = std::sync::mpsc::sync_channel(1);
        let (_tx, rx) = channel();
        let mut runtime = RasterRuntime {
            gen: 4,
            presentation_sha256: "f".repeat(64),
            desired: 2,
            shown: Some(1),
            total: Some(3),
            wake,
            wanted: Arc::new(Mutex::new(Some(vec![2]))),
            stop: Arc::new(AtomicBool::new(false)),
            rx,
            worker: None,
            textures: HashMap::new(),
            shown_texture: None,
            last_error: None,
        };
        let first = ctx.load_texture("raster-shown", image(8, 8), egui::TextureOptions::LINEAR);
        let second = ctx.load_texture("raster-pending", image(8, 8), egui::TextureOptions::LINEAR);
        runtime.textures.insert(1, RasterTexture { texture: first.clone(), bytes: 256 });
        runtime.textures.insert(2, RasterTexture { texture: second, bytes: 256 });
        runtime.shown_texture = Some(first.clone());
        runtime.request(1).unwrap();
        let (slide, _texture, desired) = runtime.texture().expect("показанный слайд");
        assert_eq!(slide, 1);
        assert!(desired, "повторный запрос снова делает слайд целевым");
        assert!(runtime.wanted.lock().unwrap().is_none(), "старая очередь отменена");
    }

    #[test]
    fn pinned_guard_releases_verified_file_after_read() {
        let root = std::env::temp_dir().join(format!(
            "presentator_agent_raster_pin_{}",
            crate::network::net::unique_prefix()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let cache = std::sync::Arc::new(Mutex::new(
            crate::fleet::transfer::Cache::open(&root, std::sync::Arc::new(presentator_platform_windows::WindowsFileSafety)).unwrap(),
        ));
        let sha = "a".repeat(64);
        cache.lock().unwrap().pin(&sha);
        {
            let _guard = PinnedFile {
                cache: cache.clone(),
                sha256: sha.clone(),
            };
            assert!(cache.lock().unwrap().is_pinned(&sha));
        }
        assert!(!cache.lock().unwrap().is_pinned(&sha));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn decode_rejects_wrong_identity_and_size_mismatch() {
        let metadata = RasterSlideMetadata {
            presentation_sha256: "c".repeat(64),
            slide: 1,
            total_slides: 2,
            profile: RASTER_PROFILE_1920X1080.into(),
            export_version: RASTER_EXPORT_VERSION,
            width: 16,
            height: 9,
            image_sha256: "d".repeat(64),
            image_size: 1,
        };
        assert!(decode_candidate(Path::new("missing.png"), &metadata, &"c".repeat(64), RASTER_PROFILE_1920X1080, RASTER_EXPORT_VERSION).is_err());
        assert!(decode_candidate(Path::new("missing.png"), &metadata, &"e".repeat(64), RASTER_PROFILE_1920X1080, RASTER_EXPORT_VERSION).is_err());
        assert!(decode_candidate(Path::new("missing.png"), &metadata, &"c".repeat(64), "other", RASTER_EXPORT_VERSION).is_err());
    }
}

//! FIX №6.5.1: миниатюра первого кадра видео для вертикальной ленты Controller.
//!
//! Извлечение выполняет один ограниченный фоновый worker через Media
//! Foundation Source Reader. Он не создаёт видимого окна, не запускает
//! воспроизведение и звук, не относится к показу Agent и не требует включения
//! «Запускать материал у оператора». В очереди всегда только последний запрос:
//! устаревший результат отбрасывается по поколению.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

const THUMB_MAX_W: u32 = 640;
const THUMB_MAX_H: u32 = 360;
const MAX_SOURCE_PIXELS: u64 = 7680 * 4320;
const MAX_SAMPLES: usize = 120;
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct VideoThumbIdentity {
    pub path: PathBuf,
    pub len: u64,
    pub modified_ms: u128,
}

impl VideoThumbIdentity {
    pub(crate) fn from_path(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        Some(Self {
            path: path.to_path_buf(),
            len: meta.len(),
            modified_ms,
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct VideoThumb {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub(crate) struct VideoThumbResult {
    pub request_id: u64,
    pub identity: VideoThumbIdentity,
    pub result: Result<VideoThumb, String>,
}

struct Job {
    request_id: u64,
    identity: VideoThumbIdentity,
}

struct Slot {
    job: Option<Job>,
    stop: bool,
}

pub(crate) struct VideoThumbnailer {
    slot: Arc<(Mutex<Slot>, Condvar)>,
    latest: Arc<AtomicU64>,
    results: Receiver<VideoThumbResult>,
    result_tx: Sender<VideoThumbResult>,
    join: Option<std::thread::JoinHandle<()>>,
    next_id: u64,
    requested: Option<(u64, VideoThumbIdentity)>,
}

impl Default for VideoThumbnailer {
    fn default() -> Self {
        let (result_tx, results) = mpsc::channel();
        Self {
            slot: Arc::new((
                Mutex::new(Slot {
                    job: None,
                    stop: false,
                }),
                Condvar::new(),
            )),
            latest: Arc::new(AtomicU64::new(0)),
            results,
            result_tx,
            join: None,
            next_id: 0,
            requested: None,
        }
    }
}

impl VideoThumbnailer {
    /// Поставить последний запрос. Предыдущий незавершённый результат будет
    /// отброшен, даже если декодер ещё не вернул управление.
    pub(crate) fn request(&mut self, identity: VideoThumbIdentity) -> u64 {
        self.ensure_worker();
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let request_id = self.next_id;
        self.latest.store(request_id, Ordering::SeqCst);
        self.requested = Some((request_id, identity.clone()));
        let (lock, wake) = &*self.slot;
        let mut slot = lock.lock().unwrap_or_else(|e| e.into_inner());
        slot.job = Some(Job {
            request_id,
            identity,
        });
        drop(slot);
        wake.notify_one();
        crate::jlog!(
            "[MediaThumbnail] MEDIA_THUMBNAIL_REQUESTED request={request_id} path={}",
            self.requested
                .as_ref()
                .map(|(_, identity)| identity.path.display().to_string())
                .unwrap_or_default()
        );
        request_id
    }

    pub(crate) fn requested(&self) -> Option<&(u64, VideoThumbIdentity)> {
        self.requested.as_ref()
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.join.is_some()
    }

    pub(crate) fn is_current(&self, request_id: u64, identity: &VideoThumbIdentity) -> bool {
        self.latest.load(Ordering::SeqCst) == request_id
            && self
                .requested
                .as_ref()
                .is_some_and(|(current, current_identity)| {
                    *current == request_id && current_identity == identity
                })
    }

    /// Отменить запросы: кадр больше не нужен, поздний результат не применится.
    pub(crate) fn cancel_all(&mut self) {
        self.latest.store(0, Ordering::SeqCst);
        self.requested = None;
        let (lock, _) = &*self.slot;
        lock.lock().unwrap_or_else(|e| e.into_inner()).job = None;
    }

    pub(crate) fn poll(&mut self) -> Vec<VideoThumbResult> {
        let mut out = Vec::new();
        while let Ok(result) = self.results.try_recv() {
            out.push(result);
        }
        out
    }

    pub(crate) fn stop_async(&mut self) -> Option<Receiver<()>> {
        self.cancel_all();
        let (lock, wake) = &*self.slot;
        {
            let mut slot = lock.lock().unwrap_or_else(|e| e.into_inner());
            slot.stop = true;
        }
        wake.notify_all();
        let join = self.join.take()?;
        let (done_tx, done) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("video-thumb-stop".into())
            .spawn(move || {
                let _ = join.join();
                let _ = done_tx.send(());
            });
        Some(done)
    }

    fn ensure_worker(&mut self) {
        if self.join.is_some() {
            return;
        }
        let slot = self.slot.clone();
        let latest = self.latest.clone();
        let tx = self.result_tx.clone();
        match std::thread::Builder::new()
            .name("video-thumbnail".into())
            .spawn(move || thumbnail_worker(slot, latest, tx))
        {
            Ok(join) => self.join = Some(join),
            Err(error) => crate::jlog!("[MediaThumbnail] worker не запущен: {error}"),
        }
    }
}

impl Drop for VideoThumbnailer {
    fn drop(&mut self) {
        let (lock, wake) = &*self.slot;
        lock.lock()
            .unwrap_or_else(|e| e.into_inner())
            .stop = true;
        wake.notify_all();
    }
}

fn thumbnail_worker(
    slot: Arc<(Mutex<Slot>, Condvar)>,
    latest: Arc<AtomicU64>,
    tx: Sender<VideoThumbResult>,
) {
    thumbnail_worker_with(slot, latest, tx, extract_first_frame)
}

/// Единственный worker. Извлечение вынесено в замыкание, чтобы детерминированно
/// проверить зависший backend и поздний/устаревший результат без второго
/// декодирующего потока.
fn thumbnail_worker_with(
    slot: Arc<(Mutex<Slot>, Condvar)>,
    latest: Arc<AtomicU64>,
    tx: Sender<VideoThumbResult>,
    mut extract: impl FnMut(
        &VideoThumbIdentity,
        &AtomicU64,
        u64,
        Instant,
    ) -> Result<VideoThumb, String>,
) {
    loop {
        let job = {
            let (lock, wake) = &*slot;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            while state.job.is_none() && !state.stop {
                state = wake.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            if state.stop {
                return;
            }
            state.job.take()
        };
        let Some(job) = job else { continue };
        if latest.load(Ordering::SeqCst) != job.request_id {
            crate::jlog!(
                "[MediaThumbnail] MEDIA_THUMBNAIL_CANCELLED request={} reason=superseded_before_start",
                job.request_id
            );
            continue;
        }
        let started = Instant::now();
        // Синхронный ReadSample нельзя безопасно прервать из другого потока.
        // Worker остаётся единственным; после возврата из зависшего вызова
        // устаревший результат отбрасывается по latest, а следующий запрос
        // (slot.job) уже ждёт обработки. GUI не блокируется и показывает
        // placeholder, пока worker не освободится.
        let result = extract(&job.identity, &latest, job.request_id, started);
        if latest.load(Ordering::SeqCst) != job.request_id {
            crate::jlog!(
                "[MediaThumbnail] MEDIA_THUMBNAIL_CANCELLED request={} reason=stale_result",
                job.request_id
            );
            continue;
        }
        match &result {
            Ok(thumb) => crate::jlog!(
                "[MediaThumbnail] MEDIA_THUMBNAIL_READY request={} {}x{} elapsed_ms={}",
                job.request_id,
                thumb.width,
                thumb.height,
                started.elapsed().as_millis()
            ),
            Err(error) => crate::jlog!(
                "[MediaThumbnail] MEDIA_THUMBNAIL_FAILED request={} reason={error}",
                job.request_id
            ),
        }
        let _ = tx.send(VideoThumbResult {
            request_id: job.request_id,
            identity: job.identity,
            result,
        });
    }
}

fn cancelled(latest: &AtomicU64, request_id: u64) -> bool {
    latest.load(Ordering::SeqCst) != request_id
}

#[cfg(windows)]
fn extract_first_frame(
    identity: &VideoThumbIdentity,
    latest: &AtomicU64,
    request_id: u64,
    started: Instant,
) -> Result<VideoThumb, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        // RPC_E_CHANGED_MODE допустим: COM уже инициализирован этим потоком.
        if hr.is_err() && hr.0 != -2147417850 {
            return Err(format!("COM для миниатюры видео: {}", hr.message()));
        }
        let mf = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
        if let Err(error) = mf {
            CoUninitialize();
            return Err(format!("Media Foundation не запущен: {error}"));
        }
        let result = (|| -> Result<VideoThumb, String> {
            let mut attributes: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attributes, 3)
                .map_err(|e| format!("атрибуты Media Foundation: {e}"))?;
            let attributes = attributes.ok_or_else(|| "атрибуты Media Foundation не созданы".to_string())?;
            attributes
                .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                .map_err(|e| format!("видеообработка Media Foundation: {e}"))?;
            let wide: Vec<u16> = identity
                .path
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attributes)
                .map_err(|e| format!("видео недоступно для миниатюры: {e}"))?;
            let video_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(|e| format!("выбор видеопотока: {e}"))?;
            reader
                .SetStreamSelection(video_stream, true)
                .map_err(|e| format!("нет видеодорожки: {e}"))?;
            let native = reader
                .GetNativeMediaType(video_stream, 0)
                .map_err(|e| format!("формат видео недоступен: {e}"))?;
            let frame_size = native
                .GetUINT64(&MF_MT_FRAME_SIZE)
                .map_err(|_| "видео не сообщило размер кадра".to_string())?;
            let width = (frame_size >> 32) as u32;
            let height = frame_size as u32;
            if width == 0
                || height == 0
                || u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS
            {
                return Err(format!("недопустимый размер видео {width}x{height}"));
            }
            let output = MFCreateMediaType().map_err(|e| format!("тип кадра: {e}"))?;
            output
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| format!("видеотип кадра: {e}"))?;
            output
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| format!("RGB32 недоступен: {e}"))?;
            output
                .SetUINT64(
                    &MF_MT_FRAME_SIZE,
                    (u64::from(width) << 32) | u64::from(height),
                )
                .map_err(|e| format!("размер выходного кадра: {e}"))?;
            reader
                .SetCurrentMediaType(video_stream, None, &output)
                .map_err(|e| format!("декодер не выдал RGB32: {e}"))?;

            let mut buffer_ptr = std::ptr::null_mut();
            let mut buffer_len = 0u32;
            let mut stride = 0i32;
            let mut buffer_guard: Option<IMFMediaBuffer> = None;
            for _ in 0..MAX_SAMPLES {
                if cancelled(latest, request_id) || started.elapsed() > EXTRACT_TIMEOUT {
                    return Err("извлечение миниатюры отменено".into());
                }
                let mut flags = 0u32;
                let mut sample: Option<IMFSample> = None;
                reader
                    .ReadSample(
                        video_stream,
                        0,
                        None,
                        Some(&mut flags),
                        None,
                        Some(&mut sample),
                    )
                    .map_err(|e| format!("чтение первого кадра: {e}"))?;
                if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                    return Err("декодер видео сообщил ошибку".into());
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    return Err("видео не содержит декодируемого кадра".into());
                }
                let Some(sample) = sample else { continue };
                let media = reader
                    .GetCurrentMediaType(video_stream)
                    .map_err(|e| format!("выходной формат кадра: {e}"))?;
                stride = media
                    .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                    .map(|value| value as i32)
                    .unwrap_or_else(|_| (width * 4) as i32);
                let contiguous = sample
                    .ConvertToContiguousBuffer()
                    .map_err(|e| format!("кадр видео: {e}"))?;
                contiguous
                    .Lock(&mut buffer_ptr, None, Some(&mut buffer_len))
                    .map_err(|e| format!("буфер кадра: {e}"))?;
                buffer_guard = Some(contiguous);
                break;
            }
            if buffer_ptr.is_null() || buffer_len == 0 {
                return Err("первый кадр видео не получен".into());
            }
            let abs_stride = stride.unsigned_abs() as usize;
            let row_bytes = width as usize * 4;
            let needed = abs_stride
                .saturating_mul(height as usize - 1)
                .saturating_add(row_bytes);
            if abs_stride < row_bytes || needed > buffer_len as usize {
                if let Some(buffer) = buffer_guard.as_ref() {
                    let _ = buffer.Unlock();
                }
                return Err(format!(
                    "некорректный буфер кадра: stride={stride}, len={buffer_len}, {width}x{height}"
                ));
            }
            // MF_MT_DEFAULT_STRIDE: положительный — top-down, отрицательный —
            // bottom-up. Это отличается от знака biHeight в GDI BITMAPINFO.
            let bottom_up = stride < 0;
            let mut rgba = vec![0u8; row_bytes * height as usize];
            for y in 0..height as usize {
                let src_y = if bottom_up {
                    height as usize - 1 - y
                } else {
                    y
                };
                let src = std::slice::from_raw_parts(
                    buffer_ptr.add(src_y * abs_stride),
                    row_bytes,
                );
                let dst = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
                for x in 0..width as usize {
                    let i = x * 4;
                    // Media Foundation RGB32 — BGRA в памяти.
                    dst[i] = src[i + 2];
                    dst[i + 1] = src[i + 1];
                    dst[i + 2] = src[i];
                    dst[i + 3] = 255;
                }
            }
            if let Some(buffer) = buffer_guard.as_ref() {
                let _ = buffer.Unlock();
            }

            let (thumb_w, thumb_h) =
                fit_thumbnail(width, height, THUMB_MAX_W, THUMB_MAX_H);
            let image = image::RgbaImage::from_raw(width, height, rgba)
                .ok_or_else(|| "кадр видео не преобразован".to_string())?;
            let image = if (thumb_w, thumb_h) != (width, height) {
                image::imageops::resize(
                    &image,
                    thumb_w,
                    thumb_h,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                image
            };
            Ok(VideoThumb {
                width: image.width(),
                height: image.height(),
                rgba: image.into_raw(),
            })
        })();
        let _ = MFShutdown();
        CoUninitialize();
        result
    }
}

#[cfg(not(windows))]
fn extract_first_frame(
    _identity: &VideoThumbIdentity,
    _latest: &AtomicU64,
    _request_id: u64,
    _started: Instant,
) -> Result<VideoThumb, String> {
    Err("миниатюра видео доступна только в Windows".into())
}

fn fit_thumbnail(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (1, 1);
    }
    let scale = (max_w as f64 / width as f64)
        .min(max_h as f64 / height as f64)
        .min(1.0);
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_changes_when_file_changes() {
        let path = std::env::temp_dir().join(format!(
            "presentator_video_thumb_identity_{}.mp4",
            crate::network::net::unique_prefix()
        ));
        std::fs::write(&path, b"one").unwrap();
        let first = VideoThumbIdentity::from_path(&path).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&path, b"two-two").unwrap();
        let second = VideoThumbIdentity::from_path(&path).unwrap();
        assert_ne!(first, second, "изменение файла меняет идентичность");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn thumbnail_fit_preserves_aspect_and_never_upscales() {
        assert_eq!(fit_thumbnail(1920, 1080, 640, 360), (640, 360));
        assert_eq!(fit_thumbnail(640, 360, 640, 360), (640, 360));
        assert_eq!(fit_thumbnail(320, 180, 640, 360), (320, 180));
        let portrait = fit_thumbnail(1080, 1920, 640, 360);
        assert_eq!(portrait, (203, 360));
    }

    #[cfg(windows)]
    #[test]
    fn first_frame_is_extracted_from_real_fixture_asynchronously() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/stage12_video.mp4");
        if !path.is_file() {
            return;
        }
        let identity = VideoThumbIdentity::from_path(&path).unwrap();
        let mut thumbs = VideoThumbnailer::default();
        let request = thumbs.request(identity.clone());
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut result = None;
        while Instant::now() < deadline {
            if let Some(item) = thumbs.poll().into_iter().next() {
                result = Some(item);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let result = result.expect("миниатюра видео не подготовлена");
        assert_eq!(result.request_id, request);
        let thumb = result.result.expect("первый кадр видео");
        assert!(thumb.width > 0 && thumb.height > 0);
        assert_eq!(thumb.rgba.len(), thumb.width as usize * thumb.height as usize * 4);
        assert!(thumb.width <= THUMB_MAX_W && thumb.height <= THUMB_MAX_H);
        let pixel = |x: u32, y: u32| {
            let offset = (y as usize * thumb.width as usize + x as usize) * 4;
            &thumb.rgba[offset..offset + 3]
        };
        let dark_top = (0..thumb.height / 4)
            .flat_map(|y| (0..thumb.width / 4).map(move |x| (x, y)))
            .filter(|&(x, y)| pixel(x, y).iter().all(|channel| *channel < 128))
            .count();
        let red_bottom = (thumb.height * 3 / 4..thumb.height)
            .flat_map(|y| (0..thumb.width / 4).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let rgb = pixel(x, y);
                rgb[0] > 200 && rgb[1] < 64 && rgb[2] < 64
            })
            .count();
        assert!(dark_top > 64, "TOP timestamp background должен остаться сверху");
        assert!(red_bottom > 64, "BOTTOM left red field должен остаться снизу");
        let _ = thumbs.stop_async();
    }

    #[test]
    fn hung_backend_keeps_one_worker_and_applies_only_latest_intent() {
        let slot = Arc::new((
            Mutex::new(Slot {
                job: None,
                stop: false,
            }),
            Condvar::new(),
        ));
        let latest = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();
        let (calls_tx, calls_rx) = mpsc::channel::<u64>();
        let released = Arc::new((Mutex::new(Vec::<u64>::new()), Condvar::new()));
        let released_worker = released.clone();
        let slot_worker = slot.clone();
        let latest_worker = latest.clone();
        let worker = std::thread::spawn(move || {
            thumbnail_worker_with(slot_worker, latest_worker, tx, move |_, _, request_id, _| {
                let _ = calls_tx.send(request_id);
                let (lock, wake) = &*released_worker;
                let mut done = lock.lock().unwrap_or_else(|error| error.into_inner());
                while !done.contains(&request_id) {
                    done = wake.wait(done).unwrap_or_else(|error| error.into_inner());
                }
                Ok(VideoThumb {
                    width: 1,
                    height: 1,
                    rgba: vec![255, 0, 0, 255],
                })
            });
        });

        let identity = |len: u64| VideoThumbIdentity {
            path: PathBuf::from("C:\\test.mp4"),
            len,
            modified_ms: 0,
        };
        latest.store(1, Ordering::SeqCst);
        slot.0.lock().unwrap().job = Some(Job {
            request_id: 1,
            identity: identity(1),
        });
        slot.1.notify_one();
        assert_eq!(calls_rx.recv_timeout(Duration::from_secs(2)).unwrap(), 1);

        // Новый запрос приходит, пока backend завис. Второй worker не
        // создаётся, но последнее намерение сохраняется в slot/latest.
        latest.store(2, Ordering::SeqCst);
        slot.0.lock().unwrap().job = Some(Job {
            request_id: 2,
            identity: identity(2),
        });
        slot.1.notify_one();
        assert_eq!(latest.load(Ordering::SeqCst), 2);
        assert!(
            calls_rx.recv_timeout(Duration::from_millis(150)).is_err(),
            "второй декодирующий вызов не начинается поверх зависшего"
        );

        {
            let (lock, wake) = &*released;
            lock.lock().unwrap().push(1);
            wake.notify_all();
        }
        assert_eq!(
            calls_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            2,
            "после освобождения worker берёт последнее намерение"
        );
        assert!(
            rx.try_recv().is_err(),
            "устаревший результат первого запроса не отправлен"
        );
        {
            let (lock, wake) = &*released;
            lock.lock().unwrap().push(2);
            wake.notify_all();
        }
        let result = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(result.request_id, 2);
        assert!(rx.try_recv().is_err(), "второй worker/результат не появился");

        slot.0.lock().unwrap().stop = true;
        slot.1.notify_all();
        worker.join().unwrap();
    }

    #[test]
    fn corrupt_video_reports_compact_error_without_panic() {
        let path = std::env::temp_dir().join(format!(
            "presentator_video_thumb_bad_{}.mp4",
            crate::network::net::unique_prefix()
        ));
        std::fs::write(&path, b"not a video").unwrap();
        let identity = VideoThumbIdentity::from_path(&path).unwrap();
        let result = extract_first_frame(&identity, &AtomicU64::new(1), 1, Instant::now());
        assert!(result.is_err());
        let _ = std::fs::remove_file(&path);
    }
}
